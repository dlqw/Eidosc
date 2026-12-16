//! Typed adapters for the token registry. The erased closure is recovered
//! only after comparing its signature key under the registry lock.
use super::{layout::OptionLayout, *};

impl Backend<'_> {
    pub(super) fn registration(&mut self, op: &str, sig: &Ty, at: usize) -> Result<String> {
        self.ensure_rc();
        if self.symbols.insert("callback.insert".into()) {
            runtime_ir!(self, "registry.ll");
        }
        let (args, result) = sig.split(self.world.names[op].arity);
        let handle = if op == "Callback.register" {
            result.parts().1[0]
        } else {
            &args[0]
        };
        if handle.root() != "Callback" || !handle.vars().is_empty() {
            return Err(unsupported(
                at,
                format!("unresolved callback signature {handle}"),
            ));
        }
        let id = self.memory_id(handle);
        let key = format!("callback.type.{id}");
        if self.symbols.insert(key.clone()) {
            writeln!(self.output, "@{key} = private constant i8 0").unwrap();
        }
        let name = format!("{op}.{id}");
        if self.symbols.insert(name.clone()) {
            match op {
                "Callback.register" => {
                    let out = OptionLayout::new(self.world, &result, at)?;
                    writeln!(
                        self.output,
                        r#"define internal {} @{name}({{ptr,ptr}} %f) {{
  %value = call i64 @callback.insert(ptr @{key}, {{ptr,ptr}} %f)
  %ok = icmp ne i64 %value, 0
  br i1 %ok, label %success, label %failure
success:
{}
failure:
{}
}}"#,
                        out.repr,
                        out.success(),
                        out.failure()
                    )
                    .unwrap();
                }
                "Callback.unregister" => writeln!(
                    self.output,
                    r#"define internal i1 @{name}(i64 %id) {{
  %ok = call i1 @callback.remove(i64 %id, ptr @{key})
  ret i1 %ok
}}"#
                )
                .unwrap(),
                "Callback.invoke" => {
                    let out = OptionLayout::new(self.world, &result, at)?;
                    self.invoke_registered(&name, &key, &args[1], out, at)?;
                }
                _ => unreachable!(),
            }
        }
        Ok(name)
    }

    fn invoke_registered(
        &mut self,
        name: &str,
        key: &str,
        input: &Ty,
        out: OptionLayout,
        at: usize,
    ) -> Result<()> {
        let arg = layout::ty(self.world, input, at)?;
        let mut cleanup = String::new();
        self.reference(&mut cleanup, input, "%arg", false, at)?;
        writeln!(
            self.output,
            r#"define internal {} @{name}(i64 %id, {arg} %arg) {{
  %f = call {{ptr,ptr}} @callback.acquire(i64 %id, ptr @{key}, i1 false)
  %fn = extractvalue {{ptr,ptr}} %f, 0
  %ok = icmp ne ptr %fn, null
  br i1 %ok, label %invoke, label %failure
invoke:
  %env = extractvalue {{ptr,ptr}} %f, 1
  %value = call {} %fn(ptr %env, {arg} %arg)
{}
failure:
{cleanup}{}
}}"#,
            out.repr,
            out.payload,
            out.success(),
            out.failure()
        )
        .unwrap();
        Ok(())
    }
}
