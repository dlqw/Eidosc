//! The instruction templates are fixed by the compiler. Neither assembly
//! strings nor register constraints are supplied by Eidos source.
use super::*;
use crate::hardware::{Operation, Space};

impl Backend<'_> {
    pub(super) fn hardware_operation(
        &mut self,
        name: &str,
        op: Operation,
        at: usize,
    ) -> Result<()> {
        use Operation::*;
        if matches!(
            op,
            Register {
                space: Space::Ram,
                ..
            }
        ) {
            if !self.freestanding {
                return Err(unsupported(at, "native memory requires freestanding LLVM"));
            }
        } else if op.privileged() && !host::bare_target(self.target) {
            return Err(unsupported(
                at,
                format!("{name} requires a bare-metal target"),
            ));
        }
        let x86 = matches!(self.abi, abi::Abi::Win64 | abi::Abi::SysV);
        if !x86
            && matches!(
                op,
                Register {
                    space: Space::Port,
                    ..
                }
            )
        {
            return Err(unsupported(at, format!("{name} requires x86_64")));
        }
        let key = format!("hardware.{name}");
        if !self.symbols.insert(key.clone()) {
            return Ok(());
        }
        let (intel, arm) = match op {
            SpinHint => ("pause", "yield"),
            MemoryBarrier => ("mfence", "dmb sy"),
            DisableInterrupts => ("cli", "msr daifset, #2"),
            EnableInterrupts => ("sti", "msr daifclr, #2"),
            WaitForInterrupt => ("hlt", "wfi"),
            Register { space, read, bits } => {
                register(&mut self.output, &key, space, read, bits);
                return Ok(());
            }
        };
        let instruction = if x86 { intel } else { arm };
        writeln!(
            self.output,
            r#"define internal {{}} @{key}({{}} %unit) alwaysinline {{
  call void asm sideeffect "{instruction}", "~{{memory}}"()
  ret {{}} zeroinitializer
}}"#
        )
        .unwrap();
        Ok(())
    }
}

fn register(out: &mut String, key: &str, space: Space, read: bool, bits: u8) {
    let port = space == Space::Port;
    let alignment = bits / 8;
    let ty = format!("i{bits}");
    let address = if port { "i16" } else { "i64" };
    if read {
        writeln!(
            out,
            "define internal {ty} @{key}({address} %addr) alwaysinline {{"
        )
        .unwrap();
    } else {
        writeln!(
            out,
            "define internal {{}} @{key}({address} %addr, {ty} %value) alwaysinline {{"
        )
        .unwrap();
    }
    if !port {
        let mode = if space == Space::Mmio {
            "volatile "
        } else {
            ""
        };
        writeln!(out, "  %p = inttoptr i64 %addr to ptr").unwrap();
        if read {
            writeln!(out, "  %value = load {mode}{ty}, ptr %p, align {alignment}").unwrap();
        } else {
            writeln!(out, "  store {mode}{ty} %value, ptr %p, align {alignment}").unwrap();
        }
    } else {
        let (suffix, reg) = match bits {
            8 => ("b", "al"),
            16 => ("w", "ax"),
            _ => ("l", "eax"),
        };
        if read {
            writeln!(out, r#"  %value = call {ty} asm sideeffect "in{suffix} %dx, %{reg}", "={{{reg}}},{{dx}},~{{memory}}"(i16 %addr)"#).unwrap();
        } else {
            writeln!(out, r#"  call void asm sideeffect "out{suffix} %{reg}, %dx", "{{dx}},{{{reg}}},~{{memory}}"(i16 %addr, {ty} %value)"#).unwrap();
        }
    }
    if read {
        writeln!(out, "  ret {ty} %value\n}}").unwrap();
    } else {
        out.push_str("  ret {} zeroinitializer\n}\n");
    }
}
