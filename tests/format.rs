use eidosc::{Project, format_source, interpret};
use std::{fs, path::Path, process::Command};

fn compiler() -> Command {
    Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
}

fn compare_cli(path: &Path, expected: &str) {
    let result = compiler()
        .arg("fmt")
        .arg(path)
        .arg("--stdout")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}: {}",
        path.display(),
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        expected,
        "{}",
        path.display()
    );
}

#[test]
fn cli_round_trips_comments_effect_rows_and_unicode() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("路径 🎵.eidos");
    for source in [
        "// 原文\r\nmain::(){x:=trace(-4);// 变量\r\n(\"// 💬\",x- -2,trace(x))}",
        "go::(forall a,b.(a,b)->a)->{IO}(i32,bool){(f)=>M.apply(f)}",
        "// 💬",
        "",
        include_str!("fixtures/effect_union.eidos"),
        include_str!("../examples/staged.eidos"),
    ] {
        fs::write(&path, source).unwrap();
        compare_cli(&path, &format_source(source).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
    }
}

#[test]
fn examples_and_standard_library_reach_a_fixed_point() {
    fn check(path: &Path) {
        // tests/game_tui.rs exercises this project with the 1.2 formatter.
        // The historical Rust parser predates selective imports.
        if path == Path::new("examples/tanks") {
            return;
        }
        if path.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                let entry = entry.unwrap();
                if entry.file_name() != "target" {
                    check(&entry.path());
                }
            }
        } else if path.extension().is_some_and(|ext| ext == "eidos") {
            let text = fs::read_to_string(path).unwrap();
            let first = format_source(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            if std::env::var_os("EIDOS_TEST_NATIVE").is_some() {
                compare_cli(path, &first);
            }
            assert_eq!(format_source(&first).unwrap(), first, "{}", path.display());
        }
    }
    for path in ["examples", "stdlib", "src/prelude.eidos"] {
        check(Path::new(path));
    }
}

#[test]
fn separates_binders_and_effect_rows_from_types() {
    let source = "go::(forall a,b.(a,b)->a)->{IO}(i32,bool){(f)=>M.apply(f)}";
    let expected = "go :: (forall a, b. (a, b) -> a) ->{IO} (i32, bool) { (f) => M.apply(f) }\n";
    assert_eq!(format_source(source).unwrap(), expected);
    assert_eq!(format_source(expected).unwrap(), expected);
}

#[test]
fn retains_comments_strings_and_effects() {
    let source = "// 原文\r\nmain::(){x:=trace(-4);// 变量\r\n(\"// 💬\",x- -2,trace(x))}";
    let formatted = format_source(source).unwrap();
    assert_eq!(
        formatted,
        "// 原文\nmain :: () {\n    x := trace(-4); // 变量\n    (\"// 💬\", x - -2, trace(x))\n}\n"
    );
    assert_eq!(
        interpret(&formatted, "main").unwrap(),
        interpret(source, "main").unwrap()
    );
    assert_eq!(format_source(&formatted).unwrap(), formatted);
    assert_eq!(format_source("// 💬").unwrap(), "// 💬\n");
    assert_eq!(format_source("").unwrap(), "");
}

