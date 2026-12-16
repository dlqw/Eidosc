//! Relocate the private working copy, never the published session snapshot.
//! A parsed file has no expansion origins or resource ownership yet.
use super::*;

impl Program {
    pub(crate) fn relocate_file(&mut self, old: usize, new: usize) -> Result<()> {
        // The project loader checked the entire byte range for overflow.
        let map = |at: usize| new + (at - old);
        for at in self.modules.values_mut() {
            *at = map(*at);
        }
        for data in &mut self.data {
            data.head.at = map(data.head.at);
            for pos in data.field_positions.iter_mut().flatten() {
                *pos = map(*pos);
            }
        }
        for protocol in &mut self.protocols {
            protocol.head.at = map(protocol.head.at);
        }
        for instance in &mut self.instances {
            instance.at = map(instance.at);
            for method in &mut instance.methods {
                method.relocate(&map)?;
            }
        }
        for function in &mut self.functions {
            function.relocate(&map)?;
        }
        Ok(())
    }
}

impl Function {
    pub(crate) fn relocate(&mut self, map: &impl Fn(usize) -> usize) -> Result<()> {
        self.head.at = map(self.head.at);
        if let Body::Arms(arms) | Body::Macro(arms) = &mut self.body {
            for arm in arms {
                for expr in arm.guard.iter_mut().chain([&mut arm.body]) {
                    relocate(expr, map)?;
                }
            }
        }
        Ok(())
    }
}

fn relocate(expr: &mut Expr, map: &impl Fn(usize) -> usize) -> Result<()> {
    crate::recurse(|| {
        expr.at = map(expr.at);
        match &mut expr.node {
            // Method syntax binds its receiver once under the dot's byte
            // offset. The binding and the use must move together.
            Node::Let(Pat::Bind(name), ..) | Node::Var(name) => {
                if let Some(at) = name.strip_prefix("#source").and_then(|v| v.parse().ok()) {
                    *name = format!("#source{}", map(at));
                }
            }
            Node::Tokens(group) => {
                group.relocate(map);
                for splice in group.splices.values_mut() {
                    relocate(splice, map)?;
                }
            }
            _ => {}
        }
        expr.visit_mut(&mut |child| relocate(child, map))
    })
}
