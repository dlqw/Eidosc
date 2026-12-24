pub(crate) mod comparison;
mod instances;
mod methods;
mod names;
use crate::{
    ast::*,
    kind::Kind,
    solve::{Solver, Subst, generic},
    types::Ty,
};
pub(crate) use names::resolve_path;
use std::collections::{BTreeMap as Map, BTreeSet};
#[derive(Clone, PartialEq)]
pub struct Symbol {
    pub ty: Ty,
    pub bounds: Vec<Bound>,
    pub(crate) evidence: Vec<crate::check::Obligation>,
    pub(crate) rows: crate::effects::Application,
    pub arity: usize,
    pub module: String,
    pub public: bool,
    pub origin: Origin,
}
impl Symbol {
    pub fn signature(&self) -> String {
        let (ty, bounds) = self.signature_parts();
        if bounds.is_empty() {
            ty.to_string()
        } else {
            format!("{ty} where {bounds}")
        }
    }
    pub(crate) fn signature_parts(&self) -> (Ty, String) {
        let mut names = Subst::new();
        for (kind, t) in &self.bounds {
            if matches!(t, Ty::Var(_)) && kind == "Functor" {
                names.insert(t.clone(), Ty::name("f"));
            }
        }
        let mut index = 0;
        let mut fresh = || {
            let i = index;
            index += 1;
            if i < 26 {
                ((b'a' + i as u8) as char).to_string()
            } else {
                format!("t{i}")
            }
        };
        let t = self.ty.transform(&mut |x| {
            if let Ty::Fn(_, fx, _) = x
                && matches!(**fx, Ty::Var(_))
                && !names.contains_key(fx)
            {
                names.insert((**fx).clone(), Ty::name(format!("!e{}", names.len())));
            }
            if !matches!(x, Ty::Var(_)) {
                return None;
            }
            if !names.contains_key(x) {
                let mut name = Ty::name(fresh());
                while names.values().any(|v| *v == name) {
                    name = Ty::name(fresh())
                }
                names.insert(x.clone(), name);
            }
            names.get(x).cloned()
        });
        let bounds = self
            .bounds
            .iter()
            .map(|(c, x)| {
                format!(
                    "{}({})",
                    crate::numeric::constraint_name(c),
                    x.substitute(&names)
                )
            })
            .chain(self.rows.describe(&names))
            .collect::<Vec<_>>()
            .join(", ");
        (t, bounds)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Constructor(String),
    Function,
    Foreign,
    Method,
    Builtin,
}
#[derive(Default, Clone)]
pub struct World {
    pub packages: std::sync::Arc<PackageScope>,
    pub kinds: Map<String, Kind>,
    pub data: Map<String, Data>,
    pub protocols: Map<String, Protocol>,
    pub functions: Map<String, Function>,
    pub names: Map<String, Symbol>,
    pub instances: Vec<Instance>,
    /// Retain each local scheme's correlated type arguments only while
    /// discovering which protocol implementations a macro can call.
    pub(crate) stage_uses: Option<Map<Ty, Vec<std::sync::Arc<Subst>>>>,
    pub warnings: Vec<Error>,
    pub solver: Solver,
}
// Embedded modules may share private data declarations with the prelude.
// Keep their source identity when copying functions into each compilation.
pub(crate) fn library() -> Result<&'static Program> {
    static LIBRARY: std::sync::OnceLock<Result<Program>> = std::sync::OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let mut library = Program::default();
            for (path, source) in [
                ("stdlib/array.eidos", include_str!("../stdlib/array.eidos")),
                (
                    "stdlib/memory.eidos",
                    include_str!("../stdlib/memory.eidos"),
                ),
                (
                    "stdlib/containers.eidos",
                    include_str!("../stdlib/containers.eidos"),
                ),
                (
                    "stdlib/bigint.eidos",
                    include_str!("../stdlib/bigint.eidos"),
                ),
                (
                    "stdlib/float_format.eidos",
                    include_str!("../stdlib/float_format.eidos"),
                ),
                (
                    "stdlib/decimal.eidos",
                    include_str!("../stdlib/decimal.eidos"),
                ),
                (
                    "stdlib/option_result.eidos",
                    include_str!("../stdlib/option_result.eidos"),
                ),
                ("stdlib/file.eidos", include_str!("../stdlib/file.eidos")),
                ("stdlib/math.eidos", include_str!("../stdlib/math.eidos")),
                ("stdlib/hash.eidos", include_str!("../stdlib/hash.eidos")),
                ("stdlib/list.eidos", include_str!("../stdlib/list.eidos")),
                (
                    "stdlib/parser.eidos",
                    include_str!("../stdlib/parser.eidos"),
                ),
                (
                    "stdlib/calendar.eidos",
                    include_str!("../stdlib/calendar.eidos"),
                ),
                (
                    "stdlib/random.eidos",
                    include_str!("../stdlib/random.eidos"),
                ),
                (
                    "stdlib/system.eidos",
                    include_str!("../stdlib/system.eidos"),
                ),
                ("stdlib/path.eidos", include_str!("../stdlib/path.eidos")),
                (
                    "stdlib/encoding.eidos",
                    include_str!("../stdlib/encoding.eidos"),
                ),
                (
                    "stdlib/compression.eidos",
                    include_str!("../stdlib/compression.eidos"),
                ),
                (
                    "stdlib/locale.eidos",
                    include_str!("../stdlib/locale.eidos"),
                ),
                ("stdlib/async.eidos", include_str!("../stdlib/async.eidos")),
                ("stdlib/net.eidos", include_str!("../stdlib/net.eidos")),
                ("stdlib/regex.eidos", include_str!("../stdlib/regex.eidos")),
                ("stdlib/json.eidos", include_str!("../stdlib/json.eidos")),
                (
                    "stdlib/unicode.eidos",
                    include_str!("../stdlib/unicode.eidos"),
                ),
                ("stdlib/text.eidos", include_str!("../stdlib/text.eidos")),
                (
                    "stdlib/collections.eidos",
                    include_str!("../stdlib/collections.eidos"),
                ),
            ] {
                let unit = crate::parse::parse_library(source)?;
                library.modules.extend(unit.modules);
                for mut proto in unit.protocols {
                    proto.head.source = Some((path, source));
                    library.protocols.push(proto);
                }
                for mut instance in unit.instances {
                    for method in &mut instance.methods {
                        method.head.source = Some((path, source));
                    }
                    library.instances.push(instance);
                }
                for mut f in unit.functions {
                    f.head.source = Some((path, source));
                    library.functions.push(f);
                }
            }
            Ok(library)
        })
        .as_ref()
        .map_err(Clone::clone)
}

