//! Native entry points use Eidos values. Only these boundary functions
//! perform C register coercion, including padding and hidden return slots.
mod classify;
use super::*;
pub(super) use classify::Abi;
use classify::{Classifier, Mode, Value};
use std::fmt::Write;

struct Signature {
    params: Vec<Value>,
    result: Value,
}

impl Value {
    fn return_type(&self) -> String {
        match &self.mode {
            Mode::Empty | Mode::Indirect { .. } => "void".into(),
            Mode::Scalar(_) => self.repr.clone(),
            Mode::Direct(parts) if parts.len() == 1 => parts[0].clone(),
            Mode::Direct(parts) => format!("{{{}}}", parts.join(", ")),
        }
    }
    fn result_decl(&self) -> String {
        match self.mode {
            Mode::Scalar(ext) if !ext.is_empty() => format!("{ext} {}", self.repr),
            _ => self.return_type(),
        }
    }
    fn params(&self, id: usize) -> Vec<String> {
        match &self.mode {
            Mode::Empty => vec![],
            Mode::Scalar(ext) => vec![format!("{} {ext} %c{id}", self.repr)],
            Mode::Indirect { byval: true } => {
                vec![format!("ptr byval({}) align 8 %c{id}", self.repr)]
            }
            Mode::Indirect { byval: false } => vec![format!("ptr %c{id}")],
            Mode::Direct(parts) => parts
                .iter()
                .enumerate()
                .map(|(k, t)| format!("{t} %c{id}.{k}"))
                .collect(),
        }
    }
    /// Allocate enough space for rounded AArch64 register groups. Freeze
    /// coerced loads so ABI padding never becomes an observable poison value.
    fn scratch(&self, out: &mut String, id: &str) {
        let bytes = self.size.next_multiple_of(8);
        writeln!(out,"  %{id} = alloca [{bytes} x i8], align 16\n  store [{bytes} x i8] zeroinitializer, ptr %{id}, align 16").unwrap();
    }
    fn unpack(&self, out: &mut String, id: usize) -> String {
        let repr = &self.repr;
        match &self.mode {
            Mode::Empty => return format!("{repr} zeroinitializer"),
            Mode::Scalar(_) => return format!("{repr} %c{id}"),
            Mode::Indirect { .. } => {
                writeln!(
                    out,
                    "  %e{id} = load {repr}, ptr %c{id}, align {}",
                    self.align
                )
                .unwrap();
            }
            Mode::Direct(parts) => {
                self.scratch(out, &format!("buf{id}"));
                for (k, part) in parts.iter().enumerate() {
                    writeln!(out,"  %slot{id}.{k} = getelementptr i8, ptr %buf{id}, i64 {}\n  store {part} %c{id}.{k}, ptr %slot{id}.{k}, align 1",k*8).unwrap()
                }
                writeln!(out, "  %e{id} = load {repr}, ptr %buf{id}, align 1").unwrap();
            }
        }
        format!("{repr} %e{id}")
    }
    fn pack(&self, out: &mut String, id: usize) {
        let repr = &self.repr;
        match &self.mode {
            Mode::Direct(parts) => {
                self.scratch(out, &format!("buf{id}"));
                writeln!(out, "  store {repr} %e{id}, ptr %buf{id}, align 1").unwrap();
                for (k, part) in parts.iter().enumerate() {
                    writeln!(out,"  %slot{id}.{k} = getelementptr i8, ptr %buf{id}, i64 {}\n  %raw{id}.{k} = load {part}, ptr %slot{id}.{k}, align 1\n  %c{id}.{k} = freeze {part} %raw{id}.{k}",k*8).unwrap()
                }
            }
            Mode::Indirect { .. } => {
                writeln!(out,"  %c{id} = alloca {repr}, align 16\n  store {repr} %e{id}, ptr %c{id}, align 16").unwrap();
            }
            _ => {}
        }
    }
    fn export_result(&self, out: &mut String) {
        let repr = &self.repr;
        let ret = self.return_type();
        match self.mode {
            Mode::Empty => out.push_str("  ret void\n"),
            Mode::Scalar(_) => writeln!(out, "  ret {repr} %value").unwrap(),
            Mode::Indirect { .. } => writeln!(
                out,
                "  store {repr} %value, ptr %sret, align {}\n  ret void",
                self.align
            )
            .unwrap(),
            Mode::Direct(_) => {
                self.scratch(out, "buffer");
                writeln!(out,"  store {repr} %value, ptr %buffer, align 1\n  %bits = load {ret}, ptr %buffer, align 1\n  %result = freeze {ret} %bits\n  ret {ret} %result").unwrap()
            }
        }
    }
    fn import_result(&self, out: &mut String) {
        let repr = &self.repr;
        match self.mode {
            Mode::Empty => out.push_str("  ret {} zeroinitializer\n"),
            Mode::Scalar(_) => writeln!(out, "  ret {repr} %value").unwrap(),
            Mode::Indirect { .. } => writeln!(
                out,
                "  %result = load {repr}, ptr %sret, align {}\n  ret {repr} %result",
                self.align
            )
            .unwrap(),
            Mode::Direct(_) => {
                self.scratch(out, "buffer");
                writeln!(out,"  store {} %value, ptr %buffer, align 1\n  %raw = load {repr}, ptr %buffer, align 1\n  %result = freeze {repr} %raw\n  ret {repr} %result",self.return_type()).unwrap()
            }
        }
    }
}

