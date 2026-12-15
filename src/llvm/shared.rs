//! Layout sharing for generic calls beyond the specialization budget.
//! A descriptor contains the worker followed by its call targets. Ordinary
//! callers enter through a thin adapter. Compatible tail edges carry the
//! next descriptor directly so recursion never re-enters an adapter.
use super::*;

// LLVM can introduce a hidden result pointer for aggregate and wide
// vector returns. A musttail edge cannot rely on that pointer being
// forwarded by the target. Make it an explicit parameter on both sides.
pub(super) fn forwards_result(
    world: &LayoutContext<'_>,
    body: &FunctionIr,
    solver: &Solver,
    signature: &Ty,
    adapters: &Adapters,
    tables: &poly::Tables,
) -> Result<bool> {
    use crate::representation::Layout;
    match Layout::of(
        world,
        &tables.output(world, &solver.resolve(&body.result)),
        body.at,
    )? {
        Layout::Product(fields) if !fields.is_empty() => {}
        Layout::Vector(..) => {}
        _ => return Ok(false),
    }
    Ok(body.blocks.iter().any(|block| {
        let Some(i) = block.code.last() else {
            return false;
        };
        let Op::Direct(c) = &i.op else { return false };
        matches!(block.end, End::Return(v) if v.reg() == i.dst)
            && !matches!(world.names[&c.name].origin, Origin::Builtin)
            && body.tail_compatible(world, signature, &solver.resolve(&c.signature), i, adapters)
    }))
}

pub(super) struct Sharing {
    limit: usize,
    counts: Map<String, usize>,
    descriptors: Map<Instance, String>,
    entries: Set<String>,
    workers: Map<Shape, String>,
}

// Exact structural equality of the ABI and lowered instructions is required.
// In particular, integer signedness, field offsets, ownership operations and
// destructor selection must not be inferred from the parameter sizes alone.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Shape {
    definition: String,
    params: String,
    result: String,
    code: String,
}

impl Sharing {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            counts: Map::new(),
            descriptors: Map::new(),
            entries: Set::new(),
            workers: Map::new(),
        }
    }
    pub fn reserve(&mut self, name: &str) -> bool {
        let count = self.counts.entry(name.to_owned()).or_default();
        if *count == self.limit {
            return false;
        }
        *count += 1;
        true
    }
    pub fn needs_dictionary(&self, name: &str) -> bool {
        self.entries.contains(name)
    }
}

#[derive(Default)]
pub(super) struct Dictionary {
    targets: Vec<String>,
    pub forwarded: Option<Reg>,
}

impl emit::Function<'_> {
    // A direct recurrence uses the same call table on every iteration.
    // Replace only saturated calls with identical types and ownership ABI.
    pub(super) fn loop_edges(&self, name: &str) -> Set<Reg> {
        if !self.adapters.slots.is_empty() || !self.adapters.inputs.is_empty() {
            return Set::new();
        }
        let params = &self.body.blocks[0].params;
        self.body
            .blocks
            .iter()
            .filter_map(|block| {
                let i = block.code.last()?;
                let Op::Direct(c) = &i.op else { return None };
                let target = c.static_target()?;
                let borrowed = self.borrow_calls.get(&i.dst);
                (target == name
                    && matches!(block.end, End::Return(Operand::Take(r)) if r == i.dst)
                    && i.args.len() == params.len()
                    && self.solver.resolve(&c.signature) == *self.signature
                    && params.iter().enumerate().all(|(k, r)| {
                        self.borrowed.contains(r) == borrowed.is_some_and(|set| set.contains(&k))
                    }))
                .then_some(i.dst)
            })
            .collect()
    }
}

