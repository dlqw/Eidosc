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
    fn service(&mut self, hosted: &'static str, bare: &'static str) -> Result<&'static str> {
        let name = if self.freestanding { bare } else { hosted };
        if !self.symbols.insert(name.into()) {
            return Err(unsupported(
                0,
                format!("host service conflicts with C symbol {name}"),
            ));
        }
        Ok(name)
    }
    pub(super) fn host_services(&mut self, writer: bool) -> Result<()> {
        let heap = self.symbols.contains("rc.allocate");
        if heap || self.symbols.contains("host.abort") {
            let abort = self.service("llvm.trap", "eidos_host_abort")?;
            writeln!(
                self.output,
                r#"declare void @{abort}() noreturn
define internal void @host.abort() alwaysinline noreturn {{
  call void @{abort}()
  unreachable
}}"#
            )
            .unwrap();
        }
        if heap {
            let alloc = self.service("malloc", "eidos_host_alloc")?;
            let free = self.service("free", "eidos_host_free")?;
            writeln!(
                self.output,
                r#"declare noalias ptr @{alloc}(i64)
declare void @{free}(ptr)
define internal ptr @host.allocate(i64 %size) alwaysinline {{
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
            let resize = self.service("realloc", "eidos_host_realloc")?;
            writeln!(
                self.output,
                r#"declare ptr @{resize}(ptr, i64)
define internal ptr @host.resize(ptr %old, i64 %size) alwaysinline {{
  %new = call ptr @{resize}(ptr %old, i64 %size)
  ret ptr %new
}}"#
            )
            .unwrap();
        }
        if writer {
            let put = self.service("putchar", "eidos_host_putchar")?;
            writeln!(
                self.output,
                r#"declare i32 @{put}(i32)
define internal i32 @host.putchar(i32 %byte) alwaysinline {{
  %status = call i32 @{put}(i32 %byte)
  ret i32 %status
}}"#
            )
            .unwrap();
        }
        Ok(())
    }
}
