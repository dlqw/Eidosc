//! A registry is a static directory. Packages contain only declared UTF-8
//! inputs. No build scripts, archive links or dependency-selected origins.
use super::*;
use semver::{Version, VersionReq};
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

type Index = BTreeMap<Version, String>;
type Files = BTreeMap<String, String>;
const MAX_INDEX: u64 = 1024 * 1024;
const MAX_PACKAGE: u64 = 32 * 1024 * 1024;

pub(super) struct Registry {
    base: String,
    cache: PathBuf,
    offline: bool,
    indexes: BTreeMap<String, Index>,
    #[cfg(not(target_arch = "wasm32"))]
    client: ureq::Agent,
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

impl Registry {
    pub fn new(root: &Path, base: &str, offline: bool) -> Load<Self> {
        let url = url::Url::parse(base).map_err(|e| e.to_string())?;
        let local = match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain("localhost")) => true,
            _ => false,
        };
        if !(url.scheme() == "https" || local && url.scheme() == "http")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(
                "expected an HTTPS registry URL without credentials, query or fragment".into(),
            );
        }
        let base = url.as_str().trim_end_matches('/').to_owned();
        let cache = root
            .join("target/eidos-registry")
            .join(blake3::hash(base.as_bytes()).to_hex().as_str());
        #[cfg(not(target_arch = "wasm32"))]
        let mut client = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .max_redirects(0);
        #[cfg(not(target_arch = "wasm32"))]
        if local {
            client = client.proxy(None);
        }
        Ok(Self {
            base,
            cache,
            offline,
            indexes: BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            client: client.build().into(),
        })
    }

    #[cfg(target_arch = "wasm32")]
    fn fetch(&self, _: &str, _: u64) -> Load<Vec<u8>> {
        Err("Package downloads are unavailable in the browser".into())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fetch(&self, path: &str, limit: u64) -> Load<Vec<u8>> {
        if self.offline {
            return Err(format!("offline: missing cached {path}"));
        }
        let url = format!("{}/{path}", self.base);
        let fail = |e| format!("{url}: {e}");
        let mut response = self.client.get(&url).call().map_err(fail)?;
        if response.status() != 200 {
            return Err(format!("{url}: HTTP {}", response.status()));
        }
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(fail)
    }

    fn index(&mut self, name: &str) -> Load<&Index> {
        if !self.indexes.contains_key(name) {
            let dir = self.cache.join(name);
            let path = dir.join("index.json");
            let bytes = if self.offline {
                fs::read(&path).map_err(|e| format!("offline: {name} index unavailable: {e}"))?
            } else {
                self.fetch(&format!("{name}/index.json"), MAX_INDEX)?
            };
            let entries: BTreeMap<String, String> = serde_json::from_slice(&bytes)
                .map_err(|e| format!("{name}: invalid index: {e}"))?;
            let mut versions = Index::new();
            for (v, digest) in entries {
                let v = Version::parse(&v).map_err(|e| e.to_string())?;
                blake3::Hash::from_hex(&digest).map_err(|e| e.to_string())?;
                versions.insert(v, digest);
            }
            if !self.offline {
                fs::create_dir_all(&dir).map_err(io)?;
                if path.try_exists().map_err(io)? {
                    let old: Files = serde_json::from_slice(&fs::read(&path).map_err(io)?)
                        .map_err(|e| e.to_string())?;
                    for (version, hash) in old {
                        let v = Version::parse(&version).map_err(|e| e.to_string())?;
                        if versions.get(&v).is_some_and(|new| new != &hash) {
                            return Err(format!("{name} {version}: published checksum changed"));
                        }
                    }
                }
                atomic(&path, &bytes, false)?;
            }
            self.indexes.insert(name.into(), versions);
        }
        Ok(&self.indexes[name])
    }

    pub fn resolve(
        &mut self,
        name: &str,
        req: &VersionReq,
        pin: Option<(Version, Option<&str>)>,
    ) -> Load<(PathBuf, String)> {
        let prefix = format!("{}/{name}/", self.base);
        let (version, digest) = if let Some((version, source)) = pin {
            let digest = source
                .and_then(|s| s.strip_prefix(&format!("{prefix}{version}#")))
                .ok_or_else(|| format!("{name}: registry differs from lock; run eidosc lock"))?;
            (version, digest.to_owned())
        } else {
            let (v, hash) = self
                .index(name)?
                .iter()
                .rev()
                .find(|(v, _)| req.matches(v))
                .ok_or_else(|| format!("no version of {name} matching {req}"))?;
            (v.clone(), hash.clone())
        };
        let expected = blake3::Hash::from_hex(&digest).map_err(|e| e.to_string())?;
        let parent = self.cache.join(name).join(expected.to_hex().as_str());
        let dir = parent.join(version.to_string());
        let cached = dir.try_exists().map_err(io)?;
        let bytes = if cached {
            fs::read(dir.join(".bundle")).map_err(io)?
        } else {
            self.fetch(&format!("{name}/{version}.json"), MAX_PACKAGE)?
        };
        if blake3::hash(&bytes) != expected {
            return Err(format!("{name} {version}: registry checksum mismatch"));
        }
        let files: Files = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        validate(&files, name, &version)?;
        if !cached {
            fs::create_dir_all(&parent).map_err(io)?;
            let tmp = tempfile::tempdir_in(&parent).map_err(io)?;
            fs::write(tmp.path().join(".bundle"), &bytes).map_err(io)?;
            for (key, value) in &files {
                let file = tmp.path().join(key);
                fs::create_dir_all(file.parent().unwrap()).map_err(io)?;
                fs::File::create_new(file)
                    .and_then(|mut f| f.write_all(value.as_bytes()))
                    .map_err(io)?;
            }
            if let Err(e) = fs::rename(tmp.path(), &dir)
                && !dir.is_dir()
            {
                return Err(io(e));
            }
        }
        for (key, value) in files {
            let path = dir.join(key);
            if !canonical(&path)?.starts_with(canonical(&dir)?) || read(&path)? != value {
                return Err(format!(
                    "{name} {version}: modified registry input {}",
                    path.display()
                ));
            }
        }
        Ok((
            dir.join("Eidos.toml"),
            format!("{prefix}{version}#{digest}"),
        ))
    }
}

