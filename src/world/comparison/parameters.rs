//! Structural equality depends on the arguments that reach stored fields.
//! Track whether every path to a parameter ends in tail position. Either
//! fact can change as a mutual dependency is discovered.
use super::*;

type Occurrence = (usize, Ty, bool);
type Parameter = (usize, usize);

pub(crate) struct Profile {
    pub template: Ty,
    pub stored: Vec<(Ty, bool)>,
}

// A recursive edge can change the type at which a constructor is applied.
// Until that constructor is known, checking f(a) once cannot establish
// equality of f(f(a)), nor can we assume that f stores its argument.
pub(super) fn open_recursion(w: &World, root: &Ty, at: usize) -> Result<bool> {
    if root.vars().is_empty() || abstract_type(w, root, &mut vec![]).is_some() {
        return Ok(false);
    }
    let mut pending = vec![root.clone()];
    let mut visited = BTreeSet::new();
    while let Some(t) = pending.pop() {
        if !visited.insert(t.clone()) {
            continue;
        }
        if t.root() == root.root() && t != *root {
            // A constant substitution (or permutation of arguments) can
            // still be enumerated. Only growth needs deferred evidence.
            let args = root.parts().1;
            if t.parts()
                .1
                .iter()
                .any(|arg| !args.contains(arg) && args.iter().any(|old| arg.contains(old)))
            {
                return Ok(true);
            }
        }
        if !t.within_resolution_budget() {
            return Err(Error::new(
                "E303",
                at,
                format!("unbounded structural equality for {root}"),
            ));
        }
        if let Ty::Tuple(fields) = t {
            pending.extend(fields);
        } else if t.root() == "Array" {
            pending.push(t.parts().1[0].clone());
        } else if w.data.contains_key(t.root()) {
            if t != *root
                && w.data[t.root()].recursive
                && let Some(p) = profile(w, &t)
            {
                pending.extend(p.stored.into_iter().map(|(arg, _)| arg));
                continue;
            }
            for (_, fields) in crate::representation::variants(&w.layouts(), &t, at)? {
                pending.extend(fields);
            }
        }
    }
    Ok(false)
}

/// Keep constructor structure, but give every argument of kind Type its
/// own local index. Nest(Result(Text),i32) thus has two independent slots.
/// A variable in constructor position still requires ordinary inference.
fn abstract_type(w: &World, t: &Ty, args: &mut Vec<Ty>) -> Option<Ty> {
    let n = t.root();
    let mut kind = w
        .kinds
        .get(n)
        .cloned()
        .or_else(|| crate::kind::builtin(n))?;
    let mut head = Ty::name(n);
    for arg in t.parts().1 {
        let Kind::Arrow(input, rest) = kind else {
            return None;
        };
        let parameter = match *input {
            Kind::Type => {
                let slot = Ty::Var(args.len() as u32);
                args.push(arg.clone());
                slot
            }
            Kind::Arrow(..) => abstract_type(w, arg, args)?,
            _ if arg.vars().is_empty() => arg.clone(),
            _ => return None,
        };
        head = head.app(parameter);
        kind = *rest;
    }
    Some(head)
}

#[derive(Default)]
struct Requirements {
    active: Map<Ty, usize>,
    pending: Vec<Occurrence>,
    required: Map<Parameter, bool>,
    uses: Map<Parameter, Vec<Occurrence>>,
}

impl Requirements {
    fn visit(&mut self, w: &World, key: &Ty) -> Option<usize> {
        if let Some(&id) = self.active.get(key) {
            return Some(id);
        }
        if !key.within_resolution_budget() {
            return None;
        }
        let id = self.active.len();
        self.active.insert(key.clone(), id);
        // Variables here index this declaration's slots, independently
        // of the caller's solver and the spelling of its binders.
        let data = &w.data[key.root()];
        let layout = crate::representation::FieldLayout::new(data, key);
        for (_, fields) in &data.variants {
            let last = fields.len();
            let types = layout.fields(&w.layouts(), fields);
            self.pending.extend(
                types
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| (id, t, data.recursive && i + 1 == last)),
            );
        }
        Some(id)
    }

    fn require(&mut self, key: Parameter, tail: bool) {
        // The only transitions are unseen -> tail -> non-tail, or
        // unseen -> non-tail. Revisit a use on each strict change.
        if let Some(&previous) = self.required.get(&key)
            && (!previous || tail)
        {
            return;
        }
        self.required.insert(key, tail);
        if let Some(uses) = self.uses.get(&key) {
            self.pending.extend(
                uses.iter()
                    .map(|(owner, t, last)| (*owner, t.clone(), *last && tail)),
            );
        }
    }

    fn application(&mut self, w: &World, (owner, t, last): Occurrence) -> Option<()> {
        let mut args = vec![];
        let shape = abstract_type(w, &t, &mut args)?;
        let id = self.visit(w, &shape)?;
        for (i, arg) in args.into_iter().enumerate() {
            let key = (id, i);
            if let Some(&tail) = self.required.get(&key) {
                self.pending.push((owner, arg.clone(), last && tail));
            }
            self.uses.entry(key).or_default().push((owner, arg, last));
        }
        Some(())
    }
}

pub(crate) fn profile(world: &World, ty: &Ty) -> Option<Profile> {
    let mut state = Requirements::default();
    let mut args = vec![];
    let shape = abstract_type(world, ty, &mut args)?;
    let root = state.visit(world, &shape)?;
    while let Some((owner, t, tail)) = state.pending.pop() {
        if let Ty::Tuple(xs) = t {
            state
                .pending
                .extend(xs.into_iter().map(|x| (owner, x, false)));
        } else if let Ty::Var(i) = t {
            state.require((owner, i as usize), tail);
        } else if !scalar(&t) {
            match t.root() {
                "Simd" | "Mask" | "NodeId" => {}
                "Array" => state.pending.push((owner, t.parts().1[0].clone(), false)),
                n if world.data.contains_key(n) => state.application(world, (owner, t, tail))?,
                _ => return None,
            }
        }
    }
    let stored = args
        .into_iter()
        .enumerate()
        .filter_map(|(i, t)| state.required.get(&(root, i)).map(|&tail| (t, tail)))
        .collect();
    let template = shape.transform(&mut |x| matches!(x, Ty::Var(_)).then(Ty::unit));
    Some(Profile { template, stored })
}
