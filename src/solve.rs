use crate::{ast::*, types::Ty};
use std::collections::{BTreeMap, BTreeSet};
pub type Subst = BTreeMap<Ty, Ty>;
pub fn generic(n: &str) -> bool {
    let n = n.strip_prefix('!').unwrap_or(n);
    n.starts_with(|c: char| c.is_ascii_lowercase())
        && !matches!(
            n,
            "i8" | "u8"
                | "i16"
                | "u16"
                | "i32"
                | "u32"
                | "i64"
                | "u64"
                | "isize"
                | "usize"
                | "bool"
                | "f32"
                | "f64"
                | "dyn"
        )
}
impl Ty {
    /// Transform only free parameters. A forall introduces a distinct scope
    /// even when it uses the same spelling as an enclosing declaration.
    pub fn map_parameters(&self, replace: &mut impl FnMut(&str) -> Ty) -> Ty {
        fn walk(t: &Ty, bound: &BTreeSet<String>, replace: &mut impl FnMut(&str) -> Ty) -> Ty {
            t.transform(&mut |part| match part {
                Ty::Forall(names, body) => {
                    let mut nested = bound.clone();
                    nested.extend(names.iter().cloned());
                    Some(Ty::Forall(
                        names.clone(),
                        Box::new(walk(body, &nested, replace)),
                    ))
                }
                Ty::Name(n) if generic(n) && !bound.contains(n.trim_start_matches('!')) => {
                    Some(replace(n))
                }
                _ => None,
            })
        }
        walk(self, &BTreeSet::new(), replace)
    }
    /// Keep the nesting and arity of each quantifier while ignoring the
    /// spelling of bound names. Free parameters have already been numbered.
    pub(crate) fn canonical_binders(&self) -> Ty {
        fn walk(ty: &Ty, scope: &BTreeMap<String, String>, depth: usize) -> Ty {
            ty.transform(&mut |t| match t {
                Ty::Forall(names, body) => {
                    let mut nested = scope.clone();
                    let binders = names
                        .iter()
                        .enumerate()
                        .map(|(index, name)| {
                            let key = format!("#bound.{depth}.{index}");
                            nested.insert(name.clone(), key.clone());
                            key
                        })
                        .collect();
                    Some(Ty::Forall(
                        binders,
                        Box::new(walk(body, &nested, depth + 1)),
                    ))
                }
                Ty::Name(name) => scope.get(name.trim_start_matches('!')).map(Ty::name),
                _ => None,
            })
        }
        walk(self, &BTreeMap::new(), 0)
    }

    pub(crate) fn alpha_equivalent(&self, other: &Ty) -> bool {
        self == other
            || self.quantified()
                && other.quantified()
                && self.canonical_binders() == other.canonical_binders()
    }

    pub(crate) fn quantified(&self) -> bool {
        match self {
            Self::Forall(..) => true,
            Self::Fn(a, e, b) => a.quantified() || e.quantified() || b.quantified(),
            Self::App(a, b) => a.quantified() || b.quantified(),
            Self::Tuple(fields) => fields.iter().any(Self::quantified),
            _ => false,
        }
    }
    pub fn contains(&self, t: &Ty) -> bool {
        if self == t {
            return true;
        }
        match self {
            Ty::Fn(a, e, b) => a.contains(t) || e.contains(t) || b.contains(t),
            Ty::App(a, b) => a.contains(t) || b.contains(t),
            Ty::Forall(_, x) => x.contains(t),
            Ty::Tuple(xs) => xs.iter().any(|x| x.contains(t)),
            _ => false,
        }
    }
    /// Substitute nominal parameters without capturing a quantifier that
    /// happens to use the same spelling inside a field.
    pub(crate) fn field_type(&self, params: &Subst) -> Ty {
        if params.is_empty() {
            return self.clone();
        }
        self.map_parameters(&mut |n| {
            let key = Ty::name(n.trim_start_matches('!'));
            params.get(&key).cloned().unwrap_or_else(|| Ty::name(n))
        })
    }
    pub fn substitute(&self, m: &Subst) -> Ty {
        self.transform(&mut |t| m.get(t).cloned())
    }
    pub fn vars(&self) -> BTreeSet<Ty> {
        let mut vs = BTreeSet::new();
        self.transform(&mut |x| {
            if matches!(x, Ty::Var(_)) {
                vs.insert(x.clone());
            }
            None
        });
        vs
    }
}

