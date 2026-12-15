//! A generalized product can have an open arrow without a register
//! representing that field (a function returning Option(a -> a), for
//! example). Allocate a demand node for that type even before projection.
use super::*;

impl Frame<'_> {
    fn arrows(&self, w: &LayoutContext<'_>, from: &Ty, to: &Ty) -> Result<Vec<(Ty, Ty)>> {
        Ok(self
            .module
            .instance_shape(w, from, to, self.body.at)?
            .arrows)
    }
}

impl Demands<'_> {
    pub(super) fn layouts(&self, frame: usize) -> Map<Ty, Vec<Ty>> {
        self.jobs[frame]
            .layouts
            .iter()
            .map(|(ty, node)| (ty.clone(), self.uses[node].iter().cloned().collect()))
            .collect()
    }

    // A projection can itself be generalized. In that case the outer
    // dictionary carries the complete representation of the inner one.
    pub(super) fn propagate_data(&mut self, w: &LayoutContext<'_>) -> Result<()> {
        self.propagate();
        if self.projections.is_empty() {
            self.expand_packages(w)?;
            self.propagate();
            return Ok(());
        }
        // A projection asks for one *complete* nested layout. An earlier
        // approximation (often an empty tuple) is not a second use. Keep
        // the direct demands fixed and replace all derived entries together.
        let base = self.uses.clone();
        loop {
            let mut demands = Vec::with_capacity(self.projections.len());
            let mut layouts = Map::new();
            for &(node, ref ty) in &self.projections {
                let entries = layouts
                    .entry(node.0)
                    .or_insert_with(|| self.layouts(node.0));
                let repr = crate::representation::entry(w, ty, entries);
                repr.check_instantiation("quantified value", self.jobs[node.0].body.at)?;
                demands.push((node, repr));
            }
            let previous = self.restore(base.clone());
            for (node, repr) in demands {
                self.uses.entry(node).or_default().insert(repr);
            }
            self.propagate();
            self.expand_packages(w)?;
            self.propagate();
            if self.uses == previous {
                return Ok(());
            }
        }
    }
    fn expand_packages(&mut self, w: &LayoutContext<'_>) -> Result<()> {
        for (node, ty) in self.packages.clone() {
            for target in self.uses[&node].clone() {
                self.specialize_fields(w, node.0, &ty, &target)?;
            }
        }
        Ok(())
    }
    pub(super) fn field_node(&mut self, frame: usize, ty: &Ty) -> Node {
        let f = &mut self.jobs[frame];
        let next = f.body.types.len() + f.layouts.len();
        let node = *f.layouts.entry(ty.clone()).or_insert((frame, next));
        self.uses.entry(node).or_default();
        node
    }
    pub(super) fn open_fields(
        &mut self,
        w: &LayoutContext<'_>,
        frame: usize,
        ty: &Ty,
    ) -> Result<()> {
        for (ref source, _) in self.jobs[frame].arrows(w, ty, ty)? {
            self.field_node(frame, source);
        }
        Ok(())
    }
    pub(super) fn share_data(
        &mut self,
        w: &LayoutContext<'_>,
        frame: usize,
        child: usize,
        ty: &Ty,
    ) -> Result<()> {
        for (ref source, _) in self.jobs[frame].arrows(w, ty, ty)? {
            let parent = self.field_node(frame, source);
            let field = self.field_node(child, source);
            if field != parent {
                self.link(parent, field);
                self.link(field, parent);
            }
        }
        Ok(())
    }
    pub(super) fn specialize_fields(
        &mut self,
        w: &LayoutContext<'_>,
        frame: usize,
        from: &Ty,
        to: &Ty,
    ) -> Result<()> {
        for (ref source, ref target) in self.jobs[frame].arrows(w, from, to)? {
            let src = self.field_node(frame, source);
            if target.vars().is_empty() {
                self.uses.entry(src).or_default().insert(target.clone());
            } else if source != target {
                let dst = self.field_node(frame, target);
                self.link(src, dst);
            }
        }
        Ok(())
    }
}

impl Demands<'_> {
    // Widening an arrow's effects at a join changes the logical type but
    // transfers the underlying value without rebuilding its adapter table.
    // Associate the open field types before resolving register aliases.
    pub(super) fn interface(&mut self, frame: usize, source: &Ty, target: &Ty) {
        if source == target || !matches!(target, Ty::Fn(..)) {
            return;
        }
        let s = &self.jobs[frame].solver;
        let (source, target) = (s.resolve(source), s.resolve(target));
        if source != target && !target.vars().is_empty() {
            let a = self.field_node(frame, &source);
            let b = self.field_node(frame, &target);
            self.link(a, b);
            self.link(b, a);
        }
    }
}
