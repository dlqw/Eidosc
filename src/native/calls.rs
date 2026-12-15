use super::*;
impl Native<'_> {
    pub(super) fn known(
        &mut self,
        n: &str,
        ty: &Ty,
        args: &[Expr],
        env: &Env,
        at: usize,
    ) -> Result<String> {
        let sym = self
            .w
            .names
            .get(n)
            .ok_or_else(|| Error::new("E600", at, format!("unbound value {n}")))?;
        if matches!(sym.origin, Origin::Method) && ty.dynamic_receiver(&sym.bounds[0].0) {
            let (inputs, _) = ty.split(1);
            let n = label(n);
            if args.is_empty() {
                let id = self.fresh();
                let body = format!("{id}.m_{n}.call(())");
                return Ok(self.curry(&inputs, &[id], vec![], body));
            }
            let values = self.args(args, env)?;
            return Ok(values[1..]
                .iter()
                .fold(format!("({}).m_{n}.call(())", values[0]), |s, x| {
                    format!("({s}).call({x})")
                }));
        }
        let key = if matches!(sym.origin, Origin::Method) {
            self.w.method(n, ty).ok_or_else(|| {
                Error::new("E303", at, format!("no implementation of {n} for {ty}"))
            })?
        } else {
            n.to_owned()
        };
        let arity = if key == "#map_array" {
            2
        } else {
            self.w.names[&key].arity
        };
        let (inputs, result) = ty.split(arity);
        if inputs.len() != arity {
            return Err(Error::new(
                "E600",
                at,
                format!("arity mismatch for {n}: {ty}"),
            ));
        }
        let k = args.len().min(arity);
        if key == "#map_array"
            && args.len() == 2
            && let Node::Lambda(arms) = &args[0].node
            && arms[0].args.len() == 1
        {
            let op = if inputs[1] == result {
                "array_update"
            } else {
                "array_map"
            };
            let types = inputs[0].split(1).0;
            let id = self.fresh();
            let mut captured = env.clone();
            captured.last.clear();
            let body = self.branches(
                arms,
                &types,
                std::slice::from_ref(&id),
                &captured,
                None,
                &result,
            )?;
            let mut source = env.before(&args[..1]);
            let xs = self.expr(&args[1], &mut source)?;
            return Ok(format!("{op}({xs},|{id}|{{{body}}})"));
        }
        let actual = self.call_args(ty, args, env)?;
        let mut captures = vec![];
        let mut names = vec![];
        let mut values = actual[..k].to_vec();
        if k < arity {
            for v in &mut values {
                let id = self.fresh();
                captures.push((id.clone(), v.clone()));
                *v = format!("{id}.clone()")
            }
            names = (k..arity).map(|_| self.fresh()).collect();
            for (i, id) in names.iter().enumerate() {
                values.push(if i + 1 == names.len() {
                    id.clone()
                } else {
                    format!("{id}.clone()")
                })
            }
        }
        let out = if key == "#map_array" {
            let a = self.fresh();
            let op = if inputs[1] == result {
                "array_update"
            } else {
                "array_map"
            };
            format!(
                "{{let {a}={};{op}({},move |item|{a}.call(item))}}",
                values[0], values[1]
            )
        } else {
            match &self.w.names[&key].origin {
                Origin::Constructor(_) => {
                    let (tag, shared) = self.variant(&result, &key);
                    let value = if tag == "None" {
                        "None".to_owned()
                    } else {
                        format!("{tag}({})", join(values))
                    };
                    if shared {
                        format!("Shared::new({value})")
                    } else if matches!(result.root(), "Option" | "Result") {
                        format!("{{let v:{}={value};v}}", self.rust_ty(&result))
                    } else {
                        value
                    }
                }
                Origin::Function | Origin::Foreign => {
                    if matches!(sym.origin, Origin::Foreign) && inputs == [Ty::unit()] {
                        values.clear()
                    }
                    let name = self.function(&key, ty);
                    format!("{name}({})", join(values))
                }
                Origin::Builtin => self.builtin(&key, &values, &result, at)?,
                Origin::Method => unreachable!(),
            }
        };
        if k < arity {
            return Ok(self.curry(&inputs[k..], &names, captures, out));
        }
        Ok(actual[k..]
            .iter()
            .fold(out, |s, v| format!("({s}).call({v})")))
    }
    fn builtin(&mut self, n: &str, xs: &[String], ty: &Ty, at: usize) -> Result<String> {
        if let Some(op) = crate::numeric::Numeric::lookup(n) {
            return Ok(self.arithmetic(op, xs, ty));
        }
        let x = &xs[0];
        Ok(match n {
            "Callback.register" => format!("<{}>::register({x})", self.rust_ty(ty.parts().1[0])),
            "Callback.invoke" => format!("({x}).invoke({})", xs[1]),
            "Callback.unregister" => format!("({x}).unregister()"),
            "Parallel.join" => format!(
                "{{let left={x};let right={};parallel::join(move ||left.call(()),move ||right.call(()))}}",
                xs[1]
            ),
            "File.withRead" | "File.withWrite" | "File.withCreate" => {
                let action = if n == "File.withRead" {
                    "open"
                } else if n == "File.withCreate" {
                    "create_new"
                } else {
                    "create"
                };
                format!(
                    "{{let path={x};let body={};std::fs::File::{action}(path).ok().map(|f|body.call(Arc::new(std::sync::Mutex::new(f))))}}",
                    xs[1]
                )
            }
            "File.readText" => format!(
                "{{use std::io::Read;let mut text=String::new();let result=({x}).lock().unwrap().read_to_string(&mut text);result.ok().map(|_|text)}}"
            ),
            "File.readBytes" => format!("file_io::read_bytes(&({x}), {}).map(Arc::new)", xs[1]),
            "File.foldBytes" => format!(
                "{{let file={x};let size={};let step={};let init={};file_io::fold_bytes(&file,size,|s,bytes|Ok::<_,std::convert::Infallible>(step.call(s).call(Arc::new(bytes))),init).unwrap()}}",
                xs[1], xs[2], xs[3]
            ),
            "File.writeBytes" => format!("file_io::write_bytes(&({x}), &({}))", xs[1]),
            "File.writeText" => format!("file_io::write_bytes(&({x}), ({}).as_bytes())", xs[1]),
            "buildArray" => format!(
                "{{let fill={x};let data=Arc::new(std::sync::Mutex::new(Vec::new()));fill.call(data.clone());Arc::new(std::mem::take(&mut *data.lock().unwrap()))}}"
            ),
            "push" => format!(
                "{{let dst={x};let item={};dst.lock().unwrap().push(item);}}",
                xs[1]
            ),
            "Graph.empty" => format!("{{let _={x};<{}>::empty()}}", self.rust_ty(ty)),
            "Graph.neighbors" => format!("Arc::new(({x}).neighbors({}))", xs[1]),
            _ if n.starts_with("Graph.") => format!("({x}).{}({})", label(n), xs[1..].join(",")),
            "trace" => format!("{{let v={x};println!(\"{{:?}}\",v);v}}"),
            "print" | "println" => format!("{n}!(\"{{:?}}\",{x})"),
            "Text.bytes" => format!("Arc::new(({x}).into_bytes())"),
            "Text.fromBytes" => format!("String::from_utf8(Arc::unwrap_or_clone({x})).ok()"),
            "Text.byteLength" | "Array.size" => format!("({x}).len()"),
            "Text.scalarCount" => format!("({x}).chars().count()"),
            "Text.trim" => format!("({x}).trim().to_owned()"),
            "Text.slice" => format!("({x}).get({}..{}).map(str::to_owned)", xs[1], xs[2]),
            "Text.join" => format!(
                "{{let sep={x};let parts:Array<String>={};parts.join(sep.as_str())}}",
                xs[1]
            ),
            "Text.split" => format!(
                "{{let sep={x};Arc::new(({}).split(sep.as_str()).map(str::to_owned).collect::<Vec<_>>())}}",
                xs[1]
            ),
            "Text.lines" => {
                format!("Arc::new(({x}).lines().map(str::to_owned).collect::<Vec<_>>())")
            }
            "Text.startsWith" | "Text.endsWith" | "Text.contains" => {
                let op = match n {
                    "Text.startsWith" => "starts_with",
                    "Text.endsWith" => "ends_with",
                    _ => "contains",
                };
                format!("{{let pat={x};({}).{op}(pat.as_str())}}", xs[1])
            }
            "show" => format!("format!(\"{{:?}}\",{x})"),
            "args" => {
                format!("{{let _={x};Arc::new(std::env::args().skip(1).collect::<Vec<_>>())}}")
            }
            "range" => format!("Arc::new((({x})..({})).collect::<Vec<_>>())", xs[1]),
            "Array.replace" => format!(
                "{{let mut array={x};let index={};let item={};if index<array.len(){{Arc::make_mut(&mut array)[index]=item;Some(array)}}else{{None}}}}",
                xs[1], xs[2]
            ),
            "Array.append" => format!(
                "{{let mut array={x};let item={};Arc::make_mut(&mut array).push(item);array}}",
                xs[1]
            ),
            "len" => format!("(({x}).len() as i32)"),
            "get" | "Array.get" => format!("({x}).get(({}) as usize).cloned()", xs[1]),
            "parseInt" => format!("({x}).parse::<i32>().ok()"),
            "filter" => format!(
                "{{let f={x};Arc::new(({}).iter().filter(|v|f.call((**v).clone())).cloned().collect::<Vec<_>>())}}",
                xs[1]
            ),
            "fold" => format!(
                "{{let f={x};let init={};({}).iter().fold(init,|a,b|f.call(a).call(b.clone()))}}",
                xs[1], xs[2]
            ),
            "splat" => format!("<{}>::splat({x})", self.rust_ty(ty)),
            "select" => format!("select({})", xs.join(",")),
            "load" => format!(
                "<{}>::load(&({x}),{})",
                self.rust_ty(ty.parts().1[0]),
                xs[1]
            ),
            "lanes" => format!("Arc::new(({x}).0.to_vec())"),
            _ => return Err(Error::new("E600", at, format!("unknown builtin {n}"))),
        })
    }
    fn arithmetic(&mut self, op: crate::numeric::Numeric, xs: &[String], out: &Ty) -> String {
        use crate::numeric::Numeric::*;
        let ty = if op.checked() { out.parts().1[0] } else { out };
        let t = self.rust_ty(ty);
        let args = xs.join(",");
        let method = match op {
            Fma => "mul_add".into(),
            Checked(op) => format!("checked_{}", op.name()),
            Saturating(op) => format!("saturating_{}", op.name()),
        };
        let vars = if xs.len() == 3 { "a,b,c" } else { "a,b" };
        let types = std::iter::repeat_n(t.clone(), xs.len())
            .collect::<Vec<_>>()
            .join(",");
        let body = if ty.root() == "Simd" {
            if op.checked() {
                format!(
                    "{{let mut v=a;for i in 0..v.0.len(){{v.0[i]=a.0[i].{method}(b.0[i])?;}}Some(v)}}"
                )
            } else {
                let extra = if xs.len() == 3 { ",c.0[i]" } else { "" };
                format!("<{t}>::from_fn(|i|a.0[i].{method}(b.0[i]{extra}))")
            }
        } else {
            let extra = if xs.len() == 3 { ",c" } else { "" };
            format!("a.{method}(b{extra})")
        };
        // Isolate '?' from the enclosing function. Bind operands outside so
        // all inputs, including an early return, are evaluated in source order.
        let body = if op.checked() && ty.root() == "Simd" {
            format!("(||{body})()")
        } else {
            body
        };
        format!("{{let ({vars}):({types})=({args});{body}}}")
    }
}
