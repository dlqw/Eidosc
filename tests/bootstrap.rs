//! Exercise the Eidos driver as a process. The reference compiler is only
//! needed to build it, never to tokenize an input or report an error.
#![cfg(any(
    all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"),
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn compiler() -> Command {
    Command::new(env!("CARGO_BIN_EXE_eidosc"))
}

fn build(input: &Path, dir: &Path, name: &str) -> PathBuf {
    let binary = dir
        .join(name)
        .with_extension(std::env::consts::EXE_EXTENSION);
    if input == Path::new("compiler") {
        // Share a single fresh build within this test process. Every test
        // gets its own executable and directory, including on Windows.
        static FRONT: std::sync::OnceLock<(Vec<u8>, fs::Permissions)> = std::sync::OnceLock::new();
        let (bytes, mode) = FRONT.get_or_init(|| {
            let temp = tempfile::tempdir().unwrap();
            let path = temp
                .path()
                .join("front")
                .with_extension(std::env::consts::EXE_EXTENSION);
            compile(input, &path);
            (
                fs::read(&path).unwrap(),
                fs::metadata(&path).unwrap().permissions(),
            )
        });
        fs::write(&binary, bytes).unwrap();
        fs::set_permissions(&binary, mode.clone()).unwrap();
    } else {
        compile(input, &binary);
    }
    binary
}

fn compile(input: &Path, binary: &Path) {
    let output = compiler()
        .arg("build")
        .arg(input)
        .args(["--standalone", "--no-cache", "--offline", "-o"])
        .arg(binary)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

fn check(output: Output, code: i32, stdout: &str, stderr: &str) {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), stdout);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), stderr);
}

#[test]
fn explicit_status_returns_after_scoped_io_in_every_execution_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("code.eidos");
    fs::write(
        &path,
        r#"
        main :: () {
            name := Array.get(args(), 0) orelse "";
            File.withCreate(name, f => {
                _ := File.writeText(f, "done");
                _ := Console.errorText("diagnostic");
                Process.status(201)
            }) orelse Process.status(7)
        }"#,
    )
    .unwrap();
    for flags in [
        &["interpret"][..],
        &["run", "--no-cache"],
        &["run", "--standalone", "--no-cache"],
        &["run", "--backend", "rust"],
    ] {
        let file = dir.join("输出.txt");
        let run = || {
            compiler()
                .arg(flags[0])
                .arg(&path)
                .args(&flags[1..])
                .arg("--")
                .arg(&file)
                .output()
                .unwrap()
        };
        check(run(), 201, "", "diagnostic");
        assert_eq!(fs::read(&file).unwrap(), b"done");
        check(run(), 7, "", "");
        fs::remove_file(file).unwrap();
    }
    let p = eidosc::CheckedProgram::analyze("main :: () => Process.status(255);").unwrap();
    assert_eq!(
        p.interpret_with_status("main", &[]).unwrap(),
        (String::new(), 255)
    );
    let p = eidosc::CheckedProgram::analyze("main :: () => 17;").unwrap();
    assert_eq!(
        p.interpret_with_status("main", &[]).unwrap(),
        ("17\n".into(), 0)
    );
    assert!(eidosc::check("main :: () => Process.status(256);").is_err());
    assert!(eidosc::check("main :: () => Process.StatusCode(7);").is_err());
}

