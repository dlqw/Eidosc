//! Update instruction offsets of source bindings for every shrinking pass.
//! Register identities stay stable until all use-site rewrites finish.
use super::*;

impl FunctionIr {
    pub(super) fn rewrite(&mut self, removed: &Set<Reg>, mut update: impl FnMut(&mut Instruction)) {
        let mut bindings = std::mem::take(&mut self.bindings);
        for (id, block) in self.blocks.iter_mut().enumerate() {
            let mut pos = 0;
            for index in 0..=block.code.len() {
                if let Some(mut vars) = bindings.remove(&(id, index)) {
                    vars.retain(|v| !removed.contains(&v.reg));
                    if !vars.is_empty() {
                        self.bindings.entry((id, pos)).or_default().extend(vars);
                    }
                }
                if let Some(i) = block.code.get(index)
                    && !removed.contains(&i.dst)
                {
                    pos += 1;
                }
            }
            block.code.retain_mut(|i| {
                if removed.contains(&i.dst) {
                    return false;
                }
                update(i);
                true
            });
        }
    }
}
