//! Runs on each supported native host. For cross checks set
//! EIDOS_RUNTIME_TARGETS when building and running cargo test.
#![cfg(any(
    all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"),
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn compiler() -> Command {
    Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
}

fn build(dir: &Path, name: &str, source: &str, target: Option<&str>) -> PathBuf {
    build_with_options(dir, name, source, target, &[])
}

fn build_with_options(
    dir: &Path,
    name: &str,
    source: &str,
    target: Option<&str>,
    options: &[&str],
) -> PathBuf {
    let input = dir.join(format!("{name}.eidos"));
    std::fs::write(&input, source).unwrap();
    let output = dir
        .join(name)
        .with_extension(std::env::consts::EXE_EXTENSION);
    let mut cmd = compiler();
    cmd.arg("build")
        .arg(input)
        .args(options)
        .args(["--standalone", "-o"])
        .arg(&output);
    if let Some(root) = std::env::var_os("EIDOS_TEST_RUNTIME_DIR") {
        let t = target.unwrap_or(env!("EIDOS_HOST_TARGET"));
        cmd.args(["--target", t, "--runtime-object"])
            .arg(PathBuf::from(root).join(format!("{t}.o")));
    } else if let Some(t) = target {
        cmd.args(["--target", t]);
    }
    let r = cmd.output().unwrap();
    assert!(
        r.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    let windows = target.map_or(cfg!(windows), |t| t.contains("windows"));
    let tool = std::env::var_os("LLVM_READOBJ").unwrap_or_else(|| "llvm-readobj".into());
    let mut inspect = Command::new(tool);
    if windows {
        inspect.arg("--coff-imports");
    } else {
        inspect.args(["--program-headers", "--needed-libs"]);
    }
    let headers = inspect.arg(&output).output().unwrap();
    assert!(headers.status.success());
    let details = String::from_utf8(headers.stdout).unwrap().to_lowercase();
    if windows {
        let mut kernel = false;
        for dll in details
            .lines()
            .filter_map(|s| s.trim().strip_prefix("name: "))
        {
            assert!(
                matches!(
                    dll,
                    "kernel32.dll" | "shell32.dll" | "bcrypt.dll" | "ws2_32.dll"
                ) || dll.starts_with("api-ms-win-core-synch-"),
                "unexpected import {dll}"
            );
            kernel |= dll == "kernel32.dll";
        }
        assert!(kernel);
    } else {
        assert!(
            !details.contains("pt_interp") && !details.contains("pt_dynamic"),
            "{details}"
        );
        assert!(details.contains("pt_load"));
    }
    output
}

fn run(program: &Path) -> String {
    let result = Command::new(program)
        .current_dir(program.parent().unwrap())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    String::from_utf8(result.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

#[test]
fn redirected_child_keeps_arguments_errors_and_exit_status() {
    let dir = tempfile::tempdir().unwrap();
    let src = include_str!("fixtures/process_output.eidos");
    let exe = build(dir.path(), "process_output", src, None);
    let result = Command::new(&exe)
        .arg(&exe)
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stderr, b"child diagnostic\n");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("out Ω.txt")).unwrap(),
        "child|雪||a b"
    );
}

#[test]
fn file_identity_and_atomic_replacement_preserve_aliases() {
    let dir = tempfile::tempdir().unwrap();
    let src = include_str!("fixtures/file_replace.eidos");
    let exe = build(dir.path(), "replace", src, None);
    let original = dir.path().join("original");
    let alias = dir.path().join("alias");
    std::fs::write(&original, b"first").unwrap();
    std::fs::hard_link(&original, &alias).unwrap();
    std::fs::write(dir.path().join("new Ω"), b"second").unwrap();
    assert_eq!(run(&exe), "Ok(true)");
    assert_eq!(std::fs::read(original).unwrap(), b"second");
    assert_eq!(std::fs::read(alias).unwrap(), b"first");
}

#[test]
fn byte_services_revoke_retained_operations_before_closing() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("fixtures/file_service.eidos");
    let exe = build(dir.path(), "service", source, None);
    let path = dir.path().join("new.txt");
    let result = Command::new(exe).arg(&path).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout).unwrap().trim_end(),
        "([97], [98, 99], Err(CloseFailed), Err(CloseFailed))"
    );
    assert_eq!(std::fs::read(path).unwrap(), b"abc");
}

#[test]
fn fused_multiply_add_rounds_once_without_libm() {
    let src = include_str!("fixtures/standalone_fma.eidos");
    let dir = tempfile::tempdir().unwrap();
    let reference = eidosc::CheckedProgram::analyze(src)
        .unwrap()
        .interpret("main")
        .unwrap();
    let exe = build(dir.path(), "fused", src, None);
    assert_eq!(run(&exe), reference.trim_end());
    assert!(reference.contains("-0.0") && reference.contains("NaN") && reference.contains("e-32"));
}

