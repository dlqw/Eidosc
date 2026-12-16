use eidosc::{Build, CheckedProgram, Emit, LlvmOptions};
use std::{collections::BTreeSet, path::Path, process::Command};

const ADJUST: &str = include_str!("../examples/freestanding/adjust.eidos");
const MANAGED: &str = include_str!("../examples/freestanding/managed.eidos");

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn tool(var: &str, name: &str) -> Command {
    Command::new(
        std::env::var_os(var)
            .unwrap_or_else(|| format!("{name}{}", std::env::consts::EXE_SUFFIX).into()),
    )
}
fn undefined(path: &Path) -> BTreeSet<String> {
    run(tool("LLVM_NM", "llvm-nm")
        .args(["--undefined-only", "--just-symbol-name"])
        .arg(path))
    .lines()
    .map(str::to_owned)
    .collect()
}
fn emit(source: &str, path: &Path, target: Option<&str>) {
    let checked = CheckedProgram::analyze(source).unwrap();
    let unit = checked
        .compile_llvm_with(
            None,
            LlvmOptions {
                target,
                freestanding: target.is_none(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!unit.format_runtime);
    Build {
        emit: Emit::Object,
        output: path.to_owned(),
        native_cpu: false,
        scalar: false,
        links: vec![],
    }
    .write_llvm(&unit)
    .unwrap();
}

#[test]
fn no_os_targets_link_without_libc_and_only_request_reachable_services() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let math = dir.join("adjust.o");
    let managed = dir.join("managed.o");
    let arena = dir.join("arena.o");
    let image = dir.join("linked.elf");
    for target in ["x86_64-unknown-none-elf", "aarch64-none-elf"] {
        emit(ADJUST, &math, Some(target));
        assert!(undefined(&math).is_empty());
        run(tool("LD_LLD", "ld.lld")
            .args(["--no-undefined", "-e", "ed_adjust"])
            .arg(&math)
            .arg("-o")
            .arg(&image));
        assert!(undefined(&image).is_empty());
        emit(MANAGED, &managed, Some(target));
        let expected = [
            "eidos_host_abort",
            "eidos_host_alloc",
            "eidos_host_free",
            "eidos_host_realloc",
        ];
        assert_eq!(
            undefined(&managed),
            expected.into_iter().map(String::from).collect()
        );
        run(tool("CLANG", "clang")
            .arg(format!("--target={target}"))
            .args([
                "-O2",
                "-ffreestanding",
                "-fno-builtin",
                "-c",
                "examples/freestanding/arena.c",
                "-o",
            ])
            .arg(&arena));
        assert!(undefined(&arena).is_empty());
        run(tool("LD_LLD", "ld.lld")
            .args(["--no-undefined", "-e", "ed_total"])
            .arg(&managed)
            .arg(&arena)
            .arg("-o")
            .arg(&image));
        assert!(undefined(&image).is_empty());
    }
}

#[test]
fn a_c_host_observes_release_output_and_all_fatal_branches() {
    let tmp = tempfile::tempdir().unwrap();
    let obj = tmp.path().join("embedded.o");
    let exe = tmp
        .path()
        .join("test")
        .with_extension(Emit::Exe.extension());
    let src = format!(
        r#"{MANAGED}
        @export pub logValue :: i32 ->{{IO}} i32 {{ (x) => trace(x) }}
        @export pub mapped :: i32 -> i32 {{
            (x) => fold(fn(a,b){{a+b}}, 0, map(n => n+1,[x,0]))
        }}"#
    );
    emit(&src, &obj, None);
    run(tool("CLANG", "clang")
        .args(["-O2", "tests/fixtures/host.c"])
        .arg(&obj)
        .arg("-o")
        .arg(&exe));
    run(&mut Command::new(&exe));
    for fault in ["alloc", "realloc", "zero", "overflow"] {
        let status = Command::new(&exe).arg(fault).status().unwrap();
        assert_eq!(status.code(), Some(73), "{fault}");
    }
}

#[test]
fn services_cannot_be_shadowed_by_foreign_symbols() {
    let src = r#"
        extern "C" eidos_host_abort: i32 ->{FFI} i32;
        @export pub call :: i32 ->{FFI} i32 { (x) => unsafe { eidos_host_abort(1/x) } }
    "#;
    let checked = CheckedProgram::analyze(src).unwrap();
    let err = checked
        .compile_llvm(None, Some("aarch64-none-elf"))
        .err()
        .unwrap();
    assert_eq!(err.code, "E620");
    assert!(err.message.contains("eidos_host_abort"));
}

#[test]
fn example_arena_preserves_live_bytes_and_recovers_the_full_region() {
    let tmp = tempfile::tempdir().unwrap();
    let obj = tmp.path().join("managed.o");
    let exe = tmp
        .path()
        .join("arena")
        .with_extension(Emit::Exe.extension());
    emit(MANAGED, &obj, None);
    let mut clang = tool("CLANG", "clang");
    if cfg!(feature = "asan-tests") {
        clang.arg("-fsanitize=address");
    }
    run(clang
        .args([
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "tests/fixtures/arena.c",
            "examples/freestanding/arena.c",
        ])
        .arg(obj)
        .arg("-o")
        .arg(&exe));
    run(&mut Command::new(&exe));
}
