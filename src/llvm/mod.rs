//! Direct LLVM emission from verified IR. No dependency on generated Rust.
// Keep the embedded source path available when generating optimizer remarks.
macro_rules! runtime_ir {
    ($backend:expr, $file:literal) => {
        $backend.runtime_ir(
            $file,
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/llvm/", $file)),
        )
    };
}
mod abi;
mod access;
mod arithmetic;
mod array;
mod buffer;
mod build;
mod builtin;
mod cache;
mod callback;
mod closure;
mod debug;
mod display;
mod division;
mod dynamic;
mod emit;
mod equality;
mod file;
mod fma;
mod hardware;
mod host;
mod layout;
mod location;
mod memory;
mod noalloc;
mod parallel;
mod partial;
mod poly;
mod process;
mod rank;
mod registry;
mod reify;
mod report;
mod scalar;
mod shared;
mod text;
mod transfer;
mod update;
use crate::{
    ast::{Error, Result},
    ir::*,
    representation::LayoutContext,
    simd::Requirement,
    solve::Solver,
    types::Ty,
    world::{Origin, World},
};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fmt::Write,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sanitizer {
    Address,
    Thread,
}
impl Sanitizer {
    fn name(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Thread => "thread",
        }
    }
}

pub struct LlvmUnit {
    freestanding: bool,
    standalone: bool,
    debug: bool,
    codeview: bool,
    pub source: String,
    /// Static decisions at typed SSA sites, before the LLVM optimization pipeline.
    pub memory_report: String,
    pub format_runtime: bool,
    sanitizer: Option<Sanitizer>,
    simd: Vec<Requirement>,
    executable: bool,
    target: Option<String>,
}
#[derive(Clone, Copy)]
pub struct LlvmOptions<'a> {
    pub target: Option<&'a str>,
    /// Use the explicit host service ABI even on a hosted target.
    pub freestanding: bool,
    /// Provide OS startup and all host services without a C runtime.
    pub standalone: bool,
    /// Collect the memory report without changing the generated LLVM module.
    pub memory_sources: Option<&'a crate::Project>,
    /// Optimizer source positions without local storage or debug sections.
    pub remark_sources: Option<&'a crate::Project>,
    pub debug_sources: Option<&'a crate::Project>,
    pub specialization_budget: usize,
}
impl Default for LlvmOptions<'_> {
    fn default() -> Self {
        Self {
            target: None,
            freestanding: false,
            standalone: false,
            debug_sources: None,
            remark_sources: None,
            memory_sources: None,
            specialization_budget: 4096,
        }
    }
}
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Instance {
    body: String,
    signature: Ty,
    borrowed: Set<usize>,
    outputs: Option<Vec<Ty>>,
    tables: poly::Tables,
}
impl Instance {
    fn ordinary(body: &str, signature: &Ty) -> Self {
        Self {
            body: body.to_owned(),
            signature: signature.clone(),
            borrowed: Set::new(),
            outputs: None,
            tables: Default::default(),
        }
    }
}
struct Job {
    instance: Instance,
    symbol: String,
    solver: Solver,
}
struct Backend<'a> {
    target: &'a str,
    freestanding: bool,
    standalone: bool,
    debug: Option<debug::Metadata>,
    format_runtime: bool,
    abi: abi::Abi,
    world: &'a LayoutContext<'a>,
    module: &'a Module,
    borrows: Borrows,
    rank: rank::Pass,
    calls: layout::Calls,
    tail_error: Option<Error>,
    jobs: Map<Instance, String>,
    provided: Set<String>,
    storage: Map<String, String>,
    sharing: shared::Sharing,
    pending: Vec<Job>,
    displays: Map<Ty, String>,
    display_steps: Map<Ty, String>,
    pending_display: Vec<(Ty, usize)>,
    pending_equality: Vec<(Ty, usize)>,
    node_tags: crate::representation::Constructors,
    conversions: Map<(Ty, Ty), usize>,
    tables: Vec<dynamic::Table>,
    memory: Map<Ty, usize>,
    report: Option<report::Report>,
    references: Map<(String, Vec<String>), usize>,
    adapters: Map<(String, Vec<Ty>, Ty), String>,
    lifted: usize,
    output: String,
    required: Vec<Requirement>,
    symbols: Set<String>,
    strings: Map<String, String>,
}
fn unsupported(at: usize, why: impl std::fmt::Display) -> Error {
    Error::new("E620", at, format!("direct LLVM backend: {why}"))
}
pub(crate) fn compile(
    w: &World,
    m: &Module,
    entry: Option<&str>,
    options: LlvmOptions<'_>,
) -> Result<LlvmUnit> {
    let mut indirect = Indirect::default();
    // A physical view belongs to a single compilation. Never mutate the
    // checked world, which may also be used by concurrent builds.
    if let Some(name) = entry {
        let result = w.entry_signature(name)?.split(1).1;
        if let Some(witness) = indirect.display_witness(w, &result, m.bodies[name].at)? {
            indirect.require(&result, &[witness], m.bodies[name].at)?;
        }
    }
    loop {
        let view = w.layouts().with_fields(&indirect);
        match compile_pass(&view, m, entry, options, indirect.clone())? {
            rank::Output::Unit(unit) => return Ok(unit),
            rank::Output::Widen(next) => indirect = next,
        }
    }
}
fn compile_pass(
    w: &LayoutContext<'_>,
    m: &Module,
    entry: Option<&str>,
    options: LlvmOptions<'_>,
    indirect: Indirect,
) -> Result<rank::Output> {
    let (mut backend, codeview) = Backend::new(w, m, options, indirect)?;
    for (key, f) in &w.functions {
        if f.head.native_root() && w.names[key].ty.vars().is_empty() {
            let symbol = backend.request(key, &w.names[key].ty, f.head.at)?;
            if let Some(service) = f.head.attrs.get("host") {
                backend.provide(&service[0], &symbol, f.head.at)?;
            }
        }
    }

    let entry_code = entry.map(|name| backend.entry_code(name)).transpose()?;
    while let Some(job) = backend.pending.pop() {
        backend.emit_body(&m.bodies[&job.instance.body], job)?;
    }
    if let Some(next) = backend.finish_rank()? {
        return Ok(rank::Output::Widen(next));
    }
    if let Some(error) = backend.tail_error {
        return Err(error);
    }

    backend.finish(entry_code, options.target, codeview)
}