#[test]
fn floating_remainder_preserves_subnormals_and_signed_zero_without_libm() {
    let src = include_str!("fixtures/standalone_remainder.eidos");
    let dir = tempfile::tempdir().unwrap();
    let reference = eidosc::CheckedProgram::analyze(src)
        .unwrap()
        .interpret("main")
        .unwrap();
    let exe = build(dir.path(), "remainder", src, None);
    assert_eq!(run(&exe), reference.trim_end());
    assert!(
        reference.contains("-0.0") && reference.contains("NaN") && reference.contains("5e-324")
    );
}

#[test]
fn debug_info_describes_shared_state_without_a_union_tag() {
    let tmp = tempfile::tempdir().unwrap();
    let program = build_with_options(
        tmp.path(),
        "shared",
        include_str!("../examples/standalone.eidos"),
        None,
        &["--debug"],
    );
    assert_eq!(run(&program), r#"Ok(Ok(("ready", 1, true)))"#);
    if cfg!(windows) {
        assert!(program.with_extension("pdb").is_file());
    } else {
        check_dwarf(&program);
    }
}

fn check_dwarf(program: &Path) {
    let tool = std::env::var_os("LLVM_DWARFDUMP").unwrap_or_else(|| "llvm-dwarfdump".into());
    let verified = Command::new(&tool)
        .arg("--verify")
        .arg(program)
        .output()
        .unwrap();
    assert!(verified.status.success(), "{verified:?}");
    let info = Command::new(tool)
        .arg("--debug-info")
        .arg(program)
        .output()
        .unwrap();
    assert!(info.status.success());
    assert!(String::from_utf8_lossy(&info.stdout).contains("Async.Shared(u64).state"));
}

#[test]
fn startup_stdio_files_environment_and_child_arguments() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let child = build(
        d,
        "child",
        r#"
    main :: () {
        _ := File.withCreate("child.txt", file => File.writeText(file, Text.join("|", args())));
        ()
    }"#,
        None,
    );
    let program = build(
        d,
        "parent",
        r#"
    main :: () {
        bytes := Console.readBytes(8) orelse [];
        _ := Console.writeBytes(bytes);
        _ := Console.errorText("diagnostic");
        _ := println(args());
        _ := println((Console.readBytes(1), Console.readBytes(-1)));
        _ := println((Process.id() != 0, Env.get("EIDOS_TEST"), Option.isSome(Clock.unixMillis()), Option.isSome(Random.systemSeed())));
        _ := println(Directory.create("测试"));
        path := match { (Ok(name)) => name, (Err(_)) => "", }(Path.join(Path.Posix, "测试/./子目录", "../海"));
        _ := println(File.withCreate(path, f => File.writeText(f, "hello")));
        _ := println(File.withCreate("测试/海", f => File.writeText(f, "bad")));
        _ := println(File.withRead("测试/海", f => File.readText(f)));
        _ := println(Directory.list("测试"));
        _ := println(File.remove("测试/海"));
        _ := println(Directory.removeEmpty("测试"));
        _ := println(Process.run(get(args(), 0) orelse "", ["雪", "", "a b"]));
        Process.run("eidos-definitely-missing-binary", [])
    }"#,
        None,
    );
    let mut p = Command::new(program)
        .arg(child)
        .args(["a b", "", "雪"])
        .env("EIDOS_TEST", "中文")
        .current_dir(d)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(&[0, 1, 255, 42]).unwrap();
    let result = p.wait_with_output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(&result.stdout[..4], &[0, 1, 255, 42]);
    assert_eq!(result.stderr, b"diagnostic");
    let out = std::str::from_utf8(&result.stdout[4..]).unwrap();
    let mut lines = out.lines();
    assert!(
        lines.next().unwrap().ends_with(r#""a b", "", "雪"]"#),
        "{out}"
    );
    assert_eq!(
        lines.collect::<Vec<_>>(),
        [
            "(Some([]), None)",
            r#"(true, Ok("中文"), true, true)"#,
            "Ok(())",
            "Some(true)",
            "None",
            r#"Some(Some("hello"))"#,
            r#"Ok(["海"])"#,
            "Ok(())",
            "Ok(())",
            "Ok(Exited(0))",
            "Err(NotFound)"
        ]
    );
    assert_eq!(
        std::fs::read_to_string(d.join("child.txt")).unwrap(),
        "雪||a b"
    );
    assert!(!d.join("测试").exists());
}

#[test]
fn virtual_pages_heap_reuse_and_parallel_synchronization() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let memory = build(
        d,
        "memory",
        include_str!("fixtures/standalone_memory.eidos"),
        None,
    );
    assert_eq!(run(&memory), "(true, true, true, true)");
    let sync = build(
        d,
        "sync",
        include_str!("fixtures/standalone_sync.eidos"),
        None,
    );
    for _ in 0..3 {
        assert_eq!(
            run(&sync),
            "(Err(Timeout), Ok(()), Ok(Ok(())), 20000, 20000, 20000, 7, 13)"
        );
    }
}

