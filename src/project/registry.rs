//! Resolve one package per qualified module path. Only the root project
//! chooses the local or remote registry. Dependencies cannot redirect lookups to a
//! different registry by changing their own manifests.
use super::*;
use semver::{Version, VersionReq};

pub(super) struct Resolver<'a> {
    pub overlays: &'a Overlays,
    pub stack: Vec<PathBuf>,
    registry: Option<PathBuf>,
    remote: Option<remote::Registry>,
    pub sources: BTreeMap<String, String>,
    offline: bool,
    lock: Option<PathBuf>,
    pins: BTreeMap<String, Locked>,
    versions: BTreeMap<String, BTreeSet<Version>>,
}

impl<'a> Resolver<'a> {
    pub fn new(root: &Path, overlays: &'a Overlays, update: bool, offline: bool) -> Self {
        Self {
            overlays,
            stack: vec![],
            registry: None,
            remote: None,
            sources: BTreeMap::new(),
            offline,
            lock: (!update).then(|| root.with_file_name("Eidos.lock")),
            pins: BTreeMap::new(),
            versions: BTreeMap::new(),
        }
    }

    pub fn configure(&mut self, root: &Path, package: &manifest::Package) -> Load<()> {
        if let Some(registry) = &package.registry {
            let path = registry.to_string_lossy();
            if path.contains("://") {
                self.remote = Some(remote::Registry::new(root, &path, self.offline)?);
            } else {
                self.registry = Some(root.join(registry));
            }
        }
        Ok(())
    }

    fn read_pins(&mut self) -> Load<()> {
        let Some(path) = self.lock.take() else {
            return Ok(());
        };
        if !path
            .try_exists()
            .map_err(|e| format!("{}: {e}", path.display()))?
        {
            return Ok(());
        }
        let saved = Lock::read(&path)?;
        for pin in saved.packages {
            let module = pin.module.clone();
            if self.pins.insert(module.clone(), pin).is_some() {
                return Err(format!(
                    "{}: duplicate lock entry for {module}",
                    path.display()
                ));
            }
        }
        Ok(())
    }

    fn pinned(
        &self,
        module: &str,
        package: &str,
        requirement: &VersionReq,
    ) -> Load<Option<Version>> {
        let Some(pin) = self.pins.get(module).filter(|p| p.package == package) else {
            return Ok(None);
        };
        let version = Version::parse(&pin.version)
            .map_err(|e| format!("{module}: invalid locked version: {e}"))?;
        Ok(requirement.matches(&version).then_some(version))
    }

    pub fn resolve(&mut self, root: &Path, module: &str, dep: &Dependency) -> Load<PathBuf> {
        if let Some(path) = &dep.path {
            let path = root.join(path);
            return Ok(if path.is_dir() {
                path.join("Eidos.toml")
            } else {
                path
            });
        }
        let name = dep
            .package
            .as_deref()
            .filter(|n| manifest::valid_name(n))
            .ok_or_else(|| {
                format!("{module}: a registry dependency requires a valid package name")
            })?;
        let requirement = dep.requirement(module)?;
        self.read_pins()?;
        let pinned = self.pinned(module, name, &requirement)?;
        if let Some(remote) = &mut self.remote {
            let pin = pinned.map(|version| (version, self.pins[module].source.as_deref()));
            let (path, source) = remote.resolve(name, &requirement, pin)?;
            self.sources.insert(module.into(), source);
            return Ok(path);
        }
        let registry = self.registry.as_ref().ok_or_else(|| {
            format!("{module}: specify a path or set package.registry in the root manifest")
        })?;
        let directory = registry.join(name);
        let version = if let Some(pin) = pinned {
            // Never silently substitute a newer release for a missing pin.
            pin
        } else {
            if !self.versions.contains_key(name) {
                self.versions.insert(name.to_owned(), versions(&directory)?);
            }
            self.versions[name]
                .iter()
                .rev()
                .find(|v| requirement.matches(v))
                .ok_or_else(|| {
                    format!(
                        "{module}: no version of {name} matching {requirement} in {}",
                        directory.display()
                    )
                })?
                .clone()
        };
        let path = directory.join(version.to_string()).join("Eidos.toml");
        if !path.is_file() {
            return Err(format!(
                "{module}: missing {name} {version} at {}",
                path.display()
            ));
        }
        Ok(path)
    }
}

fn versions(directory: &Path) -> Load<BTreeSet<Version>> {
    let fail = |e: std::io::Error| format!("{}: {e}", directory.display());
    let mut versions = BTreeSet::new();
    for item in fs::read_dir(directory).map_err(fail)? {
        let item = item.map_err(fail)?;
        if let Some(name) = item.file_name().to_str()
            && let Ok(version) = Version::parse(name)
            && item.path().is_dir()
        {
            versions.insert(version);
        }
    }
    Ok(versions)
}
