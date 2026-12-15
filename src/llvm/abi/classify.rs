//! C ABI classification for natural, unpacked, fixed-arity records.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Abi {
    Win64,
    SysV,
    Arm64,
    AppleArm64,
}
impl Abi {
    pub fn select(target: Option<&str>) -> Result<Self> {
        let triple = target.unwrap_or(env!("EIDOS_HOST_TARGET"));
        if triple.contains("x32") || triple.contains("ilp32") {
            return Err(unsupported(0, "a 64-bit pointer ABI is required"));
        }
        let windows = triple.contains("windows") || triple.contains("mingw");
        match triple.split('-').next() {
            Some("x86_64") if windows => Ok(Self::Win64),
            Some("x86_64") => Ok(Self::SysV),
            Some("aarch64") if triple.contains("apple") => Ok(Self::AppleArm64),
            Some("aarch64") => Ok(Self::Arm64),
            _ => Err(unsupported(0, "unknown C calling convention")),
        }
    }
    fn extension(self, t: &Ty) -> &'static str {
        match (self, t.root()) {
            (Self::SysV | Self::AppleArm64, "i8" | "i16") => "signext",
            (Self::SysV | Self::AppleArm64, "u8" | "u16" | "bool") | (Self::Win64, "bool") => {
                "zeroext"
            }
            _ => "",
        }
    }
}
#[derive(Debug)]
pub(super) enum Mode {
    Empty,
    Scalar(&'static str),
    Direct(Vec<String>),
    Indirect { byval: bool },
}
pub(super) struct Value {
    pub repr: String,
    pub size: usize,
    pub align: usize,
    pub mode: Mode,
}
#[derive(Clone, Copy, PartialEq)]
enum Class {
    Integer,
    Float,
    Double,
}
struct Record {
    fields: Vec<(usize, Class)>,
    size: usize,
    align: usize,
}
impl Record {
    fn of(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Self> {
        if let Some(fields) = layout::record(w, t) {
            let mut record = Self {
                fields: vec![],
                size: 0,
                align: 1,
            };
            for field in fields {
                let part = Self::of(w, field, at)?;
                let start = record.size.next_multiple_of(part.align);
                record.align = record.align.max(part.align);
                record.size = start + part.size;
                record.fields.extend(
                    part.fields
                        .into_iter()
                        .map(|(offset, class)| (offset + start, class)),
                )
            }
            record.size = record.size.next_multiple_of(record.align);
            if record.size == 0 {
                return Err(unsupported(at, "empty C record"));
            }
            return Ok(record);
        }
        let (size, class) = match t.root() {
            "bool" | "i8" | "u8" => (1, Class::Integer),
            "i16" | "u16" => (2, Class::Integer),
            "i32" | "u32" => (4, Class::Integer),
            "i64" | "u64" | "usize" | "isize" | "Callback" => (8, Class::Integer),
            "f32" => (4, Class::Float),
            "f64" => (8, Class::Double),
            _ => return Err(unsupported(at, format!("invalid C field {t}"))),
        };
        Ok(Self {
            fields: vec![(0, class)],
            size,
            align: size,
        })
    }
    fn sysv(&self) -> Vec<String> {
        let mut pieces = vec![];
        for start in (0..self.size).step_by(8) {
            let fields = self
                .fields
                .iter()
                .filter(|(offset, _)| *offset >= start && *offset < start + 8)
                .map(|(_, c)| *c)
                .collect::<Vec<_>>();
            let part = match fields.as_slice() {
                [Class::Float] => "float".into(),
                [Class::Double] => "double".into(),
                [Class::Float, Class::Float] => "<2 x float>".into(),
                _ => format!("i{}", 8 * (self.size - start).min(8)),
            };
            pieces.push(part)
        }
        pieces
    }
    fn arm(&self, result: bool) -> Mode {
        let homogeneous = self.fields.iter().all(|(_, c)| *c == self.fields[0].1);
        if homogeneous && self.fields.len() <= 4 && self.fields[0].1 != Class::Integer {
            let unit = if self.fields[0].1 == Class::Float {
                "float"
            } else {
                "double"
            };
            return Mode::Direct(vec![format!("[{} x {unit}]", self.fields.len())]);
        }
        match self.size {
            1..=8 => Mode::Direct(vec![format!(
                "i{}",
                if result { 8 * self.size } else { 64 }
            )]),
            9..=16 => Mode::Direct(vec!["[2 x i64]".into()]),
            _ => Mode::Indirect { byval: false },
        }
    }
}
pub(super) struct Classifier {
    abi: Abi,
    integer: usize,
    vector: usize,
}
impl Classifier {
    pub fn new(abi: Abi) -> Self {
        Self {
            abi,
            integer: 6,
            vector: 8,
        }
    }
    pub fn value(
        &mut self,
        w: &LayoutContext<'_>,
        t: &Ty,
        result: bool,
        at: usize,
    ) -> Result<Value> {
        let repr = layout::ty(w, t, at)?;
        if *t == Ty::unit() {
            return Ok(Value {
                repr,
                size: 0,
                align: 1,
                mode: Mode::Empty,
            });
        }
        let record = Record::of(w, t, at)?;
        let mode = if layout::record(w, t).is_none() {
            if !result {
                let count = if record.fields[0].1 == Class::Integer {
                    &mut self.integer
                } else {
                    &mut self.vector
                };
                *count = count.saturating_sub(1);
            }
            Mode::Scalar(self.abi.extension(t))
        } else {
            match self.abi {
                Abi::Win64 if matches!(record.size, 1 | 2 | 4 | 8) => {
                    Mode::Direct(vec![format!("i{}", record.size * 8)])
                }
                Abi::Win64 => Mode::Indirect { byval: false },
                Abi::Arm64 | Abi::AppleArm64 => record.arm(result),
                Abi::SysV => self.sysv(&record, result),
            }
        };
        Ok(Value {
            repr,
            size: record.size,
            align: record.align,
            mode,
        })
    }
    fn sysv(&mut self, record: &Record, result: bool) -> Mode {
        if record.size > 16 {
            if result {
                self.integer -= 1
            }
            return Mode::Indirect { byval: !result };
        }
        let pieces = record.sysv();
        if !result {
            let ints = pieces.iter().filter(|s| s.starts_with('i')).count();
            let floats = pieces.len() - ints;
            if ints > self.integer || floats > self.vector {
                return Mode::Indirect { byval: true };
            }
            self.integer -= ints;
            self.vector -= floats;
        }
        Mode::Direct(pieces)
    }
}
