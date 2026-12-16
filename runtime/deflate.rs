// RFC 1950, 1951, 1952. No global state, host libraries or heap allocator.
// A sizing pass validates structure and enforces the caller's output limit.
// The second pass fills a single caller-owned buffer and validates checksums.
use core::result::Result as StdResult;
pub type Failure = (i32, usize);
type Result<T> = StdResult<T, Failure>;
const TRUNCATED: i32 = 1;
const HEADER: i32 = 2;
const DICTIONARY: i32 = 3;
const BLOCK: i32 = 4;
const TREE: i32 = 5;
const DISTANCE: i32 = 6;
const LIMIT: i32 = 7;
const CHECKSUM: i32 = 8;
const TRAILING: i32 = 9;

const LENGTHS: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const DISTANCES: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
fn length_bits(i: usize) -> usize {
    if i == 28 {
        0
    } else {
        (i / 4).saturating_sub(1)
    }
}
fn distance_bits(i: usize) -> usize {
    (i / 2).saturating_sub(1)
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in bytes.chunks(5552) {
        for &c in chunk {
            a += u32::from(c);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}
const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut x = i as u32;
        let mut j = 0;
        while j < 8 {
            x = if x & 1 != 0 {
                (x >> 1) ^ 0xedb88320
            } else {
                x >> 1
            };
            j += 1;
        }
        table[i] = x;
        i += 1;
    }
    table
}
const CRC: [u32; 256] = crc_table();
fn crc32(bytes: &[u8]) -> u32 {
    !bytes
        .iter()
        .fold(!0u32, |v, &b| CRC[usize::from(v as u8 ^ b)] ^ (v >> 8))
}

struct Reader<'a> {
    input: &'a [u8],
    pos: usize,
    bits: u32,
    left: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.input.len() - self.pos {
            return Err((TRUNCATED, self.input.len()));
        }
        let start = self.pos;
        self.pos += n;
        Ok(&self.input[start..self.pos])
    }
    fn le16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn le32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn align(&mut self) {
        self.left = 0;
        self.bits = 0;
    }
    fn read(&mut self, n: usize) -> Result<usize> {
        while self.left < n {
            self.bits |= u32::from(self.take(1)?[0]) << self.left;
            self.left += 8;
        }
        let x = self.bits & ((1 << n) - 1);
        self.bits >>= n;
        self.left -= n;
        Ok(x as usize)
    }
    fn last(&self) -> usize {
        self.pos.saturating_sub(1)
    }
    fn gzip_header(&mut self) -> Result<()> {
        let start = self.pos;
        let head = self.take(10)?;
        let flags = head[3];
        if head[..3] != [31, 139, 8] || flags & 224 != 0 {
            return Err((HEADER, start));
        }
        if flags & 4 != 0 {
            let n = self.le16()?;
            self.take(n as usize)?;
        }
        for flag in [8, 16] {
            if flags & flag != 0 {
                while self.take(1)?[0] != 0 {}
            }
        }
        if flags & 2 != 0 {
            let end = self.pos;
            if self.le16()? != crc32(&self.input[start..end]) as u16 {
                return Err((CHECKSUM, end));
            }
        }
        Ok(())
    }
}

struct Huffman {
    counts: [usize; 16],
    symbols: [u16; 288],
}
impl Huffman {
    fn build(widths: &[u8], at: usize, allow_single: bool, allow_empty: bool) -> Result<Self> {
        let mut counts = [0; 16];
        for &w in widths {
            counts[usize::from(w)] += 1;
        }
        let mut next = [0; 16];
        let (mut count, mut free) = (0, 1usize);
        for i in 1..16 {
            free = (free * 2).checked_sub(counts[i]).ok_or((TREE, at))?;
            next[i] = count;
            count += counts[i];
        }
        if free != 0 && !(allow_single && count == 1 && counts[1] == 1 || allow_empty && count == 0)
        {
            return Err((TREE, at));
        }
        let mut symbols = [0; 288];
        for (symbol, &width) in widths.iter().enumerate() {
            if width > 0 {
                let slot = &mut next[usize::from(width)];
                symbols[*slot] = symbol as u16;
                *slot += 1;
            }
        }
        Ok(Self { counts, symbols })
    }
    fn symbol(&self, src: &mut Reader<'_>) -> Result<usize> {
        let (mut code, mut first, mut start) = (0, 0, 0);
        for width in 1..=15 {
            code = code * 2 + src.read(1)?;
            let n = self.counts[width];
            if code < first + n {
                return Ok(self.symbols[start + code - first] as usize);
            }
            start += n;
            first = (first + n) * 2;
        }
        Err((TREE, src.last()))
    }
}

