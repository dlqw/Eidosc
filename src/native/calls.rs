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
        let out = if matches!(sym.origin, Origin::Method)
            && matches!(n, "map" | "mapEffect")
            && result.root() == "List"
            && arity == 2
        {
            self.forward_list(&inputs[1], &result, &values)
        } else if key == "#map_array" {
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
                Origin::Builtin if let Some(op) = crate::numeric::Scalar::lookup(&key) => {
                    self.scalar(op, &inputs, &values, &result, at)?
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
    fn forward_list(&mut self, input: &Ty, output: &Ty, values: &[String]) -> String {
        let (cons, _) = self.variant(input, "Cons");
        let (nil, _) = self.variant(input, "Nil");
        let (mapped, _) = self.variant(output, "Cons");
        let (end, _) = self.variant(output, "Nil");
        let fresh = format!("{mapped}(value, Shared(None))");
        let allocate = if input == output {
            format!("source.reuse({fresh})")
        } else {
            format!("Shared::new({fresh})")
        };
        // The vacant link is private until the complete result is
        // returned. Shared::drop treats it as an empty edge on unwind.
        format!(
            r#"{{
            let (f,mut source)=({},{});
            let mut result=Shared(None);
            let mut link=&mut result;
            while let Some(node)=source.0.as_mut().and_then(Arc::get_mut) {{
                let {cons}(item,next)=std::mem::replace(node,{nil}()) else {{break}};
                let value=f.call(item);
                *link={allocate};
                source=next;
                let {mapped}(_,tail)=Arc::get_mut(link.0.as_mut().unwrap()).unwrap() else {{unreachable!()}};
                link=tail;
            }}
            let mut cursor=&source;
            while let {cons}(item,next)=&**cursor {{
                let value=f.call(item.clone());
                *link=Shared::new({fresh});
                let {mapped}(_,tail)=Arc::get_mut(link.0.as_mut().unwrap()).unwrap() else {{unreachable!()}};
                link=tail;
                cursor=next;
            }}
            *link=Shared::new({end}());
            result
        }}"#,
            values[0], values[1]
        )
    }

    fn file_error_mapper(&mut self, ty: &Ty) -> String {
        let mut arms = String::new();
        for name in [
            "InvalidPath",
            "NotFound",
            "AlreadyExists",
            "PermissionDenied",
            "OpenFailed",
            "InvalidCount",
            "ReadFailed",
            "InvalidUtf8",
            "WriteFailed",
            "CloseFailed",
        ] {
            let tag = self.variant(ty.parts().1[0], &format!("File.{name}")).0;
            let (pattern, arg) = if name == "InvalidUtf8" {
                ("(i)", "i")
            } else {
                ("", "")
            };
            arms.push_str(&format!("file_io::Failure::{name}{pattern}=>{tag}({arg}),"));
        }
        format!("|err|match err{{{arms}}}")
    }
    fn builtin(&mut self, n: &str, xs: &[String], ty: &Ty, at: usize) -> Result<String> {
        if let Some(op) = crate::numeric::Numeric::lookup(n) {
            return Ok(self.arithmetic(op, xs, ty));
        }
        let x = &xs[0];
        if let Some(action) = crate::system::Action::named(n) {
            let input = if action == crate::system::Action::Current {
                format!("{{let _={x};String::new()}}")
            } else {
                x.clone()
            };
            let success = if action.has_text() {
                "output"
            } else if action.has_status() {
                "code"
            } else {
                "()"
            };
            let mut arms = String::new();
            for reason in crate::system::ERRORS {
                let target = self.variant(ty.parts().1[0], &format!("System.{reason}")).0;
                arms.push_str(&format!("system::Failure::{reason}=>{target}(),"));
            }
            return Ok(format!(
                "{{let input={input};let mut output=String::new();system::request(system::Action::by_code({}).unwrap(),&input,|s|output.push_str(s)).map(|code|{success}).map_err(|e|match e{{{arms}}})}}",
                action as u32
            ));
        }
        Ok(match n {
            "Callback.register" => format!("<{}>::register({x})", self.rust_ty(ty.parts().1[0])),
            "Callback.invoke" => format!("({x}).invoke({})", xs[1]),
            "Callback.unregister" => format!("({x}).unregister()"),
            "Process.id" => format!("{{let _={x};std::process::id()}}"),
            "Thread.sleepMillis" => {
                format!("std::thread::sleep(std::time::Duration::from_millis(({x}) as u64))")
            }
            "Cpu.spinHint" => format!("{{let _={x};std::hint::spin_loop()}}"),
            "Cpu.memoryBarrier" => format!(
                "{{let _={x};std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst)}}"
            ),
            "Memory.rawReserve" | "Memory.rawRelease" => {
                return Err(Error::new(
                    "E600",
                    at,
                    "owned memory blocks require --standalone",
                ));
            }
            _ if crate::hardware::privileged(n) => {
                return Err(Error::new(
                    "E600",
                    at,
                    format!("{n} requires a bare-metal LLVM target"),
                ));
            }
            "Random.systemSeed" => format!("{{let _={x};random::seed()}}"),
            "Clock.unixMillis" => format!("{{let _={x};clock::read(false).map(|n|n as i64)}}"),
            "Clock.monotonicNanos" => format!("{{let _={x};clock::read(true)}}"),
            "Console.readBytes" => format!("file_io::console_read({x}).map(Arc::new)"),
            "Console.writeBytes" | "Console.errorBytes" => format!(
                "file_io::console_write({},&({x}))",
                n == "Console.errorBytes"
            ),
            "Async.create" => {
                format!("Arc::new((std::sync::Mutex::new(Some({x})),std::sync::Condvar::new()))")
            }
            "Async.word" => format!(
                "{{let (cell,op,x,y)=({x},{},{},{});let mut slot=cell.0.lock().unwrap();let old=slot.unwrap();*slot=Some(match op{{0=>old,1=>x,2=>old.wrapping_add(x),3=>if x==old{{y}}else{{old}},4=>{{cell.1.notify_all();old.wrapping_add(1)}},_=>unreachable!()}});old}}",
                xs[1], xs[2], xs[3]
            ),
            "Async.park" => format!(
                "{{let (cell,seen,ms)=({x},{},{});let slot=cell.0.lock().unwrap();if *slot==Some(seen){{drop(cell.1.wait_timeout(slot,std::time::Duration::from_millis(ms as u64)).unwrap());}}}}",
                xs[1], xs[2]
            ),
            "Async.change" => format!(
                "{{let state={x};let f={};let mut guard=state.0.lock().unwrap();let (next,answer)=f.call(guard.take().unwrap());*guard=Some(next);answer}}",
                xs[1]
            ),
            "Async.pause" => {
                format!("{{let _={x};std::thread::sleep(std::time::Duration::from_millis(1))}}")
            }
            "Async.fork" => format!(
                "{{let worker={x};let body={};std::thread::scope(|s|{{let thread=std::thread::Builder::new().spawn_scoped(s,move ||worker.call(())).ok()?;let answer=body.call(());thread.join().unwrap_or_else(|e|std::panic::resume_unwind(e));Some(answer)}})}}",
                xs[1]
            ),
            "Parallel.join" => format!(
                "{{let left={x};let right={};parallel::join(move ||left.call(()),move ||right.call(()))}}",
                xs[1]
            ),
            "File.tryWithRead" | "File.tryWithWrite" | "File.tryWithCreate"
            | "File.tryWithLock" => {
                let mode = n.strip_prefix("File.tryWith").unwrap();
                let mapper = self.file_error_mapper(ty);
                format!(
                    "{{let path={x};let body={};file_io::open(&path,file_io::Mode::{mode}).map_err({mapper}).and_then(|file|{{let answer=body.call(file.clone());let closed=file_io::close(file).map_err({mapper});answer.and_then(|v|closed.map(|_|v))}})}}",
                    xs[1]
                )
            }
            "File.tryReadText" => format!(
                "file_io::try_read_text(&({x})).map_err({})",
                self.file_error_mapper(ty)
            ),
            "File.tryReadBytes" => format!(
                "file_io::try_read_bytes(&({x}),{}).map(Arc::new).map_err({})",
                xs[1],
                self.file_error_mapper(ty)
            ),
            "File.tryWriteText" => format!(
                "file_io::try_write_bytes(&({x}),({}).as_bytes()).map_err({})",
                xs[1],
                self.file_error_mapper(ty)
            ),
            "File.tryWriteBytes" => format!(
                "file_io::try_write_bytes(&({x}),&({})).map_err({})",
                xs[1],
                self.file_error_mapper(ty)
            ),
            "File.tryFoldBytes" => format!(
                "{{let file={x};let size={};let step={};let init={};file_io::try_fold_bytes(&file,size,|s,bytes|step.call(s).call(Arc::new(bytes)),init,{})}}",
                xs[1],
                xs[2],
                xs[3],
                self.file_error_mapper(ty)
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
            "Graph.hasEdge" => format!("({x}).has_edge({},{})", xs[1], xs[2]),
            "Graph.edges" => format!("Arc::new(({x}).edges())"),
            "Graph.nodes" => format!("Arc::new(({x}).nodes())"),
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
            "Text.replace" => format!(
                "{{let (pattern,replacement,s):(String,String,String)=({x},{},{}); s.replace(pattern.as_str(),replacement.as_str())}}",
                xs[1], xs[2]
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
            "Net.request" => {
                self.net = true;
                format!(
                    r#"{{let mode={x};let handle={};let host={};let port={};let ms={};let limit={};let input={};
                    let mut out=vec![0u8;net::capacity(mode,limit)];
                    let reply=net::Request{{mode,handle,host:&host,port,ms,limit,data:&input}}.run(&mut out);
                    out.truncate(reply.used);
                    (reply.code,reply.number,reply.peer.text().to_owned(),Arc::new(out))
                }}"#,
                    xs[1], xs[2], xs[3], xs[4], xs[5], xs[6]
                )
            }
            "Locale.resolve" => {
                self.locales = true;
                format!("locales_core::resolve(&({x}))")
            }
            "Locale.category" => {
                self.locales = true;
                format!("locales_core::category({x},{},&({}))", xs[1], xs[2])
            }
            "Locale.render" => {
                self.locales = true;
                format!(
                    "{{let mut out=String::new();locales_core::render({x},{},&({}),|part|out.push_str(part));out}}",
                    xs[1], xs[2]
                )
            }
            "TimeZone.resolve" => {
                self.zones = true;
                format!("zones_core::resolve(&({x}))")
            }
            "TimeZone.namedOffset" => {
                self.zones = true;
                format!("zones_core::offset({x}, {})", xs[1])
            }
            "Compression.run" => {
                self.deflate = true;
                format!(
                    r#"{{let mode={x}; let limit={}; let input={};
                match deflate::plan(mode,&input,limit).and_then(|n| {{
                    let mut out=vec![0u8;n];
                    deflate::run(mode,&input,&mut out).map(|_|out)
                }}) {{
                    Ok(out)=>(0i32,0usize,Arc::new(out)),
                    Err((status,offset))=>(status,offset,Arc::new(Vec::<u8>::new()))
                }}}}"#,
                    xs[1], xs[2]
                )
            }
            "Unicode.transform" => {
                self.unicode = true;
                format!(
                    "{{let mode={x}; let text={}; let mut work=vec![0;unicode_core::workspace(mode,&text)]; unicode_core::convert(mode,&text,&mut work).to_owned()}}",
                    xs[1]
                )
            }
            "Unicode.graphemes" => {
                self.unicode = true;
                format!(
                    "Arc::new(unicode_core::graphemes(&({x})).map(str::to_owned).collect::<Vec<_>>())"
                )
            }
            "Json.parseF32" => format!("({x}).parse::<f32>().ok().filter(|v| v.is_finite())"),
            "Json.parseF64" => format!("({x}).parse::<f64>().ok().filter(|v| v.is_finite())"),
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
