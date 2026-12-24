//! Macro code is type checked in a separate world. Only a quote's splices
//! are evaluated in that world. Its syntax is checked later in the caller.
use super::*;
mod namespace;
use crate::{
    kind::Kind,
    world::{Origin, Symbol, World},
};
use namespace::meta;
use std::collections::BTreeMap;

pub(super) struct Quote {
    pub head: Header,
    pub params: Vec<String>,
    pub body: Expr,
}

#[derive(Default)]
pub(super) struct Stage {
    pub world: World,
    pub module: crate::ir::Module,
    resource_sites: std::collections::BTreeSet<usize>,
    pub quotes: BTreeMap<String, Quote>,
    pub entries: BTreeMap<String, Header>,
    pub derives: BTreeMap<String, Header>,
    pub typed: BTreeMap<String, Ty>,
}
pub(super) fn syntax(kind: &str) -> Ty {
    meta("Syntax").app(meta(kind))
}

#[test]
fn reference_covers_standard_and_macro_signatures() {
    let checked = crate::CheckedProgram::analyze(
        "main :: () => Callback.withRegistered(x => x, k => Callback.invoke(k,7));",
    )
    .unwrap();
    let mut stage = Stage::default();
    stage.syntax_api().unwrap();
    let mut signatures = Vec::new();
    for (name, symbol) in checked.0.names.iter().chain(&stage.world.names) {
        if !name.contains('#') && (symbol.public || matches!(symbol.origin, Origin::Method)) {
            signatures.push(format!(
                "{name} :: {}",
                symbol.signature().replace("#reflection.", "")
            ));
        }
    }
    signatures.push("Syntax.resource :: Text -> Text".into());
    // Compare the same declarations under the historical frontend's
    // single IO label. It also assigns different indices to row variables.
    fn legacy_signature(line: &str) -> String {
        let mut variables = Vec::new();
        let mut result = String::new();
        let mut rest = line;
        while let Some((prefix, row)) = rest.split_once("->{") {
            let (labels, suffix) = row.split_once('}').unwrap();
            result.push_str(prefix);
            result.push_str("->{");
            let mut parts = Vec::new();
            for label in labels.split(", ") {
                let name = label.trim_start_matches("..");
                if name.starts_with("IO.") {
                    parts.push("IO".to_owned());
                } else if name.starts_with(char::is_lowercase) {
                    if !variables.contains(&name) {
                        variables.push(name);
                    }
                    let index = variables.iter().position(|&v| v == name).unwrap();
                    parts.push(label.replace(name, &format!("e{index}")));
                } else {
                    parts.push(label.to_owned());
                }
            }
            parts.dedup();
            result.push_str(&parts.join(", "));
            result.push('}');
            rest = suffix;
        }
        result.push_str(rest);
        result
    }
    let mut signatures: Vec<_> = signatures.iter().map(|s| legacy_signature(s)).collect();
    signatures.sort();
    let mut published: Vec<_> = include_str!("../../docs/api.md")
        .lines()
        .filter(|line| line.contains(" :: "))
        .map(legacy_signature)
        .collect();
    published.sort();
    assert_eq!(published, signatures, "{}", signatures.join("\n"));
}

