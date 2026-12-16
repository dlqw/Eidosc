//! Expose a known callback to local call elimination. Parameters name
//! already evaluated registers, so duplicating a use cannot repeat effects.
use super::*;
use crate::solve::Solver;

struct Plan {
    arms: Vec<Arm>,
    output: Ty,
    joins: bool,
}

impl Builder<'_> {
    pub(super) fn consumer(
        &mut self,
        call: &Callee,
        args: &[Reg],
        at: usize,
    ) -> Result<Option<Reg>> {
        let Some(plan) = self.plan(call, args, at)? else {
            return Ok(None);
        };
        self.inlining = true;
        let result = self.expand(plan, args);
        self.inlining = false;
        result.map(Some)
    }

    fn plan(&self, call: &Callee, args: &[Reg], at: usize) -> Result<Option<Plan>> {
        if self.inlining || !args.iter().any(|r| self.callbacks.contains(r)) {
            return Ok(None);
        }
        let target = match &call.evidence {
            Evidence::Ordinary => &call.name,
            Evidence::Static(key)
                if verify::evidence_arity(self.w, call, None) == Some(args.len()) =>
            {
                key
            }
            _ => return Ok(None),
        };
        let Some(fun) = self.w.functions.get(target) else {
            return Ok(None);
        };
        let Body::Arms(arms) = &fun.body else {
            return Ok(None);
        };
        if self.name == target
            || fun.head.has("tailrec")
            || fun.head.has("requireSimd")
            || call.signature.quantified()
        {
            return Ok(None);
        }
        let (inputs, output) = call.signature.split(args.len());
        if args
            .iter()
            .zip(inputs)
            .any(|(&r, ty)| self.body.types[r] != ty || self.body.schemes.contains(&r))
        {
            return Ok(None);
        }
        let mut uses = Uses::default();
        for arm in arms {
            if !uses.inspect(arm, target, args, &self.callbacks) {
                return Ok(None);
            }
        }
        if !uses.applied && uses.referenced {
            return Ok(None);
        }
        let mut solver = self.w.solver.isolated();
        let declared = &self.w.names[target].ty;
        if solver
            .unify(declared, &call.signature, fun.head.at)
            .is_err()
            || solver.resolve(declared) != call.signature
            || arms.iter().any(|a| solver.resolve(&a.body.ty) != output)
        {
            return Ok(None);
        }
        let mut arms = arms.clone();
        for arm in &mut arms {
            for expr in arm.guard.iter_mut().chain([&mut arm.body]) {
                specialize(expr, &solver, fun.head.source.map(|_| at))?;
            }
        }
        Ok(Some(Plan {
            joins: uses.propagates || arms.len() > 1 || !arms[0].args.iter().all(Pat::irrefutable),
            arms,
            output,
        }))
    }

    fn expand(&mut self, plan: Plan, args: &[Reg]) -> Result<Reg> {
        if !plan.joins {
            let mut env = Scope::new();
            let arm = &plan.arms[0];
            for (p, &r) in arm.args.iter().zip(args) {
                self.pattern(p, r, &mut env, self.current, arm.body.at)?;
            }
            return self.expr(&arm.body, &env);
        }
        // Branch results and early returns target the consumer's continuation,
        // never the enclosing function's return terminator.
        let join = self.block();
        let result = self.param(join, plan.output);
        self.continuation = Some((join, result));
        self.arms(&plan.arms, args, &Scope::new())?;
        self.continuation = None;
        self.current = join;
        Ok(result)
    }
}

#[derive(Default)]
struct Uses {
    nodes: usize,
    applied: bool,
    referenced: bool,
    propagates: bool,
}

impl Uses {
    fn inspect(&mut self, arm: &Arm, name: &str, args: &[Reg], known: &Known) -> bool {
        // Bound duplication per call, including wide tuples and arrays.
        const MAX_NODES: usize = 64;
        let callbacks = arm
            .args
            .iter()
            .zip(args)
            .filter_map(|(p, r)| match p {
                Pat::Bind(n) if known.contains(r) => Some(n),
                _ => None,
            })
            .collect::<Set<_>>();
        let mut pending = arm.guard.iter().chain([&arm.body]).collect::<Vec<_>>();
        while let Some(e) = pending.pop() {
            self.nodes += 1;
            if self.nodes > MAX_NODES || e.ty.quantified() {
                return false;
            }
            match &e.node {
                Node::Try(_) => self.propagates = true,
                Node::Lambda(_) | Node::Unsafe(_) => return false,
                Node::Var(n) if n == name => return false,
                Node::Var(n) if callbacks.contains(n) => self.referenced = true,
                Node::Call(f, _) if matches!(&f.node, Node::Var(n) if callbacks.contains(n)) => {
                    self.applied = true
                }
                _ => {}
            }
            pending.extend(e.children());
        }
        true
    }
}

fn specialize(expr: &mut Expr, solver: &Solver, site: Option<usize>) -> Result<()> {
    // Standard library offsets belong to a different source buffer.
    if let Some(at) = site {
        expr.at = at;
    }
    expr.ty = solver.resolve(&expr.ty);
    if let Node::Let(_, Some(ty), ..) = &mut expr.node {
        *ty = solver.resolve(ty);
    }
    expr.visit_mut(&mut |child| specialize(child, solver, site))
}