#[derive(Clone, Default)]
pub struct Solver {
    next: u32,
    pub links: Subst,
}

// A completed inference group can be replayed after earlier declarations
// have consumed a different number of fresh variables.
pub(crate) struct Fragment {
    start: u32,
    end: u32,
    links: Subst,
}
impl Solver {
    pub fn checkpoint(&self) -> u32 {
        self.next
    }
    pub fn fragment(&self, start: u32) -> Fragment {
        let links = self
            .links
            .range((
                std::ops::Bound::Excluded(Ty::Var(start)),
                std::ops::Bound::Included(Ty::Var(self.next)),
            ))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Fragment {
            start,
            end: self.next,
            links,
        }
    }
    pub fn replay(&mut self, fragment: &Fragment) -> Subst {
        if self.next == fragment.start {
            self.next = fragment.end;
            self.links.extend(fragment.links.clone());
            return Subst::new();
        }
        let rename = (fragment.start..fragment.end)
            .map(|n| (Ty::Var(n + 1), self.fresh()))
            .collect::<Subst>();
        for (key, value) in &fragment.links {
            self.links
                .insert(rename[key].clone(), value.substitute(&rename));
        }
        rename
    }
    /// Match already resolved inputs without copying the program's substitution table.
    pub fn isolated(&self) -> Self {
        Self {
            next: self.next,
            links: Subst::new(),
        }
    }

    pub fn fresh(&mut self) -> Ty {
        self.next += 1;
        Ty::Var(self.next)
    }
    pub fn named(&mut self, ty: &Ty, env: &mut Subst) -> Ty {
        ty.map_parameters(&mut |n| {
            env.entry(Ty::name(n.trim_start_matches('!')))
                .or_insert_with(|| self.fresh())
                .clone()
        })
    }
    /// Skolemize only the declared binders. The probe starts with resolved
    /// inputs, and its substitutions are committed only after the escape check.
    pub fn check_argument(
        &mut self,
        expected: &Ty,
        actual: &Ty,
        fixed: BTreeSet<Ty>,
        at: usize,
    ) -> Result<()> {
        self.check_scheme(expected, actual, fixed, at, Self::accept)
    }
    fn check_scheme(
        &mut self,
        expected: &Ty,
        actual: &Ty,
        mut fixed: BTreeSet<Ty>,
        at: usize,
        compare: fn(&mut Solver, &Ty, &Ty, usize) -> Result<()>,
    ) -> Result<()> {
        let expected = self.resolve(expected);
        let actual = self.resolve(actual);
        let Ty::Forall(names, body) = &expected else {
            return self.unify(&expected, &actual, at);
        };
        fixed.extend(expected.vars());
        let mut probe = self.isolated();
        let mut restore = Subst::new();
        let mut binders = Subst::new();
        for name in names {
            let variable = probe.fresh();
            let rigid = Ty::name(format!("#rigid{variable}"));
            restore.insert(rigid.clone(), variable);
            binders.insert(Ty::name(name), rigid);
        }
        let required = probe.named(body, &mut binders);
        let supplied = if let Ty::Forall(other, inner) = &actual {
            if names.len() != other.len() {
                return Err(Error::new("E303", at, "different quantifier arities"));
            }
            let mut renamed = other
                .iter()
                .zip(names)
                .map(|(a, b)| (Ty::name(a), binders[&Ty::name(b)].clone()))
                .collect();
            probe.named(inner, &mut renamed)
        } else {
            actual.clone()
        };
        compare(&mut probe, &required, &supplied, at).map_err(|_| {
            Error::new(
                "E303",
                at,
                format!("expected a value valid for every type in {expected}, found {actual}"),
            )
        })?;
        for var in fixed {
            let resolved = probe.resolve(&self.resolve(&var));
            if restore.keys().any(|rigid| resolved.contains(rigid)) {
                return Err(Error::new(
                    "E303",
                    at,
                    format!("quantified type escapes {expected}"),
                ));
            }
        }
        self.next = probe.next;
        self.links.extend(
            probe
                .links
                .into_iter()
                .map(|(k, v)| (k, v.substitute(&restore))),
        );
        Ok(())
    }
    pub fn instantiate(
        &mut self,
        ty: &Ty,
        bounds: &[Bound],
        fixed: &BTreeSet<Ty>,
    ) -> (Ty, Vec<Bound>) {
        let mut m = Subst::new();
        for t in std::iter::once(ty).chain(bounds.iter().map(|b| &b.1)) {
            for x in t.vars().difference(fixed) {
                m.entry(x.clone()).or_insert_with(|| self.fresh());
            }
        }
        (
            ty.substitute(&m),
            bounds
                .iter()
                .map(|(n, t)| (n.clone(), t.substitute(&m)))
                .collect(),
        )
    }
    pub fn resolve(&self, t: &Ty) -> Ty {
        t.transform(&mut |x| {
            if let Ty::App(h, tail) = x
                && h.root().starts_with('!')
            {
                let mut r = crate::effects::Effects::default();
                r.add(&self.resolve(h));
                r.add(&self.resolve(tail));
                return Some(r.term());
            }
            self.links.get(x).map(|y| self.resolve(y))
        })
    }
    pub fn unify(&mut self, a: &Ty, b: &Ty, at: usize) -> Result<()> {
        let mut unions = Vec::new();
        self.unify_parts(a, b, at, &mut unions)?;
        self.unify_unions(unions, at)
    }

