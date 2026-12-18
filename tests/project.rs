use eidosc::{Project, Session};
use std::{fs, path::Path, process::Command};

fn compiler() -> Command {
    Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
}

#[test]
fn inventory_reconciles_unicode_rows_and_only_commits_successful_transactions() {
    let project = load(Path::new("examples/inventory"));
    project.verify_lock().unwrap();
    let program = project.analyze().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("input.txt");
    let report = temp.path().join("output.json");
    let args = [
        source.to_string_lossy().into_owned(),
        report.to_string_lossy().into_owned(),
    ];
    let run = || program.interpret_with_args("main", &args).unwrap();
    fs::write(&report, "preserve").unwrap();
    assert!(run().contains("cannot open input"));
    fs::write(&source, [255]).unwrap();
    assert!(run().contains("cannot read UTF-8"));
    assert_eq!(fs::read_to_string(&report).unwrap(), "preserve");
    let input =
        "a|梨|2147483647\r\nb|梨|1\r\n\r\nb|梨|-1\na|梨|-3\nc|apple|-1\nd|apple|0\ne|apple|4\nbad";
    fs::write(&source, input).unwrap();
    assert!(run().contains("cannot create new output"));
    assert_eq!(fs::read_to_string(&report).unwrap(), "preserve");
    fs::remove_file(&report).unwrap();
    let link = temp.path().join("alias");
    fs::hard_link(&source, &link).unwrap();
    for alias in [temp.path().join(".").join("input.txt"), link] {
        let output = program
            .interpret_with_args(
                "main",
                &[args[0].clone(), alias.to_string_lossy().into_owned()],
            )
            .unwrap();
        assert!(output.contains("cannot create new output"), "{output}");
        assert_eq!(fs::read_to_string(&source).unwrap(), input);
    }
    assert!(run().contains("saved"));
    let expected = serde_json::json!({"Report.Summary": {
        "accepted": 3,
        "stock": [
            {"Report.Balance":{"item":"apple", "quantity":4}},
            {"Report.Balance":{"item":"梨", "quantity":2147483646}}
        ],
        "rejected": [
            {"Report.Issue":{"line":2,"reason":"quantity overflow"}},
            {"Report.Issue":{"line":5,"reason":"duplicate id"}},
            {"Report.Issue":{"line":6,"reason":"insufficient stock"}},
            {"Report.Issue":{"line":7,"reason":"zero quantity"}},
            {"Report.Issue":{"line":9,"reason":"expected three fields"}}
        ]
    }});
    let read = || serde_json::from_slice::<serde_json::Value>(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(read(), expected);
    fs::remove_file(&report).unwrap();
    let result = compiler()
        .args(["run", "examples/inventory", "--locked", "--no-cache", "--"])
        .args(&args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(read(), expected);
    assert_eq!(fs::read_to_string(&source).unwrap(), input);
}

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}
fn manifest(name: &str, extra: &str) -> String {
    format!("[package]\nname='{name}'\nversion='1.2.3'\nentry='lib.eidos'\n{extra}\n")
}
fn load(dir: &Path) -> Project {
    Project::open(dir).unwrap()
}
fn rejection(project: &Project) -> String {
    let e = project.analyze().err().expect("expected failure");
    project.render(&e)
}

#[test]
fn embedded_modules_cannot_be_reopened_by_the_manifest_or_inline() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root,
        "Eidos.toml",
        &manifest("app", "[modules]\nQueue='queue.eidos'"),
    );
    write(root, "lib.eidos", "main :: () => Queue.bogus();");
    write(
        root,
        "queue.eidos",
        "pub bogus :: () -> Queue(i32) { () => Parts(Nil,Nil,42) }",
    );
    assert!(rejection(&load(root)).contains("E401"));
    for source in [
        "Queue :: module { pub bogus :: () -> Queue(i32) { () => Parts(Nil,Nil,42) } }",
        "Text :: module { bogus :: () => hexDigit(10); }",
        "Dict :: module { bogus :: () => Node(1,7,Empty,Empty,1,42); }",
        "Set :: module { leak :: match { (Keys(m)) => m } }",
        "Queue :: module { inspect :: macro Syntax(Expr) -> Syntax(Expr) { (ty) => Syntax.reflect(ty) } }",
    ] {
        assert_eq!(eidosc::check(source).unwrap_err().code, "E401", "{source}");
    }
}

#[test]
fn a_package_cannot_reopen_another_packages_module_or_capture_its_names() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root,
        "Eidos.toml",
        &manifest("app", "[dependencies]\nLib={path='lib',version='1'}"),
    );
    write(root, "lib/Eidos.toml", &manifest("lib", ""));
    write(root, "lib/lib.eidos", "secret :: () => 42;");
    write(
        root,
        "lib.eidos",
        "Lib :: module { pub leak :: () -> i32 { () => secret() } } main :: () => Lib.leak();",
    );
    let report = rejection(&load(root));
    assert!(
        report.contains("E401") && report.contains("another source"),
        "{report}"
    );
    write(
        root,
        "lib.eidos",
        r#"
        pub Root :: union { Hidden }
        pub Key :: protocol(a: Type) { key: a -> i32; }
        pub answer :: () -> i32 { () => 42 }
        pub make :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { 42 } }
        main :: () => Lib.read();
    "#,
    );
    for dep in [
        "pub read :: () -> i32 { () => answer() }",
        "pub read :: () -> Root { () => Hidden }",
        "pub read :: () -> i32 { () => @make(0) }",
        "pub read :: () -> i32 { () => 1 } bad :: a -> i32 where Key(a) { (x) => key(x) }",
        "pub read :: () -> i32 { () => 1 } bad :: () => Hidden;",
    ] {
        write(root, "lib/lib.eidos", dep);
        let report = rejection(&load(root));
        assert!(
            report.contains("E401") && report.contains("outside package Lib"),
            "{dep}: {report}"
        );
    }
    write(
        root,
        "lib/lib.eidos",
        "pub read :: () -> Option(i32) { () => map(x => x + 1, Some(41)) }",
    );
    assert_eq!(
        load(root)
            .analyze()
            .unwrap()
            .interpret("main")
            .unwrap()
            .trim(),
        "Some(42)"
    );
}

#[test]
fn packaged_program_builds_and_interprets_the_same_result() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weather");
    let project = load(&dir);
    project.verify_lock().unwrap();
    let result = project.analyze().unwrap().interpret("main").unwrap();
    assert_eq!(result.trim(), r#"(("daily", "°C"), [0, 10, 20, 30])"#);
    for backend in ["llvm", "rust"] {
        let out = compiler()
            .arg("run")
            .arg(dir.join("Eidos.toml"))
            .args(["--locked", "--backend", backend])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), result.trim());
    }
}

