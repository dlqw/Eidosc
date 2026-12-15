use crate::{
    ast::{Arm, Expr, Node},
    types::Ty,
    world::{Origin, World},
};
use std::{collections::BTreeSet, path::Path, process::Command};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Fma,
    SaturatingAdd(bool),
    SaturatingSub(bool),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Element {
    F32,
    F64,
    I8,
    I16,
    I32,
    I64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Operation(Op, Element);

impl Operation {
    fn arithmetic(op: &str, ty: &Ty) -> Option<Self> {
        let ty = if ty.root() == "Option" {
            *ty.parts().1.first()?
        } else {
            ty
        };
        let (ty, _) = ty.vector_shape()?;
        let signed = ty.root().starts_with('i');
        let op = match op {
            "+" => Op::Add,
            "-" => Op::Sub,
            "*" => Op::Mul,
            "/" => Op::Div,
            name => {
                use crate::numeric::{Numeric, Op as Arithmetic};
                match Numeric::lookup(name)? {
                    Numeric::Fma => Op::Fma,
                    Numeric::Saturating(Arithmetic::Add) => Op::SaturatingAdd(signed),
                    Numeric::Saturating(Arithmetic::Sub) => Op::SaturatingSub(signed),
                    Numeric::Saturating(kind) | Numeric::Checked(kind) => match kind {
                        Arithmetic::Add => Op::Add,
                        Arithmetic::Sub => Op::Sub,
                        Arithmetic::Mul => Op::Mul,
                    },
                }
            }
        };
        let element = match ty.root() {
            "f32" => Element::F32,
            "f64" => Element::F64,
            "i8" | "u8" => Element::I8,
            "i16" | "u16" => Element::I16,
            "i32" | "u32" => Element::I32,
            "i64" | "u64" => Element::I64,
            _ => return None,
        };
        Some(Self(op, element))
    }

    fn instruction(line: &str) -> Option<Self> {
        let line = address_suffix(line).unwrap_or(line);
        let mut words = line.split_whitespace();
        let mnemonic = words.next()?;
        Self::x86(mnemonic).or_else(|| Self::arm(mnemonic, words.next()?.trim_end_matches(',')))
    }

    fn x86(name: &str) -> Option<Self> {
        use Element::*;
        use Op::*;
        let name = name.strip_prefix('v').unwrap_or(name);
        let (op, element) = match name {
            "addps" => (Add, F32),
            "addpd" => (Add, F64),
            "subps" => (Sub, F32),
            "subpd" => (Sub, F64),
            "mulps" => (Mul, F32),
            "mulpd" => (Mul, F64),
            "divps" => (Div, F32),
            "divpd" => (Div, F64),
            "fmadd132ps" | "fmadd213ps" | "fmadd231ps" | "fmaddps" => (Fma, F32),
            "fmadd132pd" | "fmadd213pd" | "fmadd231pd" | "fmaddpd" => (Fma, F64),
            "pmullw" => (Mul, I16),
            "pmulld" | "pmuludq" | "pmuldq" => (Mul, I32),
            "pmullq" => (Mul, I64),
            "paddsb" => (SaturatingAdd(true), I8),
            "paddsw" => (SaturatingAdd(true), I16),
            "paddusb" => (SaturatingAdd(false), I8),
            "paddusw" => (SaturatingAdd(false), I16),
            "psubsb" => (SaturatingSub(true), I8),
            "psubsw" => (SaturatingSub(true), I16),
            "psubusb" => (SaturatingSub(false), I8),
            "psubusw" => (SaturatingSub(false), I16),
            _ => {
                let (op, suffix) = name
                    .strip_prefix("padd")
                    .map(|s| (Add, s))
                    .or_else(|| name.strip_prefix("psub").map(|s| (Sub, s)))?;
                let element = match suffix {
                    "b" => I8,
                    "w" => I16,
                    "d" => I32,
                    "q" => I64,
                    _ => return None,
                };
                (op, element)
            }
        };
        Some(Self(op, element))
    }

    // LLVM can print either "fmul v0.4s, ..." or "fmul.4s v0, ...".
    fn arm(name: &str, dest: &str) -> Option<Self> {
        use Element::*;
        use Op::*;
        let dest = dest.strip_prefix('v')?;
        let (name, shape) = if let Some(pair) = name.split_once('.') {
            dest.parse::<u8>().ok()?;
            pair
        } else {
            let (reg, shape) = dest.split_once('.')?;
            reg.parse::<u8>().ok()?;
            (name, shape)
        };
        let op = match name {
            "add" | "fadd" => Add,
            "sub" | "fsub" => Sub,
            "mul" | "fmul" => Mul,
            "fdiv" => Div,
            "fmla" => Fma,
            "sqadd" | "uqadd" => SaturatingAdd(name.starts_with('s')),
            "sqsub" | "uqsub" => SaturatingSub(name.starts_with('s')),
            _ => return None,
        };
        let element = match (name.starts_with('f'), shape) {
            (true, "2s" | "4s") => F32,
            (true, "2d") => F64,
            (false, "8b" | "16b") => I8,
            (false, "4h" | "8h") => I16,
            (false, "2s" | "4s") => I32,
            (false, "2d") => I64,
            _ => return None,
        };
        Some(Self(op, element))
    }
}

fn address_suffix(line: &str) -> Option<&str> {
    let (address, suffix) = line.split_once(':')?;
    (!address.is_empty() && address.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| suffix.trim_start())
}

fn symbol(line: &str) -> Option<&str> {
    // Object disassembly labels have the form "00000000 <symbol>:".
    if let Some((address, name)) = line.split_once(" <")
        && address.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return name.strip_suffix(">:");
    }
    if address_suffix(line).is_some() {
        return None;
    }
    let name = line.split_whitespace().next()?.strip_suffix(':')?;
    (!name.starts_with('.')
        && !name.starts_with("LBB")
        && !name.starts_with("Ltmp")
        && !name.bytes().all(|b| b.is_ascii_digit()))
    .then_some(name)
}

