use crate::Unit;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Emit {
    Exe,
    Library,
    Object,
    Llvm,
    Assembly,
    Rust,
}
impl Emit {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Exe => std::env::consts::EXE_EXTENSION,
            Self::Library if cfg!(windows) => "lib",
            Self::Library => "a",
            Self::Llvm => "ll",
            Self::Assembly => "s",
            Self::Object => "o",
            Self::Rust => "rs",
        }
    }
}
pub struct Build {
    pub emit: Emit,
    pub output: PathBuf,
    pub native_cpu: bool,
    pub links: Vec<PathBuf>,
    pub scalar: bool,
}
impl Build {
    pub fn write(&self, unit: &Unit) -> std::result::Result<(), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = dir.path().join("eidos.rs");
        fs::write(&file, &unit.source).map_err(|e| e.to_string())?;
        if self.emit == Emit::Rust {
            return copy(&file, &self.output);
        }
        let mut cmd = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
        let kind = match self.emit {
            Emit::Exe | Emit::Library => "link",
            Emit::Object => "obj",
            Emit::Assembly => "asm",
            Emit::Llvm => "llvm-ir",
            Emit::Rust => unreachable!(),
        };
        let output = dir
            .path()
            .join("program")
            .with_extension(self.emit.extension());
        let asm = dir.path().join("required.s");
        let mut emit = format!("{kind}={}", output.display());
        if !unit.simd.is_empty() && self.emit != Emit::Assembly {
            emit.push_str(&format!(",asm={}", asm.display()))
        }
        cmd.current_dir(dir.path()).arg(&file).args([
            "--edition=2024",
            "-Copt-level=3",
            "-Cpanic=abort",
            "-Coverflow-checks=no",
            "-Ccodegen-units=1",
            "--crate-name=eidos",
            "--color=never",
            "--emit",
            &emit,
        ]);
        match self.emit {
            Emit::Library => {
                cmd.arg("--crate-type=staticlib");
            }
            Emit::Exe => {}
            Emit::Assembly | Emit::Llvm | Emit::Object if unit.executable => {}
            _ => {
                cmd.arg("--crate-type=lib");
            }
        }
        if self.native_cpu {
            cmd.arg("-Ctarget-cpu=native");
        }
        if self.scalar {
            cmd.args(["-Cno-vectorize-loops", "-Cno-vectorize-slp"]);
        }
        for path in &self.links {
            let path = path.canonicalize().map_err(|e| e.to_string())?;
            cmd.arg(format!("-Clink-arg={}", path.display()));
        }
        let result = cmd
            .output()
            .map_err(|e| format!("cannot start rustc: {e}"))?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned());
        }
        if !unit.simd.is_empty() {
            let listing = fs::read_to_string(if self.emit == Emit::Assembly {
                &output
            } else {
                &asm
            })
            .map_err(|e| e.to_string())?;
            self.verify_simd(&unit.simd, &listing)?;
        }
        copy(&output, &self.output)
    }
    pub(crate) fn verify_simd(
        &self,
        requirements: &[crate::simd::Requirement],
        listing: &str,
    ) -> std::result::Result<(), String> {
        for required in requirements {
            let result = if self.scalar {
                Err("scalar mode requested".into())
            } else {
                required.verify(listing)
            };
            result.map_err(|reason| {
                format!(
                    "E602: SIMD verification failed in {}: {reason}",
                    required.symbol
                )
            })?;
        }
        Ok(())
    }
}
fn copy(from: &Path, to: &Path) -> std::result::Result<(), String> {
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", to.display()))
}