#[test]
fn incremental_session_reuses_only_verified_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest("app", "[modules]\nMath='math.eidos'"),
    );
    write(dir, "lib.eidos", "main :: () => Math.add(40);");
    let module = "pub add :: i32 -> i32 { (x) => x + 2 }";
    write(dir, "math.eidos", module);
    let mut session = Session::default();
    let run = |session: &mut Session| {
        session
            .analyze(&load(dir))
            .unwrap()
            .interpret("main")
            .unwrap()
    };
    assert_eq!(run(&mut session).trim(), "42");
    assert_eq!(session.stats().parsed, 2);
    run(&mut session);
    assert!(session.stats().reused_analysis);
    write(dir, "math.eidos", &module.replace("+ 2", "+ 3"));
    assert_eq!(run(&mut session).trim(), "43");
    assert_eq!(session.stats().reused, 1);
    assert_eq!(session.stats().parsed, 1);
    assert_eq!(session.stats().inferred_functions, 1);
    assert!(session.stats().reused_functions > 0);
    write(dir, "math.eidos", &module.replace("+ 2", "+ missing"));
    let e = session.analyze(&load(dir)).err().unwrap();
    assert_eq!(e.code, "E200");
    assert!(load(dir).render(&e).contains("math.eidos:1:"));
    write(dir, "math.eidos", &module.replace("+ 2", "+ 3"));
    assert_eq!(run(&mut session).trim(), "43");
    assert!(session.stats().reused_analysis);
    write(dir, "math.eidos", "pub add :: Text -> Text { (x) => x }");
    assert_eq!(session.analyze(&load(dir)).err().unwrap().code, "E202");
}

#[test]
fn inference_replay_rebases_types_and_recomputes_constants_after_private_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest("app", "[modules]\nMath='math.eidos'"),
    );
    write(
        dir,
        "lib.eidos",
        r#"
        identity :: (x) => x;
        main :: () => (@eval(Math.answer()), identity(true), identity(Math.answer()));
        unreachable :: bool -> i32 { (_) => 1, (false) => 2 }
    "#,
    );
    let mut session = Session::default();
    for (body, answer) in [("42", 42), ("20+1+2", 23), ("1+8", 9), ("42", 42)] {
        // Both the position of Math.answer and the number of solver variables change.
        write(
            dir,
            "math.eidos",
            &format!(
                "adjust :: () -> i32 {{ () => {body} }}\npub answer :: () -> i32 {{ () => adjust() }}"
            ),
        );
        let project = load(dir);
        let fresh = project.analyze().unwrap();
        let cached = session.analyze(&project).unwrap();
        assert_eq!(
            cached.interpret("main").unwrap().trim(),
            format!("({answer}, true, {answer})")
        );
        assert_eq!(cached.ir(), fresh.ir());
        assert_eq!(
            cached.compile_llvm(Some("main"), None).unwrap().source,
            fresh.compile_llvm(Some("main"), None).unwrap().source
        );
        let warnings = |p: &eidosc::CheckedProgram| {
            p.warnings()
                .iter()
                .map(|e| (e.at, e.code, e.message.clone()))
                .collect::<Vec<_>>()
        };
        assert!(!warnings(&fresh).is_empty());
        assert_eq!(warnings(&cached), warnings(&fresh));
        if session.stats().reused > 0 {
            assert_eq!(session.stats().inferred_functions, 1);
            assert!(session.stats().reused_functions >= 4);
        }
    }
}

#[test]
fn replay_rechecks_mutual_groups_and_changed_imported_signatures() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest("app", "[modules]\nMath='math.eidos'"),
    );
    write(
        dir,
        "lib.eidos",
        "main :: () -> bool { () => Math.even(2) }",
    );
    let input = "pub even :: i32 -> bool { (0) => true, (n) => odd(n-1) }
                    odd :: i32 -> bool { (0) => false, (n) => even(n-1) }";
    let mut session = Session::default();
    for (module, expected) in [
        (input.to_owned(), "true"),
        (input.replace("odd(n-1)", "odd(n-2)"), "false"),
    ] {
        write(dir, "math.eidos", &module);
        let project = load(dir);
        let cached = session.analyze(&project).unwrap();
        assert_eq!(cached.interpret("main").unwrap().trim(), expected);
        assert_eq!(cached.ir(), project.analyze().unwrap().ir());
    }
    assert_eq!(session.stats().inferred_functions, 2);
    for module in [
        input.replace("pub even", "    even"),
        input
            .replace("bool", "i32")
            .replace("true", "1")
            .replace("false", "0"),
    ] {
        write(dir, "math.eidos", &module);
        let project = load(dir);
        let error = session.analyze(&project).err().unwrap();
        assert_eq!(project.render(&error), rejection(&project));
    }
}

#[test]
fn resources_belong_to_definitions_and_are_part_of_package_digests() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest(
            "app",
            "[resources]\nlabel='root.txt'\n[dependencies]\nLib={path='lib',version='^1.0'}",
        ),
    );
    write(dir, "root.txt", "root");
    write(dir, "lib.eidos", "main :: () => @Lib.read(0);");
    write(
        dir,
        "lib/Eidos.toml",
        &manifest("lib", "[resources]\nlabel='label.txt'"),
    );
    write(
        dir,
        "lib/lib.eidos",
        r#"pub read :: macro Syntax(Expr) -> Syntax(Expr) {
        (_) => Syntax.text(Syntax.resource("label"))
    }"#,
    );
    write(dir, "lib/label.txt", "one");
    let project = load(dir);
    let mut session = Session::default();
    assert_eq!(
        session
            .analyze(&project)
            .unwrap()
            .interpret("main")
            .unwrap()
            .trim(),
        r#""one""#
    );
    project.write_lock().unwrap();
    project.verify_lock().unwrap();
    write(dir, "lib/label.txt", "two");
    let changed = load(dir);
    assert!(changed.verify_lock().is_err());
    assert_ne!(project.fingerprint(), changed.fingerprint());
    assert_eq!(
        session
            .analyze(&changed)
            .unwrap()
            .interpret("main")
            .unwrap()
            .trim(),
        r#""two""#
    );
    assert_eq!(session.stats().parsed, 0);
    assert!(!session.stats().reused_analysis);
    assert!(!session.stats().reused_macro_stage);
    write(dir, "lib/Eidos.toml", &manifest("lib", ""));
    let report = rejection(&load(dir));
    assert!(
        report.contains("E502") && report.contains("undeclared macro resource"),
        "{report}"
    );
}

