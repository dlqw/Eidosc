// Unicode 17.0.0 default mappings, normalization and extended grapheme clusters.
// The embedding module supplies unicode_data.rs in the compiler, runtime
// and generated Rust programs. All entry points borrow immutable UTF-8.

fn properties(c: u32) -> u32 {
    PROPS[STARTS.partition_point(|&x| x <= c) - 1]
}

fn mapping(table: &'static [u32], c: u32) -> Option<&'static [u32]> {
    let (mut lo, mut hi) = (0, table.len() / 2);
    while lo < hi {
        let mid = (lo + hi) / 2;
        match c.cmp(&table[mid * 2]) {
            core::cmp::Ordering::Less => hi = mid,
            core::cmp::Ordering::Greater => lo = mid + 1,
            core::cmp::Ordering::Equal => {
                let desc = table[mid * 2 + 1] as usize;
                let start = desc >> 5;
                return Some(&POOL[start..start + (desc & 31)]);
            }
        }
    }
    None
}

const S: u32 = 0xac00;
const L: u32 = 0x1100;
const V: u32 = 0x1161;
const T: u32 = 0x11a7;
const N: u32 = 21 * 28;

fn compose(a: u32, b: u32) -> Option<u32> {
    if (L..L + 19).contains(&a) && (V..V + 21).contains(&b) {
        return Some(S + (a - L) * N + (b - V) * 28);
    }
    if (S..S + 19 * N).contains(&a) && (a - S).is_multiple_of(28) && (T + 1..T + 28).contains(&b) {
        return Some(a + b - T);
    }
    PAIRS
        .binary_search(&((u64::from(a) << 21) | u64::from(b)))
        .ok()
        .map(|i| COMPOSED[i])
}

// Modes 0..3 are NFD, NFC, NFKD, NFKC. Modes 4..6 are full case folding,
// default lowercasing (including Final_Sigma), and default uppercasing.
fn expand(mode: u32, text: &str, mut emit: impl FnMut(u32)) {
    let table = match mode {
        0 | 1 => CANON,
        2 | 3 => COMPAT,
        4 => FOLD,
        5 => LOWER,
        _ => UPPER,
    };
    let mut before = false;
    for (i, ch) in text.char_indices() {
        let c = u32::from(ch);
        if mode <= 3 && (S..S + 19 * N).contains(&c) {
            let n = c - S;
            emit(L + n / N);
            emit(V + n % N / 28);
            if !n.is_multiple_of(28) {
                emit(T + n % 28);
            }
            continue;
        }
        if mode == 5 {
            let flags = properties(c);
            if c == 0x3a3 && before {
                let next = text[i + ch.len_utf8()..]
                    .chars()
                    .map(|x| properties(x.into()))
                    .find(|p| p & 256 == 0);
                if next.is_none_or(|p| p & 128 == 0) {
                    emit(0x3c2);
                    before = true;
                    continue;
                }
            }
            if flags & 256 == 0 {
                before = flags & 128 != 0;
            }
        }
        if let Some(seq) = mapping(table, c) {
            for &x in seq {
                emit(x);
            }
        } else {
            emit(c);
        }
    }
}

fn combining(c: u32) -> usize {
    (properties(c) >> 9) as usize
}

// Stable counting sort only where canonical order was violated. This also
// bounds the work on an adversarially long sequence of combining marks.
fn reorder(xs: &mut [u32], scratch: &mut [u32]) {
    let mut first = 0;
    let mut previous = 0;
    let mut unordered = false;
    for i in 0..=xs.len() {
        let class = if i == xs.len() { 0 } else { combining(xs[i]) };
        if class == 0 {
            if unordered {
                let mut counts = [0usize; 256];
                for &c in &xs[first..i] {
                    counts[combining(c)] += 1;
                }
                let mut offset = 0;
                for n in &mut counts {
                    let size = *n;
                    *n = offset;
                    offset += size;
                }
                for &c in &xs[first..i] {
                    let next = &mut counts[combining(c)];
                    scratch[*next] = c;
                    *next += 1;
                }
                xs[first..i].copy_from_slice(&scratch[..i - first]);
            }
            first = i + 1;
            unordered = false;
        } else if class < previous {
            unordered = true;
        }
        previous = class;
    }
}

fn recompose(xs: &mut [u32]) -> usize {
    let mut starter = None;
    let (mut written, mut previous) = (0, 0);
    for i in 0..xs.len() {
        let c = xs[i];
        let class = combining(c);
        if (previous == 0 || previous < class)
            && let Some(j) = starter
            && let Some(combined) = compose(xs[j], c)
        {
            xs[j] = combined;
            continue;
        }
        if class == 0 {
            starter = Some(written);
        }
        xs[written] = c;
        written += 1;
        previous = class;
    }
    written
}

pub fn workspace(mode: u32, text: &str) -> usize {
    let mut count = 0usize;
    expand(mode, text, |_| count += 1);
    count.saturating_mul(2)
}

pub fn convert<'a>(mode: u32, text: &str, work: &'a mut [u32]) -> &'a str {
    let (xs, scratch) = work.split_at_mut(work.len() / 2);
    let mut used = 0;
    expand(mode, text, |c| {
        xs[used] = c;
        used += 1;
    });
    if mode < 4 {
        reorder(&mut xs[..used], scratch);
        if mode == 1 || mode == 3 {
            used = recompose(&mut xs[..used]);
        }
    }
    // SAFETY: scratch is disjoint from xs and initialized. Each scalar
    // needs at most four bytes. Only the prefix written by encode_utf8
    // becomes part of the returned string.
    let bytes = unsafe {
        core::slice::from_raw_parts_mut(scratch.as_mut_ptr().cast::<u8>(), scratch.len() * 4)
    };
    let mut end = 0;
    for &c in &xs[..used] {
        end += char::from_u32(c)
            .unwrap()
            .encode_utf8(&mut bytes[end..])
            .len();
    }
    unsafe { core::str::from_utf8_unchecked(&bytes[..end]) }
}