pub(crate) fn disassemble(path: &Path) -> Result<String, String> {
    let tool = std::env::var_os("LLVM_OBJDUMP").unwrap_or_else(|| "llvm-objdump".into());
    let output = Command::new(&tool)
        .args(["-d", "--no-show-raw-insn"])
        .arg(path)
        .output()
        .map_err(|e| format!("cannot execute {tool:?} for SIMD verification: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{tool:?} failed during SIMD verification: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) struct Requirement {
    pub symbol: String,
    operations: BTreeSet<Operation>,
}

impl Requirement {
    pub(crate) fn from_ir(w: &World, symbol: String, body: &crate::ir::FunctionIr) -> Self {
        let operations = body
            .blocks
            .iter()
            .flat_map(|b| &b.code)
            .filter_map(|i| match &i.op {
                crate::ir::Op::Binary(op) => Operation::arithmetic(op, &body.types[i.dst]),
                crate::ir::Op::Direct(c) if matches!(w.names[&c.name].origin, Origin::Builtin) => {
                    Operation::arithmetic(&c.name, &body.types[i.dst])
                }
                _ => None,
            })
            .collect();
        Self { symbol, operations }
    }
    pub fn new(w: &World, symbol: String, arms: &[Arm]) -> Self {
        fn collect(w: &World, e: &Expr, ops: &mut BTreeSet<Operation>) {
            if let Node::Op(op, _, _) = &e.node {
                ops.extend(Operation::arithmetic(op, &e.ty));
            }
            if let Node::Call(f, _) = &e.node
                && let Node::Var(name) = &f.node
                && w.names
                    .get(name)
                    .is_some_and(|s| matches!(s.origin, Origin::Builtin))
            {
                ops.extend(Operation::arithmetic(name, &e.ty));
            }
            for child in e.children() {
                collect(w, child, ops)
            }
        }
        let mut operations = BTreeSet::new();
        for expr in arms.iter().flat_map(|a| a.guard.iter().chain([&a.body])) {
            collect(w, expr, &mut operations);
        }
        Self { symbol, operations }
    }
    pub fn verify(&self, assembly: &str) -> Result<(), String> {
        let mut lines = assembly.lines().map(str::trim);
        if !lines.any(|line| {
            symbol(line).is_some_and(|name| {
                name == self.symbol || name.strip_prefix('_') == Some(&self.symbol)
            })
        }) {
            return Err("symbol absent from listing".into());
        }
        let found: BTreeSet<_> = lines
            .take_while(|line| {
                !line.starts_with(".seh_endproc")
                    && !line.starts_with(".cfi_endproc")
                    && !line.starts_with(".globl")
                    && !line.starts_with(".section")
                    && symbol(line).is_none()
            })
            .filter_map(Operation::instruction)
            .collect();
        let missing = self
            .operations
            .difference(&found)
            .map(|Operation(op, ty)| format!("{op:?}({ty:?})"))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            Err(format!("missing {}", missing.join(", ")))
        } else if found.is_empty() {
            Err("no vector arithmetic".into())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_all_operations_within_one_symbol() {
        let req = Requirement {
            symbol: "ed_f".into(),
            operations: [
                Operation(Op::Add, Element::F32),
                Operation(Op::Mul, Element::F32),
            ]
            .into(),
        };
        for listing in [
            "other_ed_f:\nmulps\naddps",
            "ed_f:\nmulps\ned_g: # next function\naddps",
            "ed_f:\nfmul s0, s1, s2\nfadd s0, s1, s2",
            "ed_f:\nvmulpd\nvaddps",
            "ed_f:\nfmul v0.2d, v1.2d, v2.2d\nfadd v0.4s, v0.4s, v1.4s",
            "0 <ed_f>:\n0: vmulps\n4 <ed_g>:\n4: vaddps",
            "ed_f:\n# mulps\npaddd\npmulld\naddps",
        ] {
            assert!(req.verify(listing).is_err(), "{listing}");
        }
        for listing in [
            "ed_f:\nvmulps\n.LBB0_1:\nvaddps",
            "_ed_f:\nfmul v0.4s, v1.4s, v2.4s\nfadd v0.4s, v0.4s, v1.4s",
            "0000 <_ed_f>:\n  ac: fmul.4s v0, v1, v2\n  b0: fadd.4s v0, v0, v1",
            "0000 <ed_f>:\n0: vmulps\n5: vaddps",
        ] {
            req.verify(listing).unwrap();
        }
    }
    #[test]
    fn integer_lanes_are_not_interchangeable() {
        let req = Requirement {
            symbol: "ed_i".into(),
            operations: [Operation(Op::Add, Element::I16)].into(),
        };
        req.verify("ed_i:\nvpaddw").unwrap();
        req.verify("ed_i:\nadd v3.8h, v4.8h, v0.8h").unwrap();
        for name in [
            "paddd",
            "paddsw",
            "add v3.4s, v2.4s, v0.4s",
            "fadd v3.4s, v2.4s, v0.4s",
        ] {
            assert!(
                req.verify(&format!("ed_i:\n{name}"))
                    .unwrap_err()
                    .contains("I16")
            );
        }
    }
}