#[test]
fn driver_reports_child_failure_without_invoking_a_shell() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let child = dir.join("child.eidos");
    let parent = dir.join("parent.eidos");
    fs::write(
        &child,
        r#"main :: () => match {
        (true) => Process.status(13),
        (false) => Process.status(0),
    }(args() == ["a b", "", "雪"]);"#,
    )
    .unwrap();
    fs::write(&parent, format!(r#"
        Driver :: module {{ {} }}
        main :: () => Driver.finish(Driver.tool(Array.get(args(), 0) orelse "", Array.drop(1, args())));
    "#, include_str!("../compiler/src/driver.eidos"))).unwrap();
    let child = build(&child, dir, "child program");
    let parent = build(&parent, dir, "driver");
    let program = child.to_str().unwrap();
    check(
        Command::new(&parent).arg(program).output().unwrap(),
        0,
        "",
        "",
    );
    check(
        Command::new(&parent)
            .args([program, "a b", "", "雪"])
            .output()
            .unwrap(),
        1,
        "",
        &format!("{program} exited with status 13\n"),
    );
    check(
        Command::new(&parent)
            .arg("eidos-no-such-tool-371")
            .output()
            .unwrap(),
        1,
        "",
        "eidos-no-such-tool-371: NotFound\n",
    );
}

#[test]
fn cli_keeps_diagnostics_separate_from_output() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let binary = build(Path::new("compiler"), dir, "eidosc-bootstrap");
    let run = |args: &[&str]| {
        Command::new(&binary)
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    check(
        run(&["--help"]),
        0,
        "eidosc tokens|parse|recover FILE\neidosc deps|lock|expand|resolve|kinds|instances|infer|ir|check PROJECT [--locked] [--offline]\neidosc type|interpret PROJECT [--entry NAME] [--locked] [--offline] [-- ARGS...]\neidosc fmt FILE_OR_PROJECT [--check|--stdout] [--offline]\neidosc lsp\neidosc package PROJECT -o REGISTRY_DIRECTORY [--offline]\neidosc build|run|emit PROJECT [--backend llvm|rust] [--standalone|--freestanding] [--target TRIPLE] [--emit rust|llvm|asm|obj|lib|runtime|exe] [-o OUTPUT] [--runtime-object FILE] [--link FILE] [--sanitize address|thread] [--locked] [--offline] [--no-cache] [-- ARGS...]\n",
        "",
    );
    check(
        run(&["tokens"]),
        2,
        "",
        "usage: eidosc tokens|parse|recover FILE\neidosc deps|lock|expand|resolve|kinds|instances|infer|ir|check PROJECT [--locked] [--offline]\neidosc type|interpret PROJECT [--entry NAME] [--locked] [--offline] [-- ARGS...]\neidosc fmt FILE_OR_PROJECT [--check|--stdout] [--offline]\neidosc lsp\neidosc package PROJECT -o REGISTRY_DIRECTORY [--offline]\neidosc build|run|emit PROJECT [--backend llvm|rust] [--standalone|--freestanding] [--target TRIPLE] [--emit rust|llvm|asm|obj|lib|runtime|exe] [-o OUTPUT] [--runtime-object FILE] [--link FILE] [--sanitize address|thread] [--locked] [--offline] [--no-cache] [-- ARGS...]\n",
    );
    check(
        run(&["tokens", "missing.eidos"]),
        1,
        "",
        "missing.eidos: NotFound\n",
    );
    fs::write(
        dir.join("坏 文件.eidos"),
        "// skip\r\nx :: () => \"海\" & 2;\n",
    )
    .unwrap();
    check(
        run(&["tokens", "坏 文件.eidos"]),
        1,
        "",
        "坏 文件.eidos:2:16 [E001] invalid character or string escape\nx :: () => \"海\" & 2;\n               ^\n",
    );
    fs::write(dir.join("integer.eidos"), "17").unwrap();
    check(
        run(&["tokens", "integer.eidos"]),
        0,
        "Number 0 2\nEnd 2 2\n",
        "",
    );
}

#[test]
fn loader_and_resolution_match_offline_projects_and_reject_invalid_scopes() {
    let tmp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), tmp.path(), "resolver");
    let cwd = std::env::current_dir().unwrap();
    let root = tmp.path().join("多包 项目");
    let run = |cmd: &str, path: &Path, locked: bool| {
        let mut command = Command::new(&driver);
        command
            .current_dir(tmp.path())
            .env("EIDOS_SYSROOT", &cwd)
            .arg(cmd)
            .arg(path)
            .arg("--offline");
        if locked {
            command.arg("--locked");
        }
        command.output().unwrap()
    };
    let reject = |cmd: &str, locked: bool, msg: &str| {
        let output = run(cmd, &root, locked);
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.stdout.is_empty() && output.status.code() == Some(1) && err.contains(msg),
            "{msg}: {output:?}"
        );
    };
    for sample in [
        "reflection",
        "comprehensions",
        "serialization",
        "dynamic",
        "constraints",
    ] {
        let result = run(
            "resolve",
            &cwd.join(format!("examples/{sample}.eidos")),
            false,
        );
        assert!(result.status.success(), "{result:?}");
    }
    for path in ["compiler", "examples/weather", "examples/inventory"] {
        let path = cwd.join(path);
        let reference = eidosc::Project::offline(&path, false).unwrap();
        reference.verify_lock().unwrap();
        check(run("deps", &path, true), 0, &reference.dependencies(), "");
        let result = run("resolve", &path, true);
        assert!(result.status.success(), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stdout).contains("Function main\n"));
    }
    check(
        run("resolve", &cwd.join("examples/weather/Eidos.toml"), true),
        0,
        "Function main\nModule Station\nFunction Station.readings\nModule Units\nFunction Units.offset\nFunction Units.celsius\nMacro Units.caption\n",
        "",
    );
    let write = |file: &str, text: &str| {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let manifest = |name: &str, version: &str, extra: &str| {
        format!("[package]\nname='{name}'\nversion='{version}'\nentry='lib.eidos'\n{extra}\n")
    };
    let app = |extra: &str| write("Eidos.toml", &manifest("app", "1.0.0", extra));
    let lib = |extra: &str| write("lib/Eidos.toml", &manifest("lib", "1.2.3", extra));
    let dep = |v: &str| format!("[dependencies]\nLib={{path='lib', version='{v}'}}");
    write("lib.eidos", "main :: () => Lib.read();");
    write("lib/lib.eidos", "pub read :: () -> i32 { () => 42 }");
    lib("");
    for v in [
        "1",
        "1.2.*",
        "~1.2",
        "^1.2",
        "1.x.x",
        "*",
        "=1.2.3",
        ">=1.0, <2",
        "^2",
        "<=1.1",
        "1.2.4",
        "1.02",
        ">1.2",
        "=1.2.3-beta",
        "1.2.x.4",
        "~1.2.3+build",
    ] {
        app(&dep(v));
        let result = run("deps", &root, false);
        let reference = eidosc::Project::offline(&root, false);
        assert_eq!(
            result.status.success(),
            reference.is_ok(),
            "{v}: {result:?}"
        );
        if let Ok(project) = reference {
            check(result, 0, &project.dependencies(), "");
        }
    }
    app(&dep("2"));
    reject(
        "deps",
        false,
        "dependency Lib requires Lib 2, found lib 1.2.3",
    );
    app(&format!("[modules]\nLib='lib.eidos'\n{}", dep("1")));
    reject("deps", false, "invalid or duplicate module Lib");
    app(&dep("1"));
    lib("[dependencies]\nApp={path='..',version='1'}");
    reject("deps", false, "package dependency cycle");
    lib("[resources]\n'z.key'='label.txt'\na='a.txt'");
    write("lib/label.txt", "雪\n");
    write("lib/a.txt", "a\r\nb");
    let project = eidosc::Project::offline(&root, false).unwrap();
    project.write_lock().unwrap();
    check(run("deps", &root, true), 0, &project.dependencies(), "");
    write("lib/label.txt", "变更");
    reject("deps", true, "dependencies differ from the lock file");
    write("Eidos.lock", "format = 2");
    reject("deps", true, "unsupported lock format 2");
    lib("");
    write("lib/lib.eidos", "read :: () => 42;");
    reject("resolve", false, "[E401] private name Lib.read");
    write("lib/lib.eidos", "pub read :: () -> i32 { () => answer() }");
    write("lib.eidos", "answer :: () => 42; main :: () => Lib.read();");
    reject("resolve", false, "[E401] answer is outside package Lib");
    write("lib.eidos", "Lib :: module {} main :: () => 0;");
    reject(
        "resolve",
        false,
        "[E401] module Lib already belongs to another source",
    );
    app("");
    for (src, msg) in [
        ("main :: () => 1; main :: () => 2;", "E302"),
        ("X :: union { A } X :: union { B }", "E302"),
        ("Text :: module { x :: () => 1; }", "E401"),
        (
            "M :: module { Secret :: union { Secret } } f :: M.Secret -> i32 { (_) => 0 }",
            "E401",
        ),
        (
            "M :: module { Secret :: protocol(a: Type) { value: a -> i32; } pub f :: a -> i32 where Secret(a) { (x) => value(x) } }",
            "E401",
        ),
        (
            "M :: module { pub T :: opaque union { Hidden } } main :: () => M.Hidden;",
            "E401",
        ),
        ("main :: () => Process.invoke(\"x\");", "E401"),
        ("main :: () => Memory.rawRead8(0);", "E401"),
        ("main :: () => missing;", "E200"),
    ] {
        write("lib.eidos", src);
        assert_eq!(eidosc::check(src).unwrap_err().code, msg, "{src}");
        reject("resolve", false, &format!("[{msg}]"));
    }
    write("lib.eidos", "main :: () => Lib.Util.answer();");
    app("registry='local'\n[dependencies]\nLib={path='lib',version='1'}");
    lib("[dependencies]\nUtil={package='util',version='^1'}");
    write(
        "lib/lib.eidos",
        "pub read :: () -> i32 { () => Util.answer() }",
    );
    let publish = |v: &str| {
        let base = format!("local/util/{v}");
        write(&format!("{base}/Eidos.toml"), &manifest("util", v, ""));
        write(
            &format!("{base}/lib.eidos"),
            "pub answer :: () -> i32 { () => 42 }",
        );
    };
    fs::remove_file(root.join("Eidos.lock")).unwrap();
    publish("1.2.3");
    publish("1.9.0-alpha");
    publish("1.10.0-beta");
    let project = eidosc::Project::offline(&root, false).unwrap();
    check(run("deps", &root, false), 0, &project.dependencies(), "");
    project.write_lock().unwrap();
    publish("1.8.10");
    check(run("deps", &root, true), 0, &project.dependencies(), "");
    assert!(run("resolve", &root, true).status.success());
    fs::remove_file(root.join("local/util/1.2.3/Eidos.toml")).unwrap();
    reject("deps", true, "Lib.Util: missing util 1.2.3");
}