fn trees(src: &mut Reader<'_>, fixed: bool) -> Result<(Huffman, Huffman)> {
    if fixed {
        let mut codes = [8; 288];
        codes[144..256].fill(9);
        codes[256..280].fill(7);
        return Ok((
            Huffman::build(&codes, 0, false, false)?,
            Huffman::build(&[5; 32], 0, false, false)?,
        ));
    }
    let lit = 257 + src.read(5)?;
    let dist = 1 + src.read(5)?;
    let n = 4 + src.read(4)?;
    if lit > 286 {
        return Err((TREE, src.last()));
    }
    let mut lengths = [0; 19];
    for &i in [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ]
    .iter()
    .take(n)
    {
        lengths[i] = src.read(3)? as u8;
    }
    let codes = Huffman::build(&lengths, src.last(), false, false)?;
    let mut widths = [0; 318];
    let mut pos = 0;
    while pos < lit + dist {
        let (value, repeat) = match codes.symbol(src)? {
            16 if pos == 0 => return Err((TREE, src.last())),
            16 => (widths[pos - 1], 3 + src.read(2)?),
            17 => (0, 3 + src.read(3)?),
            18 => (0, 11 + src.read(7)?),
            w => (w as u8, 1),
        };
        if pos + repeat > lit + dist {
            return Err((TREE, src.last()));
        }
        widths[pos..pos + repeat].fill(value);
        pos += repeat;
    }
    if widths[256] == 0 {
        return Err((TREE, src.last()));
    }
    Ok((
        Huffman::build(&widths[..lit], src.last(), true, false)?,
        Huffman::build(&widths[lit..pos], src.last(), true, true)?,
    ))
}

struct Output<'a> {
    bytes: Option<&'a mut [u8]>,
    size: usize,
    limit: usize,
}
impl Output<'_> {
    fn reserve(&mut self, n: usize, at: usize) -> Result<usize> {
        let start = self.size;
        if n > self.limit - start {
            return Err((LIMIT, at));
        }
        self.size += n;
        Ok(start)
    }
    fn push(&mut self, bytes: &[u8], at: usize) -> Result<()> {
        let pos = self.reserve(bytes.len(), at)?;
        if let Some(out) = &mut self.bytes {
            out[pos..self.size].copy_from_slice(bytes);
        }
        Ok(())
    }
}

fn inflate(src: &mut Reader<'_>, out: &mut Output<'_>, window: usize) -> Result<()> {
    let base = out.size;
    loop {
        let last = src.read(1)?;
        let kind = src.read(2)?;
        if kind == 3 {
            return Err((BLOCK, src.last()));
        }
        if kind == 0 {
            src.align();
            let n = src.le16()?;
            if src.le16()? != !n {
                return Err((BLOCK, src.last()));
            }
            let start = src.pos;
            out.push(src.take(n as usize)?, start)?;
        } else {
            let (lit, dist) = trees(src, kind == 1)?;
            loop {
                let code = lit.symbol(src)?;
                match code {
                    0..=255 => out.push(&[code as u8], src.last())?,
                    256 => break,
                    257..=285 => {
                        let i = code - 257;
                        let len = LENGTHS[i] + src.read(length_bits(i))?;
                        let j = dist.symbol(src)?;
                        if j >= 30 {
                            return Err((DISTANCE, src.last()));
                        }
                        let back = DISTANCES[j] + src.read(distance_bits(j))?;
                        if back > out.size - base || back > window {
                            return Err((DISTANCE, src.last()));
                        }
                        let start = out.reserve(len, src.last())?;
                        if let Some(bytes) = &mut out.bytes {
                            // DEFLATE permits an overlapping match (including distance one).
                            for k in start..start + len {
                                bytes[k] = bytes[k - back];
                            }
                        }
                    }
                    _ => return Err((BLOCK, src.last())),
                }
            }
        }
        if last != 0 {
            src.align();
            return Ok(());
        }
    }
}

fn decode(format: i32, input: &[u8], limit: usize, bytes: Option<&mut [u8]>) -> Result<usize> {
    let mut src = Reader {
        input,
        pos: 0,
        bits: 0,
        left: 0,
    };
    let mut out = Output {
        bytes,
        size: 0,
        limit,
    };
    loop {
        let base = out.size;
        let mut window = 32768;
        if format == 1 {
            let h = src.take(2)?;
            if h[0] & 15 != 8
                || h[0] >> 4 > 7
                || !u16::from_be_bytes([h[0], h[1]]).is_multiple_of(31)
            {
                return Err((HEADER, 0));
            }
            if h[1] & 32 != 0 {
                return Err((DICTIONARY, 1));
            }
            window = 1 << (8 + (h[0] >> 4));
        } else if format == 2 {
            src.gzip_header()?;
        }
        inflate(&mut src, &mut out, window)?;
        let end = src.pos;
        if format == 1 {
            let checksum = src.le32()?.swap_bytes();
            if let Some(data) = &out.bytes
                && adler32(&data[..out.size]) != checksum
            {
                return Err((CHECKSUM, end));
            }
        } else if format == 2 {
            let crc = src.le32()?;
            let size = src.le32()?;
            if size != (out.size - base) as u32 {
                return Err((CHECKSUM, end + 4));
            }
            if let Some(data) = &out.bytes
                && crc32(&data[base..out.size]) != crc
            {
                return Err((CHECKSUM, end));
            }
        }
        if src.pos == input.len() {
            return Ok(out.size);
        }
        if format != 2 || !input[src.pos..].starts_with(&[31, 139]) {
            return Err((TRAILING, src.pos));
        }
    }
}