// UAX #29, extended grapheme clusters. The state records the suffixes
// needed by GB9c, GB11 and the regional indicator parity rule.
#[derive(Default)]
struct Boundary {
    prior: u32,
    indic: u32,
    pictographic: bool,
    joined: bool,
    odd: bool,
}

impl Boundary {
    fn push(&mut self, c: char) -> bool {
        let p = properties(c.into());
        let (a, b) = (self.prior, p & 15);
        let pict = p & 16 != 0;
        let incb = (p >> 5) & 3;
        let split = match (a, b) {
            (1, 2) => false,
            (1..=3, _) | (_, 1..=3) => true,
            (9, 9 | 10 | 12 | 13) | (12 | 10, 10 | 11) | (13 | 11, 11) => false,
            (_, 4 | 5 | 8) | (7, _) => false,
            _ if self.indic == 3 && incb == 1 => false,
            _ if self.joined && pict => false,
            (6, 6) if self.odd => false,
            _ => true,
        };
        self.indic = match incb {
            1 => 1,
            2 => self.indic,
            3 if self.indic != 0 => 3,
            _ => 0,
        };
        self.joined = self.pictographic && b == 5;
        self.pictographic = pict || (self.pictographic && b == 4);
        self.odd = b == 6 && !self.odd;
        self.prior = b;
        split
    }
}

pub fn graphemes(text: &str) -> impl Iterator<Item = &str> {
    let mut state = Boundary::default();
    let mut chars = text.char_indices();
    let mut start = 0;
    core::iter::from_fn(move || {
        for (i, c) in chars.by_ref() {
            if state.push(c) && i > start {
                let result = &text[start..i];
                start = i;
                return Some(result);
            }
        }
        let rest = &text[start..];
        start = text.len();
        (!rest.is_empty()).then_some(rest)
    })
}