impl<'a> Backend<'a> {
    fn new(
        w: &'a LayoutContext<'a>,
        m: &'a Module,
        options: LlvmOptions<'a>,
        indirect: Indirect,
    ) -> Result<(Self, bool)> {
        let LlvmOptions {
            target,
            freestanding,
            standalone,
            debug_sources: sources,
            remark_sources,
            memory_sources,
            specialization_budget,
        } = options;
        if standalone
            && (freestanding || host::bare_target(target.unwrap_or(env!("EIDOS_HOST_TARGET"))))
        {
            return Err(unsupported(
                0,
                "standalone requires an operating system and owns its host services",
            ));
        }
        let codeview = sources.is_some()
            && target
                .unwrap_or(env!("EIDOS_HOST_TARGET"))
                .contains("windows-msvc");
        let mut backend = Self {
            target: target.unwrap_or(env!("EIDOS_HOST_TARGET")),
            freestanding: standalone || freestanding || target.is_some_and(host::bare_target),
            standalone,
            debug: sources
                .or(remark_sources)
                .map(|p| debug::Metadata::new(p, codeview, sources.is_none())),
            format_runtime: false,
            abi: abi::Abi::select(target)?,
            world: w,
            module: m,
            borrows: Borrows::infer(m, w),
            jobs: Map::new(),
            provided: Set::new(),
            storage: Map::new(),
            calls: Default::default(),
            tail_error: None,
            rank: rank::Pass::new(indirect),
            sharing: shared::Sharing::new(specialization_budget),
            pending: vec![],
            displays: Map::new(),
            display_steps: Map::new(),
            pending_display: Vec::new(),
            pending_equality: Vec::new(),
            node_tags: Default::default(),
            conversions: Map::new(),
            tables: Vec::new(),
            memory: Map::new(),
            report: memory_sources.map(report::Report::new),
            references: Map::new(),
            adapters: Map::new(),
            lifted: 0,
            output: String::new(),
            required: vec![],
            symbols: Set::new(),
            strings: Map::new(),
        };

        backend.preamble(target)?;
        Ok((backend, codeview))
    }