struct Writer<'a> {
    bytes: Option<&'a mut [u8]>,
    size: usize,
    bits: u32,
    used: usize,
}
impl Writer<'_> {
    fn emit(&mut self, value: usize, n: usize) {
        self.bits |= (value as u32) << self.used;
        self.used += n;
        while self.used >= 8 {
            if let Some(bytes) = &mut self.bytes {
                bytes[self.size] = self.bits as u8;
            }
            self.size += 1;
            self.used -= 8;
            self.bits >>= 8;
        }
    }
    fn code(&mut self, code: usize, n: usize) {
        self.emit(code.reverse_bits() >> (usize::BITS as usize - n), n);
    }
    fn symbol(&mut self, value: usize) {
        match value {
            0..=143 => self.code(0x30 + value, 8),
            144..=255 => self.code(0x190 + value - 144, 9),
            256..=279 => self.code(value - 256, 7),
            _ => self.code(0xc0 + value - 280, 8),
        }
    }
    fn backref(&mut self, length: usize, distance: usize) {
        let i = LENGTHS.partition_point(|&v| v <= length) - 1;
        self.symbol(257 + i);
        self.emit(length - LENGTHS[i], length_bits(i));
        let j = DISTANCES.partition_point(|&v| v <= distance) - 1;
        self.code(j, 5);
        self.emit(distance - DISTANCES[j], distance_bits(j));
    }
}

// One candidate per three-byte prefix hash bounds the work even for adversarial input.
fn fixed(input: &[u8], bytes: Option<&mut [u8]>) -> usize {
    let mut out = Writer {
        bytes,
        size: 0,
        bits: 0,
        used: 0,
    };
    out.emit(3, 3);
    let mut prev = [usize::MAX; 4096];
    let mut i = 0;
    while i + 2 < input.len() {
        let key = ((usize::from(input[i]) * 251 + usize::from(input[i + 1])) * 251
            + usize::from(input[i + 2]))
            % 4096;
        let start = core::mem::replace(&mut prev[key], i);
        if start != usize::MAX && i - start <= 32768 {
            let mut n = 0;
            while n < 258 && i + n < input.len() && input[i + n] == input[start + n] {
                n += 1;
            }
            if n >= 3 {
                out.backref(n, i - start);
                i += n;
                continue;
            }
        }
        out.symbol(usize::from(input[i]));
        i += 1;
    }
    for &b in &input[i..] {
        out.symbol(usize::from(b));
    }
    out.symbol(256);
    if out.used != 0 {
        out.emit(0, 8 - out.used);
    }
    out.size
}

fn stored_size(n: usize) -> usize {
    n + n.div_ceil(65535).max(1) * 5
}
fn stored(mut input: &[u8], mut bytes: &mut [u8]) {
    loop {
        let n = input.len().min(65535) as u16;
        let (part, rest) = input.split_at(usize::from(n));
        bytes[0] = u8::from(rest.is_empty());
        bytes[1..3].copy_from_slice(&n.to_le_bytes());
        bytes[3..5].copy_from_slice(&(!n).to_le_bytes());
        let end = 5 + part.len();
        bytes[5..end].copy_from_slice(part);
        if rest.is_empty() {
            return;
        }
        input = rest;
        bytes = &mut bytes[end..];
    }
}

pub fn plan(mode: i32, input: &[u8], limit: usize) -> Result<usize> {
    let limit = limit.min(isize::MAX as usize - 64);
    match mode {
        0..=2 => {
            let size = fixed(input, None).min(stored_size(input.len())) + [0, 6, 18][mode as usize];
            if size > limit {
                Err((LIMIT, input.len()))
            } else {
                Ok(size)
            }
        }
        3..=5 => decode(mode - 3, input, limit, None),
        _ => Err((HEADER, 0)),
    }
}

// The buffer size must come from plan with the identical mode and input.
pub fn run(mode: i32, input: &[u8], out: &mut [u8]) -> Result<()> {
    let n = out.len();
    let payload = match mode {
        0 => out,
        1 => {
            out[..2].copy_from_slice(&[0x78, 1]);
            out[n - 4..].copy_from_slice(&adler32(input).to_be_bytes());
            &mut out[2..n - 4]
        }
        2 => {
            out[..10].copy_from_slice(&[31, 139, 8, 0, 0, 0, 0, 0, 0, 255]);
            out[n - 8..n - 4].copy_from_slice(&crc32(input).to_le_bytes());
            out[n - 4..].copy_from_slice(&(input.len() as u32).to_le_bytes());
            &mut out[10..n - 8]
        }
        3..=5 => return decode(mode - 3, input, n, Some(out)).map(|_| ()),
        _ => return Err((HEADER, 0)),
    };
    if payload.len() == stored_size(input.len()) {
        stored(input, payload);
    } else {
        fixed(input, Some(payload));
    }
    Ok(())
}