impl Stage {
    pub fn required(p: &Program) -> bool {
        if p.data.iter().any(|d| d.head.has("derive"))
            || p.functions.iter().any(|f| matches!(f.body, Body::Macro(_)))
        {
            return true;
        }
        p
            .functions
            .iter()
            .chain(p.instances.iter().flat_map(|i| &i.methods))
            .any(|f| {
                let (Body::Arms(arms) | Body::Macro(arms)) = &f.body else {
                    return false;
                };
                let mut pending = arms
                    .iter()
                    .flat_map(|a| a.guard.iter().chain([&a.body]))
                    .collect::<Vec<_>>();
                while let Some(e) = pending.pop() {
                    if matches!(&e.node, Node::Macro(n,_) if !matches!(n.as_str(), "typeName"|"pack"|"eval")) {
                        return true;
                    }
                    pending.extend(e.children());
                }
                false
            })
    }
    pub(super) fn compile(
        p: &Program,
        functions: &[(Option<&str>, &Function)],
        earlier: Option<&mut Expander>,
    ) -> Result<Self> {
        let mut stage = Self::default();
        let (world, mut methods) = Self::environment(p)?;
        stage.world = world;
        stage.syntax_api()?;
        stage.resource_sites.extend(p.resources.keys());
        for &base in p.resources.keys().chain([&usize::MAX]) {
            stage.operation(
                &format!("Syntax.#resource{base}"),
                vec![Ty::name("Text")],
                Ty::name("Text"),
                0,
            )?;
        }
        for &(method, f) in functions {
            if let Some(key) = method {
                let mut definition = methods.remove(key).expect("one body per method");
                definition.body = f.body.clone();
                if let Body::Arms(arms) = &mut definition.body {
                    stage.lower_arms(&definition.head, arms)?;
                }
                stage.world.functions.insert(key.into(), definition);
            } else {
                stage.install(f.clone())?;
            }
        }
        stage.world.stage_uses = Some(BTreeMap::new());
        stage.world = stage
            .world
            .infer_with(earlier, None)
            .map_err(Self::invalid)?;
        Ok(stage)
    }
    fn environment(p: &Program) -> Result<(World, BTreeMap<String, Function>)> {
        let mut prelude = parse::parse(include_str!("../prelude.eidos"))?;
        prelude.data.extend(namespace::declarations()?);
        {
            // Protocol signatures may refer to user types even at layer zero.
            let supplied = prelude
                .data
                .iter()
                .map(|d| d.head.path())
                .collect::<std::collections::BTreeSet<_>>();
            prelude.data.extend(
                p.data
                    .iter()
                    .filter(|d| !supplied.contains(&d.head.path()))
                    .cloned(),
            );
        }
        prelude.packages = p.packages.clone();
        let defaults = std::mem::replace(&mut prelude.instances, p.instances.clone());
        prelude.protocols = p.protocols.clone();
        let mut world = World::declarations(&prelude)?.define(prelude, defaults)?;
        // Instance headers supply evidence during inference. Only selected
        // implementations have their bodies expanded and checked in this stage.
        let mut methods = BTreeMap::new();
        for (i, instance) in p.instances.iter().enumerate() {
            for method in &instance.methods {
                let key = format!("#{i}:{}", method.head.name);
                let f = world.functions.remove(&key).expect("registered method");
                methods.insert(key, f);
            }
        }
        Ok((world, methods))
    }
    fn syntax_api(&mut self) -> Result<()> {
        self.world
            .kinds
            .insert(meta("Expr").root().into(), Kind::Type);
        self.world
            .kinds
            .insert(meta("Pattern").root().into(), Kind::Type);
        self.world
            .kinds
            .insert(meta("Tokens").root().into(), Kind::Type);
        self.world
            .kinds
            .insert(meta("Syntax").root().into(), Kind::Type.arrow(Kind::Type));
        self.operation(
            "Syntax.isLiteral",
            vec![syntax("Expr")],
            Ty::name("bool"),
            0,
        )?;
        self.operation(
            "Syntax.isIdentifier",
            vec![syntax("Expr")],
            Ty::name("bool"),
            0,
        )?;
        self.operation(
            "Syntax.apply",
            vec![syntax("Expr"), syntax("Expr")],
            syntax("Expr"),
            0,
        )?;
        let tokens = syntax("Tokens");
        let expr = syntax("Expr");
        let pair = Ty::Tuple(vec![tokens.clone(), tokens.clone()]);
        self.operation(
            "Syntax.split",
            vec![tokens.clone(), Ty::name("Text")],
            Ty::name("Option").app(pair),
            0,
        )?;
        self.operation("Syntax.isEmpty", vec![tokens.clone()], Ty::name("bool"), 0)?;
        self.operation(
            "Syntax.parsePattern",
            vec![tokens.clone()],
            syntax("Pattern"),
            0,
        )?;
        self.operation(
            "Syntax.bindPattern",
            vec![syntax("Pattern"), expr.clone()],
            expr.clone(),
            0,
        )?;
        self.operation("Syntax.parse", vec![tokens.clone()], expr.clone(), 0)?;
        self.operation(
            "Syntax.error",
            vec![tokens, Ty::name("Text")],
            expr.clone(),
            0,
        )?;
        self.operation("Syntax.lambda", vec![expr.clone(), expr.clone()], expr, 0)?;
        self.operation(
            "Syntax.reflect",
            vec![syntax("Expr")],
            meta("Declaration").app(syntax("Expr")),
            0,
        )?;
        self.builders()?;
        self.operation("Syntax.text", vec![Ty::name("Text")], syntax("Expr"), 0)?;
        self.operation("Syntax.integer", vec![Ty::name("i32")], syntax("Expr"), 0)?;
        self.operation("Syntax.fail", vec![Ty::name("Text")], syntax("Expr"), 0)?;
        self.operation("Syntax.typeOf", vec![syntax("Expr")], meta("FieldType"), 0)?;
        self.operation(
            "Syntax.failDeclaration",
            vec![Ty::name("Text")],
            meta("Implementation").app(syntax("Expr")),
            0,
        )?;
        Ok(())
    }

