// All locale handles and input strings are constructed by stdlib/locale.eidos.
struct Profile {
    name: &'static str,
    zero: u32,
    minus: &'static str,
    decimal: &'static str,
    group: &'static str,
    primary: usize,
    secondary: usize,
    minimum: usize,
    date: &'static str,
    cardinal: u8,
    ordinal: u8,
}

pub fn resolve(tag: &str) -> usize {
    if !tag.is_ascii() || tag.len() > 32 {
        return 0;
    }
    let mut key = [0u8; 32];
    for (byte, c) in key.iter_mut().zip(tag.bytes()) {
        *byte = if c == b'_' {
            b'-'
        } else {
            c.to_ascii_lowercase()
        };
    }
    NAMES
        .binary_search_by(|(name, _)| name.as_bytes().cmp(&key[..tag.len()]))
        .map_or(0, |i| NAMES[i].1 + 1)
}

fn digits(p: &Profile, s: &str, write: &mut impl FnMut(&str)) {
    if p.zero == 48 {
        write(s);
        return;
    }
    for c in s.bytes() {
        let numeral = char::from_u32(p.zero + u32::from(c - b'0')).unwrap();
        write(numeral.encode_utf8(&mut [0; 4]));
    }
}

fn number(p: &Profile, s: &str, write: &mut impl FnMut(&str)) {
    let raw = if let Some(rest) = s.strip_prefix('-') {
        write(p.minus);
        rest
    } else {
        s
    };
    let (integer, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    let mut rest = integer;
    if integer.len() >= p.minimum {
        let first = (integer.len() - p.primary - 1) % p.secondary + 1;
        digits(p, &integer[..first], write);
        rest = &integer[first..];
        while rest.len() > p.primary {
            write(p.group);
            digits(p, &rest[..p.secondary], write);
            rest = &rest[p.secondary..];
        }
        write(p.group);
    }
    digits(p, rest, write);
    if !fraction.is_empty() {
        write(p.decimal);
        digits(p, fraction, write);
    }
}

// The calendar enforces years 1..9999. The input is the decimal rendering
// of year * 10000 + month * 100 + day. Only the year can lack leading zeros.
fn date(p: &Profile, s: &str, write: &mut impl FnMut(&str)) {
    let (year, md) = s.split_at(s.len() - 4);
    let (month, day) = md.split_at(2);
    let mut chars = p.date.chars().peekable();
    while let Some(field) = chars.next() {
        let both = chars.peek() == Some(&field);
        if both {
            chars.next();
        }
        match field {
            'y' if both && year.len() == 1 => {
                digits(p, "0", write);
                digits(p, year, write);
            }
            'y' if both => digits(p, &year[year.len() - 2..], write),
            'y' => digits(p, year, write),
            'd' | 'M' => {
                let part = if field == 'd' { day } else { month };
                digits(
                    p,
                    if both {
                        part
                    } else {
                        part.trim_start_matches('0')
                    },
                    write,
                );
            }
            'r' => {
                const ROMAN: [&str; 12] = [
                    "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii",
                ];
                write(ROMAN[month.parse::<usize>().unwrap() - 1]);
            }
            c => write(c.encode_utf8(&mut [0; 4])),
        }
    }
}

pub fn render(mode: u32, handle: usize, s: &str, mut write: impl FnMut(&str)) {
    let profile = &PROFILES[handle - 1];
    match mode {
        0 => number(profile, s, &mut write),
        1 => date(profile, s, &mut write),
        _ => write(profile.name),
    }
}

// The generator verifies all comparison limits are below 10^6 and all
// moduli divide it. Keep an extra high digit to distinguish large values.
fn operand(digits: &str) -> usize {
    let significant = digits.trim_start_matches('0');
    let mut value = 0;
    if significant.len() > 6 {
        value = 1;
    }
    for b in significant[significant.len().saturating_sub(6)..].bytes() {
        value = value * 10 + usize::from(b - b'0');
    }
    value
}

struct Operands {
    i: usize,
    v: usize,
    f: usize,
    t: usize,
}

impl Operands {
    fn test(&self, var: u8, modulus: usize, ranges: &[(usize, usize)]) -> bool {
        let mut value = match var {
            b'n' if self.t != 0 => return false,
            b'n' | b'i' => self.i,
            b'v' => self.v,
            b'f' => self.f,
            b't' => self.t,
            // Plain decimal input never has a compact-notation exponent.
            _ => 0,
        };
        if modulus != 0 {
            value %= modulus;
        }
        ranges.iter().any(|&(lo, hi)| lo <= value && value <= hi)
    }
}

pub fn category(ordinal: u32, handle: usize, s: &str) -> u32 {
    let profile = &PROFILES[handle - 1];
    let raw = s.strip_prefix('-').unwrap_or(s);
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    let operands = Operands {
        i: operand(whole),
        v: fraction.len(),
        f: operand(fraction),
        t: operand(fraction.trim_end_matches('0')),
    };
    select_rule(
        if ordinal == 0 {
            profile.cardinal
        } else {
            profile.ordinal
        },
        &operands,
    )
}
