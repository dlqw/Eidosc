//! Cache only the product of LLVM code generation. Link inputs, the format
//! runtime, and performance constraints are checked afresh for every build.
use super::{LlvmUnit, build::BuildResult};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) struct Artifact {
    path: PathBuf,
    key: blake3::Hash,
}
impl Artifact {
    pub fn for_unit(
        dir: &Path,
        unit: &LlvmUnit,
        mut compiler: Command,
        assembly: bool,
    ) -> BuildResult<Self> {
        // Use the actual driver's resolved target CPU, feature flags, compiler
        // identity and configuration. Stable input/output names avoid temp paths.
        let args = compiler
            .args([
                "-###",
                "-x",
                "ir",
                if assembly { "-S" } else { "-c" },
                "-",
                "-o",
                "module.o",
            ])
            .output()
            .map_err(|e| format!("cannot query LLVM command: {e}"))?;
        if !args.status.success() {
            return Err(String::from_utf8_lossy(&args.stderr).into_owned());
        }
        let mut h = blake3::Hasher::new();
        for input in [
            b"eidos-object-v1".as_slice(),
            env!("CARGO_PKG_VERSION").as_bytes(),
            env!("EIDOS_HOST_TARGET").as_bytes(),
            &args.stdout,
            &args.stderr,
            unit.source.as_bytes(),
        ] {
            h.update(&(input.len() as u64).to_le_bytes());
            h.update(input);
        }
        h.update(&[u8::from(assembly)]);
        let key = h.finalize();
        Ok(Self {
            path: dir.join(format!("{}.artifact", key.to_hex())),
            key,
        })
    }
    fn digest(&self, payload: &[u8]) -> blake3::Hash {
        let mut h = blake3::Hasher::new();
        h.update(self.key.as_bytes());
        h.update(payload);
        h.finalize()
    }
    pub fn restore(&self, to: &Path) -> BuildResult<bool> {
        let Ok(bytes) = fs::read(&self.path) else {
            return Ok(false);
        };
        let Some((digest, payload)) = bytes.split_at_checked(blake3::OUT_LEN) else {
            return Ok(false);
        };
        if payload.is_empty() || self.digest(payload).as_bytes() != digest {
            return Ok(false);
        }
        fs::write(to, payload).map_err(|e| e.to_string())?;
        Ok(true)
    }
    pub fn publish(&self, from: &Path) -> BuildResult<()> {
        let dir = self.path.parent().unwrap();
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let data = fs::read(from).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        tmp.write_all(self.digest(&data).as_bytes())
            .and_then(|()| tmp.write_all(&data))
            .and_then(|()| tmp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        tmp.persist(&self.path).map_err(|e| e.to_string())?;
        Ok(())
    }
}