#[test]
fn incremental_derives_restore_hygiene_and_recheck_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let original = r#"
        @derive(Functor) Wrap :: union(a) { Wrap(a) }
        inc :: macro Syntax(Expr) -> Syntax(Expr) {
            (v) => quote { fn(x) { x + 1 }($v) }
        }
        main :: () { x := 10; map(y => @inc(y), Wrap(x)) }
    "#;
    let mut session = Session::default();
    let check = |session: &mut Session, src: &str, expected: &str, reuse: bool| {
        write(dir, "lib.eidos", src);
        let project = Project::open(dir.join("lib.eidos")).unwrap();
        let incremental = session.analyze(&project).unwrap();
        let fresh = project.analyze().unwrap();
        assert_eq!(incremental.interpret("main").unwrap().trim(), expected);
        assert_eq!(incremental.expanded(), fresh.expanded());
        assert_eq!(incremental.ir(), fresh.ir());
        assert_eq!(
            incremental.compile_llvm(Some("main"), None).unwrap().source,
            fresh.compile_llvm(Some("main"), None).unwrap().source
        );
        assert_eq!(session.stats().reused_macro_stage, reuse);
        assert_eq!(session.stats().reused_derivations, usize::from(reuse));
    };
    check(&mut session, original, "Wrap(11)", false);
    check(
        &mut session,
        &original.replace("10", "23"),
        "Wrap(24)",
        true,
    );
    let changed = original.replace("x + 1", "x + 2");
    write(dir, "lib.eidos", &changed.replace("10", "missing"));
    let invalid = Project::open(dir.join("lib.eidos")).unwrap();
    assert!(session.analyze(&invalid).is_err());
    check(
        &mut session,
        &original.replace("10", "55"),
        "Wrap(56)",
        true,
    );
    check(&mut session, &changed, "Wrap(12)", false);
    let data = changed.replace("Wrap(a) }", "Wrap(a), Empty }");
    check(&mut session, &data, "Wrap(12)", false);
    let global = format!("{data}\nextra :: () => 1;");
    check(&mut session, &global, "Wrap(12)", false);
    check(
        &mut session,
        &global.replace("@inc(y)", "@inc(@inc(y))"),
        "Wrap(14)",
        true,
    );
}

#[test]
fn cycles_and_unsatisfied_versions_report_the_dependency() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (name, path) in [("app", ""), ("lib", "lib/")] {
        let (dep, relative) = if name == "app" {
            ("Lib", "lib")
        } else {
            ("App", "..")
        };
        write(
            dir,
            &format!("{path}Eidos.toml"),
            &manifest(
                name,
                &format!("[dependencies]\n{dep}={{path='{relative}',version='1'}}"),
            ),
        );
        write(dir, &format!("{path}lib.eidos"), "");
    }
    let cycle = Project::open(dir).err().unwrap();
    assert!(
        cycle.contains("dependency cycle") && cycle.matches("Eidos.toml").count() == 3,
        "{cycle}"
    );
    write(
        dir,
        "Eidos.toml",
        &manifest("app", "[dependencies]\nLib={path='lib',version='2'}"),
    );
    let mismatch = Project::open(dir).err().unwrap();
    assert!(
        mismatch.contains("Lib") && mismatch.contains("1.2.3"),
        "{mismatch}"
    );
}

#[test]
fn diagnostics_follow_the_macro_across_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest("app", "[modules]\nM='m.eidos'"),
    );
    write(dir, "lib.eidos", "main :: () => @M.bad(1);");
    write(
        dir,
        "m.eidos",
        "hidden :: (x) => x;\npub bad :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { hidden($x) } }",
    );
    let report = rejection(&load(dir));
    for fragment in ["lib.eidos:1:15", "E401", "@M.bad defined at", "m.eidos:2:5"] {
        assert!(report.contains(fragment), "{report}");
    }
    write(dir, "m.eidos", "pub X :: union { X }\n}");
    assert!(rejection(&load(dir)).contains("m.eidos:2:1"));
}

#[test]
fn sibling_paths_inside_a_dependency_do_not_resolve_to_the_root_module() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest(
            "app",
            "[modules]\nData='data.eidos'\n[dependencies]\nLib={path='lib',version='1'}",
        ),
    );
    write(dir, "data.eidos", "pub answer :: () -> i32 { () => 0 }");
    write(
        dir,
        "lib.eidos",
        "main :: () => (Lib.read(), Data.answer());",
    );
    write(
        dir,
        "lib/Eidos.toml",
        &manifest("lib", "[modules]\nData='data.eidos'\nReader='reader.eidos'"),
    );
    write(
        dir,
        "lib/data.eidos",
        "pub answer :: () -> i32 { () => 42 }",
    );
    write(
        dir,
        "lib/reader.eidos",
        "pub read :: () -> i32 { () => Data.answer() }",
    );
    write(
        dir,
        "lib/lib.eidos",
        "pub read :: () -> i32 { () => Reader.read() }",
    );
    assert_eq!(
        load(dir)
            .analyze()
            .unwrap()
            .interpret("main")
            .unwrap()
            .trim(),
        "(42, 0)"
    );
}

#[test]
fn private_types_and_protocols_cannot_escape_module_signatures() {
    for source in [
        "M :: module { Secret :: union { Secret } } f :: M.Secret -> i32 { (_) => 0 }",
        "M :: module { Secret :: protocol(a: Type) { value: a -> i32; } } f :: dyn M.Secret -> i32 { (_) => 0 }",
        "M :: module { Secret :: protocol(a: Type) { value: a -> i32; } pub f :: a -> i32 where Secret(a) { (x) => value(x) } }",
    ] {
        let e = eidosc::check(source).unwrap_err();
        assert_eq!(e.code, "E401", "{source}: {e}");
    }
}

#[test]
fn object_cache_checks_options_damage_and_link_success() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "Eidos.toml", &manifest("demo", ""));
    write(dir, "lib.eidos", "main :: () => 6 * 7;");
    let cache = dir.join("cache");
    let run = |args: &[&str]| {
        compiler()
            .current_dir(dir)
            .args(["run", ".", "--cache-dir", "cache", "--cache-stats"])
            .args(args)
            .output()
            .unwrap()
    };
    let verify = |args: &[&str], status: &str| {
        let result = run(args);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            result.status.success() && stderr.contains(status),
            "{stderr}"
        );
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
    };
    assert!(!run(&["--link", "missing.o"]).status.success());
    assert!(!cache.exists());
    verify(&[], "miss");
    verify(&[], "hit");
    let item = fs::read_dir(&cache)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(item, b"corrupt").unwrap();
    verify(&[], "miss");
    verify(&["--scalar"], "miss");
    verify(&[], "hit");
    verify(&["--no-cache"], "disabled");
    write(dir, "lib.eidos", "main :: () => missing;");
    assert!(!run(&[]).status.success());
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 2);
}

#[test]
fn failed_macro_expansion_does_not_publish_a_lock_or_artifact() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "Eidos.toml", &manifest("demo", ""));
    write(
        dir,
        "lib.eidos",
        r#"read :: macro Syntax(Expr) -> Syntax(Expr) {
        (_) => Syntax.text(Syntax.resource("secret"))
    } main :: () => @read(0);"#,
    );
    for action in ["lock", "build"] {
        let result = compiler().arg(action).arg(dir).output().unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("E502"));
    }
    assert!(!dir.join("Eidos.lock").exists());
    assert!(!dir.join("target").exists());
}

