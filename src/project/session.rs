use super::*;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheStats {
    pub parsed: usize,
    pub reused: usize,
    pub reused_analysis: bool,
    pub reused_macro_stage: bool,
    pub reused_derivations: usize,
    pub inferred_functions: usize,
    pub reused_functions: usize,
}
struct Cached {
    digest: blake3::Hash,
    base: usize,
    program: Arc<Program>,
}
#[derive(Default)]
pub struct Session {
    macros: crate::expand::Cache,
    inference: crate::check::Cache,
    files: BTreeMap<String, Cached>,
    checked: Option<(blake3::Hash, Arc<CheckedProgram>)>,
    stats: CacheStats,
}
impl Session {
    pub fn stats(&self) -> CacheStats {
        self.stats
    }

    /// Publish only after type checking, CTFE and IR verification succeed.
    /// The reusable trees precede hygiene, so bindings are fresh on each edit.
    pub fn analyze(&mut self, project: &Project) -> Result<Arc<CheckedProgram>> {
        if let Some((key, checked)) = &self.checked
            && key == &project.fingerprint
        {
            self.stats = CacheStats {
                parsed: 0,
                reused: project.files.len(),
                reused_analysis: true,
                ..CacheStats::default()
            };
            return Ok(checked.clone());
        }
        let mut next = BTreeMap::new();
        let mut stats = CacheStats::default();
        let program = project.parse_files(|source| {
            let digest = blake3::hash(source.text.as_bytes());
            let (program, base) = if let Some(cached) = self.files.get(&source.module)
                && cached.digest == digest
            {
                stats.reused += 1;
                (cached.program.clone(), cached.base)
            } else {
                stats.parsed += 1;
                (
                    Arc::new(parse::parse_file(
                        &source.text,
                        &source.module,
                        source.base,
                    )?),
                    source.base,
                )
            };
            let mut unit = program.as_ref().clone();
            if base != source.base {
                unit.relocate_file(base, source.base)?;
            }
            next.insert(
                source.module.clone(),
                Cached {
                    digest,
                    base,
                    program,
                },
            );
            Ok(unit)
        })?;
        let mut macros = self.macros.clone();
        let mut inference = self.inference.clone();
        let checked = Arc::new(CheckedProgram::from_program_cached(
            program,
            Some(&mut macros),
            Some(&mut inference),
        )?);
        stats.reused_macro_stage = macros.hit;
        stats.reused_derivations = macros.derivations;
        stats.inferred_functions = inference.inferred;
        stats.reused_functions = inference.reused;
        self.inference = inference;
        self.macros = macros;
        self.checked = Some((project.fingerprint, checked.clone()));
        self.files = next;
        self.stats = stats;
        Ok(checked)
    }
}
