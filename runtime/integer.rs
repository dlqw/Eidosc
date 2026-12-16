//! Little-endian fixed-width arithmetic shared by the native backends.
//! Scratch buffers belong to the caller and never escape. Padding bits in
//! an input byte need not be initialized to zero by an LLVM integer store.
use core::cmp::Ordering;

#[derive(Clone, Copy)]
pub struct Width {
    pub bits: usize,
    pub signed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    EmptyInput,
    InvalidDigit(usize),
    Overflow(usize),
    NegativeUnsigned,
}

impl Width {
    /// Read an ASCII decimal magnitude, reporting the first failing byte.
    /// Only the significant prefix of the little-endian buffer participates
    /// in each multiply, even for long runs of leading zeroes.
    pub fn parse(self, text: &[u8], out: &mut [u8]) -> Result<(), ParseError> {
        use ParseError::*;
        let (negative, start) = match text.first() {
            None => return Err(EmptyInput),
            Some(b'-') if !self.signed => return Err(NegativeUnsigned),
            Some(b'-') => (true, 1),
            Some(b'+') => (false, 1),
            _ => (false, 0),
        };
        if text.len() == start {
            return Err(InvalidDigit(start));
        }
        out.fill(0);
        let mut used = 0;
        let mut i = start;
        while i < text.len() {
            // A group of nine digits adds at most 30 bits. Near the
            // limit advance one byte at a time to preserve the first
            // error, even when an invalid digit follows an overflow.
            let grouped =
                text.len() - i >= 9 && used * 8 + 30 + usize::from(self.signed) <= self.bits;
            let count = if grouped { 9 } else { 1 };
            let mut carry = 0u64;
            for &c in &text[i..i + count] {
                if !c.is_ascii_digit() {
                    return Err(InvalidDigit(i));
                }
                carry = carry * 10 + u64::from(c - b'0');
                i += 1;
            }
            let scale = if grouped { 1_000_000_000 } else { 10 };
            let (words, tail) = out[..used].as_chunks_mut::<4>();
            for x in words {
                carry += u64::from(u32::from_le_bytes(*x)) * scale;
                *x = (carry as u32).to_le_bytes();
                carry >>= 32;
            }
            for byte in tail {
                carry += u64::from(*byte) * scale;
                *byte = carry as u8;
                carry >>= 8;
            }
            while carry != 0 {
                if used == out.len() {
                    return Err(Overflow(i - 1));
                }
                out[used] = carry as u8;
                used += 1;
                carry >>= 8;
            }
            if used == out.len()
                && (out[used - 1] & !self.mask() != 0
                    || (self.negative(out) && !(negative && self.is_min(out))))
            {
                return Err(Overflow(i - 1));
            }
        }
        if negative {
            self.negate(out);
        }
        Ok(())
    }

    fn sign(self) -> u8 {
        1 << ((self.bits - 1) % 8)
    }
    fn mask(self) -> u8 {
        self.sign() | (self.sign() - 1)
    }
    pub fn trim(self, a: &mut [u8]) {
        *a.last_mut().unwrap() &= self.mask();
    }
    fn negative(self, a: &[u8]) -> bool {
        self.signed && a[a.len() - 1] & self.sign() != 0
    }
    /// Infinite two's complement extension. The sign can be below bit 7
    /// in the final byte of a non-byte-aligned source.
    fn extended(self, a: &[u8], i: usize) -> u8 {
        let fill = if self.negative(a) { u8::MAX } else { 0 };
        match a.get(i) {
            Some(&x) if i + 1 == a.len() => (x & self.mask()) | (fill & !self.mask()),
            Some(&x) => x,
            None => fill,
        }
    }