#[test]
fn an_instance_requires_ownership_of_the_protocol_or_outer_nominal_type() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "Eidos.toml",
        &manifest("app", "[dependencies]\nLib={path='lib',version='1'}"),
    );
    write(root, "lib/Eidos.toml", &manifest("lib", ""));
    write(
        root,
        "lib/lib.eidos",
        "pub Item :: union { Item(i32) }
        pub Key :: protocol(a: Type) { key: a -> i32; }",
    );
    for target in ["Lib.Item", "i32", "Array(Local)"] {
        write(
            root,
            "lib.eidos",
            &format!(
                "Local :: union {{ Local(i32) }}
            impl Lib.Key({target}) {{ key :: (_) => 42; }} main :: () => 0;"
            ),
        );
        let error = rejection(&load(root));
        assert!(
            error.contains("E401") && error.contains("outer type"),
            "{error}"
        );
    }
    write(
        root,
        "lib.eidos",
        "
        Local :: union { Local(i32) }
        impl Lib.Key(Local) { key :: match { (Local(n)) => n } }
        Rank :: protocol(a: Type) { rank: a -> i32; }
        impl Rank(Lib.Item) { rank :: match { (Lib.Item(n)) => n } }
        main :: () => (Lib.key(Local(2)),rank(Lib.Item(40)));",
    );
    assert_eq!(
        load(root)
            .analyze()
            .unwrap()
            .interpret("main")
            .unwrap()
            .trim(),
        "(2, 40)"
    );
}

#[test]
fn a_forward_declaration_invalidates_consumers_when_its_constraints_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "Eidos.toml", &manifest("app", ""));
    let mut session = Session::default();
    for class in ["Equatable", "Ordered", "Equatable"] {
        write(
            root,
            "lib.eidos",
            &format!(
                "main :: () => zsame([1],[2]); zsame :: a -> a -> bool where {class}(a) {{ (x,y) => x==y }}"
            ),
        );
        let project = load(root);
        let incremental = session.analyze(&project);
        if class == "Ordered" {
            assert_eq!(
                project.render(&incremental.err().unwrap()),
                rejection(&project)
            );
        } else {
            let program = incremental.unwrap();
            assert_eq!(program.ir(), project.analyze().unwrap().ir());
            assert_eq!(program.interpret("main").unwrap().trim(), "false");
        }
    }
}

#[test]
fn cached_derivations_preserve_the_heaviest_expansion_path_and_failure_location() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("lib.eidos");
    let program = |body: &str| {
        let defs = r#"
            @derive(Functor) Packet :: union(a) { Packet(a) }
            big :: macro Syntax(Expr) -> Syntax(Expr) {
                (x) => fold(fn(t,i) { Syntax.tuple(Cons(t,Cons(t,Nil))) }, x, range(0,15))
            }
            again :: macro Syntax(Expr) -> Syntax(Expr) { (x) => big(x) }
        "#;
        fs::write(&path, format!("{defs} main :: () => {body};")).unwrap();
        Project::open(&path).unwrap()
    };
    let mut session = Session::default();
    session.analyze(&program("1")).unwrap();
    let p = program("(@big(1),@again(2))");
    let full = rejection(&p);
    assert!(full.contains("[E503]"), "{full}");
    assert!(full.contains("on expansion path @again"), "{full}");
    assert!(full.contains("most generated nodes: @big"), "{full}");
    for _ in 0..2 {
        let err = session.analyze(&p).err().unwrap();
        assert_eq!(p.render(&err), full);
    }
    session.analyze(&program("2")).unwrap();
    assert!(session.stats().reused_macro_stage);
    assert_eq!(session.stats().reused_derivations, 1);
}

#[test]
fn macro_cache_tracks_reachable_helpers_and_keeps_the_last_successful_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::default();
    let project = |program: &str| {
        let file = dir.path().join("stage.eidos");
        fs::write(&file, program).unwrap();
        Project::open(file).unwrap()
    };
    let original = r#"
        scale :: (x) => x*2;
        helper :: (x) => scale(x)+1;
        apply :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { helper($x) } }
        constant :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(@apply(20)) }
        runtime :: () => 1;
        main :: () => @constant(0)+runtime();
    "#;
    let verify = |session: &mut Session, text: &str, expected: &str, hit: bool| {
        let input = project(text);
        let checked = session.analyze(&input).unwrap();
        let clean = input.analyze().unwrap();
        assert_eq!(checked.interpret("main").unwrap().trim(), expected);
        assert_eq!(checked.ir(), clean.ir());
        assert_eq!(checked.expanded(), clean.expanded());
        assert_eq!(session.stats().reused_macro_stage, hit);
    };
    verify(&mut session, original, "42", false);
    verify(
        &mut session,
        &original.replace("=> 1;", "=> 2;"),
        "43",
        true,
    );
    let updated = original.replace("x*2", "x*3");
    verify(&mut session, &updated, "62", false);
    let failed = project(&original.replace("x*2", "@constant(x)"));
    let error = session.analyze(&failed).err().unwrap();
    assert_eq!(error.code, "E502");
    assert_eq!(failed.render(&error), rejection(&failed));
    verify(&mut session, &updated.replace("=> 1;", "=> 3;"), "64", true);
}

#[test]
fn staged_recursion_and_indirect_callbacks_invalidate_cached_macro_results() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("stage.eidos");
    let mut session = Session::default();
    let src = r#"
        left :: (x) => x + 1;
        right :: (x) => x + 2;
        applyAt :: match {
            (0, index, xs, x) => (get(xs, index) orelse left)(x),
            (n, index, xs, x) => applyAt(n-1, index, xs, x),
        }
        answer :: macro Syntax(Expr) -> Syntax(Expr) {
            (_) => Syntax.integer(applyAt(4, 1, [left, right], 40))
        }
        main :: () => @answer(0);
    "#;
    for (text, expected) in [
        (src.to_owned(), "42"),
        (src.replace("x + 2", "x + 3"), "43"),
        (src.replace("4, 1", "4, 2"), "41"),
        (src.replace("x + 1", "x + 9").replace("4, 1", "4, 0"), "49"),
    ] {
        fs::write(&file, &text).unwrap();
        let p = Project::open(&file).unwrap();
        let cached = session.analyze(&p).unwrap();
        let clean = p.analyze().unwrap();
        assert_eq!(cached.ir(), clean.ir());
        assert_eq!(cached.expanded(), clean.expanded());
        assert_eq!(cached.interpret("main").unwrap().trim(), expected);
    }
}

#[test]
fn macro_cache_distinguishes_used_and_unrelated_instance_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::default();
    let src = r#"
        Measure :: protocol(a: Type) { measure: a -> i32; }
        impl Measure(i32) { measure :: (x) => x+1; }
        impl Measure(bool) { measure :: (_) => 7; }
        helper :: (x) => measure(x);
        answer :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(helper(41)) }
        main :: () => (@answer(0),measure(true));
    "#;
    let file = dir.path().join("test.eidos");
    for (program, expected, reused) in [
        (src.to_string(), "(42, 7)", false),
        (src.replace("=> 7", "=> 8"), "(42, 8)", true),
        (src.replace("x+1", "x+2"), "(43, 7)", false),
    ] {
        fs::write(&file, program).unwrap();
        let project = Project::open(&file).unwrap();
        let p = session.analyze(&project).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        assert_eq!(p.ir(), project.analyze().unwrap().ir());
        assert_eq!(session.stats().reused_macro_stage, reused);
    }
}

