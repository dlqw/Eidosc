use super::*;

impl Machine<'_> {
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