    pub fn shift(self, a: &[u8], count: usize, right: bool, out: &mut [u8]) {
        let count = count.min(self.bits);
        let (bytes, bits) = (count / 8, count % 8);
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = if right {
                let j = i + bytes;
                let pair = u16::from_le_bytes([self.extended(a, j), self.extended(a, j + 1)]);
                (pair >> bits) as u8
            } else if i < bytes {
                0
            } else {
                let j = i - bytes;
                let pair = u16::from_le_bytes([if j == 0 { 0 } else { a[j - 1] }, a[j]]);
                ((pair << bits) >> 8) as u8
            };
        }
        self.trim(out);
    }

    /// Fit is equivalent to equality after sign- or zero-extension to a
    /// common width plus one extra byte for a possible change of sign.
    pub fn cast(self, src: &[u8], to: Self, out: &mut [u8], sat: bool) -> bool {
        for (i, b) in out.iter_mut().enumerate() {
            *b = self.extended(src, i);
        }
        to.trim(out);
        let fits =
            (0..=src.len().max(out.len())).all(|i| self.extended(src, i) == to.extended(out, i));
        if sat && !fits {
            to.limit(out, self.negative(src));
        }
        fits
    }

    fn negate(self, a: &mut [u8]) {
        let mut carry = true;
        for b in a.iter_mut() {
            (*b, carry) = (!*b).overflowing_add(u8::from(carry));
        }
        self.trim(a);
    }
    fn magnitude(self, a: &mut [u8]) -> bool {
        self.trim(a);
        let neg = self.negative(a);
        if neg {
            self.negate(a);
        }
        neg
    }
    pub fn compare(self, a: &[u8], b: &[u8]) -> Ordering {
        self.negative(b).cmp(&self.negative(a)).then_with(|| {
            let top = a.len() - 1;
            (a[top] & self.mask())
                .cmp(&(b[top] & self.mask()))
                .then_with(|| unsigned_cmp(&a[..top], &b[..top]))
        })
    }
    fn limit(self, out: &mut [u8], low: bool) {
        out.fill(if low { 0 } else { 255 });
        let last = out.last_mut().unwrap();
        *last = if self.signed {
            if low { self.sign() } else { self.sign() - 1 }
        } else {
            *last & self.mask()
        };
    }

    /// Return overflow. Saturation uses the mathematical result's sign,
    /// including subtraction below zero for unsigned inputs.
    pub fn arithmetic(self, op: u8, sat: bool, a: &mut [u8], b: &mut [u8], out: &mut [u8]) -> bool {
        self.trim(a);
        self.trim(b);
        let negative = self.negative(a);
        let (overflow, low) = if op == b'*' {
            let neg = self.magnitude(a) ^ self.magnitude(b);
            let lost = multiply(a, b, out) || out[out.len() - 1] & !self.mask() != 0;
            self.trim(out);
            // Only the negative endpoint may have magnitude 2^(bits-1).
            let overflow = lost || (self.negative(out) && !(neg && self.is_min(out)));
            if neg {
                self.negate(out);
            }
            (overflow, neg)
        } else {
            let sub = op == b'-';
            let mut carry = sub as u16;
            for ((x, y), z) in a.iter().zip(b.iter()).zip(out.iter_mut()) {
                carry += u16::from(*x) + u16::from(if sub { !*y } else { *y });
                *z = carry as u8;
                carry >>= 8;
            }
            let lost = if sub {
                carry == 0
            } else {
                carry != 0 || out[out.len() - 1] & !self.mask() != 0
            };
            self.trim(out);
            if self.signed {
                (
                    (negative == (self.negative(b) ^ sub)) && negative != self.negative(out),
                    negative,
                )
            } else {
                (lost, sub)
            }
        };
        if sat && overflow {
            self.limit(out, low);
        }
        overflow
    }
    fn is_min(self, a: &[u8]) -> bool {
        a[a.len() - 1] == self.sign() && a[..a.len() - 1].iter().all(|x| *x == 0)
    }
    /// Long division of magnitudes. Signed quotient truncates toward zero.
    pub fn divide(self, a: &mut [u8], b: &mut [u8], q: &mut [u8], r: &mut [u8]) -> bool {
        let neg_a = self.magnitude(a);
        let neg_b = self.magnitude(b);
        let Some(last) = b.iter().rposition(|x| *x != 0) else {
            return false;
        };
        if neg_a && neg_b && self.is_min(a) && last == 0 && b[0] == 1 {
            return false;
        }
        q.fill(0);
        r.fill(0);
        let m = significant(a);
        let n = last + 1;
        match m.cmp(&n).then_with(|| unsigned_cmp(&a[..m], &b[..n])) {
            Ordering::Less => r[..m].copy_from_slice(&a[..m]),
            Ordering::Equal => q[0] = 1,
            Ordering::Greater if n <= 4 => {
                q[..m].copy_from_slice(&a[..m]);
                let rem = divide_word(&mut q[..m], word(&b[..n]));
                r[..n].copy_from_slice(&rem.to_le_bytes()[..n]);
            }
            Ordering::Greater => divide_long(&mut a[..m], &mut b[..n], q, r),
        }
        if neg_a ^ neg_b {
            self.negate(q);
        }
        if neg_a {
            self.negate(r);
        }
        true
    }

    pub fn decimal(self, a: &mut [u8], mut put: impl FnMut(u8)) {
        if self.magnitude(a) {
            put(b'-');
        }
        // ceil(65535 * log10(2)) decimal digits fit in 2193 chunks.
        let mut chunks = [0u32; 2193];
        let mut n = 0;
        let mut used = significant(a);
        while used != 0 {
            chunks[n] = divide_word(&mut a[..used], 1_000_000_000);
            n += 1;
            while used > 0 && a[used - 1] == 0 {
                used -= 1;
            }
        }
        if n == 0 {
            put(b'0');
        }
        let mut started = false;
        for chunk in chunks[..n].iter().rev() {
            let mut divisor = 100_000_000;
            while divisor != 0 {
                let digit = chunk / divisor % 10;
                started |= digit != 0;
                if started {
                    put(b'0' + digit as u8);
                }
                divisor /= 10;
            }
        }
    }
}

