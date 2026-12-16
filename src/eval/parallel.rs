use super::*;

impl Machine<'_> {
    pub(super) fn fork(&mut self, work: &Value, body: &Value, t: &Ty, at: usize) -> Flow<Value> {
        use super::builtins::optional;
        let (world, module, arguments, fuel, depth) = (
            self.world,
            self.module,
            self.arguments,
            self.fuel,
            self.depth,
        );
        let (output, callbacks, failure) = (
            self.output.clone(),
            self.callbacks.clone(),
            self.failure.clone(),
        );
        let run = move || {
            let mut worker = Machine::new(world, false);
            worker.module = module;
            worker.arguments = arguments;
            worker.fuel = fuel;
            worker.depth = depth;
            worker.output = output;
            worker.callbacks = callbacks;
            worker.failure = failure;
            let value = worker.apply(work.clone(), Value::Product(vec![]), at, &Ty::unit());
            if let Err(Exit::Error(e)) = &value {
                let _ = worker.failure.set(e.clone());
            }
            (value, fuel - worker.fuel)
        };
        std::thread::scope(|scope| {
            let Ok(thread) = std::thread::Builder::new().spawn_scoped(scope, run) else {
                return Ok(optional(None));
            };
            let answer = self.apply(body.clone(), Value::Product(vec![]), at, t.parts().1[0]);
            if let Err(Exit::Error(e)) = &answer {
                let _ = self.failure.set(e.clone());
            }
            let (done, used) = thread
                .join()
                .unwrap_or_else(|err| std::panic::resume_unwind(err));
            done?;
            let answer = answer?;
            self.step_budget(at, used)?;
            Ok(optional(Some(answer)))
        })
    }

    pub(super) fn join(&mut self, left: &Value, right: &Value, t: &Ty, at: usize) -> Flow<Value> {
        let Ty::Tuple(fields) = t else {
            return Err(fault(at, "invalid join result"));
        };
        let unit = || Value::Product(vec![]);
        if self.constant {
            // CTFE is deterministic and charged to the enclosing macro budget.
            let a = self.apply(left.clone(), unit(), at, &fields[0])?;
            let b = self.apply(right.clone(), unit(), at, &fields[1])?;
            return Ok(Value::Product(vec![a, b]));
        }
        let (world, module, arguments, fuel, depth) = (
            self.world,
            self.module,
            self.arguments,
            self.fuel,
            self.depth,
        );
        let ((a, used), b) = crate::parallel::join(
            || {
                let mut worker = Machine::new(world, false);
                worker.module = module;
                worker.arguments = arguments;
                worker.fuel = fuel;
                worker.depth = depth;
                let value = worker.apply(left.clone(), unit(), at, &fields[0]);
                (value, fuel - worker.fuel)
            },
            || self.apply(right.clone(), unit(), at, &fields[1]),
        );
        self.fuel = self
            .fuel
            .checked_sub(used)
            .ok_or_else(|| Exit::Error(Error::new("E503", at, "evaluation budget exhausted")))?;
        Ok(Value::Product(vec![a?, b?]))
    }
}