    fn unify_parts(&mut self, a: &Ty, b: &Ty, at: usize, unions: &mut Vec<(Ty, Ty)>) -> Result<()> {
        let (a, b) = (self.resolve(a), self.resolve(b));
        if a == b {
            return Ok(());
        }
        match (&a, &b) {
            (v @ Ty::Var(_), t) | (t, v @ Ty::Var(_)) => {
                if t.quantified() {
                    return Err(Error::new("E303", at, "type variables require monotypes"));
                }
                if t.contains(v) {
                    return Err(Error::new("E202", at, "infinite type"));
                }
                self.links.insert(v.clone(), t.clone());
                Ok(())
            }
            (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => xs
                .iter()
                .zip(ys)
                .try_for_each(|(x, y)| self.unify_parts(x, y, at, unions)),
            (Ty::App(f, x), Ty::App(g, y)) => {
                self.unify_parts(f, g, at, unions)?;
                self.unify_parts(x, y, at, unions)
            }
            (Ty::Fn(x, e, r), Ty::Fn(y, d, s)) => {
                self.unify_parts(x, y, at, unions)?;
                // A later parameter may determine each constituent of
                // an earlier union. Match the complete signature first.
                let multiple = |row: &Ty| matches!(row, Ty::App(h,_) if matches!(**h,Ty::App(..)));
                if multiple(e) || multiple(d) {
                    unions.push((*e.clone(), *d.clone()));
                } else {
                    self.unify_rows(e, d, at)?;
                }
                self.unify_parts(r, s, at, unions)
            }
            // Instantiation or generalization requires an explicit boundary.
            // Structural unification cannot change a field's representation.
            (Ty::Forall(..), Ty::Forall(..)) => {
                self.check_scheme(&a, &b, BTreeSet::new(), at, Self::unify)
            }
            (Ty::Forall(..), _) | (_, Ty::Forall(..)) => Err(Error::new(
                "E303",
                at,
                format!("cannot equate a quantified type with a monotype: {a} and {b}"),
            )),
            _ => Err(Error::new(
                if a.root().starts_with('!') {
                    "E304"
                } else {
                    "E202"
                },
                at,
                format!(
                    "expected {a}, found {b}{}",
                    if matches!(a, Ty::Tuple(_)) || matches!(b, Ty::Tuple(_)) {
                        " (use f((x, y)) for a tuple, f(x, y) for two inputs)"
                    } else {
                        ""
                    }
                ),
            )),
        }
    }
    pub fn ensure_generic(&self, map: &Subst, at: usize) -> Result<()> {
        let mut seen = BTreeSet::new();
        for (name, x) in map {
            let t = self.resolve(x);
            if !matches!(t, Ty::Var(_)) || !seen.insert(t.clone()) {
                return Err(Error::new(
                    "E303",
                    at,
                    format!("generic parameter {name} restricted to {t}"),
                ));
            }
        }
        Ok(())
    }
}
