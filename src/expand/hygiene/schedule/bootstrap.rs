//! Start from the language primitives and prelude alone. No program macros,
//! imports or resources are visible during standard library expansion.
use super::*;
use std::sync::OnceLock;

fn sources() -> Result<Program> {
    let mut p = parse::parse(include_str!("../../../prelude.eidos"))?;
    // Stage::compile supplies the prelude instances as defaults.
    p.instances.clear();
    for (path, src) in [
        (
            "stdlib/derive.eidos",
            include_str!("../../../../stdlib/derive.eidos"),
        ),
        (
            "stdlib/syntax.eidos",
            include_str!("../../../../stdlib/syntax.eidos"),
        ),
    ] {
        for mut function in parse::parse(src)?.functions {
            function.head.source = Some((path, src));
            p.functions.push(function);
        }
    }
    Ok(p)
}

struct Library {
    functions: Vec<Function>,
    #[cfg(test)]
    expander: Expander,
}

fn build(p: &Program, declarations: &World) -> Result<Library> {
    let mut schedule = Schedule::new(p, declarations, &[])?;
    let (_expander, plan) = schedule.run()?;
    let functions = plan
        .layers
        .into_iter()
        .flatten()
        .map(|i| schedule.prepared.remove(&i).unwrap())
        .collect();
    Ok(Library {
        functions,
        #[cfg(test)]
        expander: _expander,
    })
}

pub(super) fn library() -> Result<&'static [Function]> {
    static LIBRARY: OnceLock<Result<Library>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let p = sources()?;
            build(&p, &World::declarations(&p)?)
        })
        .as_ref()
        .map(|library| library.functions.as_slice())
        .map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_library_rebuilds_its_own_sources() {
        let p = sources().unwrap();
        let declarations = World::declarations(&p).unwrap();
        let first = build(&p, &declarations).unwrap();
        let mut compiler = first.expander;
        // This time all macros are already available. Reexpand the original
        // sources in one pass and compare every body and every signature.
        let mut raw = p
            .functions
            .into_iter()
            .map(|f| (f.head.path(), f))
            .collect::<BTreeMap<_, _>>();
        let mut rebuilt = Vec::new();
        let mut changed = false;
        for original in &first.functions {
            let mut f = raw.remove(&original.head.path()).unwrap();
            changed |= f != *original;
            if let Body::Arms(arms) | Body::Macro(arms) = &mut f.body {
                for arm in arms {
                    for e in arm.guard.iter_mut().chain([&mut arm.body]) {
                        compiler
                            .expand(&declarations, e, &f.head.module, false, 0)
                            .unwrap();
                    }
                }
            }
            assert_eq!(&f, original);
            rebuilt.push(f);
        }
        assert!(raw.is_empty() && changed);
        let functions = rebuilt.iter().map(|f| (None, f)).collect::<Vec<_>>();
        let second = Stage::compile(&sources().unwrap(), &functions, Some(&mut compiler))
            .unwrap()
            .finish()
            .unwrap();
        assert!(compiler.stage.world.names == second.world.names);
        assert_eq!(compiler.stage.module.to_string(), second.module.to_string());
    }
}