#[test]
fn staged_resource_references_preserve_definition_and_splice_authority() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest(
            "app",
            "[resources]\nlabel='root.txt'\n[dependencies]\nLib={path='lib',version='^1.0'}",
        ),
    );
    write(dir, "root.txt", "root");
    write(
        dir,
        "lib/Eidos.toml",
        &manifest("lib", "[resources]\nlabel='label.txt'"),
    );
    write(dir, "lib/label.txt", "library");
    write(
        dir,
        "lib/lib.eidos",
        r#"
        build :: Syntax(Expr) -> Syntax(Expr) { (x) => quote { Syntax.resource($x) } }
        pub direct :: macro Syntax(Expr) -> Syntax(Expr) { (x) => build(x) }
        pub typed :: macro Typed(Text) -> Typed(Text) { (x) => quote { Syntax.resource($x) } }
        pub splice :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { $x("label") } }
    "#,
    );
    write(
        dir,
        "lib.eidos",
        r#"
        a :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.text(@Lib.direct("label")) }
        b :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.text(@Lib.typed("label")) }
        c :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.text(@Lib.splice(Syntax.resource)) }
        main :: () => (@a(0),@b(0),@c(0));
    "#,
    );
    let mut session = Session::default();
    for (value, expected) in [
        ("library", r#"("library", "library", "root")"#),
        ("updated", r#"("updated", "updated", "root")"#),
    ] {
        write(dir, "lib/label.txt", value);
        let p = load(dir);
        let program = session.analyze(&p).unwrap();
        assert_eq!(program.interpret("main").unwrap().trim(), expected);
        assert_eq!(program.ir(), p.analyze().unwrap().ir());
        assert!(!session.stats().reused_macro_stage);
    }
    write(dir, "lib/Eidos.toml", &manifest("lib", ""));
    let report = rejection(&load(dir));
    assert!(
        report.contains("E502") && report.contains("undeclared macro resource"),
        "{report}"
    );
}

#[test]
fn stage_cache_tracks_methods_individually_within_one_protocol() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("methods.eidos");
    let source = r#"
        Metric :: protocol(a: Type) { first: a -> i32; second: a -> i32; }
        impl Metric(i32) { first :: (v) => v+1; second :: (_) => 7; }
        impl Metric(bool) { first :: (_) => 8; second :: (_) => 2; }
        useFirst :: (x) => first(x);
        useSecond :: (y) => second(y);
        answer :: macro Syntax(Expr) -> Syntax(Expr) {
            (_) => Syntax.integer(useFirst(@pack(Metric,39))+useSecond(true))
        }
        main :: () => (@answer(0),second(0),first(true));
    "#;
    for expr in [
        "useFirst(@pack(Metric,39))+useSecond(true)",
        "apply(first,wrap(39))+apply(second,wrap(true))",
        "(get([wrap(39)].map(first),0) orelse 0)+second(wrap(true))",
        "first(get([wrap(39),wrap(true)],0) orelse wrap(0))+second(wrap(true))",
    ] {
        let source = source
            .replace("useFirst(@pack(Metric,39))+useSecond(true)", expr)
            .replace(
                "answer :: macro",
                "wrap :: (x) => @pack(Metric,x); apply :: (f,x) => f(x); answer :: macro",
            );
        let mut session = Session::default();
        for (program, expected, hit) in [
            (source.to_owned(), "(42, 7, 8)", false),
            (
                source.replace("=> 7", "=> 4").replace("=> 8", "=> 5"),
                "(42, 4, 5)",
                true,
            ),
            (source.replace("v+1", "v+3"), "(44, 7, 8)", false),
            (
                source.replace("v+1", "v+3").replace("=> 2", "=> 3"),
                "(45, 7, 8)",
                false,
            ),
        ] {
            fs::write(&file, program).unwrap();
            let project = Project::open(&file).unwrap();
            let p = session.analyze(&project).unwrap();
            assert_eq!(p.interpret("main").unwrap().trim(), expected);
            assert_eq!(p.ir(), project.analyze().unwrap().ir());
            assert_eq!(session.stats().reused_macro_stage, hit);
        }
    }
}

#[test]
fn moving_a_module_across_source_pages_relocates_macros_warnings_and_debug_records() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(
        dir,
        "Eidos.toml",
        &manifest("app", "[modules]\nMath='math.eidos'"),
    );
    write(
        dir,
        "math.eidos",
        r#"
        Wrapped :: union { Boxed(i32) }
        Value :: protocol(a:Type) { unpack: a -> i32; }
        impl Value(Wrapped) { unpack :: match { (Boxed(n)) => n } }
        Nested :: module { pub offset :: i32 -> i32 { (x) => x+1 } }
        unused :: bool -> i32 { (_) => 0, (true) => 9 }
        pub answer :: i32 -> Array(i32) {
            (x) => [@pipe{ Boxed(x) | unpack }].map(Nested.offset)
        }
    "#,
    );
    let mut session = Session::default();
    for (index, lines) in [0, 68000, 140000, 1, 0].into_iter().enumerate() {
        write(
            dir,
            "lib.eidos",
            &format!("//{}\nmain :: () => Math.answer(41);", "x".repeat(lines)),
        );
        let project = load(dir);
        let checked = session.analyze(&project).unwrap();
        let fresh = project.analyze().unwrap();
        assert_eq!(checked.interpret("main").unwrap(), "[42]\n");
        assert_eq!(checked.ir(), fresh.ir());
        assert_eq!(checked.warnings().len(), 1);
        let report = project.render(&checked.warnings()[0]);
        assert!(report.contains("math.eidos:6:"), "{report}");
        assert_eq!(report, project.render(&fresh.warnings()[0]));
        let debug = |p: &eidosc::CheckedProgram| {
            p.compile_llvm_debug(Some("main"), None, &project)
                .unwrap()
                .source
        };
        assert_eq!(debug(&checked), debug(&fresh));
        if index > 0 {
            let stats = session.stats();
            assert_eq!((stats.parsed, stats.reused), (1, 1));
            assert_eq!(stats.inferred_functions, 0);
        }
    }
}

#[test]
fn whitespace_inside_a_function_relocates_cached_source_positions_but_never_hides_an_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("source.eidos");
    let mut session = Session::default();
    for (gap, delta, changed) in [
        (" ", 1, true),
        ("\n// 月\n", 1, false),
        ("   ", 2, true),
        ("", 2, false),
    ] {
        fs::write(
            &path,
            format!("main :: () {{ xs := [1,2];{gap}xs.map(x=>x+{delta}) }}"),
        )
        .unwrap();
        let project = load(&path);
        let cached = session.analyze(&project).unwrap();
        let fresh = project.analyze().unwrap();
        assert_eq!(cached.ir(), fresh.ir());
        assert_eq!(
            cached.interpret("main").unwrap(),
            format!("[{}, {}]\n", 1 + delta, 2 + delta)
        );
        assert_eq!(session.stats().inferred_functions != 0, changed);
        let debug = |p: &eidosc::CheckedProgram| {
            p.compile_llvm_debug(Some("main"), None, &project)
                .unwrap()
                .source
        };
        assert_eq!(debug(&cached), debug(&fresh));
    }
}

