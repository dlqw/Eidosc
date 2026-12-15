use super::{builtins::optional, *};
use Value::*;

pub(super) fn bytes_of(xs: &[Value], at: usize) -> Flow<Vec<u8>> {
    xs.iter()
        .map(|b| match b {
            Int(x) => u8::try_from(*x).map_err(|_| fault(at, "invalid byte")),
            _ => Err(fault(at, "expected byte")),
        })
        .collect()
}

impl Machine<'_> {
    pub(super) fn text(&mut self, name: &str, args: &[Value], at: usize) -> Flow<Value> {
        Ok(match (name, args) {
            ("byteLength", [Text(s)]) => Int(s.len() as i128),
            ("bytes", [Text(s)]) => {
                self.step_budget(at, s.len())?;
                Array(Arc::new(s.bytes().map(|b| Int(b.into())).collect()))
            }
            ("fromBytes", [Array(xs)]) => {
                self.step_budget(at, xs.len())?;
                let bytes = bytes_of(xs, at)?;
                optional(String::from_utf8(bytes).ok().map(|s| Text(s.into())))
            }
            ("scalarCount", [Text(s)]) => {
                self.step_budget(at, s.len())?;
                Int(s.chars().count() as i128)
            }
            ("slice", [Text(s), Int(start), Int(end)]) => {
                let part = s.get(*start as usize..*end as usize);
                if let Some(part) = part {
                    self.step_budget(at, part.len())?;
                }
                optional(part.map(|v| Text(v.into())))
            }
            ("trim", [Text(s)]) => {
                self.step_budget(at, s.len())?;
                Text(s.trim().into())
            }
            ("startsWith" | "endsWith" | "contains", [Text(pattern), Text(s)]) => {
                self.step_budget(
                    at,
                    if name == "contains" {
                        s.len().saturating_add(pattern.len())
                    } else {
                        s.len().min(pattern.len())
                    },
                )?;
                Bool(match name {
                    "startsWith" => s.starts_with(&**pattern),
                    "endsWith" => s.ends_with(&**pattern),
                    _ => s.contains(&**pattern),
                })
            }
            ("join", [Text(sep), Array(xs)]) => self.join_text(sep, xs, at)?,
            ("split", [Text(sep), Text(s)]) => {
                self.step_budget(at, s.len().saturating_add(sep.len()))?;
                self.text_parts(s.split(&**sep), at)?
            }
            ("lines", [Text(s)]) => {
                self.step_budget(at, s.len())?;
                self.text_parts(s.lines(), at)?
            }
            _ => return Err(fault(at, "invalid text operation")),
        })
    }

    fn text_parts<'a>(&mut self, parts: impl Iterator<Item = &'a str>, at: usize) -> Flow<Value> {
        let mut out = vec![];
        for part in parts {
            self.step_budget(at, 1)?;
            out.push(Text(part.into()));
        }
        Ok(Array(Arc::new(out)))
    }

    fn join_text(&mut self, sep: &str, xs: &[Value], at: usize) -> Flow<Value> {
        self.step_budget(at, xs.len())?;
        let mut size = sep.len().saturating_mul(xs.len().saturating_sub(1));
        let mut parts = Vec::with_capacity(xs.len());
        for x in xs {
            let Text(s) = x else {
                return Err(fault(at, "expected text"));
            };
            size = size.saturating_add(s.len());
            parts.push(&**s);
        }
        self.step_budget(at, size)?;
        Ok(Text(parts.join(sep).into()))
    }
}
