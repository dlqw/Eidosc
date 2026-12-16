use super::*;

impl Native<'_> {
    pub(super) fn dyn_type(&mut self, t: &Ty) -> String {
        if let Some(name) = self.types.get(t) {
            return name.clone();
        }
        let proto = &self.w.protocols[t.parts().1[0].root()];
        let name = format!("Dict{}", self.types.len());
        self.types.insert(t.clone(), name.clone());
        let fields = join(proto.methods.iter().map(|(n, ty)| {
            let ret = self.rust_ty(&ty.signature.split(1).1);
            format!("m_{n}:Fun<(),{ret}>")
        }));
        writeln!(self.out, "#[derive(Clone)] struct {name}{{receiver:Arc<dyn std::fmt::Debug + Send + Sync>,{fields}}}
            impl std::fmt::Debug for {name} {{
                fn fmt(&self, f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {{ std::fmt::Debug::fmt(&self.receiver, f) }}
            }}").unwrap();
        name
    }
    pub(super) fn pack(&mut self, x: &Expr, ty: &Ty, env: &mut Env) -> Result<String> {
        if &x.ty == ty {
            return self.expr(x, env);
        }
        let name = self.dyn_type(ty);
        let proto = &self.w.protocols[ty.parts().1[0].root()];
        let value = self.expr(x, env)?;
        let id = self.fresh();
        let mut fields = vec![];
        for (n, method) in &proto.methods {
            let t = method
                .signature
                .substitute(&Subst::from([(Ty::name(&proto.param), x.ty.clone())]));
            let local = self.fresh();
            let mut capture = Env::default();
            capture.values.insert("#receiver".into(), local.clone());
            let mut receiver = Expr::var(x.at, "#receiver");
            receiver.ty = x.ty.clone();
            let body = self.known(
                &format!("{}{n}", proto.head.module),
                &t,
                &[receiver],
                &capture,
                x.at,
            )?;
            fields.push(format!(
                "m_{n}:{{let {local}={id}.clone();Fun::new(move |()|{{{body}}})}}"
            ))
        }
        Ok(format!(
            "{{let {id}={value};{name}{{receiver:Arc::new({id}.clone()),{}}}}}",
            join(fields)
        ))
    }
}
