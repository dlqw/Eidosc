use super::*;
use crate::{Build, Emit};
use std::{fs, path::Path, process::Command};
pub(super) type BuildResult<T> = std::result::Result<T, String>;

const RUNTIMES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/runtime_index.rs"));
const STANDALONE: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/standalone_index.rs"));
impl LlvmUnit {
    /// Clang's instrumentation pass only processes marked IR functions.
    /// Mark the generated runtime and ABI thunks as well as user code.
    pub fn enable_address_sanitizer(&mut self) -> BuildResult<()> {
        self.sanitize(Sanitizer::Address)
    }
    pub fn sanitize(&mut self, sanitizer: Sanitizer) -> BuildResult<()> {
        if self.standalone {
            return Err("standalone executables cannot link sanitizer runtimes".into());
        }
        if let Some(active) = self.sanitizer {
            return if active == sanitizer {
                Ok(())
            } else {
                Err("address and thread sanitizers cannot be combined".into())
            };
        }
        let name = sanitizer.name();
        let mut marked = String::with_capacity(self.source.len());
        for line in self.source.lines() {
            if line.starts_with("define ") {
                let header = line
                    .strip_suffix(" {")
                    .ok_or_else(|| format!("unexpected LLVM function header: {line}"))?;
                if let Some((header, location)) = header.split_once(" !dbg ") {
                    writeln!(marked, "{header} sanitize_{name} !dbg {location} {{").unwrap();
                } else {
                    writeln!(marked, "{header} sanitize_{name} {{").unwrap();
                }
            } else {
                writeln!(marked, "{line}").unwrap();
            }
        }
        self.source = marked;
        self.sanitizer = Some(sanitizer);
        Ok(())
    }
    fn runtime(&self, dir: &Path) -> BuildResult<Option<std::path::PathBuf>> {
        if !self.format_runtime {
            return Ok(None);
        }
        if let Some(path) = std::env::var_os("EIDOS_FORMAT_OBJECT") {
            return std::path::PathBuf::from(path)
                .canonicalize()
                .map(Some)
                .map_err(|e| format!("invalid EIDOS_FORMAT_OBJECT: {e}"));
        }
        // A freestanding host supplies any extra text or file primitives.
        // Never put a hosted CRT-dependent object in a bare archive.
        if self.freestanding {
            return Ok(None);
        }
        let target = self.target.as_deref().unwrap_or(env!("EIDOS_HOST_TARGET"));
        let (_, object) = RUNTIMES.iter().find(|(name, _)| *name == target)
            .ok_or_else(|| format!("no embedded runtime for {target}; rebuild eidosc with EIDOS_RUNTIME_TARGETS={target} or provide EIDOS_FORMAT_OBJECT"))?;
        let path = dir.join("eidos_format.o");
        fs::write(&path, object).map_err(|e| e.to_string())?;
        Ok(Some(path))
    }
}

