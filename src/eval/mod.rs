mod arithmetic;
mod builtins;
mod constants;
#[path = "../../runtime/deflate.rs"]
mod deflate;
mod display;
mod execute;
#[path = "../../runtime/locales_core.rs"]
mod locales_core;
mod parallel;
mod profile;
#[cfg(test)]
mod reference;
mod scalar;
pub use execute::interpret;
#[cfg(test)]
use reference::reference;
mod text;
#[path = "../../runtime/unicode_core.rs"]
mod unicode_core;
mod value;
#[path = "../../runtime/zones_core.rs"]
mod zones_core;
use crate::{ast::*, types::Ty, world::*};
use std::{collections::BTreeMap, sync::Arc};
use value::Target;
pub(crate) use value::Value;

pub(crate) trait SyntaxHost {
    fn construct(&mut self, op: &str, args: &[Value], at: usize) -> Result<Value>;
}

pub(crate) fn expand_macro(
    world: &World,
    module: &crate::ir::Module,
    host: &mut dyn SyntaxHost,
    name: &str,
    args: &[Expr],
    at: usize,
) -> Result<Expr> {
    let inputs = args
        .iter()
        .map(|e| Value::Syntax(Arc::new(e.clone())))
        .collect();
    let value = invoke_macro(world, module, host, name, inputs, at)?;
    match value {
        Value::Syntax(e) => Ok(Arc::unwrap_or_clone(e)),
        _ => Err(Error::new(
            "E502",
            at,
            "macro did not return expression syntax",
        )),
    }
}
pub(crate) fn invoke_macro(
    world: &World,
    module: &crate::ir::Module,
    host: &mut dyn SyntaxHost,
    name: &str,
    inputs: Vec<Value>,
    at: usize,
) -> Result<Value> {
    let mut machine = Machine::new(world, true);
    machine.syntax = Some(host);
    machine.profile = Some(Box::default());
    machine.module = Some(module);
    execute::macro_value(&mut machine, name, inputs, at)
        .map_err(|err| machine.profile.as_ref().unwrap().report(err))
}
#[cfg(test)]
type Env = BTreeMap<String, Value>;
enum Exit {
    Error(Error),
    #[cfg(test)]
    Return(Value),
}
type Flow<T> = std::result::Result<T, Exit>;
fn fault(at: usize, message: &str) -> Exit {
    Exit::Error(Error::new("E504", at, message))
}
fn finish(v: Flow<Value>) -> Result<Value> {
    match v {
        Ok(v) => Ok(v),
        #[cfg(test)]
        Err(Exit::Return(v)) => Ok(v),
        Err(Exit::Error(e)) => Err(e),
    }
}
// Ordinary returns close sockets inside the Eidos scope. Interpreter
// faults (including exhausted fuel) must also release all pending sockets.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct OpenSockets(Vec<usize>);
#[cfg(not(target_arch = "wasm32"))]
impl Drop for OpenSockets {
    fn drop(&mut self) {
        for handle in self.0.drain(..).rev() {
            crate::net::close(handle);
        }
    }
}

struct Machine<'a> {
    #[cfg(not(target_arch = "wasm32"))]
    sockets: OpenSockets,
    profile: Option<Box<profile::Profile>>,
    syntax: Option<&'a mut dyn SyntaxHost>,
    arguments: &'a [String],
    world: &'a World,
    module: Option<&'a crate::ir::Module>,
    constant: bool,
    fuel: usize,
    depth: usize,
    callbacks: Arc<std::sync::Mutex<crate::registry::Registry<Value>>>,
    output: Arc<std::sync::Mutex<String>>,
    failure: Arc<std::sync::OnceLock<Error>>,
}
pub use constants::fold as constants;
const CONSTANT_STEPS: usize = 100_000;
const EVALUATION_DEPTH: usize = 96;

impl<'a> Machine<'a> {
    fn new(world: &'a World, constant: bool) -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            sockets: Default::default(),
            profile: None,
            syntax: None,
            arguments: &[],
            world,
            module: None,
            constant,
            fuel: if constant { CONSTANT_STEPS } else { 50_000_000 },
            depth: 0,
            callbacks: Default::default(),
            output: Default::default(),
            failure: Default::default(),
        }
    }
    fn step_budget(&mut self, at: usize, n: usize) -> Flow<()> {
        self.fuel = self.fuel.checked_sub(n).ok_or_else(|| {
            let message = if self.constant {
                format!("evaluation budget exhausted after {} of {CONSTANT_STEPS} steps (requested {n})", CONSTANT_STEPS-self.fuel)
            } else {
                "evaluation budget exhausted".into()
            };
            Exit::Error(Error::new("E503",at,message))
        })?;
        Ok(())
    }
    fn apply(&mut self, callee: Value, arg: Value, at: usize, _t: &Ty) -> Flow<Value> {
        let Value::Function(target, mut args) = callee else {
            return Err(fault(at, "expected function"));
        };
        args.push(arg);
        match target {
            Target::Code(code) => self.invoke_code(code, args, at),
            #[cfg(test)]
            target => {
                let arity = match &target {
                    Target::Code(_) => unreachable!(),
                    Target::Anonymous(a, _) => a[0].args.len(),
                    Target::Global(n) if n == "#map_array" => 2,
                    Target::Global(n) => self.world.names[n].arity,
                };
                if args.len() < arity {
                    return Ok(Value::Function(target, args));
                }
                self.invoke(target, args, at, _t)
            }
        }
    }
}
fn width(t: &Ty, at: usize) -> Flow<usize> {
    t.parts()
        .1
        .last()
        .and_then(|n| n.root().parse().ok())
        .ok_or_else(|| fault(at, "unknown vector width"))
}
