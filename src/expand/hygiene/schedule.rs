//! Each stage can run macros checked by an earlier stage. Syntax expansion
//! may reveal new helper calls, and typed expansion does the same inside
//! inference. Only publish a checked stage once both inputs have stabilized.
use super::*;
mod bootstrap;
use crate::expand::dependencies::Sources;

struct Schedule<'a> {
    sources: Sources<'a>,
    declarations: &'a World,
    library: &'a [Function],
    discovery: Box<Discovery>,
    prepared: BTreeMap<usize, Function>,
    deferred: BTreeSet<usize>,
    earlier: Option<Expander>,
}

impl Expander {
    pub(in crate::expand) fn compile(
        p: &Program,
        declarations: &World,
    ) -> Result<(Self, Dependencies)> {
        let mut schedule = Schedule::new(p, declarations, bootstrap::library()?)?;
        schedule.run()
    }
}

impl<'a> Schedule<'a> {
    fn new(p: &'a Program, declarations: &'a World, library: &'a [Function]) -> Result<Self> {
        let sources = Sources::new(p);
        Ok(Self {
            discovery: Box::new(Discovery::new(&sources)?),
            sources,
            declarations,
            library,
            prepared: BTreeMap::new(),
            deferred: BTreeSet::new(),
            earlier: None,
        })
    }
    fn prepare(&mut self, index: usize) -> Result<()> {
        if self.prepared.contains_key(&index) && !self.deferred.remove(&index) {
            return Ok(());
        }
        let f = self
            .prepared
            .entry(index)
            .or_insert_with(|| self.sources.get(index).clone());
        if let Some(expander) = &mut self.earlier
            && let Body::Arms(arms) | Body::Macro(arms) = &mut f.body
        {
            for arm in arms {
                for e in arm.guard.iter_mut().chain([&mut arm.body]) {
                    expander.expand(self.declarations, e, &f.head.module, false, 0)?;
                }
            }
            if std::mem::take(&mut expander.deferred) {
                self.deferred.insert(index);
            }
            self.discovery.expanded(index, f);
        }
        Ok(())
    }

    fn check(&mut self, plan: &Dependencies, level: usize) -> Result<Option<Dependencies>> {
        let mut functions = self.library.iter().map(|f| (None, f)).collect::<Vec<_>>();
        for index in plan.layers.iter().take(level + 1).flatten() {
            if self.deferred.contains(index) {
                return Err(Error::new(
                    "E502",
                    self.sources.get(*index).head.at,
                    "unresolved compile-time dependency",
                ));
            }
            functions.push((self.sources.method_key(*index), &self.prepared[index]));
        }
        // Keep speculative hygiene IDs and node charges local to this
        // attempt. The dependency graph is the only state a retry retains.
        let mut candidate = self.earlier.clone();
        if let Some(previous) = &mut candidate {
            previous.discovery = Some(std::mem::take(&mut self.discovery));
        }
        let stage = Stage::compile(self.sources.program, &functions, candidate.as_mut());
        if let Some(previous) = &mut candidate {
            self.discovery = previous.discovery.take().unwrap();
        }
        if let Ok(stage) = &stage {
            self.discovery.methods(&stage.world)?;
        }
        let updated = self.discovery.plan(&self.sources)?;
        if updated != *plan {
            return Ok(Some(updated));
        }
        let mut next = Expander::new(self.sources.program, self.declarations, stage?.finish()?)?;
        if let Some(previous) = candidate {
            next.bindings = previous.bindings;
            // Stage::compile rechecks every earlier typed body from its
            // prepared syntax. Charge that work once, in the final pass.
            // Syntax expansions in prepare() persist across all layers.
            next.generated = if level + 1 == plan.layers.len() {
                previous.generated
            } else {
                std::mem::take(&mut self.earlier.as_mut().unwrap().generated)
            };
        }
        self.earlier = Some(next);
        Ok(None)
    }

    fn run(&mut self) -> Result<(Expander, Dependencies)> {
        let mut plan = self.discovery.plan(&self.sources)?;
        let mut level = 0;
        while level < plan.layers.len() {
            for &index in &plan.layers[level] {
                self.prepare(index)?;
            }
            plan = self.discovery.plan(&self.sources)?;
            if let Some(missing) = plan
                .layers
                .iter()
                .take(level + 1)
                .position(|layer| layer.iter().any(|i| !self.prepared.contains_key(i)))
            {
                level = missing;
                continue;
            }
            if let Some(updated) = self.check(&plan, level)? {
                plan = updated;
                level = 0;
                continue;
            }
            level += 1;
        }
        let mut result = self
            .earlier
            .take()
            .expect("at least the standard library stage");
        result.compile_only = std::mem::take(&mut plan.compile_only);
        Ok((result, plan))
    }
}

#[test]
fn typed_expansion_is_charged_once_across_later_stages() {
    let cost = |extra: &str| {
        let mut p = parse::parse(include_str!("../../prelude.eidos")).unwrap();
        p.instances.clear();
        let user = parse::parse(&format!(
            r#"
            choose :: macro Typed(i32) -> Typed(i32) {{ (x) => quote {{ $x + 1 }} }}
            first :: macro Syntax(Expr) -> Syntax(Expr) {{ (_) => Syntax.integer(@choose(40)) }}
            {extra}
        "#
        ))
        .unwrap();
        p.functions.extend(user.functions);
        let decl = World::declarations(&p).unwrap();
        let (compiler, _) = Expander::compile(&p, &decl).unwrap();
        compiler.generated.charged("@choose")
    };
    let base = cost("");
    assert!(base > 0);
    assert_eq!(
        base,
        cost("second :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(@first(0)) }")
    );
}
