//! Project inputs are immutable snapshots. Each file is lexed independently,
//! with an offset range used consistently by the parser and expansion traces.
mod format;
#[cfg(not(target_arch = "wasm32"))]
pub mod lsp;
mod manifest;
mod registry;
mod remote;
mod session;
use crate::{CheckedProgram, Error, Result, ast::Program, parse};
use manifest::{Dependency, Lock, Locked, Manifest};
pub use session::{CacheStats, Session};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
type Load<T> = std::result::Result<T, String>;
type Resources = Arc<BTreeMap<String, String>>;
type Overlays = BTreeMap<PathBuf, String>;

struct Source {
    path: PathBuf,
    id: PathBuf,
    display: String,
    module: String,
    base: usize,
    text: String,
    resources: Resources,
}
pub struct Project {
    files: Vec<Source>,
    local_count: usize,
    inputs: BTreeSet<PathBuf>,
    manifest: Option<PathBuf>,
    lock: Lock,
    fingerprint: blake3::Hash,
}
fn canonical(path: &Path) -> Load<PathBuf> {
    fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))
}
fn read(path: &Path) -> Load<String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}
fn hash(h: &mut blake3::Hasher, s: &str) {
    h.update(&(s.len() as u64).to_le_bytes());
    h.update(s.as_bytes());
}

impl Project {
    pub fn open(input: impl AsRef<Path>) -> Load<Self> {
        Self::open_with(input.as_ref(), &Overlays::new())
    }
    fn open_with(input: &Path, overlays: &Overlays) -> Load<Self> {
        Self::resolve(input, overlays, false, false)
    }
    /// Resolve the newest compatible releases, without changing the lock file.
    pub fn for_update(input: impl AsRef<Path>) -> Load<Self> {
        Self::resolve(input.as_ref(), &Overlays::new(), true, false)
    }
    pub fn offline(input: impl AsRef<Path>, update: bool) -> Load<Self> {
        Self::resolve(input.as_ref(), &Overlays::new(), update, true)
    }
    fn resolve(input: &Path, overlays: &Overlays, update: bool, offline: bool) -> Load<Self> {
        let path = if input.is_dir() {
            input.join("Eidos.toml")
        } else {
            input.to_owned()
        };
        let mut p = Self {
            files: vec![],
            local_count: 0,
            inputs: BTreeSet::new(),
            manifest: None,
            lock: Lock {
                format: 1,
                packages: vec![],
            },
            fingerprint: blake3::hash(&[]),
        };
        if path.file_name().is_some_and(|n| n == "Eidos.toml") {
            p.manifest = Some(path.clone());
            let mut resolver = registry::Resolver::new(&path, overlays, update, offline);
            p.fingerprint = p.package(&path, "", None, &mut resolver)?;
        } else {
            let mut hasher = blake3::Hasher::new();
            p.file(&path, "", Resources::default(), &mut hasher, overlays)?;
            p.local_count = 1;
            p.fingerprint = hasher.finalize();
        }
        Ok(p)
    }