    // Quoted names use the file containing the quote. Splices retain
    // the original expression's file, even across several expansions.
    pub(super) fn bind_resource(&self, e: &mut Expr) -> bool {
        if !matches!(&e.node, Node::Var(n) if n.trim_start_matches("::")=="Syntax.resource") {
            return false;
        }
        let offset = match &e.expansion {
            Some(origin) if origin.source.is_some() => None,
            Some(origin) => Some(origin.definition),
            None => Some(e.at),
        };
        let base = offset
            .and_then(|at| self.resource_sites.range(..=at).next_back().copied())
            .unwrap_or(usize::MAX);
        e.node = Node::Var(format!("::Syntax.#resource{base}"));
        true
    }
    fn invalid(e: Error) -> Error {
        if matches!(e.code, "E401" | "E503") {
            e
        } else {
            Error::new("E502", e.at, format!("invalid macro body: {e}")).traced(&e.expansion)
        }
    }
    pub(super) fn finish(mut self) -> Result<Self> {
        self.world.stage_uses = None;
        self.world = self.world.finish_check().map_err(Self::invalid)?;
        self.module = crate::ir::Module::lower(&self.world)?;
        Ok(self)
    }
    fn builders(&mut self) -> Result<()> {
        let s = syntax("Expr");
        let list = Ty::name("List").app(s.clone());
        let site = Ty::Tuple(vec![s.clone(), Ty::name("i32")]);
        let arms = Ty::name("List").app(Ty::Tuple(vec![list.clone(), s.clone()]));
        self.operation("Syntax.fresh", vec![Ty::unit()], s.clone(), 0)?;
        self.operation("Syntax.tuple", vec![list.clone()], s.clone(), 0)?;
        self.operation("Syntax.call", vec![s.clone(), list], s.clone(), 0)?;
        self.operation("Syntax.cases", vec![arms], s.clone(), 0)?;
        self.operation(
            "Syntax.variants",
            vec![site.clone(), meta("FieldType")],
            Ty::name("List").app(meta("Variant").app(s.clone())),
            0,
        )?;
        self.operation(
            "Syntax.jsonNames",
            vec![site.clone()],
            Ty::name("List").app(Ty::name("Text")),
            0,
        )?;
        self.operation("Syntax.jsonSkip", vec![site.clone()], Ty::name("bool"), 0)?;
        self.operation(
            "Syntax.jsonDefault",
            vec![site.clone()],
            Ty::name("Option").app(s.clone()),
            0,
        )?;
        self.operation("Syntax.fieldName", vec![site.clone()], Ty::name("Text"), 0)?;
        self.operation(
            "Syntax.atField",
            vec![site.clone(), s.clone()],
            s.clone(),
            0,
        )?;
        self.operation("Syntax.failField", vec![site, Ty::name("Text")], s, 0)
    }
    fn install(&mut self, mut f: Function) -> Result<()> {
        if let Body::Arms(arms) = &mut f.body {
            if let Some(ty) = &mut f.sig {
                *ty = self.qualify(ty, &f.head, false);
            }
            self.lower_arms(&f.head, arms)?;
            self.world.insert_function(f.head.path(), f)
        } else {
            self.lower(f)
        }
    }
    fn operation(&mut self, name: &str, args: Vec<Ty>, result: Ty, at: usize) -> Result<()> {
        self.world.register(
            name.into(),
            Symbol {
                evidence: vec![],
                rows: Default::default(),
                arity: args.len(),
                ty: Ty::fun(args.into_iter(), result),
                public: true,
                module: String::new(),
                bounds: vec![],
                origin: Origin::Builtin,
            },
            at,
        )
    }
    fn lower(&mut self, mut f: Function) -> Result<()> {
        let Body::Macro(mut arms) = f.body else {
            unreachable!()
        };
        let at = f.head.at;
        let expected = Ty::fun(arms[0].args.iter().map(|_| syntax("Expr")), syntax("Expr"));
        let group = Ty::fun([syntax("Tokens")].into_iter(), syntax("Expr"));
        let projections = meta("Declaration")
            .app(syntax("Expr"))
            .arrow(Ty::pure(), meta("Projections").app(syntax("Expr")));
        let replacements = meta("Declaration")
            .app(syntax("Expr"))
            .arrow(Ty::pure(), meta("Replacements").app(syntax("Expr")));
        let declaration = meta("Declaration")
            .app(syntax("Expr"))
            .arrow(Ty::pure(), meta("Implementation").app(syntax("Expr")));
        if let Some(signature) = f
            .sig
            .as_ref()
            .and_then(|ty| typed_signature(ty, arms[0].args.len()))
        {
            self.typed.insert(f.head.path(), signature);
            f.sig = Some(expected.clone());
        } else if let Some(ty) = &mut f.sig {
            *ty = self.qualify(ty, &f.head, true);
        }
        let derive = arms[0].args.len() == 1
            && [&declaration, &projections, &replacements]
                .into_iter()
                .any(|ty| f.sig.as_ref() == Some(ty));
        if !(f.sig.as_ref() == Some(&expected)
            || arms[0].args.len() == 1 && f.sig.as_ref() == Some(&group)
            || derive)
            || !f.requires.is_empty()
        {
            return Err(Error::new(
                "E502",
                at,
                format!("expected pure macro signature {expected}"),
            ));
        }
        let key = f.head.path();
        let entries = if derive {
            &mut self.derives
        } else {
            &mut self.entries
        };
        if entries.insert(key.clone(), f.head.clone()).is_some() {
            return Err(Error::new("E502", at, "duplicate macro"));
        }
        self.lower_arms(&f.head, &mut arms)?;
        f.body = Body::Arms(arms);
        self.world.insert_function(key, f)
    }
    fn lower_arms(&mut self, head: &Header, arms: &mut [Arm]) -> Result<()> {
        for arm in arms {
            self.patterns(&mut arm.args, head);
            for e in arm.guard.iter_mut().chain([&mut arm.body]) {
                self.lower_quotes(head, e)?;
            }
        }
        Ok(())
    }
    fn lower_quotes(&mut self, head: &Header, e: &mut Expr) -> Result<()> {
        if self.bind_resource(e) {
            return Ok(());
        }
        self.qualify_node(&mut e.node, head);
        let Node::Quote(body) = &e.node else {
            if matches!(e.node, Node::Unsafe(_))
                || matches!(&e.node, Node::Macro(n,_) if !n.starts_with("::") && !matches!(n.as_str(),"eval"|"pack"|"typeName"))
            {
                return Err(Error::new("E502", e.at, "expected pure compile-time code"));
            }
            return e.visit_mut(&mut |x| self.lower_quotes(head, x));
        };
        let mut splices = BTreeMap::new();
        let mut pending = vec![body.as_ref()];
        while let Some(node) = pending.pop() {
            if let Node::Splice(name) = &node.node {
                splices.insert(name.clone(), node.at);
            }
            if let Node::Tokens(tokens) = &node.node {
                splices.extend(tokens.splice_names().map(|(n, at)| (n.clone(), at)));
            }
            pending.extend(node.children());
        }
        let mut args = splices
            .iter()
            .map(|(n, &at)| Expr::var(at, n))
            .collect::<Vec<_>>();
        let mut types = vec![syntax("Expr"); args.len()];
        if args.is_empty() {
            args.push(Expr::new(e.at, Node::Tuple(vec![])));
            types.push(Ty::unit());
        }
        let key = format!("#quote{}", self.quotes.len());
        self.operation(&key, types, syntax("Expr"), e.at)?;
        self.quotes.insert(
            key.clone(),
            Quote {
                head: head.clone(),
                params: splices.into_keys().collect(),
                body: body.as_ref().clone(),
            },
        );
        *e = Expr::var(e.at, key).call(args);
        Ok(())
    }
}

// Typed wrappers describe the runtime call. Compile-time code receives
// references to the already bound values as ordinary syntax objects.
fn typed_signature(t: &Ty, arity: usize) -> Option<Ty> {
    let unwrap = |t: &Ty| match t {
        Ty::App(f, x) if **f == Ty::name("Typed") => Some(x.as_ref().clone()),
        _ => None,
    };
    let mut inputs = Vec::new();
    let mut rest = t;
    for _ in 0..arity {
        let Ty::Fn(x, e, r) = rest else { return None };
        if **e != Ty::pure() {
            return None;
        }
        inputs.push(unwrap(x)?);
        rest = r;
    }
    Some(Ty::fun(inputs.into_iter(), unwrap(rest)?))
}