fn significant(a: &[u8]) -> usize {
    a.iter().rposition(|x| *x != 0).map_or(0, |i| i + 1)
}

// The most significant word may have only one, two or three bytes.
// Never read past a partial word or assume alignment of the byte buffers.
fn word(bytes: &[u8]) -> u32 {
    let mut raw = [0; 4];
    raw[..bytes.len()].copy_from_slice(bytes);
    u32::from_le_bytes(raw)
}

#[inline]
fn divide_word(a: &mut [u8], divisor: u32) -> u32 {
    let (words, tail) = a.as_chunks_mut::<4>();
    let divisor = u64::from(divisor);
    let mut rem = u64::from(word(tail));
    tail.copy_from_slice(&((rem / divisor) as u32).to_le_bytes()[..tail.len()]);
    rem %= divisor;
    for x in words.iter_mut().rev() {
        let pair = (rem << 32) | u64::from(u32::from_le_bytes(*x));
        *x = ((pair / divisor) as u32).to_le_bytes();
        rem = pair % divisor;
    }
    rem as u32
}

// Keep the top word plus carry in a register. This lets us normalize
// in place without requiring extra space at the maximum width.
fn normalize(low: &mut [[u8; 4]], top: u32, shift: u32) -> u64 {
    let mut carry = 0;
    for x in low {
        let wide = u64::from(u32::from_le_bytes(*x)) << shift | carry;
        *x = (wide as u32).to_le_bytes();
        carry = wide >> 32;
    }
    u64::from(top) << shift | carry
}

fn split_top(a: &mut [u8]) -> (&mut [[u8; 4]], u32) {
    let (low, top) = a.split_at_mut((a.len() - 1) / 4 * 4);
    (low.as_chunks_mut::<4>().0, word(top))
}

