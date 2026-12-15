//! Paths carry a stack of enclosing fields and a separate call context.
//! A value passed through an identity function returns to the same call.
//! A package created inside a helper can instead reach any of its callers.
use super::*;

pub(super) type Place = usize;
pub(super) const ESCAPE: Place = 0;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Sink {
    Receiver(String),
    Apply(usize),
    Escape,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Field {
    Product(Option<String>, usize),
    Element(Option<usize>),
    Indexed(Place),
}

impl Field {
    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Element(None), Self::Element(_)) | (Self::Element(_), Self::Element(None)) => {
                true
            }
            _ => self == other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Call {
    output: Place,
    site: usize,
}

enum Step {
    Copy,
    Wrap(Field),
    Read(Field),
    Enter(Call),
    Leave(Call),
}

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Path {
    fields: Vec<(Place, Field)>,
    calls: Vec<Call>,
    returns: Vec<Call>,
}

impl Path {
    // Only substitute arguments on this value's actual call path. Arrays
    // created inside a callee may not have entered via a call edge.
    fn resolve(&self, field: &Field, graph: &Graph) -> Field {
        let Field::Indexed(mut param) = *field else {
            return field.clone();
        };
        for call in self.calls.iter().rev() {
            if let Some(index) = graph.indices[call.site].get(&param) {
                match index {
                    Index::Literal(i) => return Field::Element(Some(*i)),
                    Index::Parameter(p) => param = *p,
                    Index::Unknown => break,
                }
            }
        }
        Field::Element(None)
    }

    // Recursive growth may escape. Mismatched fields cannot.
    fn follow(
        mut self,
        graph: &Graph,
        source: Place,
        step: &Step,
        dest: Place,
    ) -> Option<(Place, Self)> {
        match step {
            Step::Copy => {}
            Step::Wrap(field) => {
                if self.fields.iter().any(|(p, _)| *p == source) {
                    return Some((ESCAPE, Self::default()));
                }
                self.fields.push((source, self.resolve(field, graph)));
            }
            Step::Read(field) => {
                if !self.resolve(field, graph).matches(&self.fields.pop()?.1) {
                    return None;
                }
            }
            Step::Enter(call) => {
                if self.calls.contains(call) {
                    return Some((ESCAPE, Self::default()));
                }
                self.calls.push(*call);
            }
            Step::Leave(call) => {
                // Captures may enter a lambda without passing a parameter.
                if self.calls.last().is_some_and(|c| c.output == call.output) {
                    if self.calls.pop()? != *call {
                        return None;
                    }
                } else if self.returns.contains(call) {
                    return Some((ESCAPE, Self::default()));
                } else {
                    self.returns.push(*call);
                }
            }
        }
        Some((dest, self))
    }
}

pub(super) struct Graph {
    edges: Vec<Vec<(Step, Place)>>,
    sinks: BTreeMap<Place, Sink>,
    sites: Vec<(String, Subst)>,
    indices: Vec<BTreeMap<Place, Index>>,
}

impl Graph {
    pub fn new() -> Self {
        Self {
            edges: vec![vec![]],
            sinks: BTreeMap::from([(ESCAPE, Sink::Escape)]),
            sites: vec![],
            indices: vec![],
        }
    }

    pub fn place(&mut self) -> Place {
        self.edges.push(vec![]);
        self.edges.len() - 1
    }

    pub fn callback(&mut self, index: usize) -> Place {
        let place = self.place();
        self.sinks.insert(place, Sink::Apply(index));
        place
    }

    pub fn receiver(&mut self, name: &str) -> Place {
        let place = self.place();
        self.sinks.insert(place, Sink::Receiver(name.into()));
        place
    }

    pub fn copy(&mut self, from: Place, to: Place) {
        self.edges[from].push((Step::Copy, to));
    }

    pub fn wrap(&mut self, field: Field, to: Place) -> Place {
        let from = self.place();
        self.edges[from].push((Step::Wrap(field), to));
        from
    }

    pub fn read(&mut self, from: Place, field: Field) -> Place {
        let to = self.place();
        self.edges[from].push((Step::Read(field), to));
        to
    }

    pub fn invoke(
        &mut self,
        function: &Function,
        dest: Place,
        caller: &str,
        binding: Subst,
        indices: Vec<Index>,
    ) -> Vec<Place> {
        let call = Call {
            output: function.output,
            site: self.sites.len(),
        };
        self.sites.push((caller.into(), binding));
        self.indices
            .push(function.inputs.iter().copied().zip(indices).collect());
        self.edges[function.output].push((Step::Leave(call), dest));
        function
            .inputs
            .iter()
            .map(|&param| {
                let input = self.place();
                self.edges[input].push((Step::Enter(call), param));
                input
            })
            .collect()
    }

    // Callback arguments flow back through the sites that supplied the
    // function. The result then travels in the original direction.
    pub fn bridge(&mut self, mut from: Place, to: Place, path: &Path, reverse: bool) {
        let entering = if reverse { &path.returns } else { &path.calls };
        let leaving = if reverse { &path.calls } else { &path.returns };
        for &call in leaving.iter().rev() {
            let next = self.place();
            self.edges[from].push((Step::Leave(call), next));
            from = next;
        }
        for &call in entering {
            let next = self.place();
            self.edges[from].push((Step::Enter(call), next));
            from = next;
        }
        self.copy(from, to);
    }

    pub fn paths(&self, start: Place) -> Set<(Sink, Path)> {
        let mut pending = vec![(start, Path::default())];
        let mut seen = Set::new();
        let mut sinks = Set::new();
        while let Some((place, path)) = pending.pop() {
            if let Some(sink) = self.sinks.get(&place) {
                let target = if path.fields.is_empty() {
                    sink.clone()
                } else {
                    Sink::Escape
                };
                sinks.insert((target, path));
            } else if seen.insert((place, path.clone())) {
                pending.extend(
                    self.edges[place]
                        .iter()
                        .filter_map(|(step, next)| path.clone().follow(self, place, step, *next)),
                );
            }
        }
        sinks
    }

    pub fn sinks(&self, start: Place, owner: &str, ty: &Ty) -> Result<Set<(Sink, String, Ty)>> {
        let mut sinks = Set::new();
        for (target, path) in self.paths(start) {
            let mut receiver = ty.clone();
            let mut scope = owner;
            for call in path.returns {
                let (caller, binding) = &self.sites[call.site];
                let specialized = receiver.substitute(binding);
                if specialized != receiver {
                    specialized.check_instantiation("returned dictionary", 0)?;
                    receiver = specialized;
                    scope = caller;
                }
            }
            sinks.insert((target, scope.to_owned(), receiver));
        }
        Ok(sinks)
    }
}

#[derive(Clone)]
pub(super) struct Function {
    pub inputs: Vec<Place>,
    pub output: Place,
    pub signature: Ty,
}

impl Function {
    pub fn new(graph: &mut Graph, arity: usize, signature: Ty) -> Self {
        Self {
            inputs: (0..arity).map(|_| graph.place()).collect(),
            output: graph.place(),
            signature,
        }
    }
}
