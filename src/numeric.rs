//! Sealed arithmetic domains. Type inference, evaluation and both code
//! generators use the same signatures and width information.
use crate::types::Ty;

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
    pub fn of(ty: &Ty) -> Option<Self> {
        let bits = match ty.root() {
            "i8" | "u8" => 8,
            "i16" | "u16" => 16,
            "i32" | "u32" => 32,
            "i64" | "u64" | "isize" | "usize" => 64,
            _ => return None,
        };
        Some(Self {
            bits,
            signed: ty.root().starts_with('i'),
        })
    }
    pub fn bounds(self) -> (i128, i128) {
        let magnitude = 1i128 << (self.bits - u32::from(self.signed));
        (if self.signed { -magnitude } else { 0 }, magnitude - 1)
    }
}
pub(crate) fn sealed(name: &str) -> bool {
    matches!(name, "#Floating" | "#Integer")
}
pub(crate) fn constraint_name(name: &str) -> &str {
    name.strip_prefix('#').unwrap_or(name)
}

/// Source literals must be finite and representable at the declared width.
pub(crate) fn valid_literal(s: &str, t: &Ty) -> bool {
    if !matches!(t, Ty::Name(_)) {
        return false;
    }
    match t.root() {
        "i8" => s.parse::<i8>().is_ok(),
        "i16" => s.parse::<i16>().is_ok(),
        "i32" => s.parse::<i32>().is_ok(),
        "i64" => s.parse::<i64>().is_ok(),
        "u8" => s.parse::<u8>().is_ok(),
        "u16" => s.parse::<u16>().is_ok(),
        "u32" => s.parse::<u32>().is_ok(),
        "u64" => s.parse::<u64>().is_ok(),
        "usize" => s.parse::<usize>().is_ok(),
        "isize" => s.parse::<isize>().is_ok(),
        "f32" => s.parse::<f32>().is_ok_and(f32::is_finite),
        "f64" => s.parse::<f64>().is_ok_and(f64::is_finite),
        _ => false,
    }
}
