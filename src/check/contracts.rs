use super::*;
impl World {
    /// Tail position is checked on the call graph after local partial
    /// applications have been resolved and before code generation.
    pub(super) fn contracts(&self) -> Result<()> {
        for (key, f) in &self.functions {
            if matches!(f.body, Body::Arms(_))
                && f.head.has("requireSimd")
                && !self.names[key].ty.vars().is_empty()
            {
                return Err(Error::new(
                    "E602",
                    f.head.at,
                    "SIMD verification requires concrete types",
                ));
            }
        }
        Ok(())
    }
}
