use crate::{ast::*, parse, types::Ty, world::World};
use std::collections::BTreeMap;
mod budget;
use budget::Budget;
mod cache;
mod declaration;
mod dependencies;
pub(crate) use cache::Cache;
use dependencies::Dependencies;
mod hygiene;
mod reflect;
mod stage;
pub(crate) use hygiene::Expander;

pub fn expand(
    p: Program,
    cache: Option<&mut Cache>,
    inference: Option<&mut crate::check::Cache>,
) -> Result<World> {
    let (world, mut expander) = prepare(p, cache)?;
    world.check_with(Some(&mut expander), inference)
}

// Editor queries can still inspect hygienic bindings when an unfinished
// identifier prevents inference. Never publish this intermediate world.
pub(crate) fn prepare(mut p: Program, cache: Option<&mut Cache>) -> Result<(World, Expander)> {
    let mut standard = parse::parse(include_str!("prelude.eidos"))?;
    // Reject attempts to reopen an embedded module before user macros
    // can inspect its private representation.
    p.check_library_modules(&standard)?;
    p.check_library_modules(crate::world::library()?)?;
    let source = Some(("src/prelude.eidos", include_str!("prelude.eidos")));
    for mut d in standard.data {
        d.head.source = source;
        if !d.head.module.is_empty() || !p.data.iter().any(|x| x.head.path() == d.head.name) {
            p.data.push(d)
        }
    }
    for mut proto in standard.protocols {
        proto.head.source = source;
        if !p.protocols.iter().any(|x| x.head.path() == proto.head.name) {
            p.protocols.push(proto)
        }
    }
    let declarations = World::declarations(&p)?;
    let mut expander = cache::prepare(&mut p, &declarations, cache)?;
    for inst in &mut standard.instances {
        for method in &mut inst.methods {
            method.head.source = source;
        }
    }
    expander.retain_runtime(&mut p);
    for f in p.functions.iter_mut().chain(
        p.instances
            .iter_mut()
            .chain(&mut standard.instances)
            .flat_map(|i| &mut i.methods),
    ) {
        if let Body::Arms(arms) = &mut f.body {
            for a in arms {
                for e in a.guard.iter_mut().chain([&mut a.body]) {
                    expander.expand(&declarations, e, &f.head.module, false, 0)?
                }
            }
        }
    }
    if expander.callbacks {
        let source = include_str!("../stdlib/callback.eidos");
        for mut f in parse::parse(source)?.functions {
            f.head.module = "Callback.".into();
            f.head.source = Some(("stdlib/callback.eidos", source));
            p.functions.push(f);
        }
    }
    if expander.graph {
        let graph = parse::parse(include_str!("../stdlib/graph.eidos"))?;
        for mut f in graph.functions {
            f.head.module = "#graph.".into();
            f.head.source = Some(("stdlib/graph.eidos", include_str!("../stdlib/graph.eidos")));
            p.functions.push(f);
        }
    }
    Ok((declarations.define(p, standard.instances)?, expander))
}