#[test]
fn sockets_tasks_and_timeouts() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let source = include_str!("../examples/network.eidos");
    for (name, addr) in [("v4", "127.0.0.1"), ("v6", "::1")] {
        let binary = build(d, name, &source.replace("127.0.0.1", addr), None);
        assert_eq!(run(&binary), "(Ok(true), Ok(true))");
    }
    let binary = build(
        d,
        "async_udp",
        include_str!("../examples/async_datagram.eidos"),
        None,
    );
    assert_eq!(run(&binary), "Ok(true)");
    let service = build(
        d,
        "service",
        include_str!("fixtures/net_service.eidos"),
        None,
    );
    assert_eq!(run(&service), "Ok(true)");
    let timeout = build(
        d,
        "timeout",
        r#"main :: () => Net.withUdp("127.0.0.1", 0, socket =>
       Ok(Net.receiveFrom(socket, 2) == Err(Net.Failed(Net.Timeout, 0))));"#,
        None,
    );
    assert_eq!(run(&timeout), "Ok(true)");
}

#[test]
fn standalone_rejects_conflicting_entry_and_link_modes() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("entry.eidos");
    let output = tmp.path().join("program");
    std::fs::write(&input, "main :: () => 42;").unwrap();
    for options in [
        &["--freestanding"][..],
        &["--emit", "obj"],
        &["--target", "aarch64-none-elf"],
    ] {
        let r = compiler()
            .arg("build")
            .arg(&input)
            .arg("--standalone")
            .args(options)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        assert!(!r.status.success(), "{options:?}");
        let message = String::from_utf8_lossy(&r.stderr);
        assert!(message.contains("standalone"), "{options:?}: {message}");
        assert!(!output.exists());
    }
}

#[test]
fn private_primitives_and_escaping_blocks_are_rejected() {
    let reject = |src: &str, code: &str| {
        assert_eq!(eidosc::check(src).unwrap_err().code, code, "{src}");
        if std::env::var_os("EIDOS_TEST_NATIVE").is_some() {
            let dir = tempfile::tempdir().unwrap();
            let input = dir.path().join("invalid.eidos");
            std::fs::write(&input, src).unwrap();
            let r = compiler().arg("check").arg(&input).output().unwrap();
            let message = String::from_utf8_lossy(&r.stderr);
            assert!(
                !r.status.success() && message.contains(code),
                "{src}: {message}"
            );
        }
    };
    for probe in [
        "Memory.rawReserve(4, 0)",
        r#"File.rawReplace("one\0two")"#,
        r#"File.rawPrepareEdit("one\0two")"#,
        r#"File.rawPublish("one\0two")"#,
        r#"File.tryWithLock("guard", _ => Ok(()))"#,
        r#"Process.invokeOutput("out\0child")"#,
        "Memory.rawRelease(1, 4, 0)",
        "Async.word(1, 0, 0, 0)",
        "Async.park(1, 0, 1)",
    ] {
        let src = format!("main :: () => unsafe {{ {probe} }};");
        reject(&src, "E401");
    }
    for body in ["b", "Some(b)", "fn(x) { Memory.blockRead8(b, x) }"] {
        let src = format!("main :: () => Memory.withPages(64, fn(b) {{ {body} }});");
        reject(&src, "E402");
    }
}

#[test]
fn bundled_linux_targets_have_no_interpreter_or_dynamic_segment() {
    for target in option_env!("EIDOS_RUNTIME_TARGETS")
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| {
            matches!(
                *s,
                "x86_64-unknown-linux-gnu"
                    | "aarch64-unknown-linux-gnu"
                    | "x86_64-unknown-linux-musl"
                    | "aarch64-unknown-linux-musl"
            )
        })
    {
        let d = tempfile::tempdir().unwrap();
        build(
            d.path(),
            "fused",
            include_str!("fixtures/standalone_fma.eidos"),
            Some(target),
        );
        build(
            d.path(),
            "remainder",
            include_str!("fixtures/standalone_remainder.eidos"),
            Some(target),
        );
        build(
            d.path(),
            "async_udp",
            include_str!("../examples/async_datagram.eidos"),
            Some(target),
        );
        check_dwarf(&build_with_options(
            d.path(),
            "shared",
            include_str!("../examples/standalone.eidos"),
            Some(target),
            &["--debug"],
        ));
    }
}