// Normalized base-2^32 long division. Each quotient digit consumes one
// word from the dividend. A divisor with at least two words leaves room
// for all quotient words, even if the dividend's high word was partial.
fn divide_long(a: &mut [u8], b: &mut [u8], q: &mut [u8], r: &mut [u8]) {
    let (v, v_top) = split_top(b);
    let (u, u_top) = split_top(a);
    let shift = v_top.leading_zeros();
    let head = normalize(v, v_top, shift);
    let mut pair = normalize(u, u_top, shift);
    let digits = u.len() - v.len() + 1;
    for (i, dst) in q[..digits * 4].chunks_exact_mut(4).enumerate().rev() {
        let window = &mut u[i..i + v.len()];
        let mut digit = (pair / head).min(u64::from(u32::MAX));
        let mut borrow = 0;
        for (x, y) in window.iter_mut().zip(v.iter()) {
            let product = digit * u64::from(u32::from_le_bytes(*y)) + borrow;
            let (diff, lost) = u32::from_le_bytes(*x).overflowing_sub(product as u32);
            *x = diff.to_le_bytes();
            borrow = (product >> 32) + u64::from(lost);
        }
        // The leading divisor word is >= 2^31, so the trial digit
        // overestimates by at most two. A wrapped difference is negative.
        pair = pair.wrapping_sub(digit * head + borrow);
        while pair > u64::from(u32::MAX) {
            digit -= 1;
            let mut carry = 0;
            for (x, y) in window.iter_mut().zip(v.iter()) {
                carry += u64::from(u32::from_le_bytes(*x)) + u64::from(u32::from_le_bytes(*y));
                *x = (carry as u32).to_le_bytes();
                carry >>= 32;
            }
            pair = pair.wrapping_add(head + carry);
        }
        dst.copy_from_slice(&(digit as u32).to_le_bytes());
        if i > 0 {
            pair = pair << 32 | u64::from(u32::from_le_bytes(window[v.len() - 1]));
        }
    }
    let (low, top) = r.split_at_mut(4 * v.len());
    let len = top.len().min(4);
    top[..len].copy_from_slice(&((pair >> shift) as u32).to_le_bytes()[..len]);
    for (x, dst) in u[..v.len()].iter().zip(low.chunks_exact_mut(4)).rev() {
        pair = pair << 32 | u64::from(u32::from_le_bytes(*x));
        dst.copy_from_slice(&((pair >> shift) as u32).to_le_bytes());
    }
}

fn unsigned_cmp(a: &[u8], b: &[u8]) -> Ordering {
    a.iter().rev().cmp(b.iter().rev())
}

fn multiply(a: &[u8], b: &[u8], out: &mut [u8]) -> bool {
    let used = significant(b);
    if used <= 4 {
        // Small constant multipliers are common in hashes and recurrences.
        // There is only one row, so write it directly, including zeroes.
        let factor = u64::from(word(&b[..used]));
        let (input, tail) = a.as_chunks::<4>();
        let (output, rest) = out.as_chunks_mut::<4>();
        let mut carry = 0;
        for (x, dst) in input.iter().zip(output) {
            carry += factor * u64::from(u32::from_le_bytes(*x));
            *dst = (carry as u32).to_le_bytes();
            carry >>= 32;
        }
        for (x, dst) in tail.iter().zip(rest) {
            carry += factor * u64::from(*x);
            *dst = carry as u8;
            carry >>= 8;
        }
        return carry != 0;
    }
    out.fill(0);
    let mut overflow = false;
    for (i, x) in a.chunks(4).enumerate() {
        let factor = u64::from(word(x));
        if factor == 0 {
            continue;
        }
        let dst = &mut out[4 * i..];
        let len = used.min(dst.len());
        overflow |= used > len;
        let mut carry = 0;
        let (words, tail) = dst[..len].as_chunks_mut::<4>();
        for (z, y) in words.iter_mut().zip(b.as_chunks::<4>().0) {
            // (2^32-1)^2 + 2*(2^32-1) still fits in u64.
            carry += factor * u64::from(u32::from_le_bytes(*y)) + u64::from(u32::from_le_bytes(*z));
            *z = (carry as u32).to_le_bytes();
            carry >>= 32;
        }
        for (z, y) in tail.iter_mut().zip(&b[len / 4 * 4..]) {
            carry += factor * u64::from(*y) + u64::from(*z);
            *z = carry as u8;
            carry >>= 8;
        }
        // All previous rows end before this position.
        for byte in dst[len..].iter_mut().take(4) {
            *byte = carry as u8;
            carry >>= 8;
        }
        overflow |= carry != 0;
    }
    overflow
}
