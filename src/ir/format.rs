use super::*;
use std::fmt::{self, Display, Formatter};
impl Display for Operand {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Take(r) => write!(f, "take %{r}"),
            Self::Dup(r) => write!(f, "dup %{r}"),
        }
    }
}
fn args(xs: &[Operand]) -> String {
    xs.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
impl Display for Edge {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for r in &self.drops {
            write!(f, "drop %{r}, ")?
        }
        write!(f, "bb{}({})", self.target, args(&self.args))
    }
}
impl Display for Op {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Op::Direct(c) | Op::Partial(c) => {
                let mode = if matches!(self, Op::Direct(_)) {
                    "call"
                } else {
                    "partial"
                };
                write!(f, "{mode} @{} [{}] {:?}", c.name, c.signature, c.evidence)
            }
            Op::Construct { tag, reuse } => {
                write!(f, "construct {tag}")?;
                if let Some(x) = reuse {
                    write!(f, " reuse({x})")?
                }
                Ok(())
            }
            Op::Pack(table) => {
                write!(f, "pack {} [", table.class)?;
                for (index, slot) in table.slots.iter().enumerate() {
                    if index != 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "@{} {} {:?}", slot.name, slot.signature, slot.evidence)?;
                }
                f.write_str("]")
            }
            Op::Invoke(key) => write!(f, "invoke @{key}"),
            Op::Closure(key) => write!(f, "closure @{key}"),
            Op::Project(tag, k) => write!(f, "project {}.{k}", tag.as_deref().unwrap_or("tuple")),
            Op::Literal(s) => write!(f, "literal {s}"),
            Op::Binary(s) => write!(f, "binary {s}"),
            _ => write!(f, "{self:?}"),
        }
    }
}
impl Display for Module {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for (name, body) in &self.bodies {
            writeln!(f, "fn @{name} : {} {{", body.signature)?;
            for (id, b) in body.blocks.iter().enumerate() {
                let params = b
                    .params
                    .iter()
                    .map(|&r| format!("%{r}: {}", body.types[r]))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(f, "  bb{id}({params}):")?;
                for r in &b.discard {
                    writeln!(f, "    drop %{r}")?
                }
                for i in &b.code {
                    writeln!(
                        f,
                        "    %{}: {} = {}({})",
                        i.dst,
                        body.types[i.dst],
                        i.op,
                        args(&i.args)
                    )?;
                    if i.unused {
                        writeln!(f, "    drop %{}", i.dst)?
                    }
                }
                match &b.end {
                    End::Jump(e) => writeln!(f, "    jump {e}")?,
                    End::Branch(test, x, a, b) => {
                        writeln!(f, "    branch {test:?} {x} -> {a} | {b}")?
                    }
                    End::Return(x) => writeln!(f, "    return {x}")?,
                    _ => writeln!(f, "    unreachable")?,
                }
            }
            writeln!(f, "}}")?;
        }
        Ok(())
    }
}