#[path = "support/kinds.rs"]
mod kinds;

#[test]
fn bootstrap_kind_equations_preserve_domains_and_reject_cycles() {
    let tmp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), tmp.path(), "kinds");
    let run = |path: &Path| {
        Command::new(&driver)
            .arg("kinds")
            .arg(path)
            .arg("--offline")
            .output()
            .unwrap()
    };
    let input = tmp.path().join("kinds.eidos");
    fs::write(&input, kinds::PROGRAM).unwrap();
    check(
        run(&input),
        0,
        "Wrap :: ((Type -> Type) -> (Type -> Type))\nHigher :: (((Type -> Type) -> (Type -> Type)) -> Type)\n",
        "",
    );
    for source in kinds::REJECTED {
        fs::write(&input, source).unwrap();
        let output = run(&input);
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.code() == Some(1)
                && diagnostic.contains("kinds.eidos:")
                && diagnostic.contains("[E301]"),
            "{source}: {output:?}"
        );
    }
    for path in [
        "compiler",
        "examples/weather",
        "examples/reflection.eidos",
        "examples/staged.eidos",
    ] {
        let output = run(Path::new(path));
        assert!(output.status.success(), "{path}: {output:?}");
    }
}

#[test]
fn inference_checks_the_compiler_and_matches_signatures_diagnostics_and_borrows() {
    let tmp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), tmp.path(), "inference");
    let input = tmp.path().join("input.eidos");
    let infer = |source: &str| {
        fs::write(&input, source).unwrap();
        parse(&driver, &input, "infer")
    };
    for (source, names) in [
        ("main :: () => 17;", &["main"][..]),
        (
            "id :: (x) => x; both :: () => (id(1),id(true));",
            &["id", "both"],
        ),
        (
            "main :: () { empty := []; alias := empty; (get(alias,0) orelse 42,get(alias,0) orelse true) }",
            &["main"],
        ),
        (
            "main :: () { (f,g) := (x=>x,y=>y); (f(1),f(true),g(3),g(false)) }",
            &["main"],
        ),
        (
            "main :: () => Memory.withPages(64, b => Memory.withBuffer(1,c => Memory.blockRead8(b,0)));",
            &["main"],
        ),
        (
            "main :: () => unsafe { Cpu.disableInterrupts() };",
            &["main"],
        ),
        (
            include_str!("../examples/constraints.eidos"),
            &["main", "read", "forward"],
        ),
    ] {
        let output = infer(source);
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{source}: {output:?}"
        );
        let signatures = String::from_utf8(output.stdout).unwrap();
        let seed = eidosc::CheckedProgram::analyze(source).unwrap();
        for name in names {
            let expected = format!("{name} :: {}", seed.signature(name).unwrap());
            assert!(
                signatures.lines().any(|line| line == expected),
                "expected {expected}\n{signatures}"
            );
        }
    }
    for source in [
        "main :: () => [];",
        "main :: () { xs := []; len(xs) }",
        "main :: () { xs := []; ys := xs; len(ys) }",
        "main :: () => Memory.withPages(64, b => b);",
        "main :: () => Memory.withPages(64, b => Some(b));",
        "main :: () => Memory.withPages(64, b => fn(x) { Memory.blockRead8(b,x) });",
        "main :: () => File.withRead(\"input\", f => f);",
        "main :: () => Cpu.disableInterrupts();",
        "main :: () => Memory.withView(1,8,v=>Memory.viewRead8(v,0));",
        "main :: () -> u8 { () => 256 }",
        "main :: () -> f32 { () => 3.4028236e38 }",
        "main :: () => 1(true);",
    ] {
        let expected = eidosc::check(source).unwrap_err().code;
        let output = infer(source);
        let err = String::from_utf8(output.stderr).unwrap();
        assert!(
            output.status.code() == Some(1)
                && output.stdout.is_empty()
                && err.contains(&format!("[{expected}]")),
            "{source} expected {expected}\n{err}"
        );
    }
    let run = parse(&driver, Path::new("compiler"), "infer");
    assert!(run.status.success() && run.stderr.is_empty(), "{run:?}");
    let report = String::from_utf8(run.stdout).unwrap();
    for name in ["Infer.arms", "Groups.analyze", "Driver.finish", "main"] {
        assert!(
            report
                .lines()
                .any(|line| line.starts_with(&format!("{name} :: ")))
        );
    }
}