    fn preamble(&mut self, target: Option<&str>) -> Result<()> {
        if let Some(triple) = target {
            if !triple
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                || !matches!(triple.split('-').next(), Some("x86_64" | "aarch64"))
            {
                return Err(unsupported(
                    0,
                    "expected an x86_64 or aarch64 target triple",
                ));
            }
            writeln!(self.output, "target triple = \"{triple}\"").unwrap();
        } else if !cfg!(target_pointer_width = "64") {
            return Err(unsupported(0, "a 64-bit target is required"));
        }
        self.output
            .push_str("%header = type { i64, ptr, ptr }\n%builder = type { ptr, i64 }\n");

        Ok(())
    }

    fn entry_code(&mut self, name: &str) -> Result<String> {
        let signature = self.world.entry_signature(name)?;
        let f = &self.module.bodies[name];
        let result = poly::Tables::default().output(self.world, &signature.split(1).1);
        let symbol = self.request(name, &signature, f.at)?;
        let ret = layout::ty(self.world, &result, f.at)?;
        self.calls.check(&symbol, vec!["{}".into()], &ret, f.at)?;
        let mut main = format!("  %result = call {ret} @{symbol}({{}} zeroinitializer)\n");
        let status = result == Ty::name("Process.Status");
        if status {
            let payload = layout::tag_index(self.world, &result, "Process.StatusCode", f.at)? + 1;
            writeln!(
                main,
                "  %code = extractvalue {ret} %result, {payload}, 0\n  %status = zext i8 %code to i32"
            )
            .unwrap();
        } else if result != Ty::unit() {
            let printer = self.display(&result, f.at)?;
            writeln!(
                main,
                "  call void @{printer}(ptr null, {ret} %result)\n  call i32 @host.putchar(i32 10)"
            )
            .unwrap();
        }
        self.reference(&mut main, &result, "%result", false, f.at)?;
        main.push_str(if status {
            "  ret i32 %status\n}\n"
        } else {
            "  ret i32 0\n}\n"
        });

        Ok(main)
    }

    fn finish(
        mut self,
        entry_code: Option<String>,
        target: Option<&str>,
        codeview: bool,
    ) -> Result<rank::Output> {
        let executable = entry_code.is_some();
        let debug = self.debug.as_ref().is_some_and(|d| !d.optimized);
        if let Some(main) = entry_code {
            self.entry_point(self.target, &main)
        }
        self.emit_conversions()?;
        self.emit_comparisons()?;
        self.emit_tables()?;
        if self.symbols.contains("rc.allocate") {
            if self.symbols.contains("parallel.start")
                || self.symbols.contains("callback.insert")
                || self.symbols.contains("async.publish")
            {
                runtime_ir!(self, "rc_parallel.ll");
            } else {
                runtime_ir!(self, "rc_local.ll");
            }
        }
        let writer = !self.displays.is_empty() || self.symbols.contains("display.adapters");
        if writer {
            self.writer()
        }
        self.host_services(writer)?;
        self.verify_noalloc()?;
        // MSVC objects using floating point reference this linker marker.
        // A Windows image with /nodefaultlib supplies it without CRT startup.
        if self.freestanding
            && self.target.contains("windows-msvc")
            && (self.output.contains("float") || self.output.contains("double"))
            && self.symbols.insert("_fltused".into())
        {
            self.output
                .push_str("@_fltused = weak_odr constant i32 39029\n");
        }
        if self.target.starts_with("x86_64-") && host::bare_target(self.target) {
            // Interrupt frames can overwrite the SysV red zone. Apply to every
            // definition, including generated wrappers, helpers and workers.
            let mut kernel = String::with_capacity(self.output.len());
            for line in self.output.lines() {
                if line.starts_with("define ") {
                    let mut depth = 0;
                    let end = line
                        .char_indices()
                        .find_map(|(i, c)| {
                            match c {
                                '(' => depth += 1,
                                ')' => {
                                    depth -= 1;
                                    if depth == 0 {
                                        return Some(i + 1);
                                    }
                                }
                                _ => {}
                            }
                            None
                        })
                        .ok_or_else(|| unsupported(0, "missing kernel function parameters"))?;
                    let (signature, rest) = line.split_at(end);
                    writeln!(kernel, "{signature} noredzone{rest}").unwrap();
                } else {
                    writeln!(kernel, "{line}").unwrap();
                }
            }
            self.output = kernel;
        }
        if let Some(debug) = self.debug {
            self.output.push_str(&debug.finish());
        }
        Ok(rank::Output::Unit(LlvmUnit {
            freestanding: self.freestanding,
            standalone: self.standalone,
            debug,
            codeview,
            sanitizer: None,
            format_runtime: self.format_runtime,
            source: self.output,
            memory_report: self.report.map_or_else(String::new, report::Report::finish),
            simd: self.required,
            executable,
            target: target.map(str::to_owned),
        }))
    }
}