impl Data {
    pub(crate) fn field_name(&self, variant: usize, index: usize) -> String {
        self.field_names[variant][index]
            .clone()
            .unwrap_or_else(|| format!("field{index}"))
    }
    pub(crate) fn stores_schemes(&self) -> bool {
        self.variants
            .iter()
            .any(|(_, fs)| fs.iter().any(|t| matches!(t, Ty::Forall(..))))
    }

    pub fn require_representation(&self, caller: &str, at: usize) -> Result<()> {
        if caller == self.head.module
            || !self.opaque && (self.head.module.is_empty() || self.head.public)
        {
            return Ok(());
        }
        Err(Error::new(
            "E401",
            at,
            format!("private representation of {}", self.head.path()),
        ))
    }
}
impl World {
    pub fn constructor_fields(&self, t: &Ty, tag: &str, at: usize) -> Result<Vec<Ty>> {
        let s = self
            .names
            .get(tag)
            .ok_or_else(|| Error::new("E610", at, "missing constructor"))?;
        if !matches!(&s.origin,Origin::Constructor(root) if root==t.root()) {
            return Err(Error::new(
                "E610",
                at,
                format!("invalid variant {tag} for {t}"),
            ));
        }
        let (args, out) = s.ty.split(s.arity);
        let mut solver = self.solver.isolated();
        solver.unify(&out, t, at)?;
        Ok(args.iter().map(|x| solver.resolve(x)).collect())
    }
    pub fn declarations(p: &Program) -> Result<Self> {
        let mut w = Self {
            packages: p.packages.clone(),
            ..Self::default()
        };
        for proto in p.protocols.iter().chain(&library()?.protocols) {
            if w.protocols
                .insert(proto.head.path(), proto.clone())
                .is_some()
            {
                return Err(Error::new("E302", proto.head.at, "duplicate protocol"));
            }
        }
        for d in &p.data {
            if d.head.path() == "Callback" || w.data.insert(d.head.path(), d.clone()).is_some() {
                return Err(Error::new("E302", d.head.at, "duplicate type"));
            }
        }
        for (n, mut d) in w.data.clone() {
            if d.params.iter().collect::<BTreeSet<_>>().len() != d.params.len() {
                return Err(Error::new("E301", d.head.at, "duplicate type parameter"));
            }
            if d.params.iter().any(|v| !generic(v)) {
                return Err(Error::new(
                    "E301",
                    d.head.at,
                    "expected a lowercase type parameter",
                ));
            }
            let result = Ty::applied(&n, d.params.iter().map(Ty::name));
            for (tag, fields) in &mut d.variants {
                for t in fields.iter_mut() {
                    *t =
                        w.resolve_type(t, &d.head.module, d.head.public && !d.opaque, d.head.at)?;
                }
                let ty = Ty::fun(fields.iter().cloned(), result.clone());
                w.register(
                    format!("{}{tag}", d.head.module),
                    Symbol {
                        evidence: vec![],
                        rows: Default::default(),
                        ty,
                        bounds: vec![],
                        arity: fields.len(),
                        module: d.head.module.clone(),
                        public: d.head.public && !d.opaque,
                        origin: Origin::Constructor(n.clone()),
                    },
                    d.head.at,
                )?;
            }
            w.data.insert(n, d);
        }
        for (name, mut proto) in w.protocols.clone() {
            for method in proto.methods.values_mut() {
                let h = &proto.head;
                method.signature = w.resolve_type(&method.signature, &h.module, h.public, h.at)?;
                w.resolve_bounds(&mut method.requires, &h.module, h.public, h.at)?;
            }
            w.protocols.insert(name, proto);
        }
        w.infer_kinds()?;
        w.mark_recursive();
        // Validate only after every nested field has its qualified type.
        for (name, data) in &w.data {
            if data.head.has("repr") && !w.abi_safe(&Ty::name(name)) {
                return Err(Error::new(
                    "E401",
                    data.head.at,
                    "C representation requires a nonempty, non-generic record with ABI-safe fields",
                ));
            }
        }
        Ok(w)
    }
    pub fn define(self, p: Program, defaults: Vec<Instance>) -> Result<Self> {
        let mut w = self;
        for proto in w.protocols.clone().values() {
            for (name, method) in &proto.methods {
                w.register_method(proto, name, method)?;
            }
        }
        w.builtins(&p)?;
        for f in &library()?.functions {
            w.insert_function(f.head.path(), f.clone())?;
        }
        for inst in p.instances {
            w.insert_instance(inst)?;
        }
        w.check_instance_owners()?;
        for inst in &library()?.instances {
            w.insert_instance(inst.clone())?;
        }
        // Prelude instances are rooted at the top level. Compare them only
        // after resolving both binders in every user and derived instance.
        for inst in defaults {
            if !w.overlaps(&inst) {
                w.insert_instance(inst)?;
            }
        }
        w.check_instance_dependencies()?;
        w.check_method_annotations()?;
        for f in p.functions {
            w.insert_function(f.head.path(), f)?
        }
        Ok(w)
    }
    fn overlaps(&self, inst: &Instance) -> bool {
        self.instances
            .iter()
            .any(|i| i.class == inst.class && overlap(&i.target, &inst.target))
    }
    fn insert_instance(&mut self, mut inst: Instance) -> Result<()> {
        inst.class = self.protocol_name(&inst.class, &inst.module, false, inst.at)?;
        inst.target = self.resolve_type(&inst.target, &inst.module, false, inst.at)?;
        self.resolve_bounds(&mut inst.requires, &inst.module, false, inst.at)?;
        let proto = self
            .protocols
            .get(&inst.class)
            .cloned()
            .ok_or_else(|| Error::new("E301", inst.at, "unknown protocol"))?;
        self.kind(&inst.target, &proto.kind, &inst.requires, inst.at)?;
        if generic(inst.target.root())
            || self.overlaps(&inst)
            || inst.class == "Functor" && inst.target.root() == "Array"
        {
            return Err(Error::new(
                "E302",
                inst.at,
                format!("overlapping instance {}({})", inst.class, inst.target),
            ));
        }
        let methods = inst
            .methods
            .iter()
            .map(|m| &m.head.name)
            .collect::<BTreeSet<_>>();
        if inst.methods.len() != proto.methods.len() || methods.len() != inst.methods.len() {
            return Err(Error::new("E302", inst.at, "missing or extra method"));
        }
        self.insert_methods(&proto, &inst)?;
        self.instances.push(inst);
        Ok(())
    }
    fn mark_recursive(&mut self) {
        let mut dependencies = Map::<&str, BTreeSet<&str>>::new();
        for (name, d) in &self.data {
            let edges = dependencies.entry(name).or_default();
            for field in d.variants.iter().flat_map(|(_, fields)| fields) {
                field.transform(&mut |part| {
                    if let Ty::Name(n) = part
                        && let Some((key, _)) = self.data.get_key_value(n)
                    {
                        edges.insert(key);
                    }
                    None
                });
            }
        }
        let recursive = crate::components::cycles(&dependencies)
            .into_iter()
            .flatten()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for key in recursive {
            self.data.get_mut(&key).unwrap().recursive = true;
        }
    }
    pub(crate) fn insert_function(&mut self, key: String, mut f: Function) -> Result<()> {
        let at = f.head.at;
        self.resolve_bounds(&mut f.requires, &f.head.module, f.head.public, at)?;
        if let Some(t) = &mut f.sig {
            *t = self.resolve_type(t, &f.head.module, f.head.public, at)?;
        }
        self.insert_resolved_function(key, f)
    }
    fn insert_resolved_function(&mut self, key: String, f: Function) -> Result<()> {
        let at = f.head.at;
        if f.head.address_declaration() || f.head.has("host") {
            crate::hardware::validate_declaration(&f)?;
        }
        if let Some(t) = &f.sig {
            self.kind(t, &Kind::Type, &f.requires, at)?;
            if f.head.has("export") {
                let (inputs, result) = t.split(usize::MAX);
                if !f.head.public
                    || !self.abi_safe(&result)
                    || !self.abi_params(&inputs)
                    || !matches!(&f.body,Body::Arms(a) if a[0].args.len()==inputs.len())
                {
                    return Err(Error::new(
                        "E401",
                        at,
                        "export requires a public, fully saturated C-compatible signature",
                    ));
                }
            }
            if matches!(f.body, Body::Foreign) && !f.head.address_declaration() {
                self.ffi(t, at)?;
                let (params, _) = t.split(usize::MAX);
                if let Some(attr) = f.head.attrs.get("indirect")
                    && (!attr.is_empty()
                        || f.head.has("vtable")
                        || !matches!(params.first().map(Ty::root), Some("usize" | "u64")))
                {
                    return Err(Error::new(
                        "E401",
                        at,
                        "indirect requires an address as the first argument and excludes vtable",
                    ));
                }
                if let Some(slot) = f.head.attrs.get("vtable")
                    && (!matches!(slot.as_slice(), [n] if n.parse::<u16>().is_ok())
                        || !matches!(params.first().map(Ty::root), Some("usize" | "u64")))
                {
                    return Err(Error::new(
                        "E401",
                        at,
                        "vtable requires one u16 slot and an address as the first argument",
                    ));
                }
                if let Some(attr) = f.head.attrs.get("byRef")
                    && (!attr.is_empty()
                        || !params.iter().any(|t| self.data.contains_key(t.root())))
                {
                    return Err(Error::new(
                        "E401",
                        at,
                        "byRef requires at least one repr(C) record input",
                    ));
                }
            }
        }
        if self.names.contains_key(&key) || self.functions.insert(key.clone(), f).is_some() {
            return Err(Error::new("E302", at, format!("duplicate function {key}")));
        }
        Ok(())
    }
    pub(crate) fn register(&mut self, n: String, mut s: Symbol, at: usize) -> Result<()> {
        let mut map = Subst::new();
        s.ty = self.solver.named(&s.ty, &mut map);
        for (_, bound) in &mut s.bounds {
            *bound = self.solver.named(bound, &mut map)
        }
        if self.names.insert(n.clone(), s).is_some() {
            return Err(Error::new("E302", at, format!("duplicate declaration {n}")));
        }
        Ok(())
    }
    pub fn dynamic(&self, name: &str, at: usize) -> Result<&Protocol> {
        let p = self
            .protocols
            .get(name)
            .ok_or_else(|| Error::new("E301", at, "unknown dynamic protocol"))?;
        if p.kind != Kind::Type {
            return Err(Error::new(
                "E301",
                at,
                "dynamic protocol requires a receiver of kind Type",
            ));
        }
        for (method_name, method) in &p.methods {
            let mut free = false;
            let Ty::Fn(input, effect, result) = &method.signature else {
                return Err(Error::new("E301", at, "dynamic method requires a receiver"));
            };
            if **input != Ty::name(&p.param) {
                return Err(Error::new(
                    "E301",
                    at,
                    format!("dynamic method {method_name} must take its receiver first"),
                ));
            }
            for part in [effect, result] {
                part.transform(&mut |t| {
                    if matches!(t,Ty::Name(s) if generic(s)) || matches!(t, Ty::Forall(..)) {
                        free = true
                    }
                    None
                });
            }
            if free {
                return Err(Error::new(
                    "E301",
                    at,
                    format!(
                        "dynamic method {method_name} must have closed effects and no free type parameters after its receiver"
                    ),
                ));
            }
        }
        Ok(p)
    }
    fn ffi(&self, t: &Ty, at: usize) -> Result<()> {
        let (args, r) = t.split(usize::MAX);
        let mut arrow = t;
        while let Ty::Fn(_, e, b) = arrow {
            let expected = if matches!(**b, Ty::Fn(..)) {
                Ty::pure()
            } else {
                Ty::name("!FFI")
            };
            if **e != expected {
                return Err(Error::new(
                    "E401",
                    at,
                    "extern calls require a final FFI effect",
                ));
            }
            arrow = b
        }
        if !self.abi_params(&args) || !self.abi_safe(&r) {
            return Err(Error::new("E401", at, format!("{t} cannot cross C ABI")));
        }
        Ok(())
    }
    fn abi_params(&self, params: &[Ty]) -> bool {
        params == [Ty::unit()]
            || (!params.is_empty() && params.iter().all(|x| *x != Ty::unit() && self.abi_safe(x)))
    }
    fn abi_safe(&self, t: &Ty) -> bool {
        if *t == Ty::unit() {
            return true;
        }
        if t.root() == "Callback" {
            // Only the opaque token crosses the ABI. Its phantom function
            // must be closed so the entry point has one exact signature.
            let args = t.parts().1;
            let [callback] = args.as_slice() else {
                return false;
            };
            let mut open = false;
            callback.transform(&mut |part| {
                open |= matches!(part, Ty::Var(_) | Ty::Forall(..))
                    || matches!(part, Ty::Name(n) if generic(n));
                None
            });
            return !open && matches!(callback, Ty::Fn(..));
        }
        // Visit each nested declaration once. An edge to a record currently
        // being visited would require an infinitely large by-value layout.
        let mut visiting = BTreeSet::new();
        let mut checked = BTreeSet::new();
        let mut work = vec![(t, false)];
        while let Some((field, exit)) = work.pop() {
            let Ty::Name(name) = field else { return false };
            if exit {
                visiting.remove(name);
                checked.insert(name);
                continue;
            }
            if checked.contains(name) {
                continue;
            }
            if let Some(d) = self.data.get(name) {
                if !visiting.insert(name)
                    || d.head.attrs.get("repr").is_none_or(|a| a != &["C"])
                    || !d.params.is_empty()
                    || d.variants.len() != 1
                    || d.variants[0].1.is_empty()
                {
                    return false;
                }
                work.push((field, true));
                work.extend(d.variants[0].1.iter().map(|f| (f, false)));
            } else if !matches!(
                name.as_str(),
                "bool"
                    | "i8"
                    | "u8"
                    | "i16"
                    | "u16"
                    | "i32"
                    | "u32"
                    | "i64"
                    | "u64"
                    | "isize"
                    | "usize"
                    | "f32"
                    | "f64"
            ) {
                return false;
            }
        }
        true
    }
    /// Instance parameters may be bound during selection, but variables
    /// belonging to the caller must remain universally quantified.
    pub fn match_instance(&self, instance: &Instance, target: &Ty) -> Option<Vec<Bound>> {
        let mut solver = self.solver.isolated();
        let mut vars = Subst::new();
        let pattern = solver.named(&instance.target, &mut vars);
        solver.unify(&pattern, target, instance.at).ok()?;
        if solver.resolve(target) != *target {
            return None;
        }
        Some(
            instance
                .requires
                .iter()
                .map(|(name, ty)| (name.clone(), solver.resolve(&ty.substitute(&vars))))
                .collect(),
        )
    }
    pub fn method(&self, name: &str, t: &Ty) -> Option<String> {
        let sym = self.names.get(name)?;
        let mut sol = self.solver.isolated();
        let (ty, bounds) = sol.instantiate(&sym.ty, &sym.bounds, &BTreeSet::new());
        sol.unify(&ty, t, 0).ok()?;
        let (class, head) = bounds.first()?;
        let target = sol.resolve(head);
        if matches!(target.parts().0, Ty::Var(_)) {
            return None;
        }
        if class == "Functor" && target.root() == "Array" {
            return Some("#map_array".into());
        }
        self.instances
            .iter()
            .position(|i| &i.class == class && self.match_instance(i, &target).is_some())
            .map(|i| format!("#{i}:{}", name.rsplit('.').next().unwrap()))
    }
    fn builtins(&mut self, p: &Program) -> Result<()> {
        for (name, op) in crate::numeric::OPERATIONS {
            if self.names.contains_key(name)
                || p.functions
                    .iter()
                    .any(|f| f.head.module.is_empty() && f.head.name == name)
            {
                continue;
            }
            self.register(
                name.into(),
                Symbol {
                    evidence: vec![],
                    rows: Default::default(),
                    ty: op.signature(),
                    arity: op.arity(),
                    bounds: vec![(op.class().into(), Ty::name("a"))],
                    public: true,
                    module: String::new(),
                    origin: Origin::Builtin,
                },
                0,
            )?;
        }
        for &(name, op, signature) in crate::numeric::Scalar::ALL {
            let ty = crate::parse::parse_type(signature)?;
            let mut bounds = vec![("#ScalarInteger".into(), Ty::name("a"))];
            if op.cast() {
                bounds.push(("#ScalarInteger".into(), Ty::name("b")));
            }
            self.register(
                name.into(),
                Symbol {
                    evidence: vec![],
                    rows: Default::default(),
                    arity: ty.split(usize::MAX).0.len(),
                    ty,
                    bounds,
                    public: true,
                    module: String::new(),
                    origin: Origin::Builtin,
                },
                0,
            )?;
        }
        for line in include_str!("builtins.txt")
            .lines()
            .filter(|l| !l.is_empty())
        {
            let (n, s) = line.split_once(':').unwrap();
            let ty = crate::parse::builtin_type(s)?;
            let arity = ty.split(usize::MAX).0.len();
            self.register(
                n.into(),
                Symbol {
                    evidence: vec![],
                    rows: Default::default(),
                    ty,
                    bounds: vec![],
                    arity,
                    module: match n {
                        "Directory.readNames" => "Directory.".into(),
                        "File.rawReplace"
                        | "File.rawPrepareEdit"
                        | "File.rawPublish"
                        | "File.rawMetadata"
                        | "File.rawSymlinkMetadata"
                        | "File.tryWithLock" => "File.".into(),
                        _ if n.starts_with("Memory.raw") => "Memory.".into(),
                        "Process.invoke" | "Process.invokeOutput" => "Process.".into(),
                        "TimeZone.resolve" | "TimeZone.namedOffset" => "TimeZone.".into(),
                        "Locale.resolve" | "Locale.render" | "Locale.category" => "Locale.".into(),
                        "Async.create" | "Async.change" | "Async.fork" | "Async.pause"
                        | "Async.word" | "Async.park" => "Async.".into(),
                        "Net.request" => "Net.".into(),
                        "Compression.run" => "Compression.".into(),
                        "Unicode.transform" => "Unicode.".into(),
                        "Json.parseF32" | "Json.parseF64" => "Json.".into(),
                        _ => String::new(),
                    },
                    public: !n.starts_with("Memory.raw")
                        && !matches!(
                            n,
                            "Directory.readNames"
                                | "File.rawReplace"
                                | "File.rawPrepareEdit"
                                | "File.rawPublish"
                                | "File.rawMetadata"
                                | "File.rawSymlinkMetadata"
                                | "File.tryWithLock"
                                | "Process.invoke"
                                | "Process.invokeOutput"
                                | "TimeZone.resolve"
                                | "TimeZone.namedOffset"
                                | "Locale.resolve"
                                | "Locale.render"
                                | "Locale.category"
                                | "Async.create"
                                | "Async.change"
                                | "Async.fork"
                                | "Async.pause"
                                | "Async.word"
                                | "Async.park"
                                | "Net.request"
                                | "Compression.run"
                                | "Unicode.transform"
                                | "Json.parseF32"
                                | "Json.parseF64"
                        ),
                    origin: Origin::Builtin,
                },
                0,
            )?;
        }
        Ok(())
    }
}
pub fn overlap(a: &Ty, b: &Ty) -> bool {
    let mut s = Solver::default();
    let lhs = s.named(a, &mut Subst::new());
    let rhs = s.named(b, &mut Subst::new());
    s.unify(&lhs, &rhs, 0).is_ok()
}
