use super::*;
use crate::file_io as io;

fn file_failure(err: io::Failure) -> Value {
    use io::Failure::*;
    let name = match err {
        InvalidPath => "File.InvalidPath",
        NotFound => "File.NotFound",
        AlreadyExists => "File.AlreadyExists",
        PermissionDenied => "File.PermissionDenied",
        OpenFailed => "File.OpenFailed",
        InvalidCount => "File.InvalidCount",
        ReadFailed => "File.ReadFailed",
        WriteFailed => "File.WriteFailed",
        CloseFailed => "File.CloseFailed",
        InvalidUtf8(i) => {
            return Value::tag("File.InvalidUtf8", vec![Int(i as i128, Integer::USIZE)]);
        }
    };
    Value::tag(name, vec![])
}
fn file_result(result: std::result::Result<Value, io::Failure>) -> Value {
    match result {
        Ok(value) => Value::tag("Ok", vec![value]),
        Err(err) => Value::tag("Err", vec![file_failure(err)]),
    }
}

use crate::numeric::Integer;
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
            let Some(Int(i, _)) = args.pop() else {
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
        if let Some(op) = crate::numeric::Scalar::lookup(n) {
            return self.scalar(op, args, t, at);
        }
        let pure = Ty::unit();
        if let Some(op) = crate::numeric::Numeric::lookup(n) {
            return arithmetic::evaluate(op, args, t, at);
        }
        if self.constant
            && (matches!(n, "trace" | "print" | "println" | "args")
                || crate::system::Action::named(n).is_some()
                || matches!(n, "Random.systemSeed" | "Process.id" | "Thread.sleepMillis")
                || crate::hardware::is_operation(n)
                || n == "Net.request"
                || n.starts_with("Async.")
                || n.starts_with("Console.")
                || n.starts_with("Clock.")
                || n.starts_with("File.")
                || n.starts_with("Callback."))
        {
            return Err(fault(
                at,
                "effects are forbidden during constant evaluation",
            ));
        }
        #[cfg(target_arch = "wasm32")]
        if crate::system::Action::named(n).is_some()
            || n.starts_with("Console.")
            || n.starts_with("File.")
            || n.starts_with("Clock.")
            || matches!(
                n,
                "Random.systemSeed" | "Net.request" | "Process.id" | "Thread.sleepMillis"
            )
        {
            return Err(fault(at, &format!("{n} requires a native host")));
        }
        if matches!(n, "Memory.rawReserve" | "Memory.rawRelease") {
            return Err(fault(at, "owned memory blocks require --standalone"));
        }
        if crate::hardware::privileged(n) {
            return Err(fault(at, &format!("{n} requires a bare-metal LLVM target")));
        }
        if let Some(action) = crate::system::Action::named(n) {
            let input = if let [Text(s)] = args { s.as_ref() } else { "" };
            let mut out = String::new();
            let result = crate::system::request(action, input, |s| out.push_str(s));
            return Ok(match result {
                Ok(code) => Value::tag(
                    "Ok",
                    vec![if action.has_status() {
                        Int(i128::from(code), Integer::named("i64").unwrap())
                    } else if action.has_text() {
                        Text(out.into())
                    } else {
                        Product(vec![])
                    }],
                ),
                Err(e) => {
                    let name = crate::system::ERRORS[e as usize - 1];
                    Value::tag("Err", vec![Value::tag(&format!("System.{name}"), vec![])])
                }
            });
        }
        Ok(match (n, args) {
            ("Callback.register", [f]) => optional(
                self.callbacks
                    .lock()
                    .unwrap()
                    .register(f.clone())
                    .map(Callback),
            ),
            ("Callback.unregister", [Callback(id)]) => {
                Bool(self.callbacks.lock().unwrap().unregister(*id).is_some())
            }
            ("Callback.invoke", [Callback(id), arg]) => {
                let Some(f) = self.callbacks.lock().unwrap().get(*id).cloned() else {
                    return Ok(optional(None));
                };
                optional(Some(self.apply(f, arg.clone(), at, t.parts().1[0])?))
            }
            ("Process.id", [_]) => Int(std::process::id().into(), Integer::named("u32").unwrap()),
            ("Thread.sleepMillis", [Int(ms, _)]) => {
                std::thread::sleep(std::time::Duration::from_millis(*ms as u64));
                Product(vec![])
            }
            ("Cpu.spinHint", [_]) => {
                std::hint::spin_loop();
                Product(vec![])
            }
            ("Cpu.memoryBarrier", [_]) => {
                std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
                Product(vec![])
            }
            ("Console.readBytes", [Int(count, _)]) => {
                optional(io::console_read(*count as i32).map(byte_array))
            }
            ("Console.writeBytes" | "Console.errorBytes", [Array(xs)]) => Bool(io::console_write(
                n == "Console.errorBytes",
                &text::bytes_of(xs, at)?,
            )),
            ("Async.word", [Shared(slot), Int(op, _), Int(x, _), Int(y, _)]) => {
                let mut guard = slot.0.lock().unwrap();
                let Int(old, kind) = *guard else {
                    return Err(fault(at, "invalid atomic word"));
                };
                let next = match *op {
                    0 => old,
                    1 => *x,
                    2 => (old + *x) as u64 as i128,
                    3 => {
                        if old == *x {
                            *y
                        } else {
                            old
                        }
                    }
                    4 => {
                        slot.1.notify_all();
                        (old + 1) as u64 as i128
                    }
                    _ => return Err(fault(at, "invalid atomic operation")),
                };
                *guard = Int(next, kind);
                Int(old, kind)
            }
            ("Async.park", [Shared(slot), Int(seen, _), Int(ms, _)]) => {
                if let Some(e) = self.failure.get() {
                    return Err(Exit::Error(e.clone()));
                }
                let guard = slot.0.lock().unwrap();
                if matches!(*guard,Int(value,_) if value==*seen) {
                    drop(
                        slot.1
                            .wait_timeout(
                                guard,
                                std::time::Duration::from_millis((*ms as u64).min(50)),
                            )
                            .unwrap(),
                    );
                }
                Product(vec![])
            }
            ("Async.fork", [work, body]) => return self.fork(work, body, t, at),
            ("Async.pause", [_]) => {
                if let Some(e) = self.failure.get() {
                    return Err(Exit::Error(e.clone()));
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
                Product(vec![])
            }
            ("Async.create", [value]) => Shared(Arc::new((
                std::sync::Mutex::new(value.clone()),
                std::sync::Condvar::new(),
            ))),
            ("Async.change", [Shared(slot), f]) => {
                let mut guard = slot.0.lock().unwrap();
                let Product(mut pair) = self.apply(f.clone(), guard.clone(), at, &pure)? else {
                    return Err(fault(at, "invalid shared state update"));
                };
                let answer = pair.pop().unwrap();
                *guard = pair.pop().unwrap();
                answer
            }
            ("Parallel.join", [a, b]) => return self.join(a, b, t, at),
            (
                "File.tryWithRead" | "File.tryWithWrite" | "File.tryWithCreate"
                | "File.tryWithLock",
                [Text(path), callback],
            ) => {
                let mode = match n {
                    "File.tryWithRead" => io::Mode::Read,
                    "File.tryWithWrite" => io::Mode::Write,
                    "File.tryWithLock" => io::Mode::Lock,
                    _ => io::Mode::Create,
                };
                let handle = match io::open(path, mode) {
                    Ok(h) => h,
                    Err(err) => return Ok(file_result(Err(err))),
                };
                let result = self.apply(callback.clone(), File(handle.clone()), at, t);
                let closed = io::close(handle);
                let result = result?;
                if let Err(err) = closed
                    && matches!(&result,Tag(name,_) if name=="Ok")
                {
                    return Ok(file_result(Err(err)));
                }
                result
            }
            ("File.tryReadText", [File(file)]) => {
                file_result(io::try_read_text(file).map(|s| Text(s.into())))
            }
            ("File.tryReadBytes", [File(file), Int(size, _)]) => {
                file_result(io::try_read_bytes(file, *size as usize).map(byte_array))
            }
            ("File.tryWriteText", [File(file), Text(s)]) => {
                file_result(io::try_write_bytes(file, s.as_bytes()).map(|_| Product(vec![])))
            }
            ("File.tryWriteBytes", [File(file), Array(xs)]) => file_result(
                io::try_write_bytes(file, &text::bytes_of(xs, at)?).map(|_| Product(vec![])),
            ),
            ("File.tryFoldBytes", [File(file), Int(size, _), f, init]) => {
                let result = io::try_fold_bytes(
                    file,
                    *size as usize,
                    |acc, bytes| {
                        let step = self.apply(f.clone(), acc, at, &pure).map_err(Err)?;
                        let value = self.apply(step, byte_array(bytes), at, t).map_err(Err)?;
                        match value {
                            Tag(name, fields) if name == "Ok" => Ok(fields[0].clone()),
                            err => Err(Ok(err)),
                        }
                    },
                    init.clone(),
                    |err| Ok(file_result(Err(err))),
                );
                match result {
                    Ok(acc) => file_result(Ok(acc)),
                    Err(flow) => return flow,
                }
            }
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
            ("File.readBytes", [File(file), Int(count, _)]) => {
                optional(crate::file_io::read_bytes(file, *count as i32).map(byte_array))
            }
            ("File.foldBytes", [File(file), Int(size, _), f, init]) => {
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
            ("Random.systemSeed", [_]) => optional(
                crate::random::seed().map(|n| Int(i128::from(n), Integer::named("u64").unwrap())),
            ),
            ("Clock.unixMillis", [_]) => optional(
                crate::clock::read(false)
                    .map(|n| Int(i128::from(n as i64), Integer::named("i64").unwrap())),
            ),
            ("Clock.monotonicNanos", [_]) => optional(
                crate::clock::read(true)
                    .map(|n| Int(i128::from(n), Integer::named("u64").unwrap())),
            ),
            ("args", [_]) => Array(Arc::new(
                self.arguments
                    .iter()
                    .map(|s| Text(s.as_str().into()))
                    .collect(),
            )),
            ("trace" | "print" | "println", [v]) => {
                let mut output = self.output.lock().unwrap();
                output.push_str(&display::Public(v, self.world).to_string());
                if n != "print" {
                    output.push('\n')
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
            ("Graph.edges", [Graph(g)]) => Array(Arc::new(
                g.edges()
                    .into_iter()
                    .map(|(a, b)| Product(vec![Id(a), Id(b)]))
                    .collect(),
            )),
            ("Graph.nodes", [Graph(g)]) => Array(Arc::new(g.nodes().into_iter().map(Id).collect())),
            ("Graph.hasEdge", [Graph(g), Id(a), Id(b)]) => Bool(g.has_edge(*a, *b)),
            ("Graph.size", [Graph(g)]) => Int(g.size() as i128, Integer::USIZE),
            ("Graph.update", [Graph(g), Id(id), v]) => Graph(g.clone().update(*id, v.clone())),
            ("Graph.disconnect", [Graph(g), Id(a), Id(b)]) => Graph(g.clone().disconnect(*a, *b)),
            ("Graph.connect", [Graph(g), Id(a), Id(b)]) => Graph(g.clone().connect(*a, *b)),
            ("Graph.neighbors", [Graph(g), Id(id)]) => {
                Array(Arc::new(g.neighbors(*id).into_iter().map(Id).collect()))
            }
            ("show", [v]) => return self.show(v, at),
            ("range", [Int(x, _), Int(y, _)]) => Array(Arc::new(
                self.range_values(*x, *y, at)?
                    .map(|i| Int(i, Integer::I32))
                    .collect(),
            )),
            ("len", [Array(xs)]) => Int(xs.len() as i32 as i128, Integer::I32),
            ("Array.size", [Array(xs)]) => Int(xs.len() as i128, Integer::USIZE),
            ("get" | "Array.get", [Array(xs), Int(i, _)]) => optional(xs.get(*i as usize).cloned()),
            ("Locale.resolve", [Text(tag)]) => {
                Int(locales_core::resolve(tag) as i128, Integer::USIZE)
            }
            ("Locale.render", [Int(mode, _), Int(id, _), Text(s)]) => {
                if self.constant {
                    self.step_budget(at, s.len())?;
                }
                let mut out = String::new();
                locales_core::render(*mode as u32, *id as usize, s, |part| out.push_str(part));
                Text(out.into())
            }
            ("Locale.category", [Int(mode, _), Int(id, _), Text(s)]) => {
                if self.constant {
                    self.step_budget(at, s.len())?;
                }
                Int(
                    locales_core::category(*mode as u32, *id as usize, s).into(),
                    Integer {
                        signed: false,
                        bits: 32,
                    },
                )
            }
            ("TimeZone.resolve", [Text(name)]) => {
                Int(zones_core::resolve(name) as i128, Integer::USIZE)
            }
            ("TimeZone.namedOffset", [Int(handle, _), Int(stamp, _)]) => Int(
                zones_core::offset(*handle as usize, *stamp as i64).into(),
                Integer::I32,
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (
                "Net.request",
                [
                    Int(mode, _),
                    Int(handle, _),
                    Text(host),
                    Int(port, _),
                    Int(ms, _),
                    Int(limit, _),
                    Array(data),
                ],
            ) => {
                let (mode, handle, limit) = (*mode as i32, *handle as usize, *limit as usize);
                let input = text::bytes_of(data, at)?;
                let mut out = vec![0u8; crate::net::capacity(mode, limit)];
                if mode >= 3 && !self.sockets.0.contains(&handle) {
                    return Err(fault(at, "inactive socket handle"));
                }
                let reply = crate::net::Request {
                    mode,
                    handle,
                    host,
                    port: *port as u16,
                    ms: *ms as u32,
                    limit,
                    data: &input,
                }
                .run(&mut out);
                if mode <= 3 && reply.code == 0 {
                    self.sockets.0.push(reply.number);
                }
                if mode == 9 {
                    self.sockets.0.retain(|s| *s != handle);
                }
                out.truncate(reply.used);
                Product(vec![
                    Int(reply.code.into(), Integer::I32),
                    Int(reply.number as i128, Integer::USIZE),
                    Text(reply.peer.text().into()),
                    byte_array(out),
                ])
            }
            ("Compression.run", [Int(mode, _), Int(limit, _), Array(xs)]) => {
                if self.constant {
                    self.step_budget(at, xs.len())?;
                }
                let input = text::bytes_of(xs, at)?;
                let mode = *mode as i32;
                let mut bytes = Vec::new();
                let result = match deflate::plan(mode, &input, *limit as usize) {
                    Ok(n) => {
                        if self.constant {
                            self.step_budget(at, n)?;
                        }
                        bytes.resize(n, 0);
                        deflate::run(mode, &input, &mut bytes)
                    }
                    Err(e) => Err(e),
                };
                let (status, offset) = result.err().unwrap_or_default();
                if status != 0 {
                    bytes.clear();
                }
                Product(vec![
                    Int(status.into(), Integer::I32),
                    Int(offset as i128, Integer::USIZE),
                    byte_array(bytes),
                ])
            }
            ("Unicode.transform", [Int(mode, _), Text(s)]) => {
                let n = unicode_core::workspace(*mode as u32, s);
                if self.constant {
                    self.step_budget(at, n)?;
                }
                let mut work = vec![0; n];
                Text(unicode_core::convert(*mode as u32, s, &mut work).into())
            }
            ("Unicode.graphemes", [Text(s)]) => {
                if self.constant {
                    self.step_budget(at, s.len())?;
                }
                Array(Arc::new(
                    unicode_core::graphemes(s).map(|g| Text(g.into())).collect(),
                ))
            }
            ("Json.parseF32", [Text(s)]) => {
                optional(s.parse::<f32>().ok().filter(|x| x.is_finite()).map(Single))
            }
            ("Json.parseF64", [Text(s)]) => {
                optional(s.parse::<f64>().ok().filter(|x| x.is_finite()).map(Real))
            }
            ("parseInt", [Text(s)]) => {
                optional(s.parse::<i32>().ok().map(|v| Int(v.into(), Integer::I32)))
            }
            ("#map_array" | "filter", [f, Array(xs)]) => {
                return self.transform_items(f, xs.iter().cloned(), n == "filter", at);
            }
            ("#map.range" | "#filter.range", [f, Int(lo, _), Int(hi, _)]) => {
                let items = self
                    .range_values(*lo, *hi, at)?
                    .map(|i| Int(i, Integer::I32));
                return self.transform_items(f, items, n == "#filter.range", at);
            }
            ("#fold.range", [f, init, Int(lo, _), Int(hi, _)]) => {
                let items = self
                    .range_values(*lo, *hi, at)?
                    .map(|i| Int(i, Integer::I32));
                return self.fold_items(f, init, items, at, t);
            }
            ("fold", [f, init, Array(xs)]) => {
                return self.fold_items(f, init, xs.iter().cloned(), at, t);
            }
            ("splat", [x]) => Vector(vec![x.clone(); width(t, at)?]),
            ("lanes", [Vector(xs)]) => Array(Arc::new(xs.clone())),
            ("load", [Array(xs), Int(start, _)]) => {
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

pub(super) fn byte_array(bytes: Vec<u8>) -> Value {
    Array(Arc::new(
        bytes
            .into_iter()
            .map(|b| Int(b.into(), Integer::U8))
            .collect(),
    ))
}
pub(super) fn optional(v: Option<Value>) -> Value {
    if let Some(x) = v {
        Value::tag("Some", vec![x])
    } else {
        Value::tag("None", vec![])
    }
}
