use super::*;
use std::io::Write;

impl Project {
    pub fn format_entry(&self) -> Load<String> {
        self.files[0].formatted()
    }

    /// Validate every local source before replacing any of them. Do not edit
    /// files loaded through a dependency, even if an alias points to one.
    pub fn format(&self, write: bool) -> Load<Vec<PathBuf>> {
        let (local, deps) = self.files.split_at(self.local_count);
        let mut seen = deps
            .iter()
            .map(|s| canonical(&s.path))
            .collect::<Load<BTreeSet<_>>>()?;
        let mut pending = vec![];
        for source in local {
            let path = source.id.clone();
            if !seen.insert(path.clone()) {
                return Err(format!("{}: overlapping project inputs", source.display));
            }
            let formatted = source.formatted()?;
            if formatted != source.text {
                pending.push((source, path, formatted));
            }
        }
        if write {
            let mut replacements = vec![];
            for (file, path, formatted) in &pending {
                let temp =
                    prepare(path, formatted).map_err(|e| format!("{}: {e}", file.display))?;
                replacements.push((file, path, temp));
            }
            for (file, path, temp) in replacements {
                if read(path)? != file.text || canonical(&file.path)? != *path {
                    return Err(format!(
                        "{}: source changed during formatting",
                        file.display
                    ));
                }
                temp.persist(path)
                    .map_err(|e| format!("{}: {e}", file.display))?;
            }
        }
        Ok(pending
            .into_iter()
            .map(|(file, _, _)| file.path.clone())
            .collect())
    }
}
impl Source {
    fn formatted(&self) -> Load<String> {
        crate::format_source(&self.text).map_err(|e| e.render(&self.display, &self.text))
    }
}
fn prepare(path: &Path, text: &str) -> std::io::Result<tempfile::NamedTempFile> {
    let permissions = path.metadata()?.permissions();
    if permissions.readonly() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "read-only source",
        ));
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().set_permissions(permissions)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}