fn run_support(name: &str) -> Output {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let src = root.join("src");
    fs::create_dir(&src).unwrap();
    fs::copy("compiler/Eidos.toml", root.join("Eidos.toml")).unwrap();
    for entry in fs::read_dir("compiler/src").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|s| s == "eidos")
            && path.file_name().unwrap() != "main.eidos"
        {
            fs::copy(&path, src.join(path.file_name().unwrap())).unwrap();
        }
    }
    fs::copy(
        format!("tests/support/{name}.eidos"),
        src.join("main.eidos"),
    )
    .unwrap();
    let test = build(root, root, name);
    Command::new(test).output().unwrap()
}

#[test]
fn specialization_preserves_effect_boundaries_and_implementation_arity() {
    let out = run_support("specialize");
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let checks: Vec<bool> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(checks, [true; 16]);
}

#[test]
fn standard_syntax_library_rebuilds_its_own_sources() {
    let out = run_support("macros");
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let checks: Vec<bool> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(checks, [true; 6]);
}

#[test]
fn constant_name_tables_match_runtime_ids_in_order() {
    let zones = include_str!("../runtime/zones_data.rs")
        .split_once("static NAMES:")
        .unwrap()
        .1
        .split_once("];")
        .unwrap()
        .0
        .split('"')
        .skip(1)
        .step_by(2)
        .collect::<Vec<_>>();
    let locales = include_str!("../runtime/locales_data.rs")
        .lines()
        .filter_map(|s| s.strip_prefix("Profile{name:\""))
        .map(|s| s.split('"').next().unwrap())
        .collect::<Vec<_>>();
    for (expected, source) in [
        (zones, include_str!("../compiler/src/zone_names.eidos")),
        (locales, include_str!("../compiler/src/locale_names.eidos")),
    ] {
        let names = source.split('"').nth(3).unwrap();
        assert!(!expected.is_empty());
        assert_eq!(names, expected.join("|"));
    }
}

#[test]
fn expanded_macros_preserve_scope_argument_evaluation_and_source_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), tmp.path(), "macros");
    let path = tmp.path().join("cases.eidos");
    for src in [
        r#"choose :: macro Typed(a) -> Typed(i32) -> Typed(i32) {
            (x,y) => match { (NamedType("Text")) => quote { $y+$y }, (_) => quote { 0 } }(Syntax.typeOf(x))
        }
        main :: () => (@choose(trace("a"),trace(3)),@choose(trace(4),trace(5)));"#,
        "make :: i32 ->{IO} Simd(i32,8) { (x) => splat(trace(x)) } main :: () => @lanesOf(make(2));",
        "plus :: macro Typed(i32) -> Typed(i32) { (x) => quote { $x+1 } } main :: () => @plus(@plus(trace(1)));",
        r#"choose :: macro Typed(i32) -> Typed(i32) { (x) => quote { $x + 1 } }
            first :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(@choose(40)) }
            second :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(@first(0)+1) }
            main :: () => @second(0);"#,
        "add :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { @do{ n <- Some(2); Some(n+$x) } } } main :: () { n := 40; @add(n) }",
        "f :: (x) => x+1; useF :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { f($x) } } main :: () { f := x => x+2; @useF(1) }",
        "capture :: macro Syntax(Expr) -> Syntax(Expr) { (v) => quote { @collect{ x <- [1,2]; $v+x } } } main :: () { x := 40; @capture(x) }",
    ] {
        fs::write(&path, src).unwrap();
        let expected = eidosc::CheckedProgram::analyze(src)
            .unwrap()
            .interpret("main")
            .unwrap();
        let out = parse(&driver, &path, "interpret");
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "{src} {out:?}"
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim_end(),
            expected.trim_end(),
            "{src}"
        );
    }
    for src in [
        "main :: () => @lanesOf(7);",
        "main :: () => @lanesOf(splat(1));",
        "@derive(Functor) Sink :: union(a){ Sink(a -> i32) }",
        r#"f :: macro Typed(i32) -> Typed(i32) { (x) => quote { "bad" } } main :: () => @f(1);"#,
        r#"f :: macro Syntax(Expr) -> Syntax(Expr) { (x) => Syntax.fail("failed") } main :: () => @f(7);"#,
        "loop :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { @loop($x) } } main :: () => @loop(1);",
    ] {
        fs::write(&path, src).unwrap();
        let expected = eidosc::check(src).unwrap_err();
        let out = parse(&driver, &path, "ir");
        let msg = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{src} {msg}");
        assert!(
            msg.contains(&format!(":1:{} [{}]", expected.at + 1, expected.code)),
            "{src} {expected:?} {msg}"
        );
    }
}

#[test]
fn ownership_schedule_and_forward_proof_reject_corrupt_transfers() {
    let out = run_support("ownership");
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let checks: Vec<bool> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(checks, [true; 14]);
}

