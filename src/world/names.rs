use super::*;

/// Resolve relative paths in the nearest enclosing namespace. Hygienic
/// references already carry an absolute definition-site path.
pub(crate) fn resolve_path(module: &str, name: &str, exists: impl Fn(&str) -> bool) -> String {
    if let Some(key) = name.strip_prefix("::") {
        return key.to_owned();
    }
    let mut prefix = module.trim_end_matches('.');
    while !prefix.is_empty() {
        let key = format!("{prefix}.{name}");
        if exists(&key) {
            return key;
        }
        prefix = prefix.rsplit_once('.').map_or("", |(parent, _)| parent);
    }
    name.to_owned()
}

impl Header {
    fn accessible(&self, module: &str, exported: bool) -> bool {
        self.public || !exported && (self.module.is_empty() || self.module == module)
    }
}
impl World {
    pub fn lookup(&self, module: &str, name: &str) -> String {
        resolve_path(module, name, |key| {
            self.names.contains_key(key) || self.functions.contains_key(key)
        })
    }
    pub fn protocol_name(
        &self,
        name: &str,
        module: &str,
        exported: bool,
        at: usize,
    ) -> Result<String> {
        let key = resolve_path(module, name, |key| self.protocols.contains_key(key));
        self.packages.require(module, &key, at)?;
        if !self.protocols.contains_key(&key)
            && matches!(
                key.as_str(),
                "Integer" | "ScalarInteger" | "Floating" | "Ordered" | "Equatable" | "StructuralEq"
            )
        {
            return Ok(format!("#{key}"));
        }
        if let Some(proto) = self.protocols.get(&key)
            && !proto.head.accessible(module, exported)
            && !matches!(key.as_str(), "Bind" | "Functor")
        {
            return Err(Error::new("E401", at, format!("private protocol {key}")));
        }
        Ok(key)
    }
    pub fn resolve_type(&self, t: &Ty, module: &str, exported: bool, at: usize) -> Result<Ty> {
        let mut error = None;
        let qualified = t.transform(&mut |part| match part {
            Ty::App(f, protocol) if **f == Ty::name("dyn") => {
                match self.protocol_name(protocol.root(), module, exported, at) {
                    Ok(key) => Some(Ty::name("dyn").app(Ty::name(key))),
                    Err(e) => {
                        error = Some(e);
                        Some(part.clone())
                    }
                }
            }
            Ty::Name(n) if n.starts_with(|c: char| c.is_ascii_uppercase()) => {
                let key = resolve_path(module, n, |key| self.data.contains_key(key));
                if let Err(e) = self.packages.require(module, &key, at) {
                    error = Some(e);
                }
                if let Some(d) = self.data.get(&key)
                    && !d.head.accessible(module, exported)
                    && !matches!(key.as_str(), "Option" | "Result" | "List")
                {
                    error = Some(Error::new("E401", at, format!("private type {key}")));
                }
                Some(Ty::name(key))
            }
            _ => None,
        });
        if let Some(error) = error {
            Err(error)
        } else {
            Ok(qualified)
        }
    }
    pub(super) fn resolve_bounds(
        &self,
        bounds: &mut [Bound],
        module: &str,
        public: bool,
        at: usize,
    ) -> Result<()> {
        for (class, t) in bounds {
            *class = self.protocol_name(class, module, public, at)?;
            *t = self.resolve_type(t, module, public, at)?;
        }
        Ok(())
    }
}
