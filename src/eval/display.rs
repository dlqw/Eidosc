//! A value may be a long spine or a small shared graph with an enormous
//! printed representation. Walk it iteratively and stop at the output
//! budget before allocating the rest of a compile-time string.
use super::*;
use std::fmt::{self, Write};

enum Part<'a> {
    Item(&'a Value),
    Sequence(&'a [Value], &'static str),
}

pub(super) struct Public<'a>(pub &'a Value, pub &'a World);

impl fmt::Display for Public<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.render(f, Some(self.1))
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.render(f, None)
    }
}

impl Value {
    fn render(&self, f: &mut fmt::Formatter<'_>, world: Option<&World>) -> fmt::Result {
        use Part::*;
        let mut work = vec![Item(self)];
        while let Some(part) = work.pop() {
            match part {
                Item(value) => {
                    if let (Some(w), Value::Tag(tag, _)) = (world, value)
                        && let Some(Symbol {
                            origin: Origin::Constructor(root),
                            ..
                        }) = w.names.get(tag)
                        && w.data.get(root).is_some_and(|d| d.opaque)
                    {
                        f.write_str("<opaque>")?;
                    } else {
                        value.write_part(f, &mut work)?;
                    }
                }
                Sequence([], end) => f.write_str(end)?,
                Sequence([item, rest @ ..], end) => {
                    f.write_str(", ")?;
                    work.push(Sequence(rest, end));
                    work.push(Item(item));
                }
            }
        }
        Ok(())
    }
}

impl Value {
    fn write_part<'a>(
        &'a self,
        f: &mut fmt::Formatter<'_>,
        work: &mut Vec<Part<'a>>,
    ) -> fmt::Result {
        use Value::*;
        let (open, items, end): (&str, &[Value], &str) = match self {
            Product(xs) => ("(", xs, ")"),
            Array(xs) => ("[", xs, "]"),
            Vector(xs) => ("Simd([", xs, "])"),
            Tag(n, xs) => {
                f.write_str(n.rsplit('.').next().unwrap())?;
                if xs.is_empty() {
                    return Ok(());
                }
                ("(", xs, ")")
            }
            Pack(v, _) => {
                work.push(Part::Item(v));
                return Ok(());
            }
            Callback(_) => return f.write_str("<callback>"),
            Int(i, _) => return write!(f, "{i}"),
            Wide(i, _) => return write!(f, "{i}"),
            Single(x) => return write!(f, "{x:?}"),
            Real(x) => return write!(f, "{x:?}"),
            Bool(b) => return write!(f, "{b}"),
            Text(s) => return write!(f, "{s:?}"),
            Syntax(e) => return write!(f, "{e}"),
            Graph(_) => return f.write_str("<graph>"),
            Id(id) => return write!(f, "{id:?}"),
            Shared(_) => return f.write_str("<shared>"),
            Builder(_) => return f.write_str("<builder>"),
            File(_) => return f.write_str("<file>"),
            Function(..) => return f.write_str("<function>"),
        };
        f.write_str(open)?;
        if let Some((first, rest)) = items.split_first() {
            work.push(Part::Sequence(rest, end));
            work.push(Part::Item(first));
            Ok(())
        } else {
            f.write_str(end)
        }
    }
}

struct Limited {
    text: String,
    remaining: usize,
    attempted: usize,
}
impl Write for Limited {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.attempted = self.attempted.saturating_add(s.len());
        self.remaining = self.remaining.checked_sub(s.len()).ok_or(fmt::Error)?;
        self.text.push_str(s);
        Ok(())
    }
}

impl Machine<'_> {
    pub(super) fn show(&mut self, v: &Value, at: usize) -> Flow<Value> {
        let v = Public(v, self.world);
        if !self.constant {
            return Ok(Value::Text(v.to_string().into()));
        }
        let mut output = Limited {
            text: String::new(),
            remaining: self.fuel,
            attempted: 0,
        };
        let status = write!(&mut output, "{v}");
        self.step_budget(at, output.attempted)?;
        status.map_err(|_| fault(at, "invalid display value"))?;
        Ok(Value::Text(output.text.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn printing_a_deep_spine_does_not_consume_native_stack() {
        let mut value = Value::tag("Nil", vec![]);
        for i in 0..100_000 {
            value = Value::tag(
                "Cons",
                vec![Value::Int(i, crate::numeric::Integer::I32), value],
            );
        }
        let output = value.to_string();
        assert!(output.starts_with("Cons(99999, Cons(99998, "));
        assert!(output.ends_with(&format!("Nil{}", ")".repeat(100_000))));
        assert_eq!(output.matches("Cons(").count(), 100_000);
    }
}