impl Backend<'_> {
    fn request(&mut self, n: &str, t: &Ty, at: usize) -> Result<String> {
        self.request_with(Instance::ordinary(n, t), at)
    }
    fn request_with(&mut self, key: Instance, at: usize) -> Result<String> {
        let n = &key.body;
        let t = &key.signature;
        if let Some(name) = self.jobs.get(&key) {
            return Ok(name.clone());
        }
        let generic = !self.world.names[n].ty.vars().is_empty();
        if generic && !self.sharing.reserve(n) {
            let name = self.shared_entry(key.clone(), at)?;
            self.jobs.insert(key, name.clone());
            return Ok(name);
        }
        if generic {
            t.check_instantiation(n, at)?;
        }
        let f = &self.world.functions[n];
        let boundary = f.head.has("export")
            || f.head.has("host")
            || matches!(self.world.names[n].origin, Origin::Foreign);
        let name = if !key.borrowed.is_empty() {
            format!("borrow.{}", self.jobs.len())
        } else if !boundary && f.head.native_root() {
            if generic {
                format!("spec.{}", self.jobs.len())
            } else {
                format!("ed_{}", n.replace('.', "__"))
            }
        } else {
            format!("fn.{}", self.jobs.len())
        };
        if !self.symbols.insert(name.clone()) {
            return Err(unsupported(at, format!("duplicate symbol {name}")));
        }
        self.jobs.insert(key.clone(), name.clone());
        if f.head.address_declaration() {
            self.address(&f.head, &name)?;
        } else if boundary && !f.head.has("host") {
            self.boundary(n, t, &name)?
        }
        if !matches!(self.world.names[n].origin, Origin::Foreign) {
            let body = &self.module.bodies[n];
            let mut solver = self.world.solver.isolated();
            solver.unify(&body.signature, t, body.at)?;
            if f.head.has("requireSimd") {
                self.required
                    .push(Requirement::from_ir(self.world, name.clone(), body));
            }
            self.pending.push(Job {
                instance: key,
                symbol: name.clone(),
                solver,
            });
        }
        Ok(name)
    }
    // Lifting a nested closure may discover the next closure in a long
    // sequence. Schedule its specialization without retaining the parent frame.
    fn lift_with(&mut self, n: &str, t: &Ty, solver: Solver, tables: poly::Tables) -> String {
        self.lift(
            Instance {
                tables,
                ..Instance::ordinary(n, t)
            },
            solver,
        )
    }
    fn lift(&mut self, instance: Instance, solver: Solver) -> String {
        let symbol = self.lifted_name();
        self.pending.push(Job {
            instance,
            symbol: symbol.clone(),
            solver,
        });
        symbol
    }
    fn debug_scope(
        &mut self,
        key: Option<&str>,
        name: &str,
        at: usize,
        worker: bool,
    ) -> Option<usize> {
        let key = key?;
        let outer = key.split('$').next()?;
        let head = &self.world.functions.get(outer)?.head;
        if head.source.is_some() {
            return None;
        }
        let metadata = self.debug.as_mut()?;
        let symbol = if worker {
            format!("worker.{name}")
        } else {
            name.to_owned()
        };
        Some(metadata.function(key, &symbol, at))
    }

    fn emit_body(&mut self, body: &FunctionIr, job: Job) -> Result<()> {
        let Job {
            instance,
            symbol,
            solver,
        } = job;
        let Instance {
            body: definition,
            signature,
            borrowed,
            outputs,
            mut tables,
        } = instance;
        let t = &signature;
        let name = symbol.as_str();
        let key = self
            .module
            .bodies
            .contains_key(&definition)
            .then_some(definition.as_str());
        let specialized = body.specialize_calls(self.world, self.module, &solver)?;
        let body = specialized.as_ref().unwrap_or(body);
        let Some(layout::Frame {
            types,
            repr,
            params,
            result,
            adapters,
        }) = layout::Frame::resolve(self, body, &solver, outputs, &mut tables)?
        else {
            // A projection discovered a new field layout. The next pass
            // will rebuild both this consumer and every producer.
            return Ok(());
        };
        self.rank.observe(name, body, &adapters);
        self.calls.check(
            name,
            body.blocks[0]
                .params
                .iter()
                .map(|&r| repr[r].clone())
                .collect(),
            &result,
            body.at,
        )?;
        let public = name.starts_with("ed_");
        let linkage = if public { "" } else { "internal " };
        let dictionary = (self.sharing.needs_dictionary(name)
            || key.is_some()
                && shared::forwards_result(self.world, body, &solver, t, &adapters, &tables)?)
        .then(shared::Dictionary::default);
        let scope = self.debug_scope(key, name, body.at, dictionary.is_some());
        let attribute = scope.map(|id| format!(" !dbg !{id}")).unwrap_or_default();
        let mut fun = emit::Function {
            trace: self.report.as_ref().map(|_| report::Trace::default()),
            borrowed: borrowed.iter().map(|&k| body.blocks[0].params[k]).collect(),
            borrow_calls: Map::new(),
            transfers: transfer::Transfers::default(),
            scope,
            locations: vec![],
            debug_starts: Map::new(),
            debug_values: Map::new(),
            debug_storage: vec![],
            adapters,
            tables,
            callbacks: Map::new(),
            local_targets: Map::new(),
            body,
            types,
            repr,
            solver,
            signature: t,
            code: if dictionary.is_some() {
                String::new()
            } else {
                format!("define {linkage}{result} @{name}({params}){attribute} {{\n")
            },
            dictionary,
        };
        if key.is_some() {
            self.borrows
                .extend(&definition, body, &mut fun.borrowed, &fun.repr)?;
        }
        transfer::borrow_test_fields(body, &mut fun.borrowed, &fun.repr);
        fun.transfers = transfer::Transfers::analyze(body, &fun.borrowed, &fun.repr)?;
        for i in body.blocks.iter().flat_map(|block| &block.code) {
            let mut args = self.borrows.call(i, &fun.borrowed, &fun.repr);
            if i.scalar_list_fold()
                && (matches!(i.args[2], Operand::Dup(_)) || fun.borrowed.contains(&i.args[2].reg()))
            {
                args.insert(2);
            }
            if i.standard_list_map() {
                // A live source can be traversed without acquiring a reference
                // to its head. Its tail stays alive through that same owner.
                if matches!(i.args[1], Operand::Dup(_)) || fun.borrowed.contains(&i.args[1].reg()) {
                    args.insert(1);
                }
            }
            if !args.is_empty() {
                fun.borrow_calls.insert(i.dst, args);
            }
        }
        fun.specialize_callbacks(self)?;
        fun.emit(self, key)?;
        if let Some(report) = &mut self.report
            && let Some(trace) = fun.trace.take()
        {
            report.append(self.world, &definition, name, trace);
        }
        if fun.dictionary.is_some() {
            self.share(key.unwrap(), name, params, result, fun);
        } else if let Some(scope) = scope {
            self.debug
                .as_mut()
                .unwrap()
                .annotate(&mut self.output, scope, &fun);
        } else {
            self.output.push_str(&fun.code);
        }
        Ok(())
    }
}