fn run(cmd: &mut Command) -> BuildResult<String> {
    let output = cmd
        .output()
        .map_err(|e| format!("cannot execute {:?}: {e}", cmd.get_program()))?;
    if output.status.success()
        && !String::from_utf8_lossy(&output.stderr).contains("ignoring invalid debug info")
    {
        Ok(String::from_utf8_lossy(&output.stderr).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}
impl Build {
    pub fn debug_symbols(&self, unit: &LlvmUnit) -> Option<std::path::PathBuf> {
        (self.emit == Emit::Exe && unit.codeview).then(|| self.output.with_extension("pdb"))
    }
    pub fn write_llvm(&self, unit: &LlvmUnit) -> BuildResult<()> {
        self.build_llvm(unit, None, None).map(|_| ())
    }
    /// Returns true when an existing code generation artifact was reused.
    pub fn write_llvm_cached(&self, unit: &LlvmUnit, cache: &Path) -> BuildResult<bool> {
        self.build_llvm(unit, Some(cache), None)
    }
    /// Obtain diagnostics from the same optimization run as the output.
    /// A cached object alone cannot recover the vectorizer's decisions.
    pub fn write_llvm_with_vector_report(&self, unit: &LlvmUnit) -> BuildResult<String> {
        if self.scalar || unit.debug {
            return Err("--vector-report requires optimization without --scalar or --debug".into());
        }
        let mut report = String::new();
        self.build_llvm(unit, None, Some(&mut report))?;
        Ok(report)
    }
    fn build_llvm(
        &self,
        unit: &LlvmUnit,
        cache: Option<&Path>,
        report: Option<&mut String>,
    ) -> BuildResult<bool> {
        if self.emit == Emit::Rust {
            return Err("direct LLVM compilation does not emit Rust".into());
        }
        if self.emit == Emit::Exe && !unit.executable {
            return Err("missing entry point".into());
        }
        if unit.standalone && self.emit != Emit::Exe {
            return Err("standalone requires executable output".into());
        }
        if self.native_cpu && unit.target.is_some() {
            return Err("--native and --target cannot be combined".into());
        }
        let symbols = self.debug_symbols(unit);
        if symbols.is_some()
            && self
                .output
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("pdb"))
        {
            return Err("executable and PDB cannot use the same path".into());
        }
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = dir.path().join("module.ll");
        fs::write(&file, &unit.source).map_err(|e| e.to_string())?;
        let output = dir
            .path()
            .join("module")
            .with_extension(self.emit.extension());
        let assembly = self.emit == Emit::Assembly;
        let kind = if assembly {
            Emit::Assembly
        } else {
            Emit::Object
        };
        let compiled = dir.path().join("module").with_extension(kind.extension());
        let artifact = cache
            .map(|path| cache::Artifact::for_unit(path, unit, self.compiler(unit), assembly))
            .transpose()?;
        let hit = if let Some(a) = &artifact {
            a.restore(&compiled)?
        } else {
            false
        };
        if !hit {
            self.clang(unit, &file, &compiled, kind, report)?;
        }
        if !unit.simd.is_empty() {
            let listing = if self.scalar {
                String::new()
            } else if assembly {
                fs::read_to_string(&compiled).map_err(|e| e.to_string())?
            } else {
                crate::simd::disassemble(&compiled)?
            };
            self.verify_simd(&unit.simd, &listing)?;
        }
        match self.emit {
            Emit::Library => {
                run(
                    Command::new(std::env::var_os("LLVM_AR").unwrap_or_else(|| "llvm-ar".into()))
                        .arg("rcs")
                        .arg(&output)
                        .arg(&compiled)
                        .args(unit.runtime(dir.path())?),
                )?;
            }
            Emit::Exe if unit.standalone => self.link_standalone(unit, &compiled, &output)?,
            Emit::Exe => self.clang(unit, &compiled, &output, Emit::Exe, None)?,
            Emit::Object | Emit::Assembly | Emit::Llvm => {}
            Emit::Rust => unreachable!(),
        }
        if let Some(pdb) = symbols {
            fs::copy(output.with_extension("pdb"), &pdb)
                .map_err(|e| format!("{}: {e}", pdb.display()))?;
        }
        fs::copy(output, &self.output).map_err(|e| format!("{}: {e}", self.output.display()))?;
        if !hit && let Some(a) = artifact {
            a.publish(&compiled)?;
        }
        Ok(hit)
    }
    fn link_standalone(&self, unit: &LlvmUnit, input: &Path, output: &Path) -> BuildResult<()> {
        let target = unit.target.as_deref().unwrap_or(env!("EIDOS_HOST_TARGET"));
        let (_, bytes) = STANDALONE.iter().find(|(t,_)| *t == target)
            .ok_or_else(|| format!("no standalone runtime for {target}; supported targets are Windows x64 MSVC and x86_64/aarch64 Linux; rebuild with EIDOS_RUNTIME_TARGETS={target}"))?;
        let runtime = input.with_file_name("standalone.o");
        fs::write(&runtime, bytes).map_err(|e| e.to_string())?;
        let mut link = if target.contains("windows") {
            let mut cmd =
                Command::new(std::env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into()));
            cmd.args([
                "/nologo",
                "/machine:x64",
                "/nodefaultlib",
                "/subsystem:console",
                "/entry:eidos_start",
                "/opt:ref",
                "/stack:8388608",
            ])
            .arg(format!("/out:{}", output.display()))
            .args([
                "kernel32.lib",
                "shell32.lib",
                "ws2_32.lib",
                "bcrypt.lib",
                "synchronization.lib",
            ]);
            if let Some(pdb) = self.debug_symbols(unit) {
                cmd.arg("/debug:full")
                    .arg(format!("/pdb:{}", output.with_extension("pdb").display()))
                    .arg(format!(
                        "/pdbaltpath:{}",
                        std::path::absolute(pdb)
                            .map_err(|e| e.to_string())?
                            .display()
                    ));
            }
            cmd
        } else {
            let mut cmd = Command::new(
                std::env::var_os("LD_LLD")
                    .unwrap_or_else(|| format!("ld.lld{}", std::env::consts::EXE_SUFFIX).into()),
            );
            cmd.args([
                "-static",
                "--no-undefined",
                "--gc-sections",
                "-z",
                "noexecstack",
                "-e",
                "_start",
                "-o",
            ])
            .arg(output);
            cmd
        };
        link.arg(input).arg(runtime);
        for path in &self.links {
            link.arg(path.canonicalize().map_err(|e| e.to_string())?);
        }
        run(&mut link)?;
        Ok(())
    }
    fn compiler(&self, unit: &LlvmUnit) -> Command {
        let mut cmd = Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()));
        cmd.arg(if unit.debug { "-O0" } else { "-O3" })
            .arg("-ffp-contract=off");
        if unit.debug {
            cmd.arg("-fno-omit-frame-pointer");
        }
        if let Some(sanitizer) = unit.sanitizer {
            cmd.arg(format!("-fsanitize={}", sanitizer.name()))
                .arg("-fno-omit-frame-pointer");
        }
        if self.native_cpu {
            cmd.arg("-march=native");
        }
        if let Some(triple) = &unit.target {
            cmd.arg(format!("--target={triple}"));
        }
        if unit.freestanding {
            cmd.args(["-ffreestanding", "-fno-builtin"]);
            if unit.standalone
                && unit
                    .target
                    .as_deref()
                    .unwrap_or(env!("EIDOS_HOST_TARGET"))
                    .starts_with("aarch64-")
            {
                cmd.arg("-mno-outline-atomics");
            }
        }
        if self.scalar {
            cmd.args(["-fno-vectorize", "-fno-slp-vectorize"]);
        }
        cmd
    }
    fn clang(
        &self,
        unit: &LlvmUnit,
        input: &Path,
        output: &Path,
        kind: Emit,
        report: Option<&mut String>,
    ) -> BuildResult<()> {
        let mut cmd = self.compiler(unit);
        cmd.arg(input);
        match kind {
            Emit::Assembly => {
                cmd.arg("-S");
            }
            Emit::Object => {
                cmd.arg("-c");
            }
            Emit::Exe => {
                if unit.freestanding {
                    cmd.arg("-nostdlib");
                }
                if let Some(pdb) = self.debug_symbols(unit) {
                    let final_path = std::path::absolute(pdb).map_err(|e| e.to_string())?;
                    cmd.args(["-Xlinker", "/DEBUG:FULL", "-Xlinker"])
                        .arg(format!("/PDB:{}", output.with_extension("pdb").display()))
                        .arg("-Xlinker")
                        .arg(format!("/PDBALTPATH:{}", final_path.display()));
                }
                let target = unit.target.as_deref().unwrap_or(env!("EIDOS_HOST_TARGET"));
                if (target.contains("windows-gnu") || target.contains("mingw"))
                    && unit.source.contains("define i32 @wmain(")
                {
                    cmd.arg("-municode");
                }
                cmd.args(unit.runtime(input.parent().unwrap())?);
                if unit.format_runtime
                    && (target.contains("windows-gnu") || target.contains("mingw"))
                {
                    cmd.arg("-lws2_32");
                }
                for link in &self.links {
                    cmd.arg(link.canonicalize().map_err(|e| e.to_string())?);
                }
                if !unit.freestanding && unit.source.contains("@pthread_create(") {
                    cmd.arg("-pthread");
                }
                if !unit.freestanding
                    && (target.contains("linux")
                        || target.contains("freebsd")
                        || target.contains("android"))
                    && (unit.source.contains("@llvm.fma.") || unit.source.contains(" = frem "))
                {
                    cmd.arg("-lm");
                }
            }
            _ => unreachable!(),
        }
        if report.is_some() {
            cmd.args([
                "-Rpass=loop-vectorize",
                "-Rpass-analysis=loop-vectorize",
                "-Rpass-missed=loop-vectorize",
                "-fno-color-diagnostics",
            ]);
        }
        let diagnostics = run(cmd.arg("-o").arg(output))?;
        if let Some(out) = report {
            *out = vector_remarks(&diagnostics);
        }
        Ok(())
    }
}

fn vector_remarks(diagnostics: &str) -> String {
    let mut seen = Set::new();
    let mut out = String::new();
    for line in diagnostics.lines().filter(|s| s.contains("[-Rpass")) {
        if !seen.insert(line) {
            continue;
        }
        // Clang's C pragmas and fast-math suggestions are not available
        // in Eidos. Preserve the reason and pass ID.
        if let Some((reason, advice)) = line.split_once("; allow reordering")
            && let Some((_, pass)) = advice.rsplit_once(" [-Rpass")
        {
            writeln!(out, "{reason} [-Rpass{pass}").unwrap();
        } else {
            writeln!(out, "{line}").unwrap();
        }
    }
    if out.is_empty() {
        out.push_str("LLVM emitted no loop vectorization remarks.\n");
    }
    out
}