#[test]
fn constant_evaluation_checks_effects_limits_locations_and_reifies_values() {
    let tmp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), tmp.path(), "constants");
    let path = tmp.path().join("constant.eidos");
    for source in [
        include_str!("../examples/constants.eidos"),
        "main :: () => @eval(Array.modify(x=>x+1,0,[41]));",
        "main :: () => (@eval(1.0/0.0),@eval(0.0/0.0),@eval(-0.0));",
        "describe :: (x) => @typeName(x); main :: () => (@eval(describe(1)), @eval(@eval(2+3)*2));",
        "main :: () => @eval(Parallel.join(fn(){6},fn(){7}));",
        "make :: i32 -> Simd(i32,4) { (n) => load([n,2,3,4],0) orelse splat(0) }
         main :: () { xs := @eval(make(1)); m := @eval(make(1) < splat(3)); lanes(select(m,xs,splat(0))) }",
        "M :: module { pub Item :: opaque union { Item(i32) } pub make :: i32 -> Item { (x) => Item(x) } }
         main :: () => @eval((M.make(7), [Some(1), None]));",
    ] {
        fs::write(&path,source).unwrap();
        let expected=eidosc::CheckedProgram::analyze(source).unwrap().interpret("main").unwrap();
        let out=parse(&driver,&path,"interpret");
        assert!(out.status.success(),"{source} {out:?}");
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim_end(), expected.trim_end(), "{source}");
    }
    let out = parse(&driver, Path::new("examples/constants.eidos"), "ir");
    let text = String::from_utf8(out.stdout).unwrap();
    let body = text.split("fn main ::").nth(1).unwrap();
    assert!(
        body.contains("literal 144") && !body.contains("direct fib"),
        "{body}"
    );
    for source in [
        "main :: () => @eval(trace(1));",
        "bad :: (x) => @eval(x);",
        "main :: () => @eval(x => x);",
        "main :: () => @eval(1/0);",
        "main :: () => @eval(range(0,200000));",
        r#"main :: () => @eval(Text.join("abcdefghijklmnopqrst",range(0,6000).map(x=>"x")));"#,
    ] {
        fs::write(&path, source).unwrap();
        let err = eidosc::check(source).unwrap_err();
        let result = parse(&driver, &path, "ir");
        let message = String::from_utf8(result.stderr).unwrap();
        assert_eq!(result.status.code(), Some(1), "{source}");
        assert!(
            result.stdout.is_empty()
                && message.contains(&format!(":1:{} [{}]", err.at + 1, err.code)),
            "{source} {message}"
        );
    }
}

#[test]
fn interpreted_programs_match_the_seed_across_calls_numbers_and_effects() {
    let tmp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), tmp.path(), "interpreter");
    let run = |path: &Path, args: &[&Path]| {
        let invoke = |mut cmd: Command| {
            cmd.arg("interpret")
                .arg(path)
                .arg("--")
                .args(args)
                .output()
                .unwrap()
        };
        let expected = invoke(compiler());
        let actual = invoke(Command::new(&driver));
        assert!(expected.status.success(), "{path:?} {expected:?}");
        assert_eq!(
            actual.status.code(),
            expected.status.code(),
            "{path:?} {actual:?}"
        );
        assert_eq!(actual.stderr, expected.stderr, "{path:?}");
        assert_eq!(actual.stdout, expected.stdout, "{path:?}");
    };
    for name in [
        "arithmetic",
        "arrays",
        "async_datagram",
        "async_tasks",
        "bigint",
        "builder",
        "calendar",
        "chunks",
        "collections",
        "compression",
        "comprehensions",
        "constraints",
        "consumers",
        "decimal",
        "derive",
        "derived_functions",
        "dictionaries",
        "dynamic",
        "effects",
        "graph",
        "hash_collections",
        "integer_bytes",
        "integer_widths",
        "json_decode",
        "locale",
        "nested_calls",
        "network",
        "parallel",
        "parsers",
        "polymorphism",
        "quantified_fields",
        "ranges",
        "readings",
        "reflection",
        "serialization",
        "simd",
        "staged",
        "syntax",
        "text",
        "time_zones",
        "unicode",
        "updates",
    ] {
        run(Path::new(&format!("examples/{name}.eidos")), &[]);
    }
    for name in [
        "standalone_fma",
        "standalone_remainder",
        "effect_union",
        "net_service",
    ] {
        run(Path::new(&format!("tests/fixtures/{name}.eidos")), &[]);
    }
    let path = tmp.path().join("state.eidos");
    for src in [
        "main :: () => buildArray(b => { _ := push(b,buildArray(inner => push(inner,7))); push(b,[8]) });",
        r#"same :: () {
            a := fold(fn(m,k){ Dict.insert(m,k,k) }, Dict.empty(), [1,2,3,4]);
            b := fold(fn(m,k){ Dict.insert(m,k,k) }, Dict.empty(), [4,3,2,1]);
            x := fold(Queue.enqueue,Queue.empty(),[1,2,3]);
            y := match {
                (Some((_,q))) => Queue.enqueue(q,3),
                (None) => Queue.empty(),
            }(Queue.dequeue(fold(Queue.enqueue,Queue.empty(),[0,1,2])));
            (a==b,a!=Dict.insert(b,2,0),[Some(x)]==[Some(y)])
        }
        main :: () => (same(),@eval(same()));"#,
        r#"main :: () -> (Result(Int.ParseError,u8),Result(Int.ParseError,u8),Result(Int.ParseError,i32),Option(i9)) {
            () => (Int.parse("256"), Int.parse("-1"), Int.parse("12x"), Int.fromBytesBE([255,255]))
        }"#,
        "wide :: () -> u257 { () => Int.maxValue() } main :: () { x := wide(); (Int.bitNot(x),Int.shiftRight(x,132),Int.toBytesLE(x)) }",
        "main :: () { t := Callback.register(x => x+1)?; a := Callback.invoke(t,41); b := Callback.unregister(t); Some((a,b,Callback.invoke(t,0))) }",
    ] {
        fs::write(&path, src).unwrap();
        run(&path, &[]);
    }
    let input = tmp.path().join("字节.dat");
    let output = tmp.path().join("result.dat");
    let bytes: Vec<_> = (0..20013).map(|x| x as u8).collect();
    fs::write(&input, &bytes).unwrap();
    for name in ["bytes", "stream"] {
        run(
            Path::new(&format!("tests/fixtures/{name}.eidos")),
            &[&input, &output],
        );
        assert_eq!(fs::read(&output).unwrap(), bytes);
    }
    run(Path::new("examples/chunks.eidos"), &[&input]);
    run(Path::new("tests/fixtures/file_service.eidos"), &[&output]);
    assert_eq!(fs::read(&output).unwrap(), b"abc");
    fs::write(
        &path,
        "main :: () { _ := println(get(args(),0)); Process.status(201) }",
    )
    .unwrap();
    let actual = Command::new(&driver)
        .arg("interpret")
        .arg(&path)
        .args(["--", "--input"])
        .output()
        .unwrap();
    check(actual, 201, "Some(\"--input\")\n", "");
}

