//! Rust's standard tuple trait implementations stop at arity twelve.
//! Larger Eidos tuples keep positional access and structural formatting
//! using one generic tuple struct per arity in the reference backend.
use super::*;

impl Native<'_> {
    pub(super) fn tuple_type(&mut self, fields: Vec<String>) -> String {
        match self.wide_tuple(fields.len()) {
            Some(name) => format!("{name}<{}>", join(fields)),
            None => tuple(fields),
        }
    }

    pub(super) fn tuple_value(&mut self, fields: Vec<String>) -> String {
        match self.wide_tuple(fields.len()) {
            Some(name) => format!("{name}({})", join(fields)),
            None => tuple(fields),
        }
    }

    fn wide_tuple(&mut self, n: usize) -> Option<String> {
        if n <= 12 {
            return None;
        }
        let name = format!("Tuple{n}");
        if self.wide_tuples.insert(n) {
            let params = join((0..n).map(|i| format!("T{i}")));
            let bounds = join((0..n).map(|i| format!("T{i}:fmt::Debug")));
            let fields = (0..n)
                .map(|i| format!(".field(&self.{i})"))
                .collect::<String>();
            writeln!(
                self.out,
                r#"#[derive(Clone,Copy,PartialEq,PartialOrd)]
struct {name}<{params}>({params});
impl<{bounds}> fmt::Debug for {name}<{params}> {{
    fn fmt(&self, f:&mut fmt::Formatter<'_>)->fmt::Result {{
        f.debug_tuple(""){fields}.finish()
    }}
}}"#
            )
            .unwrap();
        }
        Some(name)
    }
}
