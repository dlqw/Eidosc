//! Build the fixed runtime once alongside eidosc. The Eidos driver only
//! links the target object and never invokes rustc on the direct path.
use std::{
    collections::BTreeSet,
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[path = "runtime/noalloc.rs"]
mod noalloc;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(eidos_standalone)");
    println!("cargo:rerun-if-changed=runtime/standalone");
    let host = env::var("TARGET").unwrap();
    // Give the legacy CLI the same stack reserve as Eidos executables on
    // Windows. The MSVC default can overflow on nested macros in debug builds.
    if host.ends_with("-windows-msvc") {
        println!("cargo:rustc-link-arg-bin=eidosc=/STACK:8388608");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=runtime/format.rs");
    println!("cargo:rerun-if-changed=runtime/integer.rs");
    println!("cargo:rerun-if-changed=runtime/system.rs");
    println!("cargo:rerun-if-changed=runtime/random.rs");
    println!("cargo:rerun-if-changed=runtime/clock.rs");
    println!("cargo:rerun-if-changed=runtime/net.rs");
    println!("cargo:rerun-if-changed=runtime/file.rs");
    println!("cargo:rerun-if-changed=runtime/text.rs");
    println!("cargo:rerun-if-changed=runtime/zones_core.rs");
    println!("cargo:rerun-if-changed=runtime/locales.rs");
    println!("cargo:rerun-if-changed=runtime/locales_core.rs");
    println!("cargo:rerun-if-changed=runtime/locales_data.rs");
    println!("cargo:rerun-if-changed=runtime/deflate.rs");
    println!("cargo:rerun-if-changed=runtime/zones.rs");
    println!("cargo:rerun-if-changed=runtime/zones_data.rs");
    println!("cargo:rerun-if-changed=runtime/unicode_core.rs");
    println!("cargo:rerun-if-changed=runtime/unicode.rs");
    println!("cargo:rerun-if-changed=runtime/unicode_data.rs");
    println!("cargo:rerun-if-changed=runtime/noalloc.rs");
    println!("cargo:rustc-env=EIDOS_HOST_TARGET={host}");
    if host == "wasm32-unknown-unknown" {
        // The web interpreter never links native objects.
        fs::write(out.join("runtime_index.rs"), "&[]").unwrap();
        fs::write(out.join("standalone_index.rs"), "&[]").unwrap();
        fs::write(out.join("runtime_noalloc.rs"), "&[]").unwrap();
        return;
    }
    println!("cargo:rerun-if-env-changed=EIDOS_RUNTIME_TARGETS");
    println!("cargo:rerun-if-env-changed=EIDOS_RUNTIME_SYSROOT");
    println!("cargo:rerun-if-env-changed=LLVM_OBJCOPY");
    let extra = env::var("EIDOS_RUNTIME_TARGETS").unwrap_or_default();
    let targets = extra
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .chain([host.as_str()])
        .collect::<BTreeSet<_>>();
    let sysroot = env::var_os("EIDOS_RUNTIME_SYSROOT").map(PathBuf::from);
    let mut index = String::from("&[\n");
    let mut standalone = String::from("&[\n");
    for target in targets {
        assert!(
            target.starts_with(|c: char| c.is_ascii_alphanumeric())
                && target
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)),
            "invalid runtime target {target:?}"
        );
        let runtime = out.join(target);
        fs::create_dir_all(&runtime).unwrap();
        let root = if target == host {
            None
        } else {
            sysroot.as_deref()
        };
        compile(target, &runtime, root, false);
        if matches!(
            target,
            "x86_64-pc-windows-msvc"
                | "x86_64-unknown-linux-gnu"
                | "aarch64-unknown-linux-gnu"
                | "x86_64-unknown-linux-musl"
                | "aarch64-unknown-linux-musl"
        ) {
            let dir = runtime.join("standalone");
            fs::create_dir_all(&dir).unwrap();
            compile(target, &dir, root, true);
            if target.contains("-linux-") {
                strip_runtime_debug(&dir.join("eidos_format.o"));
            }
            writeln!(
                standalone,
                r#"("{target}", include_bytes!("{target}/standalone/eidos_format.o")),"#
            )
            .unwrap();
        }
        writeln!(
            index,
            r#"("{target}", include_bytes!("{target}/eidos_format.o")),"#
        )
        .unwrap();
    }
    index.push(']');
    standalone.push(']');
    fs::write(out.join("standalone_index.rs"), standalone).unwrap();
    fs::write(out.join("runtime_index.rs"), index).unwrap();
    // All bundled targets must have passed the same check.
    fs::write(
        out.join("runtime_noalloc.rs"),
        format!("&{:?}", noalloc::ROOTS),
    )
    .unwrap();
}

// LTO can copy precompiled core's DWARF into the runtime even at
// debuginfo=0. After --gc-sections the discarded functions leave stale
// ranges. Strip only this object, before adding any Eidos debug info.
fn strip_runtime_debug(object: &Path) {
    let tool = env::var_os("LLVM_OBJCOPY")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let libdir = Command::new(env::var_os("RUSTC").unwrap())
                .args(["--print", "target-libdir"])
                .output()
                .expect("cannot locate Rust's host libraries");
            assert!(
                libdir.status.success(),
                "cannot locate Rust's host libraries"
            );
            let dir = String::from_utf8(libdir.stdout).unwrap();
            let tool = Path::new(dir.trim())
                .with_file_name("bin")
                .join(format!("rust-objcopy{}", env::consts::EXE_SUFFIX));
            if tool.is_file() {
                tool
            } else {
                "llvm-objcopy".into()
            }
        });
    let status = Command::new(tool)
        .arg("--strip-debug")
        .arg(object)
        .status()
        .expect("set LLVM_OBJCOPY to llvm-objcopy for the Linux standalone runtime");
    assert!(status.success(), "cannot strip runtime debug info");
}

fn compile(target: &str, out: &Path, sysroot: Option<&Path>, standalone: bool) {
    let mut compiler = Command::new(env::var_os("RUSTC").unwrap());
    if standalone {
        compiler.args(["--cfg", "eidos_standalone"]);
        if target.starts_with("aarch64-") {
            // Emit baseline LL/SC sequences without libgcc's LSE resolver.
            compiler.arg("-Ctarget-feature=-outline-atomics");
        }
    }
    if let Some(root) = sysroot {
        compiler.arg("--sysroot").arg(root);
        println!(
            "cargo:rerun-if-changed={}/lib/rustlib/{target}/lib",
            root.display()
        );
    }
    // Requesting link as well as obj makes rustc include the used parts
    // of core in the LTO object, without bundling a whole static archive.
    let status = compiler
        .args([
            "--edition=2024",
            "--crate-name=eidos_format",
            "--crate-type=staticlib",
            "--emit=obj,link,llvm-ir",
            "-Cpanic=abort",
            "-Clto=fat",
            "-Ccodegen-units=1",
            "-Copt-level=s",
            "-Crelocation-model=pic",
            "--target",
            target,
            "--out-dir",
        ])
        .arg(out)
        .arg("runtime/format.rs")
        .status()
        .expect("cannot build Eidos formatting runtime");
    assert!(status.success(), "Eidos runtime build failed for {target}");
    let ir = fs::read_to_string(out.join("eidos_format.ll")).unwrap();
    noalloc::verify(&ir, noalloc::ROOTS)
        .unwrap_or_else(|path| panic!("unverified runtime allocation on {target}: {path}"));
}