impl Signature {
    fn new(b: &Backend<'_>, sig: &Ty, at: usize) -> Result<Self> {
        let mut classifier = Classifier::new(b.abi);
        let (args, ret) = sig.split(usize::MAX);
        let result = classifier.value(b.world, &ret, true, at)?;
        let params = args
            .iter()
            .map(|t| classifier.value(b.world, t, false, at))
            .collect::<Result<_>>()?;
        Ok(Self { params, result })
    }
    fn c_params(&self) -> String {
        let mut fields = vec![];
        if matches!(self.result.mode, Mode::Indirect { .. }) {
            fields.push(format!(
                "ptr sret({}) align {} %sret",
                self.result.repr, self.result.align
            ));
        }
        for (id, v) in self.params.iter().enumerate() {
            fields.extend(v.params(id))
        }
        fields.join(", ")
    }
    fn export(&self, out: &mut String, external: &str, internal: &str) {
        writeln!(
            out,
            "define {} @{external}({}) {{",
            self.result.result_decl(),
            self.c_params()
        )
        .unwrap();
        let args = self
            .params
            .iter()
            .enumerate()
            .map(|(id, p)| p.unpack(out, id))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "  %value = call {} @{internal}({args})",
            self.result.repr
        )
        .unwrap();
        self.result.export_result(out);
        out.push_str("}\n")
    }
    fn import(
        &self,
        out: &mut String,
        external: &str,
        internal: &str,
        slot: Option<&str>,
        indirect: bool,
    ) {
        let target = if slot.is_some() || indirect {
            "%method".to_string()
        } else {
            format!("@{external}")
        };
        let decl = format!(
            "{} {target}({})",
            self.result.result_decl(),
            self.c_params()
        );
        let mut args = self
            .params
            .iter()
            .enumerate()
            .map(|(id, p)| {
                let label = if matches!(p.mode, Mode::Scalar(_)) {
                    "c"
                } else {
                    "e"
                };
                format!("{} %{label}{id}", p.repr)
            })
            .collect::<Vec<_>>()
            .join(", ");
        if indirect {
            args.insert_str(
                0,
                if args.is_empty() {
                    "i64 %address"
                } else {
                    "i64 %address, "
                },
            );
        } else if slot.is_none() {
            writeln!(out, "declare {decl}").unwrap();
        }
        writeln!(
            out,
            "define internal {} @{internal}({args}) {{",
            self.result.repr
        )
        .unwrap();
        if indirect {
            out.push_str("  %method = inttoptr i64 %address to ptr\n");
        } else if let Some(index) = slot {
            writeln!(
                out,
                r#"  %object = inttoptr i64 %c0 to ptr
  %table = load ptr, ptr %object, align 8
  %slot = getelementptr ptr, ptr %table, i64 {index}
  %method = load ptr, ptr %slot, align 8"#
            )
            .unwrap();
        }
        if matches!(self.result.mode, Mode::Indirect { .. }) {
            writeln!(out, "  %sret = alloca {}, align 16", self.result.repr).unwrap();
        }
        for (id, p) in self.params.iter().enumerate() {
            p.pack(out, id)
        }
        let assign = if self.result.return_type() == "void" {
            ""
        } else {
            "%value = "
        };
        writeln!(out, "  {assign}call {decl}").unwrap();
        self.result.import_result(out);
        out.push_str("}\n");
    }
}
impl Backend<'_> {
    pub(super) fn boundary(&mut self, n: &str, t: &Ty, internal: &str) -> Result<()> {
        let head = &self.world.functions[n].head;
        // A raw function pointer is not an argument of the native callee.
        // A vtable receiver, on the other hand, is also the first argument.
        let indirect = head.has("indirect");
        let signature;
        let t = if indirect {
            signature = t.split(1).1;
            &signature
        } else {
            t
        };
        let mut sig = Signature::new(self, t, head.at)?;
        if head.has("byRef") {
            // Pass record inputs as pointers to copies valid for this call only.
            for (arg, value) in t.split(usize::MAX).0.iter().zip(&mut sig.params) {
                if layout::record(self.world, arg).is_some() {
                    value.mode = Mode::Indirect { byval: false };
                }
            }
        }
        let slot = head.attrs.get("vtable").map(|a| a[0].as_str());
        let import = matches!(self.world.names[n].origin, Origin::Foreign);
        let external = if import {
            head.name.clone()
        } else {
            format!("ed_{}", n.replace('.', "__"))
        };
        if !indirect && slot.is_none() && !self.symbols.insert(external.clone()) {
            return Err(unsupported(
                head.at,
                format!("duplicate C symbol {external}"),
            ));
        }
        if import {
            sig.import(&mut self.output, &external, internal, slot, indirect)
        } else {
            sig.export(&mut self.output, &external, internal)
        }
        Ok(())
    }
}
