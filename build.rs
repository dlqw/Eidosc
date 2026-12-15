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

fn main() {
    let host = env::var("TARGET").unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=runtime/format.rs");
    println!("cargo:rerun-if-changed=runtime/file.rs");
    println!("cargo:rerun-if-changed=runtime/text.rs");
    println!("cargo:rustc-env=EIDOS_HOST_TARGET={host}");
    println!("cargo:rerun-if-env-changed=EIDOS_RUNTIME_TARGETS");
    println!("cargo:rerun-if-env-changed=EIDOS_RUNTIME_SYSROOT");
    let extra = env::var("EIDOS_RUNTIME_TARGETS").unwrap_or_default();
    let targets = extra
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .chain([host.as_str()])
        .collect::<BTreeSet<_>>();
    let sysroot = env::var_os("EIDOS_RUNTIME_SYSROOT").map(PathBuf::from);
    let mut index = String::from("&[\n");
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
        compile(
            target,
            &runtime,
            if target == host {
                None
            } else {
                sysroot.as_deref()
            },
        );
        writeln!(
            index,
            r#"("{target}", include_bytes!("{target}/eidos_format.o")),"#
        )
        .unwrap();
    }
    index.push(']');
    fs::write(out.join("runtime_index.rs"), index).unwrap();
}

fn compile(target: &str, out: &Path, sysroot: Option<&Path>) {
    let mut compiler = Command::new(env::var_os("RUSTC").unwrap());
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
            "--emit=obj,link",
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
}