#[test]
fn project_edit_checks_all_sources_and_excludes_dependencies() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let main = path.join("main.eidos");
    let sub = path.join("sub.eidos");
    let dep = path.join("dep/lib.eidos");
    fs::create_dir(path.join("dep")).unwrap();
    fs::write(path.join("Eidos.toml"),"[package]\nname='test'\nversion='1.0.0'\nentry='main.eidos'\n[modules]\nSub='sub.eidos'\n[dependencies]\nD={path='dep', version='1'}").unwrap();
    fs::write(
        path.join("dep/Eidos.toml"),
        "[package]\nname='dep'\nversion='1.0.0'\nentry='lib.eidos'",
    )
    .unwrap();
    let input = "main::()=>Sub.x();";
    let dependency = "pub x::()->i32{()=>42}";
    fs::write(&main, input).unwrap();
    fs::write(&sub, "pub x::()=>D.x(;").unwrap();
    fs::write(&dep, dependency).unwrap();
    let run = |args: &[&str]| compiler().arg("fmt").arg(path).args(args).output().unwrap();
    let fail = run(&[]);
    assert!(!fail.status.success());
    assert!(String::from_utf8_lossy(&fail.stderr).contains("sub.eidos:1:"));
    assert_eq!(fs::read_to_string(&main).unwrap(), input);
    fs::write(&sub, "pub x::()->i32{()=>D.x()}").unwrap();
    let preview = run(&["--stdout"]);
    assert!(preview.status.success());
    assert_eq!(preview.stdout, b"main :: () => Sub.x();\n");
    assert!(!run(&["--check"]).status.success());
    assert_eq!(fs::read_to_string(&main).unwrap(), input);
    let original = sub.metadata().unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    fs::set_permissions(&sub, locked).unwrap();
    let denied = run(&[]);
    fs::set_permissions(&sub, original).unwrap();
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("read-only source"));
    assert_eq!(fs::read_to_string(&main).unwrap(), input);
    assert!(!fs::read_dir(path).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".eidos-")
    }));
    let result = run(&[]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read(&main).unwrap(), preview.stdout);
    assert_eq!(fs::read_to_string(&dep).unwrap(), dependency);
    assert!(run(&["--check"]).status.success());
    assert_eq!(
        Project::open(path)
            .unwrap()
            .analyze()
            .unwrap()
            .interpret("main")
            .unwrap()
            .trim(),
        "42"
    );
}

#[test]
fn stale_snapshot_cannot_overwrite_live_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("app.eidos");
    fs::write(&path, "main::()=>1;").unwrap();
    let p = Project::open(&path).unwrap();
    fs::write(&path, "main::()=>2;").unwrap();
    assert!(p.format(true).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "main::()=>2;");
}

#[test]
fn inferred_effect_unions_round_trip_through_the_parser_and_formatter() {
    let source = "combine :: (f,g,x) => g(f(x));";
    let printed = eidosc::signature(source, "combine").unwrap();
    assert!(printed.contains(", .."), "{printed}");
    let annotated = format!("combine :: {printed} {{ (f,g,x) => g(f(x)) }}");
    let formatted = format_source(&annotated).unwrap();
    assert_eq!(format_source(&formatted).unwrap(), formatted);
    assert_eq!(eidosc::signature(&formatted, "combine").unwrap(), printed);
    let fixture = include_str!("fixtures/effect_union.eidos");
    let formatted = format_source(fixture).unwrap();
    assert_eq!(format_source(&formatted).unwrap(), formatted);
    assert_eq!(
        interpret(&formatted, "main").unwrap(),
        interpret(fixture, "main").unwrap()
    );
}

#[test]
fn native_formatter_rejects_a_hard_link_into_a_dependency() {
    if std::env::var_os("EIDOS_TEST_NATIVE").is_none() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    fs::create_dir(path.join("dep")).unwrap();
    fs::write(path.join("Eidos.toml"),"[package]\nname='test'\nversion='1.0.0'\nentry='main.eidos'\n[dependencies]\nD={path='dep', version='1'}").unwrap();
    fs::write(
        path.join("dep/Eidos.toml"),
        "[package]\nname='dep'\nversion='1.0.0'\nentry='lib.eidos'",
    )
    .unwrap();
    let dep = path.join("dep/lib.eidos");
    let main = path.join("main.eidos");
    fs::write(&dep, "main::()=>1;").unwrap();
    fs::hard_link(dep, &main).unwrap();
    for args in [vec![], vec!["--check"]] {
        let result = compiler().arg("fmt").arg(path).args(args).output().unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("overlapping project inputs"));
        assert_eq!(fs::read_to_string(&main).unwrap(), "main::()=>1;");
    }
}
