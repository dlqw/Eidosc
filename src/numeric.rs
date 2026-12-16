//! Sealed arithmetic domains. Type inference, evaluation and both code
//! generators use the same signatures and width information.
use crate::types::Ty;
use num_bigint::BigInt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scalar {
    And,
    Or,
    Xor,
    Not,
    Shl,
    Shr,
    Width,
    Min,
    Max,
    Checked,
    Wrap,
    Saturate,
    ToLe,
    ToBe,
    FromLe,
    FromBe,
    Parse,
}

impl Scalar {
    pub const ALL: &'static [(&'static str, Self, &'static str)] = &[
        (
            "Int.parse",
            Self::Parse,
            "Text -> Result(Int.ParseError, a)",
        ),
        ("Int.bitAnd", Self::And, "a -> a -> a"),
        ("Int.bitOr", Self::Or, "a -> a -> a"),
        ("Int.bitXor", Self::Xor, "a -> a -> a"),
        ("Int.bitNot", Self::Not, "a -> a"),
        ("Int.shiftLeft", Self::Shl, "a -> usize -> a"),
        ("Int.shiftRight", Self::Shr, "a -> usize -> a"),
        ("Int.width", Self::Width, "a -> usize"),
        ("Int.minValue", Self::Min, "() -> a"),
        ("Int.maxValue", Self::Max, "() -> a"),
        ("Int.checkedCast", Self::Checked, "a -> Option(b)"),
        ("Int.wrapCast", Self::Wrap, "a -> b"),
        ("Int.saturatingCast", Self::Saturate, "a -> b"),
        ("Int.toBytesLE", Self::ToLe, "a -> Array(u8)"),
        ("Int.toBytesBE", Self::ToBe, "a -> Array(u8)"),
        ("Int.fromBytesLE", Self::FromLe, "Array(u8) -> Option(a)"),
        ("Int.fromBytesBE", Self::FromBe, "Array(u8) -> Option(a)"),
    ];
    pub fn lookup(name: &str) -> Option<Self> {
        if !name.starts_with("Int.") {
            return None;
        }
        Self::ALL
            .iter()
            .find(|(key, _, _)| *key == name)
            .map(|entry| entry.1)
    }
    pub fn cast(self) -> bool {
        matches!(self, Self::Checked | Self::Wrap | Self::Saturate)
    }
    pub fn allocates(self) -> bool {
        matches!(self, Self::ToLe | Self::ToBe)
    }
    pub fn optional(self) -> bool {
        matches!(self, Self::Checked | Self::FromBe | Self::FromLe)
    }
    pub fn result(self, output: &Ty) -> &Ty {
        if self == Self::Parse {
            output.parts().1[1]
        } else if self.optional() {
            output.parts().1[0]
        } else {
            output
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
}
impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Sub => "sub",
            Self::Mul => "mul",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Numeric {
    Checked(Op),
    Saturating(Op),
    Fma,
}
use Numeric::*;

pub(crate) const OPERATIONS: [(&str, Numeric); 7] = [
    ("checkedAdd", Checked(Op::Add)),
    ("checkedSub", Checked(Op::Sub)),
    ("checkedMul", Checked(Op::Mul)),
    ("saturatingAdd", Saturating(Op::Add)),
    ("saturatingSub", Saturating(Op::Sub)),
    ("saturatingMul", Saturating(Op::Mul)),
    ("fma", Fma),
];
impl Numeric {
    pub fn lookup(name: &str) -> Option<Self> {
        OPERATIONS
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, op)| *op)
    }
    pub fn checked(self) -> bool {
        matches!(self, Checked(_))
    }
    pub fn class(self) -> &'static str {
        if self == Fma { "#Floating" } else { "#Integer" }
    }
    pub fn arity(self) -> usize {
        if self == Fma { 3 } else { 2 }
    }
    pub fn signature(self) -> Ty {
        let t = Ty::name("a");
        let out = if self.checked() {
            Ty::name("Option").app(t.clone())
        } else {
            t.clone()
        };
        Ty::fun(std::iter::repeat_n(t, self.arity()), out)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Integer {
    pub bits: u32,
    pub signed: bool,
}
impl Integer {
    pub const I32: Self = Self {
        bits: 32,
        signed: true,
    };
    pub const USIZE: Self = Self {
        bits: 64,
        signed: false,
    };
    pub const U8: Self = Self {
        bits: 8,
        signed: false,
    };
    pub const MAX_BITS: u32 = 65_535;

    /// Reserve decimal width spellings even when invalid. Otherwise a typo
    /// such as u65536 silently introduces a universally quantified type.
    pub fn spelling(name: &str) -> bool {
        matches!(name.as_bytes(), [b'i' | b'u', digits @ ..]
            if !digits.is_empty() && digits.iter().all(u8::is_ascii_digit))
    }

    pub fn named(name: &str) -> Option<Self> {
        let bits = match name {
            "isize" | "usize" => 64,
            _ if Self::spelling(name) && !name[1..].starts_with('0') => name[1..]
                .parse::<u32>()
                .ok()
                .filter(|n| *n <= Self::MAX_BITS)?,
            _ => return None,
        };
        Some(Self {
            bits,
            signed: name.starts_with('i'),
        })
    }

    pub fn matches_constructor(name: &str, head: &Ty) -> bool {
        Self::spelling(name)
            && matches!(head, Ty::Name(c) if c == if name.starts_with('i') { "Int" } else { "UInt" })
    }

    pub fn domain(ty: &Ty) -> bool {
        Self::of(ty).is_some()
            || matches!(ty, Ty::App(head, _) if matches!(&**head, Ty::Name(n) if matches!(n.as_str(), "Int" | "UInt")))
    }

    pub fn of(ty: &Ty) -> Option<Self> {
        match ty {
            Ty::Name(name) => Self::named(name),
            _ => None,
        }
    }

    pub fn runtime_bits(self) -> i32 {
        if self.signed {
            -(self.bits as i32)
        } else {
            self.bits as i32
        }
    }

    pub fn bounds(self) -> (BigInt, BigInt) {
        let magnitude = BigInt::from(1) << (self.bits - u32::from(self.signed));
        let min = if self.signed {
            -&magnitude
        } else {
            BigInt::from(0)
        };
        (min, magnitude - 1)
    }

    pub fn small_bounds(self) -> (i128, i128) {
        debug_assert!(self.bits <= 64);
        let magnitude = 1i128 << (self.bits - u32::from(self.signed));
        (if self.signed { -magnitude } else { 0 }, magnitude - 1)
    }

    pub fn wrap(self, n: BigInt) -> BigInt {
        let modulus = BigInt::from(1) << self.bits;
        let low = n & (&modulus - 1u32);
        if self.signed && low.bit(u64::from(self.bits - 1)) {
            low - modulus
        } else {
            low
        }
    }

    fn accepts(self, s: &str) -> bool {
        // IR literals are emitted verbatim. LLVM accepts a single minus,
        // never a plus. Parsing user-provided text has a separate grammar.
        if s.starts_with('+') || (!self.signed && s.starts_with('-')) {
            return false;
        }
        if self.bits <= 64 {
            let (lo, hi) = self.small_bounds();
            return s.parse::<i128>().is_ok_and(|x| (lo..=hi).contains(&x));
        }
        let digits = s.strip_prefix('-').unwrap_or(s);
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return false;
        }
        let significant = digits.trim_start_matches('0');
        // log10(2) < 0.30103. Reject oversized literals before parsing them.
        if significant.len() > (self.bits as usize * 30103).div_ceil(100000) {
            return false;
        }
        if significant.is_empty() {
            return true;
        }
        let Ok(value) = significant.parse::<BigInt>() else {
            return false;
        };
        let magnitude_bits = u64::from(self.bits - u32::from(self.signed));
        value.bits() <= magnitude_bits
            || (s.starts_with('-') && value == BigInt::from(1) << magnitude_bits)
    }
}
pub(crate) fn sealed(name: &str) -> bool {
    matches!(name, "#Floating" | "#Integer" | "#ScalarInteger")
}
pub(crate) fn constraint_name(name: &str) -> &str {
    name.strip_prefix('#').unwrap_or(name)
}

/// Source literals must be finite and representable at the declared width.
pub(crate) fn valid_literal(s: &str, t: &Ty) -> bool {
    if !matches!(t, Ty::Name(_)) {
        // A literal in an abstract width must fit every instantiation.
        // The one-bit range is contained in every larger range.
        return Integer::domain(t)
            && Integer {
                bits: 1,
                signed: t.root() == "Int",
            }
            .accepts(s);
    }
    match t.root() {
        "f32" => s.parse::<f32>().is_ok_and(f32::is_finite),
        "f64" => s.parse::<f64>().is_ok_and(f64::is_finite),
        _ => Integer::of(t).is_some_and(|int| int.accepts(s)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_integer_widths_have_one_canonical_type() {
        for bits in 1..=Integer::MAX_BITS {
            for (ctor, prefix, signed) in [("Int", "i", true), ("UInt", "u", false)] {
                let ty = Ty::name(ctor).app(Ty::name(bits.to_string()));
                assert_eq!(ty, Ty::name(format!("{prefix}{bits}")));
                let repr = Integer::of(&ty).unwrap();
                assert_eq!((repr.bits, repr.signed), (bits, signed));
                assert!(!crate::solve::generic(ty.root()));
            }
        }
    }
}