#[test]
fn typed_blocks_preserve_argument_order_match_arms_and_contracts() {
    let tmp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), tmp.path(), "typed-ir");
    let path = tmp.path().join("ir.eidos");
    let dump = |source: &str| {
        fs::write(&path, source).unwrap();
        let out = parse(&driver, &path, "ir");
        if let Err(err) = eidosc::check(source) {
            let diagnostic = String::from_utf8(out.stderr).unwrap();
            assert_eq!(out.status.code(), Some(1), "{source}\n{diagnostic}");
            assert!(
                out.stdout.is_empty() && diagnostic.contains(&format!("[{}]", err.code)),
                "{source}\n{diagnostic}"
            );
            return diagnostic;
        }
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "{source}: {out:?}"
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let ir = dump(include_str!("../examples/lists.eidos"));
    let fused = dump(include_str!("../examples/ranges.eidos"));
    for operation in ["#fold.range", "#filter.range", "#map.range"] {
        assert!(fused.contains(operation), "{fused}");
    }
    assert!(!fused.contains("direct range "), "{fused}");
    let shared = dump("main :: () { xs := range(1, 3); (len(xs), fold(fn(a,b){a+b},0,xs)) }");
    assert!(
        shared.contains("direct range ") && !shared.contains("#fold.range"),
        "{shared}"
    );
    for token in [
        "branch Tag(\"Cons\") dup",
        "drop %",
        "direct build Ordinary",
        "return take",
    ] {
        assert!(ir.contains(token), "{token} in {ir}");
    }
    let methods = dump(include_str!("../examples/constraints.eidos"));
    for token in ["Static(", "Parameter(", "pack Reading", "fn #impl."] {
        assert!(methods.contains(token), "{token} in {methods}");
    }
    let call = dump("add :: (x,y) => x+y; main :: () => trace(42).add(trace(1));");
    let main = call.split("fn main").nth(1).unwrap();
    assert_eq!(main.matches("direct trace ").count(), 2);
    assert!(main.find("literal 42()").unwrap() < main.find("literal 1()").unwrap());
    let closure = dump("build :: (x) => y => (x,y); main :: () => build(true)(42);");
    assert!(closure.contains("Closure(") && closure.contains("Apply("));
    let short = dump(
        "read :: Option(i32) -> Option(i32) { (x) => Some(x? + 1) } main :: () => read(Some(1)) orelse 7;",
    );
    assert!(short.contains("branch Tag(\"Some\")") && short.contains("jump b"));
    for source in [
        "@noalloc twice :: Array(i32) -> i32 { (xs) => { f := fn(a,b){a+b}; fold(f,0,xs)+fold(f,0,xs) } }",
        "@noalloc count :: List(i32) -> i32 -> i32 { (Nil,n)=>n, (Cons(_,xs),n)=>count(xs,n+1) }",
        "@noalloc eq :: List(i32) -> List(i32) -> bool { (a,b) => a == b }",
        "@tailrec first :: i32 -> i32 -> i32 { (0,_) => 1, (n,_) => other(n-1,1) } other :: i32 -> u32 -> i32 { (n,_) => first(n,1) }",
    ] {
        assert!(dump(source).starts_with("fn "), "{source}");
    }
    for source in [
        "@noalloc make :: i32 -> i32 -> i32 { (x) => y => x+y }",
        "@noalloc reduce :: (i32 -> i32 -> i32) -> Array(i32) -> i32 { (f,xs) => fold(f,0,xs) }",
        "@noalloc escape :: Array(i32) -> (i32,i32 -> i32 -> i32) { (xs) => { f := fn(a,b){a+b+len(xs)}; (fold(f,0,xs),f) } }",
        "Tree :: union { Leaf, Node(Tree,Tree) } @noalloc eq :: Tree -> Tree -> bool { (x,y) => x == y }",
        "@tailrec even :: i32 -> bool { (0) => true, (n) => odd(n-1) } odd :: i32 -> bool { (0) => false, (n) => even(n-1)==true }",
        "@tailrec first :: i32 -> f32 -> i32 { (0,_) => 1, (n,_) => other(n-1,1) } other :: i32 -> u32 -> i32 { (n,_) => first(n,1.0) }",
    ] {
        let err = dump(source);
        assert!(
            err.contains("[E601]") || err.contains("[E603]"),
            "{source}\n{err}"
        );
    }
    let path = dump(
        "build :: match { (0) => [42], (x) => build(x-1) } middle :: (x) => build(x); @noalloc top :: (x) => middle(x);",
    );
    assert!(path.contains("top -> middle -> build"), "{path}");
    let compiler = parse(&driver, Path::new("compiler"), "ir");
    assert!(
        compiler.status.success() && compiler.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&compiler.stderr)
    );
    assert!(
        String::from_utf8(compiler.stdout)
            .unwrap()
            .contains("fn Lower.build :: ")
    );
}