impl Dictionary {
    pub fn target(
        &mut self,
        code: &mut String,
        key: String,
        dst: Reg,
        args: &mut Vec<String>,
        continuation: bool,
    ) -> String {
        let slot = self.targets.len() + 1;
        self.targets.push(if continuation {
            format!("ptr @dict.{key}")
        } else {
            format!("ptr @{key}")
        });
        writeln!(
            code,
            "  %slot{dst} = getelementptr ptr, ptr %dictionary, i64 {slot}"
        )
        .unwrap();
        let address = if continuation {
            writeln!(code, "  %next{dst} = load ptr, ptr %slot{dst}").unwrap();
            args.insert(0, format!("ptr %next{dst}, ptr %output"));
            self.forwarded = Some(dst);
            format!("%next{dst}")
        } else {
            format!("%slot{dst}")
        };
        writeln!(code, "  %callee{dst} = load ptr, ptr {address}").unwrap();
        format!("%callee{dst}")
    }

    fn emit(self, output: &mut String, entry: &str, worker: &str, params: &str, result: &str) {
        let mut slots = vec![format!("ptr @{worker}")];
        slots.extend(self.targets);
        writeln!(
            output,
            "@dict.{entry} = private constant [{} x ptr] [{}]",
            slots.len(),
            slots.join(", ")
        )
        .unwrap();
        let linkage = if entry.starts_with("ed_") {
            ""
        } else {
            "internal "
        };
        writeln!(
            output,
            "define {linkage}{result} @{entry}({params}) {{
  %output = alloca {result}
  call void @{worker}(ptr @dict.{entry}, ptr %output, {params})
  %value = load {result}, ptr %output
  ret {result} %value
}}"
        )
        .unwrap();
    }
}

impl Backend<'_> {
    pub(super) fn shared_entry(&mut self, key: Instance, at: usize) -> Result<String> {
        if let Some(entry) = self.sharing.descriptors.get(&key) {
            return Ok(entry.clone());
        }
        key.signature.check_instantiation(&key.body, at)?;
        let mut solver = self.world.solver.isolated();
        solver.unify(&self.module.bodies[&key.body].signature, &key.signature, at)?;
        let name = format!("entry.{}", self.sharing.descriptors.len());
        self.sharing.descriptors.insert(key.clone(), name.clone());
        self.sharing.entries.insert(name.clone());
        self.pending.push(Job {
            instance: key,
            symbol: name.clone(),
            solver,
        });
        Ok(name)
    }

    pub(super) fn share(
        &mut self,
        definition: &str,
        name: &str,
        params: String,
        result: String,
        mut fun: emit::Function<'_>,
    ) {
        let mut code = String::new();
        if let Some(scope) = fun.scope {
            self.debug
                .as_mut()
                .unwrap()
                .annotate(&mut code, scope, &fun);
        } else {
            code = fun.code;
        }
        let dictionary = fun.dictionary.take().unwrap();
        let shape = Shape {
            definition: definition.into(),
            params,
            result,
            code,
        };
        let slot = self.sharing.workers.entry(shape);
        let shape = slot.key();
        let worker = match &slot {
            std::collections::btree_map::Entry::Occupied(known) => known.get().clone(),
            std::collections::btree_map::Entry::Vacant(_) => {
                let worker = format!("worker.{name}");
                let debug = fun.scope.map(|s| format!(" !dbg !{s}")).unwrap_or_default();
                let params = fun.body.blocks[0]
                    .params
                    .iter()
                    .map(|&r| format!("{} %initial{r}", fun.repr[r]))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(self.output,
                    "define internal void @{worker}(ptr %dictionary, ptr %output, {params}) noinline{debug} {{"
                ).unwrap();
                self.output.push_str(&shape.code);
                if self
                    .world
                    .functions
                    .get(definition)
                    .is_some_and(|f| f.head.has("requireSimd"))
                {
                    self.required.retain(|item| item.symbol != name);
                    self.required
                        .push(Requirement::from_ir(self.world, worker.clone(), fun.body));
                }
                worker
            }
        };
        dictionary.emit(
            &mut self.output,
            name,
            &worker,
            &shape.params,
            &shape.result,
        );
        slot.or_insert(worker);
    }
}
