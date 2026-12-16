//! Kind inference shares constructor variables across mutually dependent
//! declarations. Values, effect rows and type-level naturals are disjoint.
use crate::{
    ast::{Bound, Error, Result},
    solve::generic,
    types::Ty,
    world::World,
};
use std::{collections::BTreeMap as Map, fmt};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Type,
    Row,
    Nat,
    Var(usize),
    Arrow(Box<Kind>, Box<Kind>),
}
use Kind::*;

impl Kind {
    pub fn arrow(self, result: Self) -> Self {
        Arrow(Box::new(self), Box::new(result))
    }
    fn occurs(&self, id: usize) -> bool {
        match self {
            Var(x) => *x == id,
            Arrow(a, b) => a.occurs(id) || b.occurs(id),
            _ => false,
        }
    }
    fn defaulted(self) -> Self {
        match self {
            Var(_) => Type,
            Arrow(x, y) => x.defaulted().arrow(y.defaulted()),
            k => k,
        }
    }
}
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Arrow(x, y) => write!(f, "({x} -> {y})"),
            Var(i) => write!(f, "?k{i}"),
            k => write!(f, "{k:?}"),
        }
    }
}

type Scope = Map<Ty, Kind>;
#[derive(Default)]
struct Solver {
    links: Vec<Option<Kind>>,
    constructors: Map<String, Kind>,
}
impl Solver {
    fn fresh(&mut self) -> Kind {
        let id = self.links.len();
        self.links.push(None);
        Var(id)
    }
    fn resolve(&self, k: &Kind) -> Kind {
        match k {
            Var(i) if let Some(target) = &self.links[*i] => self.resolve(target),
            Arrow(x, y) => self.resolve(x).arrow(self.resolve(y)),
            _ => k.clone(),
        }
    }
    fn unify(&mut self, left: &Kind, right: &Kind, at: usize) -> Result<()> {
        let (a, b) = (self.resolve(left), self.resolve(right));
        match (&a, &b) {
            _ if a == b => Ok(()),
            (Var(i), k) | (k, Var(i)) => {
                if k.occurs(*i) {
                    return Err(Error::new(
                        "E301",
                        at,
                        format!("infinite kind: ?k{i} occurs in {k}"),
                    ));
                }
                self.links[*i] = Some(k.clone());
                Ok(())
            }
            (Arrow(x, y), Arrow(p, q)) => {
                self.unify(x, p, at)?;
                self.unify(y, q, at)
            }
            _ => Err(Error::new(
                "E301",
                at,
                format!("kind mismatch: expected {a}, found {b}"),
            )),
        }
    }

    fn check(
        &mut self,
        w: &World,
        scope: &mut Scope,
        ty: &Ty,
        expected: &Kind,
        at: usize,
    ) -> Result<()> {
        let actual = match ty {
            Ty::Var(_) => scope
                .entry(ty.clone())
                .or_insert_with(|| self.fresh())
                .clone(),
            Ty::Name(n) if generic(n) => {
                let key = Ty::name(n.trim_start_matches('!'));
                scope.entry(key).or_insert_with(|| self.fresh()).clone()
            }
            Ty::Name(n) if n.starts_with('!') => Row,
            Ty::Name(n) if n.parse::<usize>().is_ok() => Nat,
            Ty::Name(n)
                if crate::numeric::Integer::spelling(n)
                    && crate::numeric::Integer::named(n).is_none() =>
            {
                return Err(Error::new(
                    "E301",
                    at,
                    format!(
                        "invalid integer type {n}: expected width 1..65535 without leading zeros"
                    ),
                ));
            }
            Ty::Name(n) => builtin(n)
                .or_else(|| self.constructors.get(n).or_else(|| w.kinds.get(n)).cloned())
                .ok_or_else(|| Error::new("E301", at, format!("unknown type {n}")))?,
            Ty::Fn(a, e, b) => {
                self.check(w, scope, a, &Type, at)?;
                self.check(w, scope, e, &Row, at)?;
                self.check(w, scope, b, &Type, at)?;
                Type
            }
            Ty::Tuple(fields) => {
                for field in fields {
                    self.check(w, scope, field, &Type, at)?
                }
                Type
            }
            Ty::Forall(names, body) => {
                let saved = names
                    .iter()
                    .map(|n| {
                        let t = Ty::name(n);
                        let previous = scope.insert(t.clone(), self.fresh());
                        (t, previous)
                    })
                    .collect::<Vec<_>>();
                self.check(w, scope, body, &Type, at)?;
                for (t, previous) in saved {
                    if let Some(k) = previous {
                        scope.insert(t, k);
                    } else {
                        scope.remove(&t);
                    }
                }
                Type
            }
            Ty::App(h, tail) if h.root().starts_with('!') => {
                self.check(w, scope, h, &Row, at)?;
                self.check(w, scope, tail, &Row, at)?;
                Row
            }
            Ty::App(h, p) if **h == Ty::name("dyn") => {
                w.dynamic(p.root(), at)?;
                Type
            }
            Ty::App(f, x) => {
                let input = self.fresh();
                self.check(w, scope, f, &input.clone().arrow(expected.clone()), at)?;
                self.check(w, scope, x, &input, at)?;
                validate_vector(ty, at)?;
                return Ok(());
            }
            Ty::Hole => return Err(Error::new("E301", at, "unresolved type")),
        };
        self.unify(expected, &actual, at)
    }
}