#[test]
fn protocol_edits_recheck_consumers_without_invalidating_unrelated_inference_groups() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("protocol.eidos");
    let mut session = Session::default();
    let input = r#"
        Metric :: protocol(a: Type) { measure: a -> i32; }
        impl Metric(i32) { measure :: (x) => x+2; }
        Label :: protocol(a: Type) { label: a -> bool; }
        impl Label(bool) { label :: (x) => x; }
        aUnrelated :: () => label(true);
        bIdentity :: (x) => x;
        cContainer :: (x) => Some(bIdentity(x));
        dStatic :: () => measure(40);
        eDynamic :: () => measure(@pack(Metric,40));
        main :: () => (dStatic(),eDynamic(),aUnrelated(),cContainer(false));
    "#;
    let changed = input
        .replace("a -> i32", "a -> bool")
        .replace("x+2", "x==40");
    for (index, (src, expected)) in [
        (input, "(42, 42, true, Some(false))"),
        (&changed, "(true, true, true, Some(false))"),
        (input, "(42, 42, true, Some(false))"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&path, src).unwrap();
        let project = load(&path);
        let cached = session.analyze(&project).unwrap();
        let fresh = project.analyze().unwrap();
        assert_eq!(cached.ir(), fresh.ir());
        assert_eq!(cached.interpret("main").unwrap().trim(), expected);
        assert_eq!(
            cached.compile_llvm(Some("main"), None).unwrap().source,
            fresh.compile_llvm(Some("main"), None).unwrap().source
        );
        if index > 0 {
            assert_eq!(session.stats().inferred_functions, 4);
            assert!(session.stats().reused_functions >= 4);
        }
    }
}

#[test]
fn cached_obligations_include_prerequisites_and_dynamic_receiver_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("protocol.eidos");
    let input = r#"
        Wrap :: union(a) { W(a) }
        Inner :: protocol(a:Type) { inner: a -> i32; }
        Outer :: protocol(a:Type) { outer: a -> i32; }
        impl Inner(bool) { inner :: (_) => 1; }
        impl Outer(Wrap(a)) where Inner(a) { outer :: (_) => 42; }
        main :: () => outer(W(true));
    "#;
    let packed = r#"
        Value :: protocol(a:Type) { value: a -> i32; }
        impl Value(i32) { value :: (x) => x; }
        main :: () { _ := @pack(Value,1); 42 }
    "#;
    for (valid, invalid, code) in [
        (
            input,
            input.replace("impl Inner(bool)", "impl Inner(i32)"),
            "E303",
        ),
        (packed, packed.replace("a -> i32", "a -> a"), "E301"),
    ] {
        let mut session = Session::default();
        fs::write(&path, valid).unwrap();
        session.analyze(&load(&path)).unwrap();
        fs::write(&path, invalid).unwrap();
        let project = load(&path);
        let error = session.analyze(&project).err().unwrap();
        assert_eq!(error.code, code);
        assert_eq!(project.render(&error), rejection(&project));
        fs::write(&path, valid).unwrap();
        assert_eq!(
            session
                .analyze(&load(&path))
                .unwrap()
                .interpret("main")
                .unwrap()
                .trim(),
            "42"
        );
        assert!(session.stats().reused_analysis);
    }
}

#[test]
fn replay_tracks_shadowing_by_new_methods_functions_and_local_collision_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("scope.eidos");
    let mut session = Session::default();
    let input = r#"
        adjust :: (x) => x+1;
        Box :: module {
            Calc :: protocol(a: Type) { bias: a -> i32; }
            impl Calc(i32) { bias :: (x) => x; }
            pub run :: i32 -> i32 { (x) => adjust(x) }
        }
        local :: (factor) => factor+1;
        stable :: (s) => Some(s);
        main :: () => (Box.run(10),local(3),stable(false));
    "#;
    let method = input
        .replace("bias: a -> i32;", "bias: a -> i32; adjust: a -> i32;")
        .replace(
            "bias :: (x) => x;",
            "bias :: (x) => x; adjust :: (x) => x+2;",
        );
    let function = input.replace("pub run", "adjust :: (x) => x+3; pub run");
    let local = format!("{input} factor :: () => 99;");
    for (index, (src, n)) in [
        (input, 11),
        (&method, 12),
        (&function, 13),
        (&local, 11),
        (input, 11),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&path, src).unwrap();
        let project = load(&path);
        let cached = session.analyze(&project).unwrap();
        let fresh = project.analyze().unwrap();
        assert_eq!(
            cached.interpret("main").unwrap().trim(),
            format!("({n}, 4, Some(false))")
        );
        assert_eq!(cached.ir(), fresh.ir());
        assert_eq!(
            cached.compile_llvm(Some("main"), None).unwrap().source,
            fresh.compile_llvm(Some("main"), None).unwrap().source
        );
        if index > 0 {
            assert!(session.stats().reused_functions >= 2);
        }
    }
}

#[test]
fn cached_method_constraints_follow_receiver_renaming_and_independent_requirements() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("conditional.eidos");
    let mut session = Session::default();
    let src = r#"
        Metric :: protocol(a:Type) { measure:a->i32; }
        impl Metric(i32) { measure :: (x)=>x; }
        Readable :: protocol(a:Type) { read:a->i32 where Metric(a); }
        impl Readable(i32) { read :: (x)=>x; }
        Box :: union(t) { Box(t) }
        impl Readable(Box(t)) { read :: (_)=>0; }
        impl Metric(Box(t)) where Num(t) { measure :: (_)=>0; }
        aFirst :: (x)=>x;
        forward :: (x)=>read(x);
        pass :: (x)=>forward(x);
        main :: () => (pass(@pack(Readable,42)),pass(21));
    "#;
    let shifted = src.replace(
        "aFirst :: (x)=>x;",
        "aFirst :: (x)=>(x,x); another :: (x)=>Some(x);",
    );
    let unrestricted = shifted
        .replace(" where Metric(a)", "")
        .replace("pass(21)", "pass(Box(true))");
    for (input, expected) in [
        (src, "(42, 21)"),
        (shifted.as_str(), "(42, 21)"),
        (unrestricted.as_str(), "(42, 0)"),
        (shifted.as_str(), "(42, 21)"),
    ] {
        fs::write(&path, input).unwrap();
        let project = load(&path);
        let cached = session.analyze(&project).unwrap();
        let fresh = project.analyze().unwrap();
        assert_eq!(cached.ir(), fresh.ir());
        assert_eq!(cached.interpret("main").unwrap().trim(), expected);
        assert_eq!(
            cached.compile_llvm(Some("main"), None).unwrap().source,
            fresh.compile_llvm(Some("main"), None).unwrap().source
        );
        if input != src {
            assert!(session.stats().reused_functions > 0);
        }
    }
    for invalid in [
        shifted.replace(
            "forward :: (x)=>read(x);",
            "forward :: (x)=>{ _ := measure(x); read(x) };",
        ),
        shifted.replace("pass(21)", "pass(Box(true))"),
        shifted.replace("Readable,42", "Readable,Box(true)"),
    ] {
        fs::write(&path, invalid).unwrap();
        let project = load(&path);
        let err = session.analyze(&project).err().unwrap();
        assert_eq!(err.code, "E303");
        assert_eq!(project.render(&err), rejection(&project));
    }
}

