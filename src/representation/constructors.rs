//! A polymorphic conversion preserves constructor tags. Track the concrete
//! conversions implied by each field, including when one conversion produces
//! the input to another. Pending edges are activated by their source tags.
use super::*;

#[derive(Default, Debug, Clone)]
pub(crate) struct Constructors(BTreeMap<Ty, BTreeSet<usize>>);

type Edge = (Ty, Ty, usize);

#[derive(Default)]
struct Graph {
    pending: Vec<Edge>,
    seen: BTreeSet<(Ty, Ty)>,
    waiting: BTreeMap<(Ty, usize), Vec<Edge>>,
}

impl Constructors {
    pub fn register(&mut self, t: &Ty, tag: usize) -> bool {
        self.0.entry(t.canonical_binders()).or_default().insert(tag)
    }

    pub fn contains(&self, t: &Ty, tag: usize) -> bool {
        self.0
            .get(&t.canonical_binders())
            .is_some_and(|set| set.contains(&tag))
    }

    pub fn propagate(
        &mut self,
        w: &LayoutContext<'_>,
        roots: impl Iterator<Item = Edge>,
    ) -> Result<()> {
        let mut graph = Graph::default();
        graph.pending.extend(roots);
        while let Some((a, z, at)) = graph.pending.pop() {
            if a == z || a.root() != z.root() || !graph.seen.insert((a.clone(), z.clone())) {
                continue;
            }
            a.check_instantiation("conversion source", at)?;
            z.check_instantiation("conversion target", at)?;
            if let (Ty::Tuple(xs), Ty::Tuple(ys)) = (&a, &z) {
                graph.pending.extend(
                    xs.iter()
                        .cloned()
                        .zip(ys.iter().cloned())
                        .map(|(x, y)| (x, y, at)),
                );
            } else if a.root() == "Array" {
                graph
                    .pending
                    .push((a.parts().1[0].clone(), z.parts().1[0].clone(), at));
            } else if matches!(a.root(), "Graph" | "NodeId") {
                graph
                    .pending
                    .push((storage(w, &a, at)?, storage(w, &z, at)?, at));
            } else if let Some(d) = w.data.get(a.root()) {
                for (tag, (_, fields)) in d.variants.iter().enumerate() {
                    if fields.is_empty() {
                        continue;
                    }
                    if !d.recursive || self.contains(&a, tag) {
                        self.activate(w, &mut graph, tag, (a.clone(), z.clone(), at));
                    } else {
                        graph
                            .waiting
                            .entry((a.canonical_binders(), tag))
                            .or_default()
                            .push((a.clone(), z.clone(), at));
                    }
                }
            }
        }
        Ok(())
    }

    fn activate(&mut self, w: &LayoutContext<'_>, graph: &mut Graph, tag: usize, edge: Edge) {
        let mut ready = vec![edge];
        while let Some((a, z, at)) = ready.pop() {
            let d = &w.data[a.root()];
            if d.recursive
                && self.register(&z, tag)
                && let Some(edges) = graph.waiting.remove(&(z.canonical_binders(), tag))
            {
                ready.extend(edges);
            }
            let fields = &d.variants[tag].1;
            let source = FieldLayout::new(d, &a).fields(w, fields);
            let target = FieldLayout::new(d, &z).fields(w, fields);
            graph
                .pending
                .extend(source.into_iter().zip(target).map(|(x, y)| (x, y, at)));
        }
    }
}
