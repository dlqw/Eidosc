//! Emit only the services used by this module. Internal wrappers keep the
//! runtime IR independent of platform symbol names and are always inlined.
use super::*;

pub(super) fn bare_target(target: &str) -> bool {
    let mut parts = target.split('-').skip(1);
    matches!(
        (parts.next(), parts.next()),
        (_, Some("none")) | (Some("none"), None | Some("elf" | "eabi" | "eabihf"))
    )
}

impl Backend<'_> {
    pub(super) fn address(&mut self, head: &crate::ast::Header, internal: &str) -> Result<()> {
        if !self.freestanding {
            return Err(unsupported(
                head.at,
                "native storage requires freestanding LLVM",
            ));
        }
        let global =
            if let Some(literal) = head.attrs.get("utf8z").or_else(|| head.attrs.get("utf16z")) {
                let text = crate::parse::decode_text(&literal[0]);
                let (width, units): (usize, Vec<u16>) = if head.has("utf16z") {
                    (16, text.encode_utf16().collect())
                } else {
                    (8, text.bytes().map(u16::from).collect())
                };
                let name = format!("string.{internal}");
                write!(
                    self.output,
                    "@{name} = private unnamed_addr constant [{} x i{width}] [",
                    units.len() + 1
                )
                .unwrap();
                for unit in units {
                    write!(self.output, "i{width} {unit}, ").unwrap();
                }
                writeln!(self.output, "i{width} 0], align {}", width / 8).unwrap();
                name
            } else if let Some(params) = head.attrs.get("storage") {
                // Specializations and wrappers for one declaration share its bytes.
                let next = self.storage.len();
                self.storage
                    .entry(head.path())
                    .or_insert_with(|| {
                        let name = format!("storage.{next}");
                        writeln!(
                            self.output,
                            "@{name} = internal global [{} x i8] zeroinitializer, align {}",
                            params[0], params[1]
                        )
                        .unwrap();
                        name
                    })
                    .clone()
            } else {
                let name = &head.attrs["linkAddress"][0];
                if !self.storage.contains_key(&format!("#{name}")) {
                    if !self.symbols.insert(name.clone()) {
                        return Err(unsupported(head.at, format!("duplicate symbol {name}")));
                    }
                    writeln!(self.output, "@{name} = external global i8").unwrap();
                    self.storage.insert(format!("#{name}"), name.clone());
                }
                name.clone()
            };
        writeln!(
            self.output,
            r#"define internal i64 @{internal}({{}} %unit) alwaysinline {{
  ret i64 ptrtoint (ptr @{global} to i64)
}}"#
        )
        .unwrap();
        Ok(())
    }

    // Only the host boundary converts native pointers to Eidos address words.
    pub(super) fn provide(&mut self, service: &str, callee: &str, at: usize) -> Result<()> {
        if self.standalone {
            return Err(unsupported(
                at,
                "standalone executables already provide host services",
            ));
        }
        if !self.freestanding {
            return Err(unsupported(at, "host services require freestanding LLVM"));
        }
        let name = format!("eidos_host_{service}");
        if !self.symbols.insert(name.clone()) {
            return Err(unsupported(at, format!("duplicate host service {name}")));
        }
        self.provided.insert(name.clone());
        let (result, params, args) = match service {
            "alloc" => ("ptr", "i64 %size", "i64 %size"),
            "realloc" => ("ptr", "ptr %old, i64 %size", "i64 %address, i64 %size"),
            "free" => ("void", "ptr %old", "i64 %address"),
            "abort" => {
                self.intrinsic("llvm.trap", "void", "");
                ("void", "", "{} zeroinitializer")
            }
            "putchar" => ("i32", "i32 %byte", "i32 %byte"),
            _ => return Err(unsupported(at, "invalid host service")),
        };
        let attr = if service == "abort" { " noreturn" } else { "" };
        let out = &mut self.output;
        writeln!(out, "define {result} @{name}({params}){attr} {{").unwrap();
        if matches!(service, "free" | "realloc") {
            out.push_str("  %address = ptrtoint ptr %old to i64\n");
        }
        match result {
            "ptr" => {
                writeln!(out, "  %result = call i64 @{callee}({args})").unwrap();
                out.push_str("  %ptr = inttoptr i64 %result to ptr\n  ret ptr %ptr\n");
            }
            "void" => {
                writeln!(out, "  call {{}} @{callee}({args})").unwrap();
                if service == "abort" {
                    out.push_str("  call void @llvm.trap()\n  unreachable\n");
                } else {
                    out.push_str("  ret void\n");
                }
            }
            _ => writeln!(
                out,
                "  %status = call i32 @{callee}({args})\n  ret i32 %status"
            )
            .unwrap(),
        }
        out.push_str("}\n");
        Ok(())
    }

    fn service(
        &mut self,
        hosted: &'static str,
        bare: &'static str,
        result: &str,
        params: &str,
    ) -> Result<&'static str> {
        let name = if self.freestanding { bare } else { hosted };
        if self.provided.contains(name) {
            return Ok(name);
        }
        if !self.symbols.insert(name.into()) {
            return Err(unsupported(
                0,
                format!("host service conflicts with C symbol {name}"),
            ));
        }
        let attr = if bare == "eidos_host_abort" {
            " noreturn"
        } else {
            ""
        };
        writeln!(self.output, "declare {result} @{name}({params}){attr}").unwrap();
        Ok(name)
    }
    pub(super) fn host_services(&mut self, writer: bool) -> Result<()> {
        let heap = self.symbols.contains("rc.allocate");
        if heap || self.symbols.contains("host.abort") {
            let abort = self.service("llvm.trap", "eidos_host_abort", "void", "")?;
            writeln!(
                self.output,
                r#"define internal void @host.abort() alwaysinline noreturn {{
  call void @{abort}()
  unreachable
}}"#
            )
            .unwrap();
        }
        if heap {
            let alloc = self.service("malloc", "eidos_host_alloc", "noalias ptr", "i64")?;
            let free = self.service("free", "eidos_host_free", "void", "ptr")?;
            writeln!(
                self.output,
                r#"define internal ptr @host.allocate(i64 %size) alwaysinline {{
  %p = call ptr @{alloc}(i64 %size)
  ret ptr %p
}}
define internal void @host.free(ptr %p) alwaysinline {{
  call void @{free}(ptr %p)
  ret void
}}"#
            )
            .unwrap();
        }
        if self.symbols.contains("host.resize") {
            let resize = self.service("realloc", "eidos_host_realloc", "ptr", "ptr, i64")?;
            writeln!(
                self.output,
                r#"define internal ptr @host.resize(ptr %old, i64 %size) alwaysinline {{
  %new = call ptr @{resize}(ptr %old, i64 %size)
  ret ptr %new
}}"#
            )
            .unwrap();
        }
        if writer {
            let put = self.service("putchar", "eidos_host_putchar", "i32", "i32")?;
            writeln!(
                self.output,
                r#"define internal i32 @host.putchar(i32 %byte) alwaysinline {{
  %status = call i32 @{put}(i32 %byte)
  ret i32 %status
}}"#
            )
            .unwrap();
        }
        Ok(())
    }
}