#[test]
fn cached_partial_calls_keep_disjunctive_effect_bounds() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("effects.eidos");
    let mut session = Session::default();
    let original = include_str!("fixtures/effect_union.eidos");
    let moved = format!("aFirst :: (x) => (x, x);\n{original}");
    let pure = moved
        .replace(
            "prefix :: () => route(trace);",
            "prefix :: () => route(inc);",
        )
        .replace(
            "prefix((), pureInput, ioInput, 46)",
            "prefix((), pureInput, pureInput, 46)",
        );
    let invalid = pure.replace("route(inc);", "route(trace);");
    for input in [original, &moved, &pure, &invalid, &moved] {
        fs::write(&path, input).unwrap();
        let project = load(&path);
        if input == invalid {
            let err = session.analyze(&project).err().unwrap();
            assert_eq!(err.code, "E304");
            assert_eq!(project.render(&err), rejection(&project));
            continue;
        }
        let cached = session.analyze(&project).unwrap();
        let fresh = project.analyze().unwrap();
        assert_eq!(
            cached.signature("prefix").unwrap(),
            fresh.signature("prefix").unwrap()
        );
        assert_eq!(cached.ir(), fresh.ir());
        assert_eq!(
            cached.interpret("main").unwrap(),
            fresh.interpret("main").unwrap()
        );
        assert_eq!(
            cached.compile_llvm(Some("main"), None).unwrap().source,
            fresh.compile_llvm(Some("main"), None).unwrap().source
        );
        if input != original {
            assert!(session.stats().reused_functions > 0);
        }
    }
}

#[test]
fn transitive_registry_pins_isolate_updates_and_invalidate_cached_callers() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root,
        "Eidos.toml",
        &manifest(
            "app",
            "registry='vendor'\n[dependencies]\nLib={package='lib',version='^1'}",
        ),
    );
    write(root, "lib.eidos", "main :: () => Lib.value();");
    let lib = root.join("vendor/lib/1.2.3");
    write(
        &lib,
        "Eidos.toml",
        &manifest(
            "lib",
            "registry='ignored'\n[dependencies]\nUtil={package='util',version='^1'}",
        ),
    );
    write(
        &lib,
        "lib.eidos",
        "pub value :: () -> i32 { () => Util.value()+1 }",
    );
    let release = |version: &str, source: &str| {
        let path = root.join("vendor/util").join(version);
        write(
            &path,
            "Eidos.toml",
            &manifest("util", "").replace("1.2.3", version),
        );
        write(&path, "lib.eidos", source);
    };
    release("1.2.3", "pub value :: () -> i32 { () => 41 }");
    let mut session = Session::default();
    let original = load(root);
    let lock = original.write_lock().unwrap();
    let saved = fs::read(&lock).unwrap();
    let verify = |session: &mut Session, p: &Project, expected: &str| {
        let cached = session.analyze(p).unwrap().interpret("main").unwrap();
        assert_eq!(cached, expected);
        assert_eq!(cached, p.analyze().unwrap().interpret("main").unwrap());
    };
    verify(&mut session, &original, "42\n");
    release("1.3.0", "pub value :: () -> i32 { () => 99 }");
    verify(&mut session, &load(root), "42\n");
    assert!(session.stats().reused_analysis);
    fs::remove_file(root.join("vendor/util/1.2.3/Eidos.toml")).unwrap();
    assert!(
        Project::open(root)
            .err()
            .unwrap()
            .contains("Lib.Util: missing util 1.2.3")
    );
    assert_eq!(fs::read(&lock).unwrap(), saved);
    let updated = Project::for_update(root).unwrap();
    assert!(updated.verify_lock().is_err());
    verify(&mut session, &updated, "100\n");
    assert!(!session.stats().reused_analysis);
    updated.write_lock().unwrap();
    load(root).verify_lock().unwrap();
    release("1.3.0", "pub value :: () -> bool { () => true }");
    let incompatible = load(root);
    assert!(incompatible.verify_lock().is_err());
    let cold = rejection(&incompatible);
    let error = session.analyze(&incompatible).err().unwrap();
    assert_eq!(cold, incompatible.render(&error));
    verify(&mut session, &updated, "100\n");
    assert!(session.stats().reused_analysis);
}

#[test]
fn cli_resolves_pins_and_writes_a_compatible_lock_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root,
        "Eidos.toml",
        &manifest(
            "app",
            "registry='vendor'\n[dependencies]\nLib={package='lib',version='^1'}",
        ),
    );
    write(root, "lib.eidos", "main :: () => Lib.value();");
    let release = |version: &str, value: i32| {
        let path = root.join("vendor/lib").join(version);
        write(
            &path,
            "Eidos.toml",
            &manifest("lib", "").replace("1.2.3", version),
        );
        write(
            &path,
            "lib.eidos",
            &format!("pub value :: () -> i32 {{ () => {value} }}"),
        );
    };
    let checked = |args: &[&str]| {
        let r = compiler().current_dir(root).args(args).output().unwrap();
        assert!(
            r.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        String::from_utf8(r.stdout).unwrap()
    };
    release("1.2.3", 1);
    release("1.4.0-beta.1", 4);
    checked(&["lock", ".", "--offline"]);
    load(root).verify_lock().unwrap();
    let lock = root.join("Eidos.lock");
    let original = fs::read(&lock).unwrap();
    release("1.10.0", 10);
    assert!(checked(&["deps", ".", "--locked", "--offline"]).contains("lib 1.2.3 "));
    assert_eq!(original, fs::read(&lock).unwrap());
    checked(&["lock", ".", "--offline"]);
    assert!(checked(&["deps", ".", "--locked"]).contains("lib 1.10.0 "));
    let p = load(root);
    p.verify_lock().unwrap();
    let updated = fs::read(&lock).unwrap();
    p.write_lock().unwrap();
    assert_eq!(updated, fs::read(lock).unwrap());
}