pub(crate) fn builtin(n: &str) -> Option<Kind> {
    Some(match n {
        "Async.Shared" | "Callback" | "Graph" | "Array" | "Builder" => Type.arrow(Type),
        "Mask" => Nat.arrow(Type),
        "Simd" => Type.arrow(Nat.arrow(Type)),
        "Int" | "UInt" => Nat.arrow(Type),
        _ if crate::numeric::Integer::named(n).is_some() => Type,
        "bool" | "f32" | "f64" | "Text" | "Type" | "NodeId" | "File.Reader" | "File.Writer" => Type,
        _ => return None,
    })
}
fn validate_vector(ty: &Ty, at: usize) -> Result<()> {
    if !matches!(ty.root(), "Simd" | "Mask") {
        return Ok(());
    }
    let args = ty.parts().1;
    if ty.root() == "Simd" {
        if !matches!(
            args[0].root(),
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64"
        ) {
            return Err(Error::new("E301", at, "invalid SIMD element type"));
        }
        if args.len() < 2 {
            return Ok(());
        }
    }
    if !matches!(args.last().unwrap().root().parse::<usize>(), Ok(1..=1024)) {
        return Err(Error::new(
            "E301",
            at,
            "vector width must be a constant in 1..1024",
        ));
    }
    Ok(())
}

impl World {
    pub(crate) fn infer_kinds(&mut self) -> Result<()> {
        let mut s = Solver::default();
        let mut scopes = Map::new();
        for (name, d) in &self.data {
            if builtin(name).is_some() {
                return Err(Error::new("E302", d.head.at, "duplicate builtin type"));
            }
            let mut scope = Scope::new();
            let constructor = d.params.iter().rev().fold(Type, |result, n| {
                let k = s.fresh();
                scope.insert(Ty::name(n), k.clone());
                k.arrow(result)
            });
            scopes.insert(name, scope);
            s.constructors.insert(name.clone(), constructor);
        }
        for (name, d) in &self.data {
            let scope = scopes.get_mut(name).unwrap();
            for field in d.variants.iter().flat_map(|(_, xs)| xs) {
                s.check(self, scope, field, &Type, d.head.at)?;
            }
            if let Some(extra) = scope
                .keys()
                .find(|k| !d.params.iter().any(|p| *k == &Ty::name(p)))
            {
                return Err(Error::new(
                    "E301",
                    d.head.at,
                    format!("undeclared type parameter {extra}"),
                ));
            }
        }
        self.kinds = s
            .constructors
            .iter()
            .map(|(n, k)| (n.clone(), s.resolve(k).defaulted()))
            .collect();
        Ok(())
    }

    /// Instantiate only unconstrained parameters of the executable entry.
    /// No caller can supply a value of a free result type. Unit provides
    /// its empty storage, and an open effect tail needs no extra labels.
    /// Picking a protocol dictionary or a constructor would be observable.
    pub(crate) fn entry_signature(&self, name: &str) -> Result<Ty> {
        let sym = self
            .names
            .get(name)
            .filter(|s| matches!(s.origin, crate::world::Origin::Function))
            .ok_or_else(|| Error::new("E200", 0, format!("unknown entry {name}")))?;
        let at = self.functions[name].head.at;
        if sym.arity != 1 || sym.ty.split(1).0 != [Ty::unit()] {
            return Err(Error::new("E201", at, "entry must take ()"));
        }
        if sym.ty.vars().is_empty() {
            return Ok(sym.ty.clone());
        }
        let ambiguous = |t: &Ty| {
            Error::new(
                "E303",
                at,
                format!(
                    "ambiguous entry parameter {t} in {}. Annotate the result of {name}",
                    sym.signature()
                ),
            )
        };
        if let Some((_, t)) = sym.bounds.iter().find(|(_, t)| !t.vars().is_empty()) {
            return Err(ambiguous(t));
        }
        let mut subst = crate::solve::Subst::new();
        let mut solver = self.solver.isolated();
        sym.rows
            .clone()
            .solve(&mut solver, &Ty::unit(), &Default::default())?;
        let instance = solver.resolve(&sym.ty);
        self.witnesses(&instance, &Default::default(), &mut subst, at)?;
        Ok(solver.resolve(&instance.substitute(&subst)))
    }

    pub(crate) fn witnesses(
        &self,
        t: &Ty,
        protected: &std::collections::BTreeSet<Ty>,
        subst: &mut crate::solve::Subst,
        at: usize,
    ) -> Result<()> {
        let mut s = Solver::default();
        let mut scope = Scope::new();
        s.check(self, &mut scope, t, &Type, at)?;
        for (var, k) in scope {
            if !matches!(var, Ty::Var(_)) || protected.contains(&var) {
                continue;
            }
            let witness = match s.resolve(&k).defaulted() {
                Type => Ty::unit(),
                Row => Ty::pure(),
                kind => {
                    return Err(Error::new(
                        "E303",
                        at,
                        format!("ambiguous {var} of kind {kind} in {t}. Annotate the result type"),
                    ));
                }
            };
            subst.insert(var, witness);
        }
        Ok(())
    }

    pub(crate) fn kind(&self, t: &Ty, expected: &Kind, bounds: &[Bound], at: usize) -> Result<()> {
        let mut s = Solver::default();
        let mut scope = Scope::new();
        for (class, target) in bounds {
            let k = if class == "Num"
                || crate::numeric::sealed(class)
                || crate::world::comparison::sealed(class)
            {
                &Type
            } else {
                &self
                    .protocols
                    .get(class)
                    .ok_or_else(|| Error::new("E303", at, format!("unknown protocol {class}")))?
                    .kind
            };
            s.check(self, &mut scope, target, k, at)?;
        }
        s.check(self, &mut scope, t, expected, at)
    }
}