fn validate(files: &Files, name: &str, version: &Version) -> Load<()> {
    let inputs = inputs(files, name, version)?;
    if !inputs.into_iter().eq(files.keys().cloned()) {
        return Err(format!(
            "{name}: package contents differ from declared inputs"
        ));
    }
    Ok(())
}

fn inputs(files: &Files, name: &str, version: &Version) -> Load<BTreeSet<String>> {
    let manifest = Manifest::parse(
        files.get("Eidos.toml").ok_or("missing Eidos.toml")?,
        Path::new("Eidos.toml"),
    )?;
    let pkg = &manifest.package;
    if pkg.name != name || pkg.version != version.to_string() {
        return Err(format!("expected registry package {name} {version}"));
    }
    if manifest.dependencies.values().any(|d| d.path.is_some()) {
        return Err(format!(
            "{name}: remote packages cannot use path dependencies"
        ));
    }
    let mut inputs = BTreeSet::from(["Eidos.toml".to_string()]);
    for path in [&pkg.entry]
        .into_iter()
        .chain(manifest.modules.values())
        .chain(manifest.resources.values())
    {
        let key = path.to_str().ok_or("invalid package path")?;
        if key.split('/').any(|part| {
            part.is_empty()
                || part == "."
                || part == ".."
                || part == ".bundle"
                || part.ends_with(['.', ' '])
                || part.contains(['\\', ':', '\0'])
        }) {
            return Err(format!("invalid registry input {key}"));
        }
        inputs.insert(key.to_owned());
    }
    Ok(inputs)
}

fn atomic(path: &Path, bytes: &[u8], immutable: bool) -> Load<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(io)?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(io)?;
    if immutable {
        tmp.persist_noclobber(path).map_err(|e| e.to_string())?;
    } else {
        tmp.persist(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl Project {
    /// Prepare a static registry directory locally. The index is published
    /// last so a failed write cannot advertise an incomplete package.
    pub fn package_to(&self, directory: impl AsRef<Path>) -> Load<PathBuf> {
        let path = self
            .manifest
            .as_deref()
            .ok_or("expected an Eidos.toml project")?;
        let root = canonical(path.parent().unwrap().join(".").as_path())?;
        let text = read(path)?;
        let manifest = Manifest::parse(&text, path)?;
        let pkg = &manifest.package;
        let version = Version::parse(&pkg.version).map_err(|e| e.to_string())?;
        let mut files = Files::from([("Eidos.toml".into(), text)]);
        for key in inputs(&files, &pkg.name, &version)? {
            let input = canonical(&root.join(&key))?;
            if !input.starts_with(&root) || !self.inputs.contains(&input) {
                return Err(format!("input outside package: {key}"));
            }
            files.insert(key, read(&input)?);
        }
        let bytes = serde_json::to_vec(&files).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_PACKAGE {
            return Err("package exceeds 32 MiB".into());
        }
        let hash = blake3::hash(&bytes).to_string();
        let dir = directory.as_ref().join(&pkg.name);
        fs::create_dir_all(&dir).map_err(io)?;
        let guard = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(".lock"))
            .map_err(io)?;
        guard.lock().map_err(io)?;
        let index = dir.join("index.json");
        let bundle = dir.join(format!("{version}.json"));
        if self.protects(&index) || self.protects(&bundle) {
            return Err("refusing to overwrite a project input".into());
        }
        let mut entries: Files = if index.try_exists().map_err(io)? {
            serde_json::from_slice(&fs::read(&index).map_err(io)?).map_err(|e| e.to_string())?
        } else {
            Files::new()
        };
        if entries.get(&pkg.version).is_some_and(|old| old != &hash)
            || bundle.try_exists().map_err(io)? && fs::read(&bundle).map_err(io)? != bytes
        {
            return Err(format!(
                "{} {version} already published with different contents",
                pkg.name
            ));
        }
        entries.insert(pkg.version.clone(), hash);
        let metadata = serde_json::to_vec(&entries).map_err(|e| e.to_string())?;
        if metadata.len() as u64 > MAX_INDEX {
            return Err("index exceeds 1 MiB".into());
        }
        if !bundle.exists() {
            atomic(&bundle, &bytes, true)?;
        }
        atomic(&index, &metadata, false)?;
        Ok(bundle)
    }
}
