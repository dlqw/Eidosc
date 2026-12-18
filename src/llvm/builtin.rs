use super::*;
impl emit::Function<'_> {
    pub(super) fn builtin(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        n: &str,
        sig: &Ty,
        args: &[String],
    ) -> Result<String> {
        if let Some(trace) = &mut self.trace {
            trace.builtin(n, i);
        }
        let out = &self.repr[i.dst];
        if let Some(op) = crate::hardware::lookup(n) {
            b.hardware_operation(n, op, i.at)?;
            return Ok(format!("call {out} @hardware.{n}({})", args.join(", ")));
        }
        if let Some(op) = crate::numeric::Scalar::lookup(n) {
            let types = i
                .args
                .iter()
                .map(|v| &self.types[v.reg()])
                .collect::<Vec<_>>();
            let key = b.scalar(op, &types, &self.types[i.dst], i.at)?;
            return Ok(format!("call {out} @{key}({})", args.join(", ")));
        }
        if let Some(op) = crate::numeric::Numeric::lookup(n) {
            let key = b.arithmetic(op, &self.types[i.args[0].reg()], &self.types[i.dst], i.at)?;
            return Ok(format!("call {out} @{key}({})", args.join(", ")));
        }
        match n {
            "Memory.rawReserve" | "Memory.rawRelease" => {
                if !b.standalone {
                    return Err(unsupported(
                        i.at,
                        "owned memory blocks require --standalone",
                    ));
                }
                if n == "Memory.rawReserve" {
                    b.intrinsic("eidos_reserve", "i64", "i64, i32");
                    Ok(format!("call i64 @eidos_reserve({})", args.join(", ")))
                } else {
                    b.intrinsic("eidos_release", "void", "i64, i64, i32");
                    writeln!(self.code, "  call void @eidos_release({})", args.join(", ")).unwrap();
                    Ok("freeze {} zeroinitializer".into())
                }
            }
            "Process.id" | "Thread.sleepMillis" => {
                if b.freestanding {
                    let key = b.os_operation(n, i.at)?;
                    return Ok(format!("call {out} @{key}({})", args.join(", ")));
                }
                if !(b.target.contains("windows")
                    || b.target.contains("mingw")
                    || b.target.contains("linux")
                    || b.target.contains("apple")
                    || b.target.contains("freebsd"))
                {
                    return Err(unsupported(
                        i.at,
                        format!("{n} requires a supported hosted target"),
                    ));
                }
                b.format_runtime = true;
                if n == "Process.id" {
                    b.intrinsic("eidos_rt_process_id", "i32", "");
                    Ok("call i32 @eidos_rt_process_id()".into())
                } else {
                    b.intrinsic("eidos_rt_sleep", "void", "i32");
                    writeln!(self.code, "  call void @eidos_rt_sleep({})", args[0]).unwrap();
                    Ok("freeze {} zeroinitializer".into())
                }
            }
            "Callback.register" | "Callback.invoke" | "Callback.unregister" => {
                let key = b.registration(n, sig, i.at)?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "Async.create" | "Async.change" | "Async.fork" | "Async.pause" | "Async.word"
            | "Async.park" => {
                let key = b.async_operation(n, sig, i.at)?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "Parallel.join" => {
                let key = b.join(&self.types[i.dst], i.at)?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "File.foldBytes" | "File.tryFoldBytes" => {
                let callback = self.callbacks.get(&i.args[2].reg());
                let key = if n == "File.tryFoldBytes" {
                    b.try_fold_bytes(&self.types[i.dst], callback, i.at)?
                } else {
                    b.fold_bytes(&self.types[i.dst], callback, i.at)?
                };
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            _ if crate::system::Action::named(n).is_some() => {
                let key = b.system_operation(n, &self.types[i.dst], i.at)?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "Console.readBytes" | "Console.writeBytes" | "Console.errorBytes" => {
                let (index, op) = match n {
                    "Console.readBytes" => (0, "File.readBytes"),
                    "Console.writeBytes" => (1, "File.writeBytes"),
                    _ => (2, "File.writeBytes"),
                };
                let key = b.file_operation(op, &self.types[i.dst], i.at)?;
                b.intrinsic("eidos_rt_stdio", "ptr", "i32");
                writeln!(
                    self.code,
                    "  %stdio{} = call ptr @eidos_rt_stdio(i32 {index})",
                    i.dst
                )
                .unwrap();
                Ok(format!(
                    "call {out} @{key}(ptr %stdio{}, {})",
                    i.dst, args[0]
                ))
            }
            _ if n.starts_with("File.") => {
                let key = b.file_operation(n, &self.types[i.dst], i.at)?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "#graph.key" | "#graph.parts" | "#graph.wrap" | "#graph.unpack" => {
                if self.repr[i.args[0].reg()] != *out {
                    return Err(unsupported(i.at, "incompatible opaque representation"));
                }
                Ok(format!("freeze {}", args[0]))
            }
            "#graph.emptyArray" => {
                let key = b.array_allocator(&self.types[i.dst], i.at)?;
                Ok(format!("call ptr @{key}(i64 0)"))
            }
            "#graph.replace" | "Array.replace" => {
                let checked = (n == "Array.replace").then_some(&self.types[i.dst]);
                let key = b.replace(&self.types[i.args[0].reg()], checked, i.at)?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "#graph.append" | "Array.append" => {
                let key = b.append(&self.types[i.dst], i.at)?;
                Ok(format!("call ptr @{key}({})", args.join(", ")))
            }
            "Clock.unixMillis" | "Clock.monotonicNanos" | "Random.systemSeed" => {
                let call = b.host_word(n, &self.types[i.dst], i.at)?;
                Ok(format!("call {out} {call}"))
            }
            "args" => {
                b.arguments(i.at)?;
                Ok("call ptr @process.args()".into())
            }
            "filter" | "fold" | "#fold.range" | "#filter.range" | "#map.range" => {
                use array::Transform;
                let callback = self.callbacks.get(&i.args[0].reg());
                let key = match n {
                    "filter" => b.transform(sig, i.at, Transform::Filter, callback)?,
                    "#filter.range" => b.transform(sig, i.at, Transform::FilterRange, callback)?,
                    "#map.range" => b.transform(sig, i.at, Transform::MapRange, callback)?,
                    "#fold.range" => b.fold_range(sig, i.at, callback)?,
                    _ => b.fold(sig, i.at, callback)?,
                };
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "Text.bytes" => Ok(format!("freeze {}", args[0])),
            "Text.byteLength" | "Array.size" => {
                let key = b.access("size", sig, access::Read::Plain, i.at)?;
                Ok(format!("call i64 @{key}({})", args[0]))
            }
            _ if n.starts_with("Text.")
                || n.starts_with("Unicode.")
                || n.starts_with("Locale.")
                || n == "Net.request"
                || n == "Compression.run" =>
            {
                let key = b.text_operation(n, &self.types[i.dst], i.at)?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "TimeZone.resolve" => {
                b.format_runtime = true;
                b.text_view();
                if b.symbols.insert("TimeZone.resolve".into()) {
                    b.output.push_str(
                        r#"declare i64 @eidos_rt_zone(ptr, i64)
define internal i64 @TimeZone.resolve(ptr %s) {
  %p = call ptr @text.data(ptr %s)
  %n = call i64 @text.length(ptr %s)
  %key = call i64 @eidos_rt_zone(ptr %p, i64 %n)
  ret i64 %key
}
"#,
                    );
                }
                Ok(format!("call i64 @TimeZone.resolve({})", args[0]))
            }
            "TimeZone.namedOffset" => {
                b.format_runtime = true;
                b.intrinsic("eidos_rt_zone_offset", "i32", "i64, i64");
                Ok(format!(
                    "call i32 @eidos_rt_zone_offset({})",
                    args.join(", ")
                ))
            }
            "Json.parseF32" | "Json.parseF64" => {
                let key = b.parse_float(&self.types[i.dst], i.at)?;
                Ok(format!("call {out} @{key}({})", args[0]))
            }
            "parseInt" => {
                b.parse_int(&self.types[i.dst], i.at)?;
                Ok(format!("call {out} @parse.int({})", args[0]))
            }
            "show" => {
                let key = b.show(&self.types[i.args[0].reg()], i.at)?;
                Ok(format!("call ptr @{key}({})", args[0]))
            }
            "push" => {
                let t = Ty::name("Array").app(self.types[i.args[1].reg()].clone());
                let (_, key) = b.builder(&t, i.at)?;
                Ok(format!("call {{}} @{key}({})", args.join(", ")))
            }
            "buildArray" => {
                let key = b.build_array(&self.types[i.dst], i.at)?;
                Ok(format!("call ptr @{key}({})", args.join(", ")))
            }
            "lanes" | "load" | "get" | "Array.get" | "len" | "range" | "#graph.size"
            | "#graph.atIndex" => {
                let mode = access::Read::select(self, i);
                let key = b.access(
                    n.trim_start_matches("#graph.").trim_start_matches("Array."),
                    sig,
                    mode,
                    i.at,
                )?;
                Ok(format!("call {out} @{key}({})", args.join(", ")))
            }
            "splat" => {
                let d = i.dst;
                let width = self.types[d].parts().1[1];
                writeln!(
                    self.code,
                    "  %lane{d} = insertelement {out} poison, {}, i32 0",
                    args[0]
                )
                .unwrap();
                Ok(format!(
                    "shufflevector {out} %lane{d}, {out} poison, <{width} x i32> zeroinitializer"
                ))
            }
            "select" => Ok(format!("select {}", args.join(", "))),
            "trace" | "print" | "println" => {
                let reg = i.args[0].reg();
                if self.adapters.slots.contains_key(&reg) {
                    b.display_adapters();
                    self.code
                        .push_str("  call void @display.adapters(ptr null)\n");
                } else {
                    let print = b.display(&self.types[reg], i.at)?;
                    writeln!(self.code, "  call void @{print}(ptr null, {})", args[0]).unwrap();
                }
                if n != "print" {
                    self.code.push_str("  call i32 @host.putchar(i32 10)\n")
                }
                if n == "trace" {
                    Ok(format!("freeze {}", args[0]))
                } else {
                    Ok("freeze {} zeroinitializer".into())
                }
            }
            _ => Err(unsupported(i.at, n)),
        }
    }
}