    pub fn analyze(&self) -> Result<CheckedProgram> {
        CheckedProgram::from_program(
            self.parse_files(|file| parse::parse_file(&file.text, &file.module, file.base))?,
        )
    }
    fn parse_files(&self, mut parse: impl FnMut(&Source) -> Result<Program>) -> Result<Program> {
        let mut program = Program::default();
        let reserved = self
            .files
            .iter()
            .map(|f| f.module.as_str())
            .collect::<BTreeSet<_>>();
        for file in &self.files {
            let mut unit = parse(file)?;
            // Include manifest-assigned modules in the same ownership check
            // as explicit module declarations.
            if !file.module.is_empty() {
                program.modules.insert(file.module.clone(), file.base);
            }
            for (name, at) in unit.modules {
                if reserved.contains(name.as_str())
                    || program.modules.insert(name.clone(), at).is_some()
                {
                    return Err(Error::new(
                        "E401",
                        at,
                        format!(
                            "module {} already belongs to another source",
                            name.trim_end_matches('.')
                        ),
                    ));
                }
            }
            program.functions.append(&mut unit.functions);
            program.instances.append(&mut unit.instances);
            program.protocols.append(&mut unit.protocols);
            program.data.append(&mut unit.data);
            program.resources.insert(file.base, file.resources.clone());
        }
        program.packages = Arc::new(crate::ast::PackageScope::new(
            &program,
            self.lock.packages.iter().map(|p| p.module.clone()),
        ));
        Ok(program)
    }
    pub fn render(&self, error: &Error) -> String {
        error.render_with(|at| {
            let file = self.locate(at);
            (&file.display, &file.text, at - file.base)
        })
    }
    fn locate(&self, at: usize) -> &Source {
        &self.files[self
            .files
            .partition_point(|s| s.base <= at)
            .saturating_sub(1)]
    }
    pub fn entry_path(&self) -> &Path {
        &self.files[0].path
    }
    pub(crate) fn debug_files(&self) -> impl Iterator<Item = (usize, &Path, &str)> {
        self.files
            .iter()
            .map(|s| (s.base, s.id.as_path(), s.text.as_str()))
    }
    pub fn default_cache(&self) -> Option<PathBuf> {
        self.manifest
            .as_ref()
            .map(|path| path.with_file_name("target").join("eidos-cache"))
    }
    pub fn fingerprint(&self) -> String {
        self.fingerprint.to_hex().to_string()
    }
    pub fn protects(&self, path: &Path) -> bool {
        canonical(path).is_ok_and(|p| {
            self.inputs.contains(&p)
                || self
                    .lock_path()
                    .ok()
                    .and_then(|q| canonical(&q).ok())
                    .as_ref()
                    == Some(&p)
        })
    }
    pub fn dependencies(&self) -> String {
        self.lock
            .packages
            .iter()
            .map(|p| {
                format!(
                    "{} = {} {} {}\n",
                    p.module, p.package, p.version, p.checksum
                )
            })
            .collect()
    }
    fn lock_path(&self) -> Load<PathBuf> {
        self.manifest
            .as_ref()
            .map(|path| path.with_file_name("Eidos.lock"))
            .ok_or_else(|| "expected an Eidos.toml project".to_owned())
    }
    pub fn verify_lock(&self) -> Load<()> {
        let path = self.lock_path()?;
        let saved = Lock::read(&path)?;
        if saved == self.lock {
            Ok(())
        } else {
            Err(format!(
                "{}: dependencies differ from the lock file",
                path.display()
            ))
        }
    }
    pub fn write_lock(&self) -> Load<PathBuf> {
        use std::io::Write;
        let path = self.lock_path()?;
        if canonical(&path).is_ok_and(|p| self.inputs.contains(&p)) {
            return Err("refusing to overwrite a project input".into());
        }
        let contents = toml::to_string(&self.lock).map_err(|e| e.to_string())?;
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
        temp.write_all(contents.as_bytes())
            .and_then(|()| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        temp.persist(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

impl Project {
    fn package(
        &mut self,
        path: &Path,
        module: &str,
        dependency: Option<&Dependency>,
        resolver: &mut registry::Resolver<'_>,
    ) -> Load<blake3::Hash> {
        let stack = &mut resolver.stack;
        let overlays = resolver.overlays;
        let id = canonical(path)?;
        if let Some(index) = stack.iter().position(|p| *p == id) {
            let chain = stack[index..]
                .iter()
                .chain([&id])
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>();
            return Err(format!("package dependency cycle: {}", chain.join(" -> ")));
        }
        self.inputs.insert(id.clone());
        stack.push(id);
        let text = read(path)?;
        let manifest = Manifest::parse(&text, path)?;
        let root = path.parent().unwrap();
        if let Some(dep) = dependency {
            let alias = module.trim_end_matches('.');
            dep.check(&manifest.package, alias)?;
            if dep.path.is_none() && root.file_name() != Some(manifest.package.version.as_ref()) {
                return Err(format!(
                    "{alias}: version {} does not match registry directory {}",
                    manifest.package.version,
                    root.display()
                ));
            }
        } else {
            resolver.configure(root, &manifest.package)?;
        }
        let empty = Overlays::new();
        let overlays = if resolver.sources.contains_key(module.trim_end_matches('.')) {
            &empty
        } else {
            overlays
        };
        let mut h = blake3::Hasher::new();
        hash(&mut h, &text);
        let mut resources = BTreeMap::new();
        for (name, file) in manifest.resources {
            let resource = root.join(file);
            self.inputs.insert(canonical(&resource)?);
            let value = read(&resource)?;
            hash(&mut h, &name);
            hash(&mut h, &value);
            resources.insert(name, value);
        }
        let resources = Arc::new(resources);
        self.file(
            &root.join(&manifest.package.entry),
            module,
            resources.clone(),
            &mut h,
            overlays,
        )?;
        for (name, relative) in manifest.modules {
            self.file(
                &root.join(relative),
                &format!("{module}{name}."),
                resources.clone(),
                &mut h,
                overlays,
            )?;
        }
        if dependency.is_none() {
            self.local_count = self.files.len();
        }
        for (alias, dep) in manifest.dependencies {
            let name = format!("{module}{alias}");
            let path = resolver.resolve(root, &name, &dep)?;
            let digest =
                crate::recurse(|| self.package(&path, &format!("{name}."), Some(&dep), resolver))?;
            hash(&mut h, &alias);
            h.update(digest.as_bytes());
        }
        resolver.stack.pop();
        let checksum = h.finalize();
        if dependency.is_some() {
            self.lock.packages.push(Locked {
                module: module.trim_end_matches('.').into(),
                package: manifest.package.name,
                version: manifest.package.version,
                checksum: checksum.to_hex().to_string(),
                source: resolver.sources.get(module.trim_end_matches('.')).cloned(),
            });
        }
        Ok(checksum)
    }
    fn file(
        &mut self,
        path: &Path,
        module: &str,
        resources: Resources,
        h: &mut blake3::Hasher,
        overlays: &Overlays,
    ) -> Load<()> {
        let id = if overlays.contains_key(path) {
            path.to_owned()
        } else {
            canonical(path)?
        };
        self.inputs.insert(id.clone());
        let text = overlays.get(&id).cloned().map_or_else(|| read(path), Ok)?;
        hash(h, &text);
        let base = self
            .files
            .last()
            .map_or(0, |s| s.base + s.text.len() + 1)
            .checked_next_multiple_of(65536)
            .ok_or("project too large")?;
        base.checked_add(text.len())
            .and_then(|n| n.checked_add(1))
            .ok_or("project too large")?;
        self.files.push(Source {
            id,
            path: path.to_owned(),
            display: path.display().to_string(),
            module: module.into(),
            base,
            text,
            resources,
        });
        Ok(())
    }
}