#[test]
fn effect_inclusions_agree_with_every_two_variable_truth_table() {
    let out = run_support("solver");
    assert!(out.status.success(), "{out:?}");
    let results: Vec<i32> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(results.len(), 4096);
    for (code, chosen) in results.into_iter().enumerate() {
        let valid = |bits: usize| {
            [0usize, 6].iter().all(|shift| {
                let pair = code >> shift;
                let assignment = bits | 4;
                pair & assignment == 0 || (pair >> 3) & assignment != 0
            })
        };
        assert_eq!(chosen != -1, (0..4).any(valid), "system {code}");
        if chosen != -1 {
            assert!(
                (0..4).contains(&chosen) && valid(chosen as usize),
                "system {code}: {chosen}"
            );
        }
    }
}

#[test]
fn package_hashes_match_the_seed_across_block_chunk_and_tree_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("digest.eidos");
    let sizes = [
        0, 1, 3, 63, 64, 65, 127, 128, 1023, 1024, 1025, 2048, 2049, 3072, 4096, 6145, 16385,
    ];
    let text = format!(
        r#"
        Digest :: module {{ {} }}
        main :: () => map(n => Digest.hex(Digest.hash(map(i => Int.wrapCast(i % 251), range(0,n)))), {:?});
    "#,
        include_str!("../compiler/src/digest.eidos"),
        sizes
    );
    fs::write(&path, text).unwrap();
    let exe = build(&path, tmp.path(), "digest");
    let run = Command::new(exe).output().unwrap();
    assert!(run.status.success(), "{run:?}");
    let actual: Vec<String> = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(actual.len(), sizes.len());
    for (n, digest) in sizes.into_iter().zip(actual) {
        let bytes: Vec<_> = (0..n).map(|i| (i % 251) as u8).collect();
        assert_eq!(digest, blake3::hash(&bytes).to_hex().as_str(), "{n} bytes");
    }
}

// Compile the seed compiler's actual Logos rules into this test. The Eidos
// binary sees only the source files, never the expected token stream.
#[path = "../src/parse/lex.rs"]
mod lex;
use lex::Lex;
use logos::Logos;
fn reference(source: &str) -> Result<String, usize> {
    use std::fmt::Write;
    let mut output = String::new();
    let mut lex = Lex::lexer(source);
    while let Some(kind) = lex.next() {
        let at = lex.span();
        let label = match kind.map_err(|_| at.start)? {
            Lex::Id => "Id",
            Lex::Number => "Number",
            Lex::Text => "Quoted",
            Lex::Symbol => "Symbol",
            Lex::Comment => continue,
        };
        writeln!(output, "{label} {} {}", at.start, at.end).unwrap();
    }
    writeln!(output, "End {} {}", source.len(), source.len()).unwrap();
    Ok(output)
}

fn compare_lexer(driver: &Path, path: &Path) {
    let source = fs::read_to_string(path).unwrap();
    let output = Command::new(driver)
        .arg("tokens")
        .arg(path)
        .output()
        .unwrap();
    match reference(&source) {
        Ok(tokens) => {
            assert!(output.status.success(), "{path:?}: {output:?}");
            assert!(output.stderr.is_empty(), "{path:?}: {output:?}");
            let text = String::from_utf8(output.stdout).unwrap();
            if tokens != text {
                let row = tokens
                    .lines()
                    .zip(text.lines())
                    .position(|(a, b)| a != b)
                    .unwrap_or_else(|| tokens.lines().count().min(text.lines().count()));
                panic!(
                    "{path:?} token {row}: {:?} != {:?}",
                    tokens.lines().nth(row),
                    text.lines().nth(row)
                );
            }
        }
        Err(at) => {
            let error = eidosc::check(&source).unwrap_err();
            assert_eq!((error.code, error.at), ("E001", at));
            let expected = error.render(path.to_str().unwrap(), &source);
            check(output, 1, "", &format!("{expected}\n"));
        }
    }
}

#[test]
fn lexer_matches_the_seed_on_sources_and_token_boundaries() {
    fn visit(driver: &Path, dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() && !path.is_symlink() && path.file_name().unwrap() != "target" {
                visit(driver, &path);
            } else if path.extension().is_some_and(|ext| ext == "eidos") {
                compare_lexer(driver, &path);
                compare_parser(driver, &path);
            }
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), temp.path(), "lexer");
    for dir in ["compiler/src", "stdlib", "examples"] {
        visit(&driver, Path::new(dir));
    }
    compare_lexer(&driver, Path::new("src/prelude.eidos"));
    compare_parser(&driver, Path::new("src/prelude.eidos"));
    let path = temp.path().join("boundary.eidos");
    for text in [
        "",
        "\r\n\n",
        "123. 23.e 42e 1e- 3.21e+42",
        "1.2.3 1.e+3 0e++ 1e2.0 1...2 0.5E-4 1.3e-",
        "x :: \"中\\0\\\\\\\"\" 2.0 //c\r\n 0..2",
        "x :: \"bad\\q\" 2",
        "/*a*/ &",
        "a &",
        "aé",
        "\"unterminated",
        "x\n \"a\nb\"",
        "\" \" | && || == => < > >= -> <- .. ?!$|",
        "abc\0",
        "💬",
        "\"a\0b\"",
        "\"\\\"",
        "// end",
        " \t// hi\r\n \r\n@",
    ] {
        fs::write(&path, text).unwrap();
        compare_lexer(&driver, &path)
    }
    fs::write(&path, [0xff, 0xfe]).unwrap();
    let bad = Command::new(driver)
        .arg("tokens")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("InvalidUtf8(0)"),
        "{bad:?}"
    );
}

