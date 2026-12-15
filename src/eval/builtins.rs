use super::*;
use Value::*;

impl Machine<'_> {
    fn range_values(&mut self, lo: i128, hi: i128, at: usize) -> Flow<std::ops::Range<i128>> {
        let length = usize::try_from(hi.saturating_sub(lo).max(0)).unwrap_or(usize::MAX);
        if self.constant {
            self.step_budget(at, length)?;
        } else if length > self.fuel {
            return Err(fault(at, "range exceeds evaluation budget"));
        }
        Ok(lo..hi)
    }

    fn transform_items(
        &mut self,
        f: &Value,
        items: impl Iterator<Item = Value>,
        filter: bool,
        at: usize,
    ) -> Flow<Value> {
        let mut out = vec![];
        for x in items {
            if filter {
                if matches!(
                    self.apply(f.clone(), x.clone(), at, &Ty::unit())?,
                    Bool(true)
                ) {
                    out.push(x);
                }
            } else {
                out.push(self.apply(f.clone(), x, at, &Ty::unit())?);
            }
        }
        Ok(Array(Arc::new(out)))
    }

    fn fold_items(
        &mut self,
        f: &Value,
        init: &Value,
        items: impl Iterator<Item = Value>,
        at: usize,
        ty: &Ty,
    ) -> Flow<Value> {
        let mut acc = init.clone();
        for item in items {
            let step = self.apply(f.clone(), acc, at, &Ty::unit())?;
            acc = self.apply(step, item, at, ty)?;
        }
        Ok(acc)
    }

    fn update_array(&mut self, name: &str, mut args: Vec<Value>, at: usize) -> Flow<Value> {
        let item = args.pop().ok_or_else(|| fault(at, "expected item"))?;
        let index = if name == "Array.replace" {
            let Some(Int(i)) = args.pop() else {
                return Err(fault(at, "expected index"));
            };
            Some(i as usize)
        } else {
            None
        };
        let Some(Array(mut xs)) = args.pop() else {
            return Err(fault(at, "expected array"));
        };
        if index.is_some_and(|i| i >= xs.len()) {
            return Ok(optional(None));
        }
        if self.constant && Arc::strong_count(&xs) > 1 {
            self.step_budget(at, xs.len())?;
        }
        let values = Arc::make_mut(&mut xs);
        if let Some(i) = index {
            values[i] = item;
            Ok(optional(Some(Array(xs))))
        } else {
            values.push(item);
            Ok(Array(xs))
        }
    }

    pub(super) fn builtin(&mut self, n: &str, args: Vec<Value>, t: &Ty, at: usize) -> Flow<Value> {
        if n.starts_with("#quote") || n.starts_with("Syntax.") {
            if n == "Syntax.text"
                && let [Text(s)] = args.as_slice()
            {
                self.step_budget(at, s.len())?;
            }
            let result = self
                .syntax
                .as_deref_mut()
                .ok_or_else(|| fault(at, "syntax operation outside expansion"))?
                .construct(n, &args, at)
                .map_err(Exit::Error)?;
            if let Text(s) = &result {
                self.step_budget(at, s.len())?;
            }
            return Ok(result);
        }
        if matches!(n, "Array.append" | "Array.replace") {
            return self.update_array(n, args, at);
        }
        let args = args.as_slice();
        if let Some(op) = n.strip_prefix("Text.") {
            return self.text(op, args, at);
        }
        let pure = Ty::unit();
        if let Some(op) = crate::numeric::Numeric::lookup(n) {
            return arithmetic::evaluate(op, args, t, at);
        }
        if self.constant
            && (matches!(n, "trace" | "print" | "println" | "args")
                || n.starts_with("File.")
                || n.starts_with("Callback."))
        {
            return Err(fault(
                at,
                "effects are forbidden during constant evaluation",
            ));
        }
        Ok(match (n, args) {
            ("Callback.register", [f]) => {
                optional(self.callbacks.register(f.clone()).map(Callback))
            }
            ("Callback.unregister", [Callback(id)]) => {
                Bool(self.callbacks.unregister(*id).is_some())
            }
            ("Callback.invoke", [Callback(id), arg]) => {
                let Some(f) = self.callbacks.get(*id).cloned() else {
                    return Ok(optional(None));
                };
                optional(Some(self.apply(f, arg.clone(), at, t.parts().1[0])?))
            }
            ("Parallel.join", [a, b]) => return self.join(a, b, t, at),
            ("File.withRead" | "File.withWrite" | "File.withCreate", [Text(path), callback]) => {
                let file = if n == "File.withRead" {
                    std::fs::File::open(path.as_ref())
                } else if n == "File.withCreate" {
                    std::fs::File::create_new(path.as_ref())
                } else {
                    std::fs::File::create(path.as_ref())
                };
                let Ok(file) = file else {
                    return Ok(optional(None));
                };
                let handle = File(Arc::new(std::sync::Mutex::new(file)));
                optional(Some(self.apply(callback.clone(), handle, at, &pure)?))
            }
            ("File.readText", [File(file)]) => {
                use std::io::Read;
                let mut text = String::new();
                optional(
                    file.lock()
                        .unwrap()
                        .read_to_string(&mut text)
                        .ok()
                        .map(|_| Text(text.into())),
                )
            }
            ("File.readBytes", [File(file), Int(count)]) => {
                optional(crate::file_io::read_bytes(file, *count as i32).map(byte_array))
            }
            ("File.foldBytes", [File(file), Int(size), f, init]) => {
                optional(crate::file_io::fold_bytes(
                    file,
                    *size as i32,
                    |acc, bytes| {
                        let step = self.apply(f.clone(), acc, at, &pure)?;
                        self.apply(step, byte_array(bytes), at, t.parts().1[0])
                    },
                    init.clone(),
                )?)
            }
            ("File.writeText", [File(file), Text(text)]) => {
                Bool(crate::file_io::write_bytes(file, text.as_bytes()))
            }
            ("File.writeBytes", [File(file), Array(xs)]) => {
                Bool(crate::file_io::write_bytes(file, &text::bytes_of(xs, at)?))
            }
            ("args", [_]) => Array(Arc::new(
                self.arguments
                    .iter()
                    .map(|s| Text(s.as_str().into()))
                    .collect(),
            )),
            ("trace" | "print" | "println", [v]) => {
                self.output
                    .push_str(&display::Public(v, self.world).to_string());
                if n != "print" {
                    self.output.push('\n')
                }
                if n == "trace" {
                    v.clone()
                } else {
                    Product(vec![])
                }
            }
            ("buildArray", [fill]) => {
                let data = Arc::new(std::sync::Mutex::new(Vec::new()));
                self.apply(fill.clone(), Builder(data.clone()), at, &pure)?;
                Array(Arc::new(std::mem::take(&mut *data.lock().unwrap())))
            }
            ("push", [Builder(dst), item]) => {
                dst.lock().unwrap().push(item.clone());
                Product(vec![])
            }
            ("Graph.empty", [_]) => Graph(crate::graph::Graph::empty()),
            ("Graph.insert", [Graph(g), v]) => {
                let (g, id) = g.clone().insert(v.clone());
                Product(vec![Graph(g), Id(id)])
            }
            ("Graph.remove", [Graph(g), Id(id)]) => Graph(g.clone().remove(*id)),
            ("Graph.get", [Graph(g), Id(id)]) => optional(g.get(*id)),
            ("Graph.connect", [Graph(g), Id(a), Id(b)]) => Graph(g.clone().connect(*a, *b)),
            ("Graph.neighbors", [Graph(g), Id(id)]) => {
                Array(Arc::new(g.neighbors(*id).into_iter().map(Id).collect()))
            }
            ("show", [v]) => return self.show(v, at),
            ("range", [Int(x), Int(y)]) => {
                Array(Arc::new(self.range_values(*x, *y, at)?.map(Int).collect()))
            }
            ("len", [Array(xs)]) => Int(xs.len() as i32 as i128),
            ("Array.size", [Array(xs)]) => Int(xs.len() as i128),
            ("get" | "Array.get", [Array(xs), Int(i)]) => optional(xs.get(*i as usize).cloned()),
            ("parseInt", [Text(s)]) => optional(s.parse::<i32>().ok().map(|v| Int(v.into()))),
            ("#map_array" | "filter", [f, Array(xs)]) => {
                return self.transform_items(f, xs.iter().cloned(), n == "filter", at);
            }
            ("#map.range" | "#filter.range", [f, Int(lo), Int(hi)]) => {
                let items = self.range_values(*lo, *hi, at)?.map(Int);
                return self.transform_items(f, items, n == "#filter.range", at);
            }
            ("#fold.range", [f, init, Int(lo), Int(hi)]) => {
                let items = self.range_values(*lo, *hi, at)?.map(Int);
                return self.fold_items(f, init, items, at, t);
            }
            ("fold", [f, init, Array(xs)]) => {
                return self.fold_items(f, init, xs.iter().cloned(), at, t);
            }
            ("splat", [x]) => Vector(vec![x.clone(); width(t, at)?]),
            ("lanes", [Vector(xs)]) => Array(Arc::new(xs.clone())),
            ("load", [Array(xs), Int(start)]) => {
                let n = width(t.parts().1[0], at)?;
                optional(
                    xs.get(*start as usize..)
                        .and_then(|v| v.get(..n))
                        .map(|v| Vector(v.to_vec())),
                )
            }
            ("select", [Vector(mask), Vector(xs), Vector(ys)]) => Vector(
                mask.iter()
                    .zip(xs.iter().zip(ys))
                    .map(|(m, (x, y))| {
                        if matches!(m, Bool(true)) {
                            x.clone()
                        } else {
                            y.clone()
                        }
                    })
                    .collect(),
            ),
            _ => return Err(fault(at, &format!("unsupported evaluator operation {n}"))),
        })
    }
}

fn byte_array(bytes: Vec<u8>) -> Value {
    Array(Arc::new(bytes.into_iter().map(|b| Int(b.into())).collect()))
}
pub(super) fn optional(v: Option<Value>) -> Value {
    if let Some(x) = v {
        Value::tag("Some", vec![x])
    } else {
        Value::tag("None", vec![])
    }
}
