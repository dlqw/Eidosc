// Included in the generated Rust module. Eidos values always have zero
// padding, including after wrapping arithmetic and signed division.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fixed<const N: usize, const BITS: usize, const SIGNED: bool>([u8; N]);

macro_rules! fixed_op {
    ($op:literal, $wrapping:ident, $checked:ident, $sat:ident) => {
        fn $wrapping(self, rhs: Self) -> Self {
            self.compute(rhs, $op, false).0
        }
        fn $checked(self, rhs: Self) -> Option<Self> {
            let (value, overflow) = self.compute(rhs, $op, false);
            (!overflow).then_some(value)
        }
        fn $sat(self, rhs: Self) -> Self {
            self.compute(rhs, $op, true).0
        }
    };
}

impl<const N: usize, const B: usize, const S: bool> Fixed<N, B, S> {
    const WIDTH: integer::Width = integer::Width { bits: B, signed: S };
    fn to_le_bytes(self) -> [u8; N] {
        self.0
    }
    fn from_le_bytes(bytes: [u8; N]) -> Self {
        Self(bytes)
    }
    fn to_f32(self) -> f32 {
        let negative = S && self.0[(B - 1) / 8] & (1 << ((B - 1) % 8)) != 0;
        let magnitude = if negative {
            Self([0; N]).wrapping_sub(self)
        } else {
            self
        };
        // All magnitudes above u128::MAX also round to f32::INFINITY.
        let (raw, _) = fixed_cast(
            integer::Width { bits: B, signed: false },
            &magnitude.0,
            integer::Width { bits: 128, signed: false },
            true,
        );
        let value = u128::from_le_bytes(raw) as f32;
        if negative { -value } else { value }
    }
    fn combine(mut self, rhs: Self, f: impl Fn(u8, u8) -> u8) -> Self {
        for (a, b) in self.0.iter_mut().zip(rhs.0) {
            *a = f(*a, b);
        }
        self
    }
    fn invert(mut self) -> Self {
        for x in &mut self.0 {
            *x = !*x;
        }
        Self::WIDTH.trim(&mut self.0);
        self
    }
    fn shift(self, count: usize, right: bool) -> Self {
        let mut out = Self([0; N]);
        Self::WIDTH.shift(&self.0, count, right, &mut out.0);
        out
    }
    fn compute(mut self, mut other: Self, op: u8, sat: bool) -> (Self, bool) {
        let mut result = Self([0; N]);
        let overflow = Self::WIDTH.arithmetic(op, sat, &mut self.0, &mut other.0, &mut result.0);
        (result, overflow)
    }
    fixed_op!(b'+', wrapping_add, checked_add, saturating_add);
    fixed_op!(b'-', wrapping_sub, checked_sub, saturating_sub);
    fixed_op!(b'*', wrapping_mul, checked_mul, saturating_mul);
    fn div_rem(mut self, mut other: Self) -> Option<(Self, Self)> {
        let mut q = Self([0; N]);
        let mut r = Self([0; N]);
        Self::WIDTH
            .divide(&mut self.0, &mut other.0, &mut q.0, &mut r.0)
            .then_some((q, r))
    }
    fn checked_div(self, other: Self) -> Option<Self> {
        self.div_rem(other).map(|v| v.0)
    }
    fn checked_rem(self, other: Self) -> Option<Self> {
        self.div_rem(other).map(|v| v.1)
    }
}

impl<const N: usize, const B: usize, const S: bool> PartialOrd for Fixed<N, B, S> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(Self::WIDTH.compare(&self.0, &other.0))
    }
}
impl<const N: usize, const B: usize, const S: bool> fmt::Debug for Fixed<N, B, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use std::fmt::Write;
        let mut bytes = self.0;
        let mut status = Ok(());
        Self::WIDTH.decimal(&mut bytes, |b| {
            if status.is_ok() {
                status = f.write_char(char::from(b));
            }
        });
        status
    }
}

fn fixed_cast<const N: usize>(
    from: integer::Width,
    src: &[u8],
    to: integer::Width,
    saturate: bool,
) -> ([u8; N], bool) {
    let mut out = [0; N];
    let fits = from.cast(src, to, &mut out, saturate);
    (out, fits)
}
