//! Deprecated Rust seed compiler retained for historical builds and compatibility checks.
//! The maintained compiler lives in `compiler/src` and builds with a standalone Eidos SDK.
mod ast;
mod check;
#[path = "../runtime/clock.rs"]
mod clock;
mod components;
mod driver;
mod effects;
mod eval;
mod expand;
mod file_io;
mod graph;
mod hardware;
mod inspect;
mod ir;
mod kind;
mod llvm;
mod native;
#[cfg(not(target_arch = "wasm32"))]
#[path = "../runtime/net.rs"]
mod net;
mod numeric;
mod optimize;
mod parallel;
mod parse;
#[cfg(target_arch = "wasm32")]
mod playground;
mod project;
#[path = "../runtime/random.rs"]
mod random;
mod registry;
mod representation;
mod simd;
mod solve;
#[path = "../runtime/system.rs"]
mod system;
mod types;
mod world;

pub use ast::{Error, Result};
pub use driver::{Build, Emit};
pub use llvm::{LlvmOptions, LlvmUnit, Sanitizer};
pub use native::Unit;
pub use parse::format_source;
#[cfg(not(target_arch = "wasm32"))]
pub use project::lsp;
pub use project::{CacheStats, Project, Session};
use world::World;

pub struct CheckedProgram(World, ir::Module);

// Nested source and compiler-generated expressions share the same walkers.
// Keep their logical limits independent of the host thread's stack size.
#[inline]
fn recurse<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(target_arch = "wasm32")]
    return f();
    #[cfg(not(target_arch = "wasm32"))]
    stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, f)
}

impl CheckedProgram {
    pub fn analyze(source: &str) -> Result<Self> {
        let parsed = parse::parse(source)?;
        Self::from_program(parsed)
    }
    fn from_program(parsed: ast::Program) -> Result<Self> {
        Self::from_program_cached(parsed, None, None)
    }
    fn from_program_cached(
        parsed: ast::Program,
        cache: Option<&mut expand::Cache>,
        inference: Option<&mut check::Cache>,
    ) -> Result<Self> {
        let world = expand::expand(parsed, cache, inference)?;
        let ir = ir::Module::lower(&world)?;
        Ok(Self(world, ir))
    }
    pub fn ir(&self) -> String {
        self.1.to_string()
    }
    /// Rebuild the transfer plan without recursive node reuse. The new plan
    /// goes through the same ownership, type and contract verification.
    pub fn disable_node_reuse(&mut self) -> Result<()> {
        self.1 = ir::Module::lower_with_reuse(&self.0, false)?;
        Ok(())
    }
    pub fn expanded(&self) -> String {
        self.0.expanded()
    }
    pub fn warnings(&self) -> &[Error] {
        &self.0.warnings
    }
    pub fn signature(&self, name: &str) -> Result<String> {
        self.0
            .names
            .get(name)
            .map(world::Symbol::signature)
            .ok_or_else(|| Error::new("E200", 0, format!("unknown function {name}")))
    }
    /// Validate an executable entry without generating code or running it.
    pub fn check_entry(&self, name: &str) -> Result<()> {
        self.0.entry_signature(name).map(drop)
    }
    pub fn interpret(&self, entry: &str) -> Result<String> {
        self.interpret_with_args(entry, &[])
    }
    pub fn interpret_with_args(&self, entry: &str, arguments: &[String]) -> Result<String> {
        self.interpret_with_status(entry, arguments)
            .map(|(text, _)| text)
    }
    /// Interpret an entry without terminating the embedding process.
    /// Only a top-level Process.Status selects a nonzero process status.
    pub fn interpret_with_status(&self, entry: &str, arguments: &[String]) -> Result<(String, u8)> {
        eval::interpret(&self.0, &self.1, entry, arguments)
    }
    pub fn compile(&self, entry: Option<&str>) -> Result<Unit> {
        self.0.native(&self.1, entry)
    }
    pub fn compile_llvm(&self, entry: Option<&str>, target: Option<&str>) -> Result<LlvmUnit> {
        self.compile_llvm_with(
            entry,
            LlvmOptions {
                target,
                ..Default::default()
            },
        )
    }
    pub fn compile_llvm_debug(
        &self,
        entry: Option<&str>,
        target: Option<&str>,
        sources: &Project,
    ) -> Result<LlvmUnit> {
        self.compile_llvm_with(
            entry,
            LlvmOptions {
                target,
                debug_sources: Some(sources),
                ..Default::default()
            },
        )
    }
    pub fn compile_llvm_with(
        &self,
        entry: Option<&str>,
        options: LlvmOptions<'_>,
    ) -> Result<LlvmUnit> {
        llvm::compile(&self.0, &self.1, entry, options)
    }
}

pub fn check(source: &str) -> Result<Vec<Error>> {
    Ok(CheckedProgram::analyze(source)?.0.warnings)
}
pub fn signature(source: &str, name: &str) -> Result<String> {
    CheckedProgram::analyze(source)?.signature(name)
}
pub fn interpret(source: &str, entry: &str) -> Result<String> {
    CheckedProgram::analyze(source)?.interpret(entry)
}
pub fn compile(source: &str, entry: Option<&str>) -> Result<Unit> {
    CheckedProgram::analyze(source)?.compile(entry)
}

pub fn parse_only(source: &str) -> Result<()> {
    parse::parse(source).map(drop)
}