#[test]
fn registry_resolution_preserves_compatible_pins_until_explicit_update() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root,
        "Eidos.toml",
        &manifest(
            "app",
            "registry='vendor'\n[dependencies]\nLib={package='lib',version='^1'}",
        ),
    );
    write(root, "lib.eidos", "main :: () => Lib.value();");
    let release = |version: &str, n: i32| {
        let path = root.join("vendor/lib").join(version);
        write(
            &path,
            "Eidos.toml",
            &manifest("lib", "").replace("1.2.3", version),
        );
        write(
            &path,
            "lib.eidos",
            &format!("pub value :: () -> i32 {{ () => {n} }}"),
        );
    };
    release("1.2.3", 1);
    release("2.0.0", 2);
    release("1.9.0-beta.1", 9);
    let value = |project: &Project| project.analyze().unwrap().interpret("main").unwrap();
    let original = load(root);
    assert_eq!(value(&original), "1\n");
    original.write_lock().unwrap();
    release("1.10.0", 10);
    release("1.3.0", 3);
    let pinned = load(root);
    pinned.verify_lock().unwrap();
    assert_eq!(value(&pinned), "1\n");
    let updated = Project::for_update(root).unwrap();
    assert_eq!(value(&updated), "10\n");
    assert!(updated.verify_lock().is_err());
    updated.write_lock().unwrap();
    release("1.10.0", 11);
    assert!(load(root).verify_lock().is_err());
    write(root, "vendor/lib/1.10.0/Eidos.toml", &manifest("lib", ""));
    assert!(
        Project::open(root)
            .err()
            .unwrap()
            .contains("does not match registry directory")
    );
}
#[test]
fn staged_indices_follow_call_context_and_unknown_choices_keep_all_possible_methods() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("indexed.eidos");
    let source = r#"
        Metric :: protocol(a: Type) { first: a -> i32; second: a -> i32; }
        impl Metric(i32) { first :: (v) => v+1; second :: (_) => 7; }
        impl Metric(bool) { first :: (_) => 8; second :: (_) => 2; }
        pick :: (xs,i) => get(xs,i) orelse @pack(Metric,0);
        relay :: (xs,i) => pick(xs,i);
        choose :: macro Typed(i32) -> Typed(i32) { (i) => quote { $i } }
        answer :: macro Syntax(Expr) -> Syntax(Expr) {
            (_) => {
                idx := @choose(0);
                Syntax.integer(first(relay([@pack(Metric,41),@pack(Metric,true)],idx)))
            }
        }
        main :: () => (@answer(0),first(true));
    "#;
    let mut session = Session::default();
    for (index, b, expected, hit) in [
        ("0", 8, 42, false),
        ("0", 9, 42, true),
        ("1", 9, 9, false),
        ("1", 5, 5, false),
        ("1-1", 5, 42, false),
        ("1-1", 6, 42, false),
    ] {
        fs::write(
            &file,
            source
                .replace("@choose(0)", &format!("@choose({index})"))
                .replace("=> 8", &format!("=> {b}")),
        )
        .unwrap();
        let p = Project::open(&file).unwrap();
        let clean = p.analyze().unwrap();
        let cached = session.analyze(&p).unwrap();
        assert_eq!(clean.ir(), cached.ir());
        assert_eq!(clean.expanded(), cached.expanded());
        assert_eq!(
            cached.interpret("main").unwrap().trim(),
            format!("({expected}, {b})")
        );
        assert_eq!(session.stats().reused_macro_stage, hit, "{index} {b}");
    }
}

#[test]
fn cached_projections_and_instances_restore_and_invalidate_together() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("derive.eidos");
    let mut session = Session::default();
    for (name, n, hit) in [
        ("x", 41, false),
        ("x", 42, true),
        ("y", 43, false),
        ("y", 44, true),
    ] {
        let src = format!(
            "@derive(Accessors, Serialize) Point :: union(a) {{ Point({name}:a) }} main :: () => (Point.{name}(Point({n})),serialize(Point({n})));"
        );
        fs::write(&file, src).unwrap();
        let p = Project::open(&file).unwrap();
        let program = session.analyze(&p).unwrap();
        assert_eq!(program.ir(), p.analyze().unwrap().ir());
        assert_eq!(
            program.interpret("main").unwrap().trim(),
            format!(r#"({n}, "{{\"Point\":{{\"{name}\":{n}}}}}")"#)
        );
        assert_eq!(session.stats().reused_derivations, if hit { 2 } else { 0 });
    }
}

#[test]
fn incremental_type_macro_and_instance_edits_agree_with_clean_debug_builds() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "Eidos.toml",
        &manifest("app", "[modules]\nLib='lib2.eidos'"),
    );
    let mut session = Session::default();
    for (kind, offset, arg) in [
        ("i32", 1, 41),
        ("i32", 3, 41),
        ("i64", 3, 41),
        ("i64", 3, 50),
        ("i32", 1, 41),
    ] {
        write(
            root,
            "lib2.eidos",
            &format!(
                r#"
            Box :: union {{ Box({kind}) }}
            Score :: protocol(a:Type) {{ score: a -> {kind}; }}
            impl Score(Box) {{ score :: match {{ (Box(x)) => x+{offset} }} }}
            pub answer :: {kind} -> {kind} {{ (x) => score(Box(x)) }}
            pub apply :: (forall a. a -> a) -> ({kind},bool) {{
                (transform) => (transform(answer({arg})),transform(true))
            }}
        "#
            ),
        );
        write(
            root,
            "lib.eidos",
            &format!(
                r#"
            local :: macro Syntax(Expr) -> Syntax(Expr) {{
                (x) => quote {{ {{ saved_value := $x; saved_value }} }}
            }}
            main :: () => (Lib.apply(x => x), @local(Lib.answer({arg})));
        "#
            ),
        );
        let p = load(root);
        let cached = session.analyze(&p).unwrap();
        let clean = p.analyze().unwrap();
        assert_eq!(cached.ir(), clean.ir());
        assert_eq!(cached.expanded(), clean.expanded());
        assert_eq!(
            cached.interpret("main").unwrap(),
            format!("(({0}, true), {0})\n", arg + offset)
        );
        let debug = |program: &eidosc::CheckedProgram| {
            program
                .compile_llvm_debug(Some("main"), None, &p)
                .unwrap()
                .source
        };
        let ir = debug(&cached);
        assert_eq!(ir, debug(&clean));
        for name in ["transform", "saved_value"] {
            assert!(
                ir.contains(&format!("!DILocalVariable(name: \"{name}\"")),
                "{name}"
            );
        }
        assert!(!ir.contains("!DILocalVariable(name: \"#macro"));
    }
}

#[test]
fn width_parameters_survive_module_boundaries_and_incremental_rechecking() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root,
        "Eidos.toml",
        &manifest("numbers", "[modules]\nScale='scale.eidos'"),
    );
    write(
        root,
        "scale.eidos",
        "pub twice :: UInt(n) -> UInt(n) { (x) => x + x }",
    );
    let mut session = Session::default();
    for (width, expected) in [(7, "72"), (257, "200"), (7, "72")] {
        write(
            root,
            "lib.eidos",
            &format!(
                "scaled :: UInt({width}) -> u{width} {{ (x) => Scale.twice(x) }} main :: () => scaled(100);"
            ),
        );
        let p = load(root);
        let cached = session.analyze(&p).unwrap();
        assert_eq!(cached.interpret("main").unwrap().trim(), expected);
        assert_eq!(
            cached.signature("scaled").unwrap(),
            format!("u{width} -> u{width}")
        );
        let llvm = cached.compile_llvm(Some("main"), None).unwrap();
        assert!(llvm.source.contains(&format!("i{width} ")));
        assert_eq!(
            p.analyze().unwrap().interpret("main").unwrap().trim(),
            expected
        );
    }
    write(
        root,
        "scale.eidos",
        "pub twice :: Int(n) -> Int(n) { (x) => x + x }",
    );
    assert!(session.analyze(&load(root)).is_err());
}
