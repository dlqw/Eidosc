//! Shared byte offsets for LLVM debug locations and code generation reports.
use std::path::Path;

pub(super) struct Files<T>(Vec<File<T>>);
struct File<T> {
    base: usize,
    lines: Vec<usize>,
    id: T,
}

impl<T> Files<T> {
    pub fn new(project: &crate::Project, mut identify: impl FnMut(&Path) -> T) -> Self {
        Self(
            project
                .debug_files()
                .map(|(base, path, text)| {
                    let lines = std::iter::once(base)
                        .chain(text.match_indices('\n').map(|(i, _)| base + i + 1))
                        .collect();
                    File {
                        base,
                        lines,
                        id: identify(path),
                    }
                })
                .collect(),
        )
    }

    pub fn position(&self, at: usize) -> (&T, usize, usize) {
        let file = &self.0[self.0.partition_point(|f| f.base <= at) - 1];
        let line = file.lines.partition_point(|offset| *offset <= at);
        (&file.id, line, at - file.lines[line - 1] + 1)
    }
}
