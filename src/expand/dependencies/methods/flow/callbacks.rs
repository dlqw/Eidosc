//! Indirect calls receive functions through the same places that carry data.
//! Discover further connections until no new function reaches a call site.
use super::*;

pub(super) struct Supply {
    pub owner: String,
    pub callee: Callable,
    pub signature: Ty,
    pub dest: Place,
}

struct Application {
    inputs: Vec<Place>,
    output: Place,
}

#[derive(Default)]
pub(super) struct Callbacks {
    pub supplied: Vec<Supply>,
    calls: Vec<Application>,
}

impl Flow<'_> {
    pub(super) fn callback(&mut self, inputs: Vec<Place>, output: Place) -> Place {
        let place = self.graph.callback(self.callbacks.calls.len());
        self.callbacks.calls.push(Application { inputs, output });
        place
    }

    pub(super) fn array_loop(&mut self, name: &str, dest: Place) -> Vec<Place> {
        let array = self.graph.place();
        let item = self.graph.read(array, Field::Element(None));
        match name {
            "map" => {
                let result = self.graph.wrap(Field::Element(None), dest);
                vec![self.callback(vec![item], result), array]
            }
            "filter" => {
                let result = self.graph.wrap(Field::Element(None), dest);
                self.graph.copy(item, result);
                let predicate = self.graph.place();
                vec![self.callback(vec![item], predicate), array]
            }
            "fold" => {
                let state = self.graph.place();
                self.graph.copy(state, dest);
                vec![self.callback(vec![state, item], state), state, array]
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn resolve_callbacks(&mut self) {
        let supplied = std::mem::take(&mut self.callbacks.supplied);
        let mut connected = Set::new();
        let mut invoked = BTreeMap::new();
        let mut resolved = Set::new();
        loop {
            let mut changed = false;
            for (id, value) in supplied.iter().enumerate() {
                for (sink, path) in self.graph.paths(value.dest) {
                    if !connected.insert((id, sink.clone(), path.clone())) {
                        continue;
                    }
                    changed = true;
                    let Sink::Apply(index) = sink else {
                        if let Some(f) = self.function(&value.callee) {
                            self.graph.copy(f.output, ESCAPE);
                        }
                        continue;
                    };
                    resolved.insert(index);
                    let count = self.callbacks.calls[index].inputs.len();
                    let (inputs, output) = invoked.entry((id, index)).or_insert_with(|| {
                        let output = self.graph.place();
                        let inputs = self.arguments(
                            &value.owner,
                            &value.callee,
                            &value.signature,
                            Arguments::Callback(count),
                            output,
                        );
                        (inputs, output)
                    });
                    let call = &self.callbacks.calls[index];
                    self.graph.bridge(*output, call.output, &path, false);
                    for (i, &from) in call.inputs.iter().enumerate() {
                        let to = inputs.get(i).copied().unwrap_or(ESCAPE);
                        self.graph.bridge(from, to, &path, true);
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for (index, call) in self.callbacks.calls.iter().enumerate() {
            if !resolved.contains(&index) {
                for &input in &call.inputs {
                    self.graph.copy(input, ESCAPE);
                }
            }
        }
    }
}