// Decode independently of the Eidos tree writer. A span may be empty
// (e.g. an implicit pure effect), but must remain inside its parent.
fn validate_tree(source: &str, dump: &str) {
    let mut stack = Vec::new();
    let mut text = dump.trim_end();
    let mut roots = 0;
    while !text.is_empty() {
        if let Some(tail) = text.strip_prefix(')') {
            stack.pop().unwrap();
            text = tail.trim_start();
            continue;
        }
        let mut fields = text.strip_prefix('(').unwrap().splitn(4, ' ');
        let tag = fields.next().unwrap();
        let start: usize = fields.next().unwrap().parse().unwrap();
        let end: usize = fields.next().unwrap().parse().unwrap();
        if stack.is_empty() {
            assert_eq!(tag, "FileUnit");
            roots += 1;
        }
        if let Some(&(a, b)) = stack.last() {
            assert!(
                a <= start && end <= b,
                "{tag} {start}..{end} outside {a}..{b}"
            );
        }
        assert!(source.get(start..end).is_some(), "{tag} {start}..{end}");
        stack.push((start, end));
        let rest = fields.next().unwrap();
        let mut strings = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let label = strings.next().unwrap().unwrap();
        if matches!(
            tag,
            "Literal" | "Variable" | "Raw" | "Name" | "TypeName" | "Bind"
        ) {
            let spelling = &source[start..end];
            // Paths and folded negative literals may have intervening trivia.
            if !label.contains('.') && !label.starts_with('-') {
                assert_eq!(spelling, label, "{tag} {start}..{end}");
            }
        }
        text = rest[strings.byte_offset()..].trim_start();
    }
    assert!(stack.is_empty());
    assert_eq!(roots, 1);
}

fn parse(driver: &Path, path: &Path, command: &str) -> Output {
    Command::new(driver)
        .arg(command)
        .arg(path)
        .output()
        .unwrap()
}

fn compare_parser(driver: &Path, path: &Path) {
    let source = fs::read_to_string(path).unwrap();
    let strict = parse(driver, path, "parse");
    if let Err(error) = eidosc::parse_only(&source) {
        check(
            strict,
            1,
            "",
            &format!("{}\n", error.render(path.to_str().unwrap(), &source)),
        );
        return;
    }
    assert!(strict.status.success(), "{path:?}: {strict:?}");
    assert!(strict.stderr.is_empty());
    let tree = String::from_utf8(strict.stdout).unwrap();
    validate_tree(&source, &tree);
    check(parse(driver, path, "recover"), 0, &tree, "");
}

#[test]
fn parser_keeps_precedence_diagnostics_and_recovered_neighbors() {
    let dir = tempfile::tempdir().unwrap();
    let driver = build(Path::new("compiler"), dir.path(), "parser");
    let path = dir.path().join("parse.eidos");
    fs::write(&path, "main :: () => 1 + 2 * 3;").unwrap();
    check(
        parse(&driver, &path, "parse"),
        0,
        "(FileUnit 0 24 \"\" (Function 0 24 \"main\" (Branch 8 24 \"\" (ArgumentList 8 10 \"\" (TuplePattern 8 10 \"\")) (Infix 14 23 \"+\" (Literal 14 15 \"1\") (Infix 18 23 \"*\" (Literal 18 19 \"2\") (Literal 22 23 \"3\"))))))\n",
        "",
    );
    let deep = format!("main :: () => {}true{};", "(".repeat(160), ")".repeat(160));
    for text in [
        "main :: () => add 1 2;",
        "bad :: match { | (true) => 1 | (false) => 2 }",
        "bad :: fn(a,b) -> c { (x,y) => x }",
        "bad :: (x:a,y:b) -> c { (x,y) => x }",
        "main :: () => a < b < c;",
        "bad :: match {}",
        "f :: match { (x) => x, (x,y) => y }",
        "T :: union { C(x:i32, x:i32) }",
        "pub f :: () => 1;",
        "pub f :: i32 { () => 1 }",
        "x :: () => @m { a (] };",
        "x :: () => @m { a , [b,c] | (d,e) };",
        &deep,
        "f :: forall x,x. x -> x { (v) => v }",
        "f :: i32 ->{IO, e} i32 { (x) => x }",
        "f :: () => a orelse b orelse c;",
        "f :: () => foo(1).bar(2)?;",
    ] {
        fs::write(&path, text).unwrap();
        compare_parser(&driver, &path);
    }
    for source in [
        include_str!("../README.md"),
        include_str!("../design/language.md"),
        include_str!("../design/metaprogramming.md"),
        include_str!("../design/sugar.md"),
        include_str!("../design/native.md"),
    ] {
        for part in source.split("\x60\x60\x60text").skip(1) {
            let snippet = part.split("\x60\x60\x60").next().unwrap().trim();
            if !snippet.starts_with("T ::=") {
                fs::write(&path, snippet).unwrap();
                compare_parser(&driver, &path);
            }
        }
    }
    fs::write(&path,"M :: module {\n    bad :: () => ;\n    good :: () => \"海\";\n}\nopen :: () { x := 2; x\nafter :: () => 3;\n").unwrap();
    let recovered = parse(&driver, &path, "recover");
    let text = String::from_utf8(recovered.stdout).unwrap();
    let errors = String::from_utf8(recovered.stderr).unwrap();
    assert_eq!(recovered.status.code(), Some(1));
    assert!(
        text.contains("\"good\"") && text.contains("\"after\""),
        "{text}"
    );
    assert!(
        errors.contains(":2:18 [E001]") && errors.contains(":6:1 [E001]"),
        "{errors}"
    );
    fs::write(
        &path,
        "bad :: () => \"\\q fake :: () => 42;\";\n@tailrec\nok :: () => 1;\n",
    )
    .unwrap();
    let recovered = parse(&driver, &path, "recover");
    let text = String::from_utf8(recovered.stdout).unwrap();
    assert_eq!(recovered.status.code(), Some(1));
    assert!(
        !text.contains("\"fake\"") && text.contains("\"ok\"") && text.contains("\"tailrec\""),
        "{text}"
    );
}
