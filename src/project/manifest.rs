use super::*;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub package: Package,
    #[serde(default)]
    pub modules: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub resources: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, Dependency>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Package {
    pub name: String,
    pub version: String,
    pub entry: PathBuf,
    pub registry: Option<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dependency {
    pub path: Option<PathBuf>,
    pub version: String,
    pub package: Option<String>,
}
#[derive(Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Lock {
    pub format: u32,
    #[serde(default)]
    pub packages: Vec<Locked>,
}
#[derive(Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Locked {
    pub module: String,
    pub package: String,
    pub version: String,
    pub checksum: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl Lock {
    pub fn read(path: &Path) -> Load<Self> {
        let lock: Self =
            toml::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        if lock.format != 1 {
            return Err(format!(
                "{}: unsupported lock format {}",
                path.display(),
                lock.format
            ));
        }
        Ok(lock)
    }
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

impl Manifest {
    pub fn parse(source: &str, path: &Path) -> Load<Self> {
        let manifest: Self =
            toml::from_str(source).map_err(|e| format!("{}: {e}", path.display()))?;
        let package = &manifest.package;
        if !valid_name(&package.name) {
            return Err(format!("{}: invalid package name", path.display()));
        }
        Version::parse(&package.version).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut seen = BTreeSet::new();
        for key in manifest.modules.keys().chain(manifest.dependencies.keys()) {
            if !key.starts_with(|c: char| c.is_ascii_uppercase())
                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || !seen.insert(key)
            {
                return Err(format!(
                    "{}: invalid or duplicate module {key}",
                    path.display()
                ));
            }
        }
        Ok(manifest)
    }
}
impl Dependency {
    pub fn requirement(&self, alias: &str) -> Load<VersionReq> {
        VersionReq::parse(&self.version).map_err(|e| format!("{alias}: {e}"))
    }

    pub fn check(&self, package: &Package, alias: &str) -> Load<()> {
        let version = Version::parse(&package.version).map_err(|e| e.to_string())?;
        let requirement = self.requirement(alias)?;
        if self.package.as_ref().is_some_and(|n| n != &package.name)
            || !requirement.matches(&version)
        {
            return Err(format!(
                "dependency {alias} requires {} {}, found {} {version}",
                self.package.as_deref().unwrap_or(alias),
                self.version,
                package.name
            ));
        }
        Ok(())
    }
}
