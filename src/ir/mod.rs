//! Typed SSA. Recursion is represented by calls, so individual bodies are DAGs.
//! A block argument is defined by the incoming edge. All other cross-block
//! values must dominate their uses. Ownership is explicit after scheduling.
mod borrow;
mod callback;
mod contracts;
mod dictionary;
pub(crate) use dictionary::Dictionary;
mod specialize;
pub(crate) use borrow::Borrows;
mod format;
mod fusion;
mod local_calls;
mod lower;
mod rewrite;
pub(crate) use lower::free_names;
mod ownership;
mod poly;
pub(crate) use poly::{Adapters, Indirect};
mod verify;
use crate::{ast::*, types::Ty, world::*};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

pub type Reg = usize;
pub type Label = usize;
#[derive(Clone, Debug, Default)]
pub struct Module {
    producers: std::sync::OnceLock<Result<crate::representation::Constructors>>,
    pub bodies: Map<String, FunctionIr>,
    constant: bool,
    pub(crate) reuse_nodes: bool,
}
#[derive(Clone, Debug)]
pub struct FunctionIr {
    pub required_tails: Set<Reg>,
    /// Registers instantiated locally or by a nested closure.
    pub schemes: Set<Reg>,
    pub bindings: Map<(Label, usize), Vec<DebugBinding>>,
    pub signature: Ty,
    pub arity: usize,
    pub result: Ty,
    pub types: Vec<Ty>,
    pub blocks: Vec<Block>,
    pub at: usize,
}
#[derive(Clone, Debug)]
pub struct DebugBinding {
    pub name: String,
    pub reg: Reg,
    pub at: usize,
}
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub params: Vec<Reg>,
    pub discard: Vec<Reg>,
    pub code: Vec<Instruction>,
    pub end: End,
}
#[derive(Clone, Debug)]
pub struct Instruction {
    pub at: usize,
    pub dst: Reg,
    pub op: Op,
    pub args: Vec<Operand>,
    pub unused: bool,
}
#[derive(Debug, Clone, Copy)]
pub enum Operand {
    Take(Reg),
    Dup(Reg),
}
impl Operand {
    pub fn reg(self) -> Reg {
        match self {
            Self::Take(i) | Self::Dup(i) => i,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Op {
    Literal(String),
    Tuple,
    Array,
    Vector,
    Binary(String),
    Project(Option<String>, usize),
    Construct {
        tag: String,
        reuse: Option<Operand>,
    },
    Closure(String),
    /// Call a lifted lambda with its captures preceding its explicit parameters.
    Invoke(String),
    /// Identity at run time. Only the statically permitted effects change.
    Widen,
    Instantiate,
    /// Package an evaluated data value for a quantified parameter.
    Quantify,
    Direct(Callee),
    Partial(Callee),
    Apply,
    Pack(Dictionary),
    TypeName,
}
#[derive(Clone, Debug)]
pub struct Callee {
    pub name: String,
    pub signature: Ty,
    pub evidence: Evidence,
}
#[derive(Clone, Debug)]
pub enum Evidence {
    Ordinary,
    Static(String),
    Parameter(String),
    Dynamic(String),
}
impl Callee {
    /// Before specialization only ordinary calls and selected instances
    /// have a body whose borrow summary and input layouts are known.
    pub(crate) fn static_target(&self) -> Option<&str> {
        match &self.evidence {
            Evidence::Ordinary => Some(&self.name),
            Evidence::Static(key) => Some(key),
            Evidence::Parameter(_) | Evidence::Dynamic(_) => None,
        }
    }

    /// A parameter may become a static instance at a particular use.
    /// Calls through an existential dictionary never have a fixed target.
    pub(crate) fn specialized_target(&self, w: &World, signature: &Ty) -> Option<String> {
        match &self.evidence {
            Evidence::Parameter(class) if !signature.dynamic_receiver(class) => {
                w.method(&self.name, signature)
            }
            _ => self.static_target().map(str::to_owned),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum End {
    #[default]
    Unset,
    Fail,
    Return(Operand),
    Jump(Edge),
    Branch(Test, Operand, Edge, Edge),
}
#[derive(Clone, Debug)]
pub enum Test {
    True,
    Literal(String),
    Tag(String),
}
#[derive(Clone, Debug)]
pub struct Edge {
    pub target: Label,
    pub args: Vec<Operand>,
    pub drops: Vec<Reg>,
}
impl Edge {
    fn new(target: Label, args: Vec<Reg>) -> Self {
        Self {
            target,
            args: args.into_iter().map(Operand::Take).collect(),
            drops: vec![],
        }
    }
}
fn invalid(at: usize, msg: impl Into<String>) -> Error {
    Error::new("E610", at, msg)
}
impl Instruction {
    pub(crate) fn publishes_scheme(&self, body: &FunctionIr) -> bool {
        matches!(self.op, Op::Project(..) | Op::Apply | Op::Direct(_))
            && matches!(body.types[self.dst], Ty::Forall(..))
    }

    pub(crate) fn has_quantified_fields(&self, w: &World, owner: &Ty) -> bool {
        match (&self.op, owner) {
            (Op::Tuple, Ty::Tuple(fs)) => fs.iter().any(|f| matches!(f, Ty::Forall(..))),
            (Op::Construct { tag, .. }, _) => w.names.get(tag).is_some_and(|s| s.ty.quantified()),
            _ => false,
        }
    }

    /// Only product construction has a persistent per-field dictionary.
    /// Use the instantiated owner to substitute external parameters first.
    pub(crate) fn quantified_fields(&self, w: &World, owner: &Ty) -> Result<Vec<(usize, Ty)>> {
        if !self.has_quantified_fields(w, owner) {
            return Ok(vec![]);
        }
        let tag = match &self.op {
            Op::Construct { tag, .. } => Some(tag.as_str()),
            _ => None,
        };
        let fields = fields(w, owner, tag, self.at)?;
        Ok(fields
            .into_iter()
            .enumerate()
            .filter(|(_, x)| matches!(x, Ty::Forall(..)))
            .collect())
    }
}

fn fields(w: &World, t: &Ty, tag: Option<&str>, at: usize) -> Result<Vec<Ty>> {
    if let Some(tag) = tag {
        w.constructor_fields(t, tag, at)
    } else if let Ty::Tuple(xs) = t {
        Ok(xs.clone())
    } else {
        Err(invalid(at, "expected tuple"))
    }
}
impl Module {
    /// Give first-class intrinsics the same saturated entry ABI as functions.
    pub fn intrinsic(&self, w: &World, key: &str, sig: &Ty, at: usize) -> Result<FunctionIr> {
        let sym = &w.names[key];
        let arity = sym.arity;
        let (mut types, result) = sig.split(arity);
        types.push(result.clone());
        let op = match sym.origin {
            Origin::Constructor(_) => Op::Construct {
                tag: key.into(),
                reuse: None,
            },
            Origin::Builtin => Op::Direct(Callee {
                name: key.into(),
                signature: sig.clone(),
                evidence: Evidence::Ordinary,
            }),
            _ => return Err(invalid(at, "expected intrinsic")),
        };
        let instruction = Instruction {
            dst: arity,
            op,
            at,
            args: (0..arity).map(Operand::Take).collect(),
            unused: false,
        };
        let block = Block {
            params: (0..arity).collect(),
            discard: vec![],
            code: vec![instruction],
            end: End::Return(Operand::Take(arity)),
        };
        let mut body = FunctionIr {
            required_tails: Set::new(),
            schemes: Set::new(),
            bindings: Map::new(),
            signature: sig.clone(),
            arity,
            result,
            types,
            blocks: vec![block],
            at,
        };
        ownership::schedule(&mut body, w, true)?;
        verify::verify(&body, w, self)?;
        Ok(body)
    }
    pub fn lower(w: &World) -> Result<Self> {
        Self::lower_with_reuse(w, true)
    }
    pub fn lower_with_reuse(w: &World, reuse: bool) -> Result<Self> {
        let mut module = Self::compile_with(w, &[], reuse)?;
        contracts::check(w, &mut module)?;
        Ok(module)
    }
    pub(crate) fn compile(w: &World, constants: &[&Expr]) -> Result<Self> {
        Self::compile_with(w, constants, true)
    }
    fn compile_with(w: &World, constants: &[&Expr], reuse: bool) -> Result<Self> {
        let mut module = Self {
            constant: !constants.is_empty(),
            reuse_nodes: reuse,
            ..Self::default()
        };
        for (key, f) in &w.functions {
            if let Body::Arms(arms) = &f.body {
                lower::compile(
                    &mut module,
                    w,
                    key,
                    &w.names[key].ty,
                    arms,
                    Default::default(),
                    f.head.at,
                )?;
            }
        }
        for (index, expr) in constants.iter().enumerate() {
            let sig = Ty::unit().arrow(Ty::pure(), expr.ty.clone());
            let arm = Arm {
                args: vec![Pat::Tuple(vec![])],
                guard: None,
                body: (*expr).clone(),
            };
            lower::compile(
                &mut module,
                w,
                &format!("#constant{index}"),
                &sig,
                &[arm],
                Default::default(),
                expr.at,
            )?;
        }
        local_calls::resolve_returns(w, &mut module);
        if !module.constant {
            fusion::list_folds(&mut module);
        }
        for body in module.bodies.values_mut() {
            if !module.constant {
                fusion::ranges(body);
            }
            ownership::schedule(body, w, reuse)?;
        }
        for (name, body) in &module.bodies {
            verify::verify(body, w, &module).map_err(|mut e| {
                e.message = format!("in {name}: {}", e.message);
                e
            })?;
        }
        Ok(module)
    }
}
#[cfg(test)]
mod tests;
