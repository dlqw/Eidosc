#[path = "support/allocator.rs"]
mod allocator;
use eidosc::{Build, CheckedProgram, Emit};
use std::{fs, path::PathBuf, process::Command};

fn compiler() -> Command {
    Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
}

fn build(output: PathBuf, emit: Emit) -> Build {
    Build {
        emit,
        output,
        native_cpu: false,
        scalar: false,
        links: vec![],
    }
}
fn run(source: &str, allocations: Option<usize>) -> String {
    measured(source, allocations, None)
}
fn measured(source: &str, allocations: Option<usize>, retains: Option<usize>) -> String {
    let reference = measured_unit(source, allocations, retains, None);
    if let Some(driver) = std::env::var_os("EIDOS_TEST_NATIVE") {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("native.eidos");
        fs::write(&path, source).unwrap();
        let result = Command::new(&driver)
            .arg("run")
            .arg(&path)
            .args(["--offline", "--no-cache", "--standalone"])
            .env("RUSTC", temp.path().join("missing-rustc"))
            .env("CARGO", temp.path().join("missing-cargo"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{source}\n{}\n{}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        );
        let actual = String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n");
        assert_eq!(actual, reference, "{source}");
        if allocations.is_some() {
            let counted = measured_unit(source, allocations, retains, Some(&driver));
            assert_eq!(counted, reference, "{source}");
        }
    }
    reference
}

fn measured_unit(
    source: &str,
    allocations: Option<usize>,
    retains: Option<usize>,
    driver: Option<&std::ffi::OsStr>,
) -> String {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("input.eidos");
    fs::write(&file, source).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_eidosc"));
    cmd.env("RUSTC", dir.path().join("missing-rustc"))
        .arg("run")
        .arg(&file);
    if cfg!(feature = "asan-tests") {
        cmd.args(["--sanitize", "address"]);
    }
    if let Some(expected) = allocations {
        // Observe allocator calls and, when requested, count each increment
        // of a non-static reference. Keep the generated RC operations intact.
        let program = CheckedProgram::analyze(source).unwrap();
        let mut unit = program.compile_llvm(Some("main"), None).unwrap();
        if let Some(driver) = driver {
            // Use the same hosted counter fixture for both modules. Replace
            // only the five standalone host bindings and the process entry.
            let ll = dir.path().join("self.ll");
            let result = Command::new(driver)
                .arg("build")
                .arg(&file)
                .args(["--offline", "--no-cache", "--emit", "llvm", "-o"])
                .arg(&ll)
                .output()
                .unwrap();
            assert!(result.status.success(), "{source}\n{result:?}");
            unit.source = fs::read_to_string(ll)
                .unwrap()
                .replace("@eidos_host_alloc(", "@malloc(")
                .replace("@eidos_host_free(", "@free(")
                .replace("@eidos_host_realloc(", "@realloc(")
                .replace("@eidos_host_abort(", "@abort(")
                .replace("@eidos_host_putchar(", "@putchar(")
                .replace("@eidos_main(", "@main(");
            unit.format_runtime = unit.source.contains("@eidos_rt_");
        }
        if cfg!(feature = "asan-tests") {
            unit.enable_address_sanitizer().unwrap();
        }
        let obj = allocator::instrument(&mut unit, dir.path(), retains.is_some());
        let bin = dir
            .path()
            .join("test")
            .with_extension(Emit::Exe.extension());
        let mut config = build(bin.clone(), Emit::Exe);
        config.links.push(obj);
        config.write_llvm(&unit).unwrap();
        cmd = Command::new(bin);
        let output = cmd.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap().trim(),
            format!(
                "{expected} {expected}{}",
                retains.map(|n| format!(" {n}")).unwrap_or_default()
            ),
            "{source}\ncompiler = {driver:?}"
        );
        return String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n");
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn published_closures_share_nested_graphs_and_balance_concurrent_frees() {
    observed_threads(
        include_str!("fixtures/parallel.eidos"),
        "tests/fixtures/parallel.c",
        "verify",
    );
}

#[test]
fn registered_callbacks_keep_an_inflight_reference_and_reject_stale_tokens() {
    observed_threads(
        include_str!("fixtures/callbacks.eidos"),
        "tests/fixtures/callbacks.c",
        "main",
    );
}

fn observed_threads(source: &str, fixture: &str, entry: &str) {
    observe_runtime(source, fixture, entry, |ir| ir)
}

#[test]
fn nested_file_scopes_close_once_in_reverse_order_and_release_captures() {
    observe_runtime(
        include_str!("fixtures/scope_lifetime.eidos"),
        "tests/fixtures/scope_lifetime.c",
        "main",
        |ir| {
            ir.replace("@eidos_rt_open(", "@observed_open(")
                .replace("@eidos_rt_close(", "@observed_close(")
        },
    );
}

#[test]
fn nested_joins_release_worker_permits_and_owners_on_launch_failure() {
    observe_runtime(
        include_str!("fixtures/nested.eidos"),
        "tests/fixtures/nested.c",
        "verify",
        |ir| {
            let platform = if cfg!(windows) {
                "@_beginthreadex("
            } else {
                "@pthread_create("
            };
            let mut checked = ir
                .replace(platform, "@observed_create(")
                .replace("call i32 @parallel.cpus()", "call i32 @observed_cpus()")
                .replace(
                    "call void @parallel.wait(ptr %thread)",
                    "call void @parallel.wait(ptr %thread)\n  call void @observed_completion()",
                );
            checked.push_str(include_str!("fixtures/nested.ll"));
            checked
        },
    );
}

fn observe_runtime(
    source: &str,
    fixture: &str,
    entry: &str,
    observe: impl FnOnce(String) -> String,
) {
    let dir = tempfile::tempdir().unwrap();
    let program = CheckedProgram::analyze(source).unwrap();
    let mut unit = program.compile_llvm(Some(entry), None).unwrap();
    let obj = dir.path().join("reference.o");
    let mut clang = Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()));
    if cfg!(all(feature = "tsan-tests", target_os = "linux")) {
        unit.sanitize(eidosc::Sanitizer::Thread).unwrap();
        clang.arg("-fsanitize=thread");
    } else if cfg!(feature = "asan-tests") {
        unit.enable_address_sanitizer().unwrap();
        clang.arg("-fsanitize=address");
    }
    unit.source = observe(
        unit.source
            .replace("@malloc(", "@observed_alloc(")
            .replace("@free(", "@observed_free("),
    );
    let output = clang
        .args(["-O2", "-std=c11", "-DOBSERVE_RC", "-c", fixture, "-o"])
        .arg(&obj)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let path = dir
        .path()
        .join("publish")
        .with_extension(Emit::Exe.extension());
    let mut cfg = build(path.clone(), Emit::Exe);
    cfg.links.push(obj);
    cfg.write_llvm(&unit).unwrap();
    let output = Command::new(path).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "1",
        "{output:?}"
    );
}

#[test]
fn allocation_contract_follows_direct_fold_callbacks() {
    let src = "
        scale :: i32 -> i32 -> i32 -> i32 { (x,a,b) => a+x*b }
        @noalloc sum :: i32 -> Array(i32) -> (i32,i32,i32) {
            (x,xs) => (fold(fn(a,b){a+x*b},0,xs), fold(scale(x),0,xs),
                       fold(fn(a,b){a+len(xs)+b},0,xs))
        }
        main :: () => sum(2,[1,2,3]);";
    assert_eq!(run(src, Some(1)), "(12, 12, 15)\n");
    for (expr, body) in [("a+x*b}", "sum$lambda"), ("a+x*b }", "scale")] {
        let bad = src.replace(expr, "a+len([x,b]) }");
        let error = eidosc::check(&bad).unwrap_err();
        assert_eq!(error.code, "E601");
        assert!(error.message.contains(&format!("sum -> {body}")), "{error}");
        assert_eq!(error.at, bad.find("[x,b]").unwrap());
    }
}

#[test]
fn explicit_library_entry_packs_the_matching_runtime_without_invoking_rustc() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("bundle.a");
    let exe = dir
        .path()
        .join("check")
        .with_extension(Emit::Exe.extension());
    let status = compiler()
        .env("RUSTC", dir.path().join("missing-rustc"))
        .env_remove("EIDOS_FORMAT_OBJECT")
        .args([
            "emit",
            "examples/simd.eidos",
            "--entry",
            "main",
            "--emit",
            "lib",
            "-o",
        ])
        .arg(&archive)
        .status()
        .unwrap();
    assert!(status.success());
    let status = Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .arg(&archive)
        .arg("-o")
        .arg(&exe)
        .status()
        .unwrap();
    assert!(status.success());
    let result = Command::new(exe).output().unwrap();
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stdout).unwrap().trim(),
        "([3.0, 5.0, 7.0, 9.0], [3.0, 5.0, 7.0, 9.0, 11.0])"
    );
}

#[test]
fn thread_sanitizer_instruments_the_generated_parallel_object() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("race.o");
    let mut cmd = compiler();
    cmd.args([
        "emit",
        "examples/parallel.eidos",
        "--entry",
        "main",
        "--target",
        "x86_64-unknown-linux-gnu",
        "--emit",
        "obj",
        "--sanitize",
        "thread",
        "-o",
    ])
    .arg(&output);
    let result = cmd.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let bytes = fs::read(&output).unwrap();
    let object = String::from_utf8_lossy(&bytes);
    for name in [
        "__tsan_atomic64_fetch_sub",
        "__tsan_atomic64_fetch_add",
        "__tsan_func_entry",
    ] {
        assert!(object.contains(name), "{name}");
    }
    let duplicate = cmd.args(["--sanitize", "address"]).output().unwrap();
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("cannot be combined"));
    assert_eq!(fs::read(output).unwrap(), bytes);
}

#[test]
fn parallel_runtime_is_selected_only_when_needed() {
    let simple = CheckedProgram::analyze("main :: () => [1,2,3];")
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
    assert!(!simple.source.contains("atomic") && !simple.source.contains("parallel.start"));
    let dir = tempfile::tempdir().unwrap();
    let p = CheckedProgram::analyze(include_str!("../examples/parallel.eidos")).unwrap();
    for target in [
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
    ] {
        let unit = p.compile_llvm(Some("main"), Some(target)).unwrap();
        assert!(unit.source.contains("atomicrmw sub ptr %p"));
        assert!(unit.source.contains(if target.contains("windows") {
            "@_beginthreadex"
        } else {
            "@pthread_create"
        }));
        build(dir.path().join("parallel.o"), Emit::Object)
            .write_llvm(&unit)
            .unwrap();
    }
}

#[test]
fn unicode_command_line_is_shared_by_the_interpreter_and_native_entry() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("arguments.eidos");
    fs::write(&file, "main :: () => (args(),len(args()));").unwrap();
    for mode in ["interpret", "run"] {
        for arguments in [
            vec![],
            vec!["", "--native", "two words", "图形🥑", "a\\\"b"],
        ] {
            let out = compiler()
                .env("RUSTC", dir.path().join("missing-rustc"))
                .arg(mode)
                .arg(&file)
                .args(["--backend", "llvm", "--"])
                .args(&arguments)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8(out.stdout).unwrap().trim(),
                format!("({arguments:?}, {})", arguments.len())
            );
        }
    }
}
#[test]
fn llvm_cli_executes_without_rustc() {
    let src = "
        id :: (x) => x;
        sum :: i32 -> i32 -> i32 { (0,a) => a, (n,a) => sum(n-1,a+n) }
        lift :: Option(i32) -> Option((i32,bool)) { (v) => Some((v?,true)) }
        main :: () {
            x := Some(40) orelse trace(1);
            (sum(10,0), lift(None),lift(Some(id(x+2))),true || trace(false),trace(42/2),id(false))
        }";
    assert_eq!(run(src, None), eidosc::interpret(src, "main").unwrap());
}
#[test]
fn staged_calls_and_rank_two_parameters_agree() {
    for src in [
        include_str!("../examples/readings.eidos"),
        include_str!("../examples/options.eidos"),
        include_str!("../examples/results.eidos"),
        include_str!("../examples/dynamic.eidos"),
        include_str!("../examples/builder.eidos"),
        include_str!("../examples/simd.eidos"),
        include_str!("../examples/constants.eidos"),
        include_str!("../examples/graph.eidos"),
        include_str!("../examples/effects.eidos"),
        include_str!("../examples/polymorphism.eidos"),
        "first :: (x,y) => x; main :: () { f := first(Cons(1,Nil)); (f(true), f(2)) }",
        "apply :: (i32 ->{IO} i32) -> i32 ->{IO} i32 { (f,x) => f(x) }
         main :: () { c := Cons(4); (apply(trace,2), c(Nil)) }",
    ] {
        assert_eq!(run(src, None), eidosc::interpret(src, "main").unwrap());
    }
}
#[test]
fn graph_keys_and_edges_remain_valid_only_in_their_own_snapshot() {
    let source = r#"
        main :: () {
            (one,a) := Graph.insert(Graph.empty(),[show(10)]);
            (two,b) := Graph.insert(one,[show(20)]);
            (three,c) := Graph.insert(two,[show(30)]);
            cycle := Graph.connect(Graph.connect(Graph.connect(three,a,b),a,a),b,a);
            duplicate := Graph.connect(cycle,a,b);
            removed := Graph.remove(Graph.remove(duplicate,a),a);
            (newer,d) := Graph.insert(removed,[show(40)]);
            stale := Graph.connect(Graph.connect(newer,a,d),b,a);
            read := Graph.get(stale);
            (a,d,a == d,Graph.neighbors(duplicate,a),Graph.neighbors(stale,b),
             Graph.neighbors(one,c),Graph.neighbors(stale,a),Graph.get(cycle,a),
             read(a),read(d),read(c),Graph.get(removed,d),show(stale))
        }"#;
    assert_eq!(
        run(source, None),
        eidosc::interpret(source, "main").unwrap()
    );
}
#[test]
fn quantified_callbacks_forward_project_and_capture_typed_entries() {
    for source in [
        "ignore :: (x,y) => x;
         choose :: (forall a. a -> b) -> (b,b) { (f) => (f(1),f(false)) }
         main :: () => choose(ignore(42));",
        "id :: (x) => x;
         num :: (forall a. a -> a) -> i32 { (f) => f(42) }
         flag :: (forall a. a -> a) -> bool { (f) => f(true) }
         relay :: (forall a. a -> a) -> (i32,bool) { (f) => (num(f), flag(f)) }
         main :: () => relay(id);",
        "id :: (x) => x;
         capt :: (forall a. a -> a) -> i32 -> (bool,i32) { (f) => x => (f(true),f(x)) }
         main :: () => capt(id, 3);",
        "id :: (x) => x;
         walk :: (forall a. a -> a) -> i32 -> bool {
            (f,0) => f(true),
            (f,n) => walk(f,f(n-1)),
         }
         main :: () => walk(id,50);",
        r#"first :: (x,y) => x;
        main :: () {
            f := first(Cons(1,Nil));
            use := x => (f(true),f(x));
            (f(show(1)),use(2),use("ok"),use(false))
        }"#,
        r#"keep :: (value,x) => value;
        step :: (forall a. a -> List(i32)) -> i32 -> (List(i32),List(i32)) {
            (f, x) => (f(x), f(true))
        }
        dispatch :: (forall a. a -> List(i32)) -> (List(i32),List(i32),List(i32)) {
            (f) => {
                invoke := x => f(x);
                (a,b) := step(f,3);
                (invoke("example"),a,b)
            }
        }
        main :: () => dispatch(keep(trace(Cons(1,Nil))));"#,
    ] {
        assert_eq!(
            run(source, None),
            eidosc::interpret(source, "main").unwrap()
        );
    }
}
#[test]
fn fixed_width_arithmetic_and_integer_vectors_agree() {
    let source = "
        square :: u64 -> u64 { (x) => x*x }
        signed :: Simd(i16,3) -> Simd(i16,3) -> (Array(i16),Array(i16)) {
            (x,y) => (lanes(x/y),lanes(x%y))
        }
        unsigned :: Simd(u64,2) -> Simd(u64,2) -> Array(u64) {
            (x,y) => lanes(x/y)
        }
        main :: () => (square(18446744073709551615),
            signed(load([-11,0,32767],0) orelse splat(0),splat(3)),
            unsigned(splat(18446744073709551615),splat(2)));";
    let expected =
        "(1, ([-3, 0, 10922], [-2, 0, 1]), [9223372036854775807, 9223372036854775807])\n";
    assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
    assert_eq!(run(source, None), expected);
    let bad = "div :: i8 -> i8 -> i8 { (x,y) => x/y } main :: () => div(-128,-1);";
    assert_eq!(eidosc::interpret(bad, "main").unwrap_err().code, "E504");
}
#[test]
fn single_use_callbacks_keep_captures_inline() {
    let src = "main :: () {
        delta := trace(3);
        xs := [1,2,3].map(x => x + delta);
        fold(fn(acc,x) {acc+x+delta},0,xs)
    }";
    assert_eq!(run(src, Some(1)), "3\n24\n");
    let managed = "main :: () {
        v := show(42);
        [1,2,3].map(x => (x,v))
    }";
    assert_eq!(
        run(managed, Some(3)),
        eidosc::interpret(managed, "main").unwrap()
    );
}
#[test]
fn array_callbacks_preserve_aliases_and_accumulator_order() {
    for src in [
        "sub :: (x,y) => x-y; main :: () { f := fold(sub,10); (f(range(2,2)), f([3,4,1])) }",
        "keep :: (x) => x != 2; main :: () { xs := [2,3,2,4]; (filter(keep,xs),xs,filter(keep,xs)) }",
        "prepend :: (xs,x) => Cons(x,xs); main :: () => fold(prepend,Nil,[show(1),show(2)]);",
        "main :: () { z := show(2); filter(x => x != z, [show(1),show(2),show(3)]) }",
    ] {
        assert_eq!(run(src, None), eidosc::interpret(src, "main").unwrap());
    }
    let source =
        r#"keep :: (x) => x != "2"; main :: () => filter(keep,[show(1),show(2),show(3)]);"#;
    assert_eq!(
        run(source, Some(4)),
        eidosc::interpret(source, "main").unwrap()
    );
}
#[test]
fn decimal_parser_handles_signs_boundaries_and_embedded_zeros() {
    let source = r#"main :: () => [
        parseInt(""),parseInt("-"),parseInt("+"),parseInt("0"),
        parseInt("-0"),parseInt("+007"),parseInt(" 1"),parseInt("1 "),
        parseInt("2147483647"),parseInt("2147483648"),
        parseInt("-2147483648"),parseInt("-2147483649"),
        parseInt("1\02"),parseInt("9999999999999999999999999")
    ];"#;
    assert_eq!(
        run(source, Some(1)),
        eidosc::interpret(source, "main").unwrap()
    )
}
#[test]
fn output_and_patterns_share_text_encoding() {
    let source = r#"matchText :: Text -> bool {
        ("abc\0文") => true,
        (_) => false
    }
    main :: () {
        t := show(("中文\n\t\"\\\0", true, 42));
        (matchText("abc\0文"),matchText("abc"),show(t),t,
         "a\0x" != "a\0y", "z" < "中文", show(42) == "42")
    }"#;
    assert_eq!(
        run(source, Some(3)),
        eidosc::interpret(source, "main").unwrap()
    )
}
#[test]
fn builder_growth_preserves_owned_fields() {
    let source = "main :: () { v := Cons(2,Nil); buildArray(b => {
        _ := push(b,v); _ := push(b,v); _ := push(b,v); _ := push(b,v); push(b,v)
    }) }";
    assert_eq!(
        run(source, Some(3)),
        eidosc::interpret(source, "main").unwrap()
    )
}
#[test]
fn packed_display_borrows_receivers_and_preserves_dispatch() {
    let source = r#"
        Read :: protocol(a: Type) { read: a -> i32; }
        impl Read(i32) { read :: (x) => x; }
        impl Read(List(i32)) { read :: match { (Nil) => 0, (Cons(x,_)) => x } }
        main :: () {
            v := @pack(Read,Cons(42,Nil));
            w := @pack(Read,v);
            (show(w), read(w), v, @pack(Read,7))
        }"#;
    assert_eq!(
        run(source, Some(4)),
        eidosc::interpret(source, "main").unwrap()
    );
    let nested = r#"
        Read :: protocol(a: Type) { read: a -> i32; }
        Info :: protocol(a: Type) { info: a -> bool; }
        Wrapper :: union { Wrap(dyn Read) }
        impl Read(i32) { read :: (x) => x; }
        impl Info(Wrapper) { info :: (_) => true; }
        main :: () => @pack(Info,Wrap(@pack(Read,42)));
    "#;
    assert_eq!(run(nested, Some(2)), "Wrap(42)\n");
}
#[test]
fn dynamic_receiver_survives_repeated_and_partial_calls() {
    let source = "Scale :: protocol(a: Type) { scale: a -> i32 -> i32; peek: a -> i32; }
        impl Scale(List(i32)) {
            peek :: match { (Nil) => 0, (Cons(x,_)) => x }
            scale :: (v,y) => peek(v)*y;
        }
        calc :: (x) => scale(x,peek(x));
        main :: () {
            v := @pack(Scale,Cons(4,Nil));
            f := scale(v);
            (peek(v),f(3),calc(v))
        }";
    assert_eq!(run(source, Some(4)), "(4, 12, 16)\n");
}
#[test]
fn structural_equality_borrows_only_active_fields() {
    let source = r#"main :: () {
        xs := [Some(("one",Cons(2,Nil))),None];
        ys := [Some(("one",Cons(2,Nil))),None];
        nan := 0.0 / 0.0;
        zs := [nan];
        (xs == ys, xs != [None],get(xs,0) == get(ys,1),zs == zs, xs)
    }"#;
    assert_eq!(
        run(source, Some(6)),
        eidosc::interpret(source, "main").unwrap()
    )
}
#[test]
fn repeated_closure_calls_balance_the_captured_list() {
    let src = "head :: List(i32) -> i32 { (Cons(x,_)) => x, (Nil) => 0 }
        make :: List(i32) -> i32 -> i32 -> i32 { (xs) => fn(a,b) { head(xs)+a+b } }
        main :: () {
            add := make(Cons(3,Nil));
            inc := add(1);
            (inc(2),inc(3),add(4,5))
        }";
    assert_eq!(run(src, Some(4)), "(6, 7, 12)\n");
}
#[test]
fn direct_mutual_tail_calls() {
    let src = "even :: i32 -> bool { (0) => true, (n) => odd(n-1) }
             odd :: i32 -> bool { (0) => false, (n) => even(n-1) }
             main :: () => odd(1000001);";
    let unit = CheckedProgram::analyze(src)
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
    assert_eq!(unit.source.matches("musttail call").count(), 2);
    assert_eq!(run(src, None), "true\n")
}
#[test]
fn mutual_tail_calls_share_layouts_without_conflating_source_types() {
    let source = r#"
        @tailrec
        signed :: i32 -> Text -> i32 {
            (0, _) => 1,
            (n, _) => unsigned(n-1, [42]),
        }
        unsigned :: i32 -> Array(i32) -> i32 {
            (0, xs) => get(xs, 0) orelse 0,
            (n, _) => signed(n-1, "repeat"),
        }
        main :: () => signed(1000001, "start");
    "#;
    let unit = CheckedProgram::analyze(source)
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
    assert_eq!(unit.source.matches("musttail call").count(), 2);
    assert_eq!(run(source, Some(500001)), "42\n");
}
#[test]
fn recursive_storage_is_reused_only_when_exclusive() {
    let defs = "bump :: List(i32) -> List(i32) { (Nil) => Nil, (Cons(x,xs)) => Cons(x+1,xs) }";
    let exclusive = format!("{defs} main :: () => bump(Cons(1,Nil));");
    let shared = format!("{defs} main :: () {{ xs := Cons(1,Nil); (bump(xs),xs) }}");
    assert_eq!(measured(&exclusive, Some(1), Some(0)), "Cons(2, Nil)\n");
    assert_eq!(
        measured(&shared, Some(2), Some(1)),
        "(Cons(2, Nil), Cons(1, Nil))\n"
    );
}
#[test]
fn exclusive_projection_moves_only_the_selected_edge() {
    let defs = "Tree :: union { Empty, Node(Array(i32),Array(i32),Tree) }
        selectChild :: Tree -> Array(i32) { (Node(_,xs,_)) => xs, (Empty) => [] }";
    let unique = format!("{defs} main :: () => selectChild(Node([1],[2],Empty));");
    assert_eq!(measured(&unique, Some(3), Some(0)), "[2]\n");
    let shared = format!("{defs} main :: () {{ t := Node([1],[2],Empty); (selectChild(t),t) }}");
    assert_eq!(
        measured(&shared, Some(3), Some(1)),
        eidosc::interpret(&shared, "main").unwrap()
    );
    // The parent itself has already been copied into a second owner. The
    // consuming entry must retain the child before giving up its parent.
    let held = format!(
        "{defs} main :: () {{ t := Node([1],[2],Empty); pair := Some(t); (selectChild(t),pair) }}"
    );
    assert_eq!(
        measured(&held, Some(3), Some(2)),
        eidosc::interpret(&held, "main").unwrap()
    );
    let alias = format!("{defs} main :: () {{ a := [42]; selectChild(Node(a,a,Empty)) }}");
    assert_eq!(measured(&alias, Some(2), Some(1)), "[42]\n");
}
#[test]
fn read_only_calls_and_inline_products_do_not_retain_live_inputs() {
    let src = "main :: () { xs := [40,42]; (len(xs),get(xs,1),xs==xs,xs) }";
    assert_eq!(
        measured(src, Some(1), Some(0)),
        eidosc::interpret(src, "main").unwrap()
    );
    let src = "take :: (Array(i32),Array(i32)) -> Array(i32) { ((a,_)) => a } main :: () => take(([1],[2]));";
    assert_eq!(measured(src, Some(2), Some(0)), "[1]\n");
    let src = "main :: () { xs := [[1],[2]]; at := get(xs); (at(1),get(xs,0)) }";
    assert_eq!(run(src, None), eidosc::interpret(src, "main").unwrap());
}
#[test]
fn borrowed_inputs_survive_mutually_recursive_calls_and_branch_drops() {
    let source = "
        inspect :: Array(i32) -> i32 { (xs) => len(xs) }
        ping :: Array(i32) -> i32 -> i32 {
            (xs,0) => inspect(xs),
            (xs,n) => pong(xs,n-1),
        }
        pong :: Array(i32) -> i32 -> i32 {
            (_,0) => -1,
            (xs,n) => ping(xs,n-1),
        }
        main :: () { xs := [40,41,42]; (ping(xs,1000000),ping(xs,1),xs) }";
    assert_eq!(
        measured(source, Some(1), Some(0)),
        "(3, -1, [40, 41, 42])\n"
    );
}
#[test]
fn specialized_array_protocol_does_not_allocate_intermediate_closures() {
    let src = format!(
        "{}\nmain :: () => (increment(40), direct(40), readings(10, 2));",
        include_str!("../benchmarks/kernels.eidos")
    );
    assert_eq!(measured(&src, Some(1), Some(0)), "(42, 42, 65)\n");
    let unit = CheckedProgram::analyze(&src)
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
    assert!(!unit.source.contains("@apply."));
}
#[test]
fn containers_move_owned_elements_and_retain_shared_ones() {
    let map = "main :: () => map(x => len(x), [[1],[2,3]]);";
    assert_eq!(measured(map, Some(4), Some(0)), "[1, 2]\n");
    let fold = "main :: () => fold(fn(sum,x) { sum + len(x) },0,[[1],[2,3]]);";
    assert_eq!(measured(fold, Some(3), Some(0)), "3\n");
    let shared = "main :: () { xs := [[1],[2,3]]; (map(x => len(x),xs),fold(fn(a,b) { a + len(b) },0,xs),xs) }";
    assert_eq!(
        // Only the two calls acquire an array owner. Their callbacks
        // borrow the elements even when the container is shared.
        measured(shared, Some(4), Some(2)),
        eidosc::interpret(shared, "main").unwrap()
    );
    let closure = "make :: (xs) => fn() { len(xs) }; main :: () { f := make([42]); (f(),f()) }";
    assert_eq!(measured(closure, Some(2), Some(2)), "(1, 1)\n");
}
#[test]
fn escaping_or_repeated_inputs_preserve_the_last_owner() {
    let repeated = "both :: (xs,ys) => (len(ys),len(xs)); main :: () { xs := [1]; both(xs,xs) }";
    assert_eq!(measured(repeated, Some(1), Some(1)), "(1, 1)\n");
    let escape = "
        save :: (xs) => fn() { len(xs) };
        forward :: (xs) => save(xs);
        main :: () { xs := [1]; later := forward(xs); (len(xs),later()) }";
    assert_eq!(measured(escape, Some(2), Some(1)), "(1, 1)\n");
}
#[test]
fn failure_edges_release_nested_owners() {
    let src = "
        guarded :: List(i32) -> Option(i32) -> Option((List(i32),i32)) {
            (Cons(x,xs),v) if (x>3) => Some((xs,v?)),
            (xs,v) => Some((xs,v?))
        }
        main :: () {
            xs := Cons(2,Nil);
            _ := guarded(xs,None);
            pair := (Some(xs),xs);
            (a,b) := pair;
            guarded(a orelse b,Some(4))
        }";
    assert_eq!(run(src, Some(1)), "Some((Cons(2, Nil), 4))\n");
}
#[test]
fn mutual_data_recursion_uses_a_single_iterative_release_queue() {
    let types = "
        Forest :: union { Empty, More(Tree) }
        Tree :: union { Leaf(i32), Branch(Forest) }
    ";
    let small = format!(
        "{types}
        main :: () {{
            left := More(Branch(More(Leaf(7))));
            right := More(Branch(More(Leaf(7))));
            (left == right,left,More(Branch(Empty)))
        }}"
    );
    assert_eq!(
        run(&small, Some(10)),
        eidosc::interpret(&small, "main").unwrap()
    );
    let deep = format!(
        "{types}
        @tailrec build :: i32 -> Forest -> Forest {{
            (0,f) => f,
            (n,f) => build(n-1,More(Branch(f)))
        }}
        main :: () {{ _ := build(100000,Empty); 42 }}"
    );
    assert_eq!(run(&deep, Some(200000)), "42\n");
}
#[test]
fn list_walk_and_release_keep_the_same_stack_span_at_a_million_nodes() {
    observe_runtime(
        include_str!("fixtures/stack_usage.eidos"),
        "tests/fixtures/stack_usage.c",
        "main",
        |ir| ir,
    );
}

#[test]
fn deep_release_uses_a_work_list() {
    let src =
        "build :: i32 -> List(i32) -> List(i32) { (0,xs) => xs, (n,xs) => build(n-1,Cons(n,xs)) }
        main :: () { _ := build(1000000,Nil); 42 }";
    assert_eq!(run(src, Some(1000000)), "42\n");
}
#[test]
fn simd_object_and_cross_target_assembly() {
    let src = "@noalloc @requireSimd pub affine :: f32 -> f32 -> Simd(f32,4) -> Simd(f32,4) {
        (gain,bias,v) => splat(gain)*v+splat(bias) }";
    let p = CheckedProgram::analyze(src).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (triple, instructions) in [
        ("x86_64-unknown-linux-gnu", ["mulps", "addps"]),
        ("aarch64-unknown-linux-gnu", ["fmul", "fadd"]),
    ] {
        let unit = p.compile_llvm(None, Some(triple)).unwrap();
        assert!(unit.source.contains("fmul <4 x float>"));
        assert!(!unit.source.contains("@malloc"));
        let path = dir.path().join("vector.s");
        let mut cfg = build(path.clone(), Emit::Assembly);
        cfg.write_llvm(&unit).unwrap();
        let asm = fs::read_to_string(path).unwrap();
        for op in instructions {
            assert!(asm.contains(op), "{asm}")
        }
        cfg.emit = Emit::Object;
        cfg.output = dir.path().join("vector.o");
        cfg.write_llvm(&unit).unwrap();
        assert!(fs::read(&cfg.output).unwrap().starts_with(b"\x7fELF"));
        cfg.scalar = true;
        assert!(cfg.write_llvm(&unit).unwrap_err().contains("E602"));
    }
}
#[test]
fn simd_reuses_only_identical_arithmetic_on_the_same_path() {
    let dir = tempfile::tempdir().unwrap();
    let source = "@requireSimd pub twice :: Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) {
        (x,y) => (x*y)+(x*y) }";
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let compile = |s: &str| {
            CheckedProgram::analyze(s)
                .unwrap()
                .compile_llvm(None, Some(target))
                .unwrap()
        };
        let common = compile(source);
        let explicit = compile(&source.replace("(x*y)+(x*y)", "{ v := x*y; v+v }"));
        let mut distinct = compile(&source.replace("(x*y)+(x*y)", "(x*y)+(y*y)"));
        distinct.source = common.source.clone();
        for kind in [Emit::Assembly, Emit::Object] {
            let cfg = build(dir.path().join("out"), kind);
            cfg.write_llvm(&common).unwrap();
            cfg.write_llvm(&explicit).unwrap();
            let err = cfg.write_llvm(&distinct).unwrap_err();
            assert!(err.contains("Mul(F32) 1/2"), "{err}");
        }
    }
}

#[test]
fn simd_return_paths_are_checked_in_assembly_objects_and_cache_hits() {
    let source = "@requireSimd pub choose :: bool -> Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) {
        (true,x,y) => x*y, (false,x,y) => x+y }";
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let program = CheckedProgram::analyze(source).unwrap();
        let unit = program.compile_llvm(None, Some(target)).unwrap();
        let mixed = CheckedProgram::analyze(&source.replace("x+y", "x"))
            .unwrap()
            .compile_llvm(None, Some(target))
            .unwrap();
        for kind in [Emit::Assembly, Emit::Object] {
            let cfg = build(dir.path().join("out"), kind);
            assert!(!cfg.write_llvm_cached(&unit, &cache).unwrap());
            assert!(cfg.write_llvm_cached(&unit, &cache).unwrap());
            let prior = fs::read(&cfg.output).unwrap();
            let err = cfg.write_llvm_cached(&mixed, &cache).unwrap_err();
            assert!(err.contains("E602") && err.contains("return path"), "{err}");
            assert_eq!(fs::read(&cfg.output).unwrap(), prior);
        }
    }
}

#[test]
fn simd_checks_the_cached_object_and_preserves_prior_output_on_failure() {
    let source = "@requireSimd pub affine :: f32 -> f32 -> Simd(f32,4) -> Simd(f32,4) {
        (gain,bias,v) => splat(gain)*v+splat(bias) }";
    let mut unit = CheckedProgram::analyze(source)
        .unwrap()
        .compile_llvm(None, None)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let cfg = build(dir.path().join("affine.o"), Emit::Object);
    assert!(!cfg.write_llvm_cached(&unit, &cache).unwrap());
    let good = fs::read(&cfg.output).unwrap();
    assert!(cfg.write_llvm_cached(&unit, &cache).unwrap());

    // Simulate the loss of an operation after collecting the source contract.
    unit.source = unit.source.replace("fmul <4 x float>", "fsub <4 x float>");
    let error = cfg.write_llvm_cached(&unit, &cache).unwrap_err();
    assert!(
        error.contains("E602") && error.contains("Mul(F32)"),
        "{error}"
    );
    assert_eq!(fs::read(&cfg.output).unwrap(), good);
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);

    // An unannotated build can cache the same code. Its object must still be
    // checked against the stronger contract when subsequently restored.
    let mut plain = CheckedProgram::analyze(&source.replace("@requireSimd", ""))
        .unwrap()
        .compile_llvm(None, None)
        .unwrap();
    plain.source.clone_from(&unit.source);
    let other = build(dir.path().join("other.o"), Emit::Object);
    assert!(!other.write_llvm_cached(&plain, &cache).unwrap());
    assert!(other.write_llvm_cached(&plain, &cache).unwrap());
    assert!(
        cfg.write_llvm_cached(&unit, &cache)
            .unwrap_err()
            .contains("Mul(F32)")
    );
    assert_eq!(fs::read(&cfg.output).unwrap(), good);
}
#[test]
fn invalid_target_is_a_diagnostic() {
    let p = CheckedProgram::analyze(include_str!("../examples/ffi/layout.eidos")).unwrap();
    assert_eq!(
        p.compile_llvm(Some("main"), Some("not-a-target"))
            .err()
            .unwrap()
            .code,
        "E620"
    );
}
#[test]
fn shared_and_unique_vector_inputs_match_independent_scalar_results() {
    for width in [1usize, 3, 4, 8, 16] {
        let mut calls = vec![];
        let mut results = vec![];
        for n in [0, 1, width - 1, width, width + 1, 2 * width + 1] {
            let input = (1..=n).collect::<Vec<_>>();
            let vector = if n >= width {
                (1..=width).map(|x| 3 * x + 7).collect::<Vec<_>>()
            } else {
                vec![7; width]
            };
            calls.push(format!(
                "(compute(range(1,{})),shared(range(1,{})))",
                n + 1,
                n + 1
            ));
            results.push(format!("({vector:?}, ({vector:?}, {input:?}))"));
        }
        let src = format!(
            "
            compute :: Array(i32) -> Array(i32) {{
                (xs) => {{
                    v: Simd(i32,{width}) = load(xs,0) orelse splat(0);
                    lanes(v*splat(3)+splat(7))
                }}
            }}
            shared :: (xs) => (compute(xs),xs);
            main :: () => ({});",
            calls.join(",")
        );
        let expected = format!("({})\n", results.join(", "));
        assert_eq!(eidosc::interpret(&src, "main").unwrap(), expected);
        assert_eq!(run(&src, None), expected);
    }
}

#[test]
fn cache_never_reuses_an_object_from_another_architecture() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let cfg = build(dir.path().join("out.o"), Emit::Object);
    let p = CheckedProgram::analyze("pub inc :: i32 -> i32 { (x) => x+1 }").unwrap();
    for hit in [false, true] {
        for (target, machine) in [
            ("x86_64-unknown-linux-musl", 62u16),
            ("aarch64-unknown-linux-musl", 183),
        ] {
            let unit = p.compile_llvm(None, Some(target)).unwrap();
            assert_eq!(cfg.write_llvm_cached(&unit, &cache).unwrap(), hit);
            let bytes = fs::read(&cfg.output).unwrap();
            assert_eq!(&bytes[..4], b"\x7fELF");
            assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), machine);
        }
    }
    assert_eq!(fs::read_dir(cache).unwrap().count(), 2);
}

#[test]
fn array_access_checks_width_before_computing_an_address() {
    for width in [1, 3, 4, 8] {
        let values = [0, 1, width - 1, width, width + 1, 2 * width + 1]
            .map(|n| format!("read(range(0,{n}),0)"))
            .join(", ");
        let source = format!(
            "read :: Array(i32) -> usize -> Array(i32) {{
            (xs,start) => lanes(load(xs,start) orelse zero())
        }}
        zero :: () -> Simd(i32,{width}) {{ () => splat(0) }}
        main :: () => ({values},read(range(0,32),18446744073709551615),read(range(0,32),1));"
        );
        assert_eq!(
            run(&source, None),
            eidosc::interpret(&source, "main").unwrap()
        );
    }
    let source = "main :: () { xs := [Cons(1,Nil)]; (len(xs),get(xs,0-1),get(xs,0),get(xs,1)) }";
    assert_eq!(
        run(source, Some(2)),
        eidosc::interpret(source, "main").unwrap()
    );
}
#[test]
fn mapped_arrays_share_elements_but_not_mutations() {
    assert_eq!(
        run("main :: () => [1,2,3].map(x => x+1);", Some(1)),
        "[2, 3, 4]\n"
    );
    let source = "main :: () {
        xs := [Cons(1,Nil), Cons(2,Nil)];
        ys := xs.map(x => x);
        (xs,ys)
    }";
    assert_eq!(
        run(source, Some(4)),
        eidosc::interpret(source, "main").unwrap()
    );
    let different = "main :: () => [Cons(1,Nil)].map(x => (x,x));";
    assert_eq!(
        run(different, Some(3)),
        eidosc::interpret(different, "main").unwrap()
    );
}

#[test]
fn structural_equality_reduces_lanes_and_orders_only_scalar_values() {
    let src = r#"
        same :: (x,y) => x == y;
        less :: (x,y) => x < y;
        test :: Simd(i32,4) -> Simd(i32,4) -> (bool,bool,bool,bool) {
            (x,y) => (same(Some([x]),Some([x])), same(Cons(x,Nil), Cons(y,Nil)),
                      same(x < y, x != y), same((x,y), (y,x)))
        }
        main :: () => (test(splat(2),splat(4)), less(false,true), true >= false, false > true, false <= false);
    "#;
    let expected = "((true, false, true, false), true, true, false, true)";
    assert_eq!(eidosc::interpret(src, "main").unwrap().trim(), expected);
    assert_eq!(run(src, None).trim(), expected);
}

#[test]
fn scoped_callbacks_release_captures_on_early_return_and_discard_invalid_arguments() {
    let src = "
        test :: (x) => Callback.withRegistered(y => x+y, k => {
            got := Callback.invoke(k, 1)?;
            n := get([got], 2)?;
            Some(n)
        });
        main :: () => test(40);";
    assert_eq!(run(src, Some(3)), "Some(None)\n");
    let src = "
        main :: () => Callback.withRegistered(fn(x) { [x,x] }, k => {
            _ := Callback.unregister(k);
            Callback.invoke(k, [1,2])
        });";
    assert_eq!(run(src, Some(2)), "Some(None)\n");
}

#[test]
fn saturated_local_calls_pass_live_captures_as_borrowed_arguments() {
    let src = r#"
        @noalloc calc :: Array(i32) -> i32 {
            (xs) => {
                f := fn(a,b) { len(xs)+a+b };
                g := f(1);
                g(2)+g(3)+f(4,5)
            }
        }
        main :: () { xs := [2,3]; (calc(xs),xs) }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    assert_eq!(p.ir().matches("invoke @calc$lambda").count(), 3);
    assert!(!p.ir().contains("closure @calc$lambda"));
    assert_eq!(measured(src, Some(1), Some(0)), "(22, [2, 3])\n");
}

#[test]
fn early_exit_after_partial_application_drops_the_unconsumed_prefix() {
    let src = r#"
        run :: (xs,v) {
            f := fn(a,b) { trace(len(xs)+len(a)+b) };
            g := f(trace([1]));
            n := v?;
            Some(g(n)+g(3)+f([2,3,4,5],5))
        }
        main :: () { xs := [2,3]; (run(xs,None),run(xs,Some(2)),xs) }
    "#;
    let output = "[1]\n[1]\n5\n6\n11\n(None, Some(22), [2, 3])\n";
    assert_eq!(eidosc::interpret(src, "main").unwrap(), output);
    assert_eq!(measured(src, Some(4), Some(0)), output);
}

#[test]
fn partial_self_calls_are_tail_checked_after_saturation() {
    let src = r#"
        @noalloc @tailrec loop :: i32 -> i32 -> i32 {
            (0,x) => x,
            (n,x) => { f := loop(n-1); f(x+1) }
        }
        main :: () => loop(1000000,0);
    "#;
    assert_eq!(run(src, Some(0)), "1000000\n");
    let bad = src.replace("f(x+1)", "f(x+1)+1");
    assert_eq!(eidosc::check(&bad).unwrap_err().code, "E603");
    let bad = src.replace("f(x+1)", "{ g:=Some(f) orelse f; g(x+1) }");
    assert_eq!(eidosc::check(&bad).unwrap_err().code, "E601");
    let bad = bad.replace("@noalloc", "");
    assert_eq!(eidosc::check(&bad).unwrap_err().code, "E603");
}

#[test]
fn allocation_proof_follows_lifted_bodies_and_rejects_escaping_captures() {
    let src = "@noalloc bad :: (x) { f := fn(y){ [x,y] }; f(2) }";
    let error = eidosc::check(src).unwrap_err();
    assert_eq!(error.code, "E601");
    assert_eq!(error.at, src.find("[x,y]").unwrap());
    assert!(error.message.contains("bad -> bad$lambda"));
    let both = "bad :: (x) { f := y => x + y; (f(2),f) }";
    assert_eq!(
        eidosc::check(&format!("@noalloc {both}")).unwrap_err().code,
        "E601"
    );
    let src = format!("{both} main :: () {{ (n,g):=bad(4); (n,g(5)) }}");
    assert_eq!(run(&src, Some(1)), "(6, 9)\n");
}

#[test]
fn multiple_folds_borrow_captures_across_iterations_and_release_on_early_return() {
    let source = r#"
        step :: (bias,a,b) => a+b+len(bias);
        @noalloc twice :: Array(i32) -> Array(i32) -> Option(i32) -> Option(i32) {
            (bias,xs,v) => {
                f := fn(a,b) { a+b+len(bias) };
                n := v?;
                Some(fold(f,n,xs)+fold(f,0,xs))
            }
        }
        main :: () => (twice([9],[1,2,3],None),twice([9],[1,2,3],Some(1)));
    "#;
    for callback in ["fn(a,b) { a+b+len(bias) }", "step(bias)"] {
        let src = source.replace("fn(a,b) { a+b+len(bias) }", callback);
        // The first fold duplicates the environment and the input array.
        // A borrowed capture incurs no additional per-element increments.
        assert_eq!(measured(&src, Some(4), Some(2)), "(None, Some(19))\n");
        let bad = src.replace("len(bias)", "len([bias])");
        assert_eq!(eidosc::check(&bad).unwrap_err().code, "E601");
    }
}

#[test]
fn repeated_array_callbacks_distinguish_borrowed_and_escaping_fields() {
    let src = "main :: () { bias := [1,2]; f := fn(n){n+len(bias)}; (map(f,[1,2]),map(f,[3,4])) }";
    assert_eq!(measured(src, Some(3), Some(1)), "([3, 4], [5, 6])\n");
    let owner = src.replace("n+len(bias)", "(n,bias)");
    assert_eq!(
        measured(&owner, Some(5), Some(5)),
        eidosc::interpret(&owner, "main").unwrap()
    );
}

#[test]
fn nested_partial_calls_allocate_only_the_demanded_environments() {
    let src = r#"
        id :: (x) => x;
        apply :: (forall a. a -> a) -> i32 -> i32 -> a -> a {
            (f,_,_,x) => f(x)
        }
        higher :: (forall b. (forall b. b -> b) -> i32 -> i32 -> b -> b) -> (i32,bool) {
            (k) => { q := k(id); r := q(1); p := r(2); (p(42),p(true)) }
        }
        main :: () => higher(apply);
    "#;
    // q and r each have one entry. Only p needs two concrete environments.
    let unit = CheckedProgram::analyze(src)
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
    assert!(!unit.source.contains("define internal {} @lifted."));
    assert_eq!(run(src, Some(4)), "(42, true)\n");
}

#[test]
fn comprehension_threads_one_output_array_through_all_selected_elements() {
    // Count malloc/free pairs. Growth through realloc is independent of
    // the number of live arrays and is checked separately by ASan.
    let source = "main :: () => len(@collect{ x <- range(0,10000); if x%2==0; x*x });";
    let ir = CheckedProgram::analyze(source).unwrap().ir();
    assert!(ir.contains("call @#fold.range"));
    assert!(!ir.contains("call @range "));
    assert_eq!(measured(source, Some(1), Some(0)), "5000\n");
    // Reading the original range after the comprehension forces a real
    // input array as well as the output. Both must be released.
    let retained = r#"
        main :: () {
            xs := range(0,10000);
            ys := @collect{ x <- xs; if x%2==0; x*x };
            (len(ys),get(ys,4999),get(xs,9999))
        }
    "#;
    let ir = CheckedProgram::analyze(retained).unwrap().ir();
    assert!(ir.contains("call @range "));
    assert_eq!(
        measured(retained, Some(2), Some(1)),
        "(5000, Some(99960004), Some(9999))\n"
    );
    let shared = r#"
        main :: () {
            xs := [[1],[2]];
            ys := Array.append(xs,[3]);
            zs := Array.append(ys,[4]);
            (xs,zs)
        }
    "#;
    assert_eq!(run(shared, Some(6)), "([[1], [2]], [[1], [2], [3], [4]])\n");
}

#[test]
fn borrowed_elements_transfer_only_selected_references() {
    let unique = "main :: () => filter(x => len(x)>1, [[1],[2,3],[4]]);";
    assert_eq!(measured(unique, Some(4), Some(0)), "[[2, 3]]\n");
    let shared = "main :: () { xs := [[1],[2,3],[4]]; (filter(x => len(x)>1,xs),xs) }";
    assert_eq!(
        measured(shared, Some(5), Some(2)),
        eidosc::interpret(shared, "main").unwrap()
    );
    let consumed = "main :: () { xs := [[1],[2,3],[4]]; (filter(x => len(trace(x))>1,xs),xs) }";
    assert_eq!(
        measured(consumed, Some(5), Some(5)),
        eidosc::interpret(consumed, "main").unwrap()
    );
    let same = "main :: () => map(x => [len(x)], [[1],[2,3],[4]]);";
    assert_eq!(measured(same, Some(7), Some(0)), "[[1], [2], [1]]\n");
}

#[test]
fn recursive_display_borrows_spines_and_reclaims_pending_siblings() {
    let list = r#"
        build :: i32 -> List(i32) -> List(i32) {
            (0,xs) => xs,
            (n,xs) => build(n-1,Cons(7,xs)),
        }
        main :: () => build(100000,Nil);
    "#;
    let expected = format!("{}Nil{}\n", "Cons(7, ".repeat(100000), ")".repeat(100000));
    assert_eq!(measured(list, Some(100000), Some(0)), expected);
    let tree = r#"
        Tree :: union { Leaf, Branch(Tree,i32) }
        grow :: i32 -> Tree -> Tree { (0,t) => t, (n,t) => grow(n-1,Branch(t,7)) }
        main :: () => grow(16384,Leaf);
    "#;
    let expected = format!("{}Leaf{}\n", "Branch(".repeat(16384), ", 7)".repeat(16384));
    // Three outstanding actions per level plus the current child.
    assert_eq!(
        measured(tree, Some(16384 + 3 * 16384 / 64), Some(0)),
        expected
    );
    assert_eq!(eidosc::interpret(tree, "main").unwrap(), expected);
}

#[test]
fn recursive_display_keeps_borrowed_fields_live_across_dynamic_and_array_frames() {
    let src = r#"
        R :: protocol(a: Type) { r: a -> i32; }
        Wrap :: union { W(dyn R) }
        impl R(i32) { r :: (x) => x; }
        impl R(Wrap) { r :: (_) => 2; }
        nest :: i32 -> dyn R -> dyn R {
            (0,x) => x,
            (n,x) => nest(n-1,@pack(R,W(x))),
        }
        main :: () => nest(20000,@pack(R,1));
    "#;
    let expected = format!("{}1{}\n", "W(".repeat(20000), ")".repeat(20000));
    assert_eq!(measured(src, Some(20001), Some(0)), expected);
    assert_eq!(eidosc::interpret(src, "main").unwrap(), expected);
    let src = r#"
        Tree :: union { Leaf(i32), Node(Array(Option(Tree)),(Tree,Text)) }
        deep :: i32 -> Tree -> Tree {
            (0,t) => t,
            (n,t) => deep(n-1,Node([Some(t),None],(Leaf(0),"x"))),
        }
        main :: () { t := deep(4096,Leaf(42)); (show(t),t) }
    "#;
    let expected = eidosc::interpret(src, "main").unwrap();
    assert_eq!(run(src, None), expected);
}

#[test]
fn recursive_equality_releases_pages_on_success_and_early_exit() {
    let tree = r#"
        Tree :: union { Leaf(i32), Branch(Tree,i32) }
        grow :: i32 -> Tree -> Tree { (0,t) => t, (n,t) => grow(n-1,Branch(t,7)) }
        main :: () => grow(100000,Leaf(1)) == grow(100000,Leaf(2));
    "#;
    // Each step leaves one pending sibling while descending the left side.
    let allocs = Some(2 * 100001 + 100000 / 64);
    assert_eq!(measured(tree, allocs, Some(0)), "false\n");
    let equal = tree.replace("Leaf(2)", "Leaf(1)");
    assert_eq!(measured(&equal, allocs, Some(0)), "true\n");
    assert_eq!(eidosc::interpret(tree, "main").unwrap(), "false\n");
}

#[test]
fn recursive_equality_handles_arrays_tags_shared_nan_and_inline_tuples() {
    let src = include_str!("fixtures/deep_compare.eidos");
    assert_eq!(run(src, None), "(true, true, true)\n");
    assert_eq!(
        eidosc::interpret(src, "main").unwrap(),
        "(true, true, true)\n"
    );
    let src = r#"
        Tree :: union { Leaf(f64), Node(Array(Option((Tree,Text)))) }
        main :: () {
            t := Node([None,Some((Leaf(0.0 / 0.0),"x"))]);
            (t == t,t != t,Node([]) == Node([None]),Node([None]) == Node([Some((Leaf(1.0),"x"))]),Leaf(0.0) == t)
        }
    "#;
    assert_eq!(run(src, None), "(false, true, false, false, false)\n");
    assert_eq!(run(src, None), eidosc::interpret(src, "main").unwrap());
}

#[test]
fn recursive_equality_tail_transfers_across_mutual_types_without_scratch() {
    let src = r#"
        Forest :: union { Empty, More(Tree) }
        Tree :: union { Leaf, Branch(i32,Forest) }
        grow :: i32 -> Forest -> Forest {
            (0,t) => t, (n,t) => grow(n-1,More(Branch(7,t)))
        }
        @noalloc same :: Forest -> Forest -> bool { (x,y) => x == y }
        main :: () => same(grow(50000,Empty),grow(50000,Empty));
    "#;
    assert_eq!(measured(src, Some(200000), Some(0)), "true\n");
}

#[test]
fn recursive_equality_contract_covers_indirect_and_abstract_comparisons() {
    for source in [
        "Tree :: union { Leaf, Node(Tree,Tree) } @noalloc eq :: Tree -> Tree -> bool { (x,y) => x == y }",
        "Tree :: union { Leaf, Node(Array(Tree)) } same :: (a,b) => a != b; @noalloc eq :: Option(Tree) -> Option(Tree) -> bool { (a,b) => same(a,b) }",
        "@noalloc eq :: (a,b) => a == b;",
    ] {
        let err = eidosc::check(source).unwrap_err();
        assert_eq!(err.code, "E601", "{err:?}");
        assert!(err.message.contains("structural comparison"), "{err:?}");
    }
    eidosc::check("@noalloc eq :: (x,y) => x < y || x == y;").unwrap();
    eidosc::check("@noalloc eq :: (x,y) => x+y == y;").unwrap();
}

#[test]
fn recursive_constants_have_full_aligned_layouts_without_heap_ownership() {
    let src = r#"
        Tree :: union { Branch(Simd(f32,8), Tree), Empty, Closed }
        @noalloc empty :: () -> Tree { () => Empty }
        @noalloc end :: Tree -> Tree {
            (Branch(_, _)) => Empty,
            (Empty) => Closed,
            (Closed) => Empty,
        }
        main :: () { t := empty(); (t,end(t),end(Closed),t == Closed) }
    "#;
    assert_eq!(
        measured(src, Some(0), Some(0)),
        "(Empty, Closed, Empty, false)\n"
    );
    let parallel = r#"
        Tree :: union { Branch(Tree,Tree), Empty, Closed }
        main :: () {
            tree := Branch(Empty,Closed);
            Parallel.join(fn(){ tree == Branch(Empty,Closed) },fn(){ tree })
        }
    "#;
    assert_eq!(run(parallel, None), "(true, Branch(Empty, Closed))\n");
    let src = "main :: () { nil := Nil; (Cons(1,nil),Cons(true,nil),Cons([1],nil)) }";
    assert_eq!(run(src, Some(4)), eidosc::interpret(src, "main").unwrap());
}

#[test]
fn list_traversals_preserve_effect_order_and_short_circuit() {
    let src = r#"
        main :: () {
            xs := List.fromArray([1,2,3,4]);
            ys := List.mapReverse(trace,xs);
            hit := List.find(x=>trace(x)==2,xs);
            code := List.foldLeft(fn(s,x){trace(s*10+x)},0,xs);
            (List.toArray(ys),hit,code,List.toArray(xs))
        }
    "#;
    let expected =
        "1\n2\n3\n4\n1\n2\n1\n12\n123\n1234\n([4, 3, 2, 1], Some(2), 1234, [1, 2, 3, 4])\n";
    assert_eq!(run(src, None), expected);
    assert_eq!(eidosc::interpret(src, "main").unwrap(), expected);
    let src = include_str!("../examples/collections.eidos");
    assert_eq!(
        run(src, None),
        "([2, 4, 6, 8], Some(6), 20, [4, 3, 2, 1])\n"
    );
}

#[test]
fn list_mapping_and_search_are_stack_bounded_and_reverse_reuses_storage() {
    let src = r#"
        @tailrec build :: i32 -> List(i32) -> List(i32) {
            (0,xs) => xs, (n,xs) => build(n-1,Cons(n,xs))
        }
        main :: () {
            xs := build(1000000,Nil).map(x=>x+1);
            List.find(x=>x>1000000,xs)
        }
    "#;
    // Unique input cells become the mapped spine without a reverse pass.
    assert_eq!(measured(src, Some(1000000), Some(0)), "Some(1000001)\n");
}

#[test]
fn immediate_return_matches_share_the_correct_failure_target_and_tail_edges() {
    let src = r#"
        @tailrec loop :: i32 -> Option(i32) -> Option(i32) {
            (n,x) => {
                ok := n==0;
                match {
                    (true) => Some(x?+1),
                    (false) => loop(n-1,x),
                }(ok)
            }
        }
        inner :: Option(i32) ->{IO} Option(i32) {
            (v) => match {
                (a,b) if (a>0) => Some(b?+a),
                (_,_) => None,
            }(trace(1),trace(v))
        }
        main :: () => (loop(1000000,Some(41)),loop(1,None),inner(None),inner(Some(4)));
    "#;
    assert_eq!(
        run(src, None),
        "1\nNone\n1\nSome(4)\n(Some(42), None, None, Some(5))\n"
    );
}

#[test]
fn list_array_conversion_keeps_one_output_buffer() {
    let src = "main :: () => len(List.toArray(List.fromArray(range(0,10000))));";
    assert_eq!(measured(src, Some(10002), Some(0)), "10000\n");
}

#[test]
fn text_conversion_transfers_storage_and_updates_preserve_aliases() {
    let src = r#"
        @noalloc roundtrip :: Text -> Option(Text) {
            (s) => Text.fromBytes(Text.bytes(s))
        }
        main :: () => (roundtrip("🌱"), roundtrip(""), Text.fromBytes([240,128,128,128]));
    "#;
    assert_eq!(
        measured(src, Some(1), Some(0)),
        "(Some(\"🌱\"), Some(\"\"), None)\n"
    );
    let src = r#"
        main :: () {
            s := Text.trim("  海 ");
            bytes := Text.bytes(s);
            bad := Array.append(bytes,255);
            ok := Array.append(Text.bytes("a"),0);
            (Text.fromBytes(bad), Text.fromBytes(ok), Text.fromBytes(bytes), s)
        }
    "#;
    assert_eq!(
        run(src, Some(3)),
        "(None, Some(\"a\\0\"), Some(\"海\"), \"海\")\n"
    );
}

#[test]
fn text_readers_share_immutable_inputs_across_workers() {
    let src = r#"
        main :: () {
            s := Text.join(",", ["花", "🌱", "雨"]);
            pair := Parallel.join(fn(){Text.split(",",s)},fn(){Text.fromBytes(Array.append(Text.bytes(s),33))});
            (pair,Text.trim(s),Text.slice(s,0,Text.byteLength(s)))
        }
    "#;
    let expected =
        "(([\"花\", \"🌱\", \"雨\"], Some(\"花,🌱,雨!\")), \"花,🌱,雨\", Some(\"花,🌱,雨\"))\n";
    assert_eq!(run(src, None), expected);
    assert_eq!(eidosc::interpret(src, "main").unwrap(), expected);
    assert_eq!(
        run(include_str!("../examples/text.eidos"), None),
        "(\"海 风 / 🌱 雨\", Some(\"海\"), 9, 18, true)\n"
    );
}

#[test]
fn text_literals_and_type_names_have_static_storage() {
    let src = r#"
        @noalloc words :: i32 -> (Text,Text,Option(Text)) {
            (x) => ("abc", @typeName(x), Text.fromBytes(Text.bytes("海")))
        }
        main :: () => words(7);
    "#;
    assert_eq!(
        measured(src, Some(0), Some(0)),
        "(\"abc\", \"i32\", Some(\"海\"))\n"
    );
    let module = CheckedProgram::analyze(src)
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
    assert!(!module.source.contains("@eidos_rt_split("));
    assert!(!module.source.contains("@Text.join("));
}

#[test]
fn borrowed_fields_cross_recursive_calls_and_read_only_joins_without_retains() {
    let source = r#"
        @tailrec build :: i32 -> List(Array(i32)) -> List(Array(i32)) {
            (0,xs) => xs, (n,xs) => build(n-1, Cons([n,n],xs))
        }
        @tailrec count :: List(Array(i32)) -> i32 -> i32 {
            (Nil,n) => n, (Cons(xs,tail),n) => count(tail,n+len(xs))
        }
        main :: () {
            xs := build(100000,Nil);
            (count(xs,0), count(xs,1))
        }
    "#;
    assert_eq!(
        measured(source, Some(200000), Some(0)),
        "(200000, 200001)\n"
    );

    let source = r#"
        width :: (Option(Array(i32)),Array(i32)) -> i32 { ((x,y)) => len(x orelse y) }
        size :: Option(Array(i32)) -> Array(i32) -> i32 { (x,y) => len(x orelse y) }
        missing :: () -> Option(Array(i32)) { () => None }
        main :: () {
            a := (Some([1]),[2,3]);
            empty := missing();
            b := (empty,[4,5,6]);
            x := Some([7]);
            y := [8,9];
            (width(a),width(b),size(x,y),size(empty,y),a,b,x,y,empty)
        }
    "#;
    assert_eq!(
        measured(source, Some(5), Some(0)),
        "(1, 3, 1, 2, (Some([1]), [2, 3]), (None, [4, 5, 6]), Some([7]), [8, 9], None)\n"
    );
}

#[test]
fn borrowed_fields_acquire_owners_at_mixed_joins_and_escaping_uses() {
    let source = r#"
        width :: Option(Array(i32)) -> i32 { (x) => len(x orelse [1,2,3]) }
        main :: () {
            x := Some([42]);
            (width(x),width(None),x)
        }
    "#;
    // The Some path borrows the field until it meets the allocated fallback.
    assert_eq!(measured(source, Some(2), Some(1)), "(1, 3, Some([42]))\n");

    let source = r#"
        choose :: (Option(Array(i32)),Array(i32)) -> Array(i32) { ((x,y)) => x orelse y }
        main :: () {
            a := (Some([1]),[2,3]);
            b := (None,[4,5,6]);
            (Array.append(choose(a),7), Array.append(choose(b),8),a,b)
        }
    "#;
    assert_eq!(
        run(source, Some(5)),
        "([1, 7], [4, 5, 6, 8], (Some([1]), [2, 3]), (None, [4, 5, 6]))\n"
    );
}

#[test]
fn disjoint_projections_move_only_live_fields_and_preserve_shared_nodes() {
    let inline = r#"
        parts :: (Array(i32), Array(i32), Array(i32), i32) -> (Array(i32), Array(i32), i32) {
            ((a,_,b,x)) => (b,a,x)
        }
        main :: () => parts(([1],[2],[3],4));
    "#;
    assert_eq!(measured(inline, Some(3), Some(0)), "([3], [1], 4)\n");

    let source = r#"
        Chain :: union { End, Link(Array(i32),Array(i32),Chain) }
        swap :: Chain -> Chain {
            (End) => End,
            (Link(a,b,rest)) => Link(b,a,rest)
        }
        main :: () {
            x := Link([1],[2],Link([3],[4],End));
            swap(x)
        }
    "#;
    assert_eq!(
        measured(source, Some(6), Some(0)),
        "Link([2], [1], Link([3], [4], End))\n"
    );
    let shared = source.replace("swap(x)", "(swap(x),x)");
    // The borrowed fields escape into a different node. The original
    // remains owned by main and keeps its original field order.
    assert_eq!(
        measured(&shared, Some(7), Some(4)),
        "(Link([2], [1], Link([3], [4], End)), Link([1], [2], Link([3], [4], End)))\n"
    );

    let aliased = source.replace("x := Link([1],[2],", "a := [1]; x := Link(a,a,");
    assert_eq!(
        measured(&aliased, Some(5), Some(1)),
        "Link([1], [1], Link([3], [4], End))\n"
    );
}

#[test]
fn polymorphic_and_owned_alternatives_keep_independent_join_lifetimes() {
    let src = r#"
        width :: (Option(Array(i32)),Array(i32)) -> i32 { ((x,y)) => len(x orelse y) }
        size :: Option(Array(i32)) -> Array(i32) -> i32 { (x,y) => len(x orelse y) }
        main :: () {
            a := (Some([1]),[2,3]);
            b := (None,[4,5,6]);
            x := Some([7]);
            y := [8,9];
            (width(a),width(b),size(x,y),size(None,y),a,b,x,y)
        }
    "#;
    // The first instantiation shares b's array and the final one moves it.
    // The last size call borrows the fallback but owns its optional value.
    assert_eq!(
        measured(src, Some(5), Some(2)),
        "(1, 3, 1, 2, (Some([1]), [2, 3]), (None, [4, 5, 6]), Some([7]), [8, 9])\n"
    );
}

#[test]
fn saturated_builtin_prefixes_and_constructors_do_not_allocate_closures() {
    let source = r#"
        @noalloc check :: Text -> Text -> bool {
            (prefix,s) => { p := Text.startsWith(prefix); p(s) && p(prefix) }
        }
        Pair :: union { Pair(Array(i32), Array(i32)) }
        main :: () {
            p := Pair([trace(1)]);
            a := Array.append([trace(2)]);
            (check("a","ab"),p(a(trace(3))),p(a(trace(4))))
        }
    "#;
    // Two arrays and one copy for the first append. The final append
    // grows the original buffer with realloc.
    assert_eq!(
        run(source, Some(3)),
        "1\n2\n3\n4\n(true, Pair([1], [2, 3]), Pair([1], [2, 4]))\n"
    );
    let source = r#"
        main :: () {
            take := Text.slice(trace("abc"));
            from := take(trace(0));
            (from(trace(1)),from(trace(3)))
        }
    "#;
    assert_eq!(
        run(source, Some(1)),
        "\"abc\"\n0\n1\n3\n(Some(\"a\"), Some(\"abc\"))\n"
    );
}

#[test]
fn saturated_static_methods_stop_before_the_returned_closure() {
    let src = r#"
        P :: protocol(a: Type) { stage: a -> i32 ->{IO} (i32 ->{IO} i32); }
        impl P(i32) { stage :: (x,y) { k := trace(x+y); z => trace(k+z) } }
        main :: () {
            f := stage(trace(1));
            g := f(trace(2));
            (g(trace(4)),g(trace(5)))
        }
    "#;
    let expected = "1\n2\n3\n4\n7\n5\n8\n(7, 8)\n";
    assert_eq!(run(src, Some(1)), expected);
    assert_eq!(eidosc::interpret(src, "main").unwrap(), expected);
}

#[test]
fn direct_intrinsic_array_callbacks_obey_borrow_and_consume_contracts() {
    let src = r#"
        main :: () {
            p := Text.startsWith(Text.trim(" a "));
            xs := [Text.trim(" ab "),Text.trim(" z ")];
            (xs.map(p),filter(p,xs),xs)
        }
    "#;
    // One shared capture, two additional references to xs and a retained
    // accepted item. No retain of a per-iteration argument or environment.
    assert_eq!(
        measured(src, Some(6), Some(4)),
        "([true, false], [\"ab\"], [\"ab\", \"z\"])\n"
    );
    let src = r#"
        Pair :: union { Pair(Array(i32),i32) }
        main :: () => [1,2,3].map(Pair([trace(4)]));
    "#;
    assert_eq!(
        measured(src, Some(3), Some(3)),
        "4\n[Pair([4], 1), Pair([4], 2), Pair([4], 3)]\n"
    );
    let src = r#"main :: () => fold(Array.append,[],["x","y","z"].map(Text.bytes));"#;
    assert_eq!(run(src, Some(3)), "[[120], [121], [122]]\n");
}

#[test]
fn noalloc_fold_proofs_follow_intrinsic_and_selected_protocol_bodies() {
    let src = r#"
        P :: protocol(a: Type) { add: a -> i32 -> i32; }
        impl P(i32) { add :: (x,y)=>x+y; }
        @noalloc sum :: Array(i32) -> (i32,i32) {
            (xs) => (fold(add,0,xs),fold(saturatingAdd,0,xs))
        }
        main :: () => (sum([1,2,3]),[1,2,3].map(add(3)));
    "#;
    // Both input literals allocate. The second map updates in place.
    assert_eq!(run(src, Some(2)), "((6, 6), [4, 5, 6])\n");
    for bad in [
        "@noalloc grow :: Array(i32) -> Array(i32) -> Array(i32) { (x,y) => fold(Array.append,x,y) }",
        "P :: protocol(a:Type){add:a -> i32 -> i32;} impl P(i32){add :: (x,y)=>len([x,y]);} @noalloc sum :: Array(i32) -> i32 { (xs) => fold(add,0,xs) }",
    ] {
        assert_eq!(eidosc::check(bad).unwrap_err().code, "E601");
    }
}

#[test]
fn final_instantiation_moves_unchanged_edges_and_discards_unselected_slots() {
    let source = r#"
        keep :: (value,_) => value;
        run :: (forall a. a -> Array(i32)) -> Array(i32) {
            (f) => f(1)
        }
        main :: () => run(keep([42]));
    "#;
    assert_eq!(measured(source, Some(2), Some(0)), "[42]\n");
    let source = r#"
        keep :: (value,_) => value;
        run :: (forall a. a -> Array(i32)) -> bool -> Array(i32) {
            (f,true) => f(1),
            (f,false) => f(false)
        }
        main :: () => (run(keep([1]),true),run(keep([2]),false));
    "#;
    // Each table has two closures holding one shared array. At the
    // branch's final invocation only the selected capture survives.
    assert_eq!(measured(source, Some(6), Some(2)), "([1], [2])\n");
    let source = r#"
        Box :: union(a) { Item(Array(i32), Option(a)), Missing }
        read :: Box(Text) -> (Array(i32),Option(Text)) {
            (Item(xs,s)) => (xs,s), (Missing) => ([],None)
        }
        main :: () {
            x := Item([1,2,3],None);
            read(x)
        }
    "#;
    assert_eq!(measured(source, Some(1), Some(0)), "([1, 2, 3], None)\n");
}

#[test]
fn known_higher_order_calls_share_evaluated_registers() {
    let source = r#"
        inc :: (x) => x+1;
        add :: (x,y) => x+y;
        twice :: (f,x) => f(f(x));
        @noalloc test :: (x) {
            plus := add(1);
            next := y => y+x;
            (twice(inc,x),twice(y=>y+1,x),twice(y=>y+x,x),
             twice(plus,x),twice(next,x),twice(add(1),x))
        }
        main :: () => test(2);
    "#;
    assert_eq!(measured(source, Some(0), Some(0)), "(4, 4, 6, 4, 6, 4)\n");
    let source = r#"
        twice :: (f,x) { y := f(x); f(y) }
        @noalloc test :: (xs) {
            f := n => n+len(xs);
            (twice(f,1),twice(f,3),len(xs))
        }
        main :: () => test([1,2,3]);
    "#;
    assert_eq!(measured(source, Some(1), Some(0)), "(7, 9, 3)\n");
    let bad = source.replace("n+len(xs)", "n+len([xs])");
    let error = eidosc::check(&bad).unwrap_err();
    assert_eq!(error.code, "E601");
    assert_eq!(error.at, bad.find("[xs]").unwrap());
}

#[test]
fn higher_order_expansion_preserves_prefix_and_argument_effects() {
    for (source, expected) in [
        (
            "add :: (x,y)=>trace(x+y); twice :: (f,x){ y:=f(x);f(y) }
          main :: () => twice(add(trace(1)),trace(40));",
            "1\n40\n41\n42\n42\n",
        ),
        (
            "call :: (f,x)=>f(x); add :: (x,y)=>x+y;
          main :: () => call(add,trace(1),trace(41));",
            "1\n41\n42\n",
        ),
        (
            "apply :: (f,x,y) { first := f(x); f(first+y) }
          main :: () { z := trace(1); apply(x=>trace(x+z),trace(39),trace(1)) }",
            "1\n39\n1\n40\n42\n42\n",
        ),
    ] {
        assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
        assert_eq!(run(source, Some(0)), expected);
    }
}

#[test]
fn inlined_consumers_join_guarded_and_static_protocol_branches() {
    let source = r#"
        guarded :: match { (f,Some(x)) if (x>1) => f(x), (_,_) => 1 }
        @noalloc adjust :: i32 -> Option(i32) -> (Option(i32),i32) {
            (k,v) => { f := x => x+k; (map(f,v),guarded(f,v)+k) }
        }
        @noalloc checked :: i32 -> Result(i32,i32) -> Result(i32,i32) {
            (k,v) => bind(v,x => Ok(x+k))
        }
        main :: () => (adjust(2,Some(40)),adjust(2,Some(0)),adjust(2,None),
                       checked(2,Ok(40)),checked(2,Err(8)));
    "#;
    let expected = "((Some(42), 44), (Some(2), 3), (None, 3), Ok(42), Err(8))\n";
    assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
    assert_eq!(measured(source, Some(0), Some(0)), expected);
    let unknown = "@noalloc adjust :: (n,x) => map(y => y+n,x);";
    assert_eq!(eidosc::check(unknown).unwrap_err().code, "E601");
}

#[test]
fn question_mark_inside_a_consumer_returns_to_the_call_site() {
    let src = r#"
        each :: (f,value){ x:=value?; Some(f(x)) }
        @noalloc run :: (n,x) => (each(y=>y+n,x) orelse 0)+n;
        main :: () => (run(2,Some(40)),run(2,None));
    "#;
    assert_eq!(run(src, Some(0)), "(44, 2)\n");
    let src = r#"
        each :: (f,value){ x:=value?; Ok(f(x)) }
        run :: (n,x) => (each(y=>trace(y+n),x),trace(n));
        main :: () => (run(2,Ok(40)),run(3,Err(9)));
    "#;
    let expected = "42\n2\n3\n((Ok(42), 2), (Err(9), 3))\n";
    assert_eq!(eidosc::interpret(src, "main").unwrap(), expected);
    assert_eq!(run(src, Some(0)), expected);
}

#[test]
fn unused_environments_disappear_without_skipping_argument_effects() {
    let source = r#"
        add :: (x,y) => x+y;
        ignore :: (f,x) => x;
        @noalloc unused :: (xs) {
            plus := add(len(xs));
            _ := y => plus(y);
            ignore(add(1),len(xs))
        }
        main :: () => unused([3,4]);
    "#;
    assert_eq!(measured(source, Some(1), Some(0)), "2\n");
    let source = r#"
        sum :: (a,b,c) => trace(a+b+c);
        make :: (x) { _ := trace(x); y => x+y }
        main :: () {
            f := sum(trace(1));
            _ := f(trace(2));
            _ := make(3);
            _ := f(trace(4),trace(5));
            trace(42)
        }
    "#;
    // make is saturated. Its effects and its escaping result survive.
    let expected = "1\n2\n3\n4\n5\n10\n42\n42\n";
    assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
    assert_eq!(run(source, Some(1)), expected);
}

#[test]
fn captured_callbacks_forward_fields_only_when_the_child_can_consume_them() {
    let src = include_str!("fixtures/higher_order.eidos");
    let expected = "42\n2\n3\n(42, Some(42), None, Some(42), None, (Ok(42), 2), (Err(9), 3))\n";
    assert_eq!(eidosc::interpret(src, "main").unwrap(), expected);
    assert_eq!(measured(src, Some(0), Some(0)), expected);
    let nested = r#"
        @noalloc test :: i32 -> i32 -> i32 {
            (k,x) => { f:=n=>n+k; g:=y=>f(y)+1; h:=n=>g(f(n)); h(x) }
        }
        main :: () => test(1,39);
    "#;
    assert_eq!(measured(nested, Some(0), Some(0)), "42\n");
    let borrowed = r#"
        adj :: (xs,x) => x+len(xs);
        @noalloc test :: Array(i32) -> i32 -> i32 {
            (xs,x) => { f:=adj(xs); g:=y=>f(y)+len(xs); g(x) }
        }
        main :: () { xs := [1]; (test(xs,40),xs) }
    "#;
    assert_eq!(measured(borrowed, Some(1), Some(0)), "(42, [1])\n");
    let escaping = r#"
        add :: (x,y) => x+y;
        make :: (k) { f:=add(trace(k)); g:=n=>(f(n),f); g }
        main :: () { g:=make(2); (a,h):=g(40); (b,j):=g(3); (a,h(10),b,j(20)) }
    "#;
    assert_eq!(run(escaping, Some(2)), "2\n(42, 12, 5, 22)\n");
}

#[test]
fn captured_loops_forward_evaluated_fields_and_preserve_escaping_callbacks() {
    let borrowed = r#"
        @noalloc sum :: Array(i32) -> Array(i32) -> Option(i32) -> Option(i32) {
            (bias,xs,v) => {
                f := fn(a,b) { a+b+len(bias) };
                g := fn(ys,m) {
                    n := m?;
                    Some(fold(f,n,ys)+fold(f,0,ys))
                };
                g(xs,v)
            }
        }
        main :: () {
            b := [0];
            (sum(b,[18,1],Some(0)),sum(b,[40],None),b)
        }
    "#;
    assert_eq!(run(borrowed, Some(3)), "(Some(42), None, [0])\n");
    let partial = r#"
        add :: (k,a,b) => k+a+b;
        @noalloc total :: i32 -> Array(i32) -> i32 {
            (k,xs) => { f:=add(k); g:=ys=>fold(f,0,ys); g(xs) }
        }
        main :: () => total(trace(1),[19,21]);
    "#;
    assert_eq!(measured(partial, Some(1), Some(0)), "1\n42\n");
    let mapping = "main :: () { ys:=[1]; f:=x=>x+len(ys); g:=xs=>map(f,xs); (g([2]),ys) }";
    assert_eq!(run(mapping, Some(2)), "([3], [1])\n");
    let filter = "main :: () { ys:=[1]; f:=x=>x!=len(ys); g:=xs=>filter(f,xs); (g([1,2]),ys) }";
    assert_eq!(run(filter, Some(2)), "([2], [1])\n");
    let escape = r#"
        main :: () {
            ys := [1];
            f := x=>x!=len(ys);
            g := xs=>(filter(f,xs),f);
            (a,h) := g([1,2]);
            (a,h(2),ys)
        }
    "#;
    assert_eq!(run(escape, Some(3)), "([2], true, [1])\n");
    let alloc = borrowed.replace("a+b+len(bias)", "a+b+len([bias])");
    let err = eidosc::check(&alloc).unwrap_err();
    assert_eq!(err.code, "E601");
    assert!(err.to_string().contains("array storage"));
}

#[test]
fn nested_patterns_reuse_outer_nodes_first_without_mutating_shared_tails() {
    let defs = r#"
        reverse3 :: List(i32) -> List(i32) {
            (Cons(x,Cons(y,Cons(z,rest)))) => Cons(z,Cons(y,Cons(x,rest))),
            (xs) => xs
        }
    "#;
    let cases = [
        ("reverse3(Cons(1,Cons(2,Cons(3,Nil))))", 3),
        ("reverse3(Cons(1,Cons(2,Nil)))", 2),
        ("{ t:=Cons(2,Cons(3,Nil)); (reverse3(Cons(1,t)),t) }", 5),
        ("{ t:=Cons(1,Cons(2,Cons(3,Nil))); (reverse3(t),t) }", 6),
        ("reverse3(Cons(1,Cons(2,Cons(3,Cons(4,Nil)))))", 4),
    ];
    for (body, allocations) in cases {
        let source = format!("{defs} main :: () => {body};");
        let expected = eidosc::interpret(&source, "main").unwrap();
        assert_eq!(run(&source, Some(allocations)), expected, "{body}");
    }
    let wild = r#"
        replace :: List(i32) -> List(i32) {
            (Cons(_,_)) => Cons(1,Nil),
            (Nil) => Cons(0,Nil)
        }
        main :: () => (replace(Cons(9,Cons(2,Nil))),replace(Nil));
    "#;
    assert_eq!(run(wild, Some(3)), "(Cons(1, Nil), Cons(0, Nil))\n");
}

#[test]
fn changing_the_constructor_releases_only_the_old_edges_and_installs_the_new_visitor() {
    let defs = r#"
        Tree :: union { Empty, Leaf(Array(i32)), Branch(Array(i32),Tree,Tree), Mark(i32) }
        edit :: Tree -> Tree {
            (Branch(_,_,_)) => Leaf([9]),
            (Leaf(xs)) => Branch(xs,Empty,Empty),
            (Mark(_)) => Leaf([8]),
            (Empty) => Mark(0)
        }
        discard :: Tree -> Tree { (Leaf(_)) => Mark(7), (x) => x }
    "#;
    for (body, allocations) in [
        ("edit(Branch([1],Leaf([2]),Leaf([3])))", 7),
        ("edit(Leaf([4]))", 2),
        ("discard(edit(Mark(5)))", 2),
        ("{ t:=Branch([1],Leaf([2]),Leaf([3])); (edit(t),t) }", 8),
        ("{ t:=Leaf([4]); (edit(t),t) }", 3),
    ] {
        let source = format!("{defs} main :: () => {body};");
        let expected = eidosc::interpret(&source, "main").unwrap();
        assert_eq!(run(&source, Some(allocations)), expected, "{body}");
    }
    let source = format!("{defs} main :: () => discard(edit(Branch([1],Leaf([2]),Mark(3))));");
    let unit = CheckedProgram::analyze(&source)
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
    let mut counts = unit
        .source
        .split("define internal ptr @destroy.node.")
        .skip(1)
        .map(|body| {
            body.split_once("\n}")
                .unwrap()
                .0
                .matches("call ptr %visit(")
                .count()
        })
        .collect::<Vec<_>>();
    counts.sort_unstable();
    assert_eq!(counts, [0, 1, 3]);
}

#[test]
fn fused_ranges_keep_bound_order_and_the_original_empty_interval_semantics() {
    let src = r#"
        @noalloc sum :: i32 -> i32 -> i32 {
            (lo,hi) => {
                xs := range(lo,hi);
                total := fold(fn(a,i){a+i},0);
                total(xs)
            }
        }
        main :: () => (sum(-3,3),sum(2,2),sum(2147483647,-2147483648),
            sum(-2147483648,-2147483646),sum(2147483645,2147483647));
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    assert!(p.ir().contains("call @#fold.range"));
    let unit = p.compile_llvm(Some("main"), None).unwrap();
    assert!(unit.source.contains("@range.fold."));
    assert!(!unit.source.contains("@malloc("));
    assert_eq!(run(src, Some(0)), "(-3, 0, 0, 1, -5)\n");
    let fx = r#"
        main :: () => fold(fn(a,b){trace(a+b)},trace(10),range(trace(-1),trace(2)));
    "#;
    assert_eq!(run(fx, Some(0)), "10\n-1\n2\n9\n9\n10\n10\n");
    let shared = r#"
        main :: () { xs:=range(-2,3); (fold(fn(a,b){a+b},0,xs),xs) }
    "#;
    let p = CheckedProgram::analyze(shared).unwrap();
    assert!(!p.ir().contains("call @#fold.range"));
    assert_eq!(run(shared, Some(1)), "(0, [-2, -1, 0, 1, 2])\n");
}

#[test]
fn fused_ranges_check_allocations_inside_the_callback_and_keep_captures_live() {
    let program = r#"
        make :: (n) => fold(fn(a,x){Cons(x,a)},Nil,range(0,n));
        main :: () => make(3);
    "#;
    assert_eq!(run(program, Some(3)), "Cons(2, Cons(1, Cons(0, Nil)))\n");
    assert_eq!(
        eidosc::check(&format!("@noalloc {program}"))
            .unwrap_err()
            .code,
        "E601"
    );
    let captured = r#"
        main :: () {
            bias := [9,10];
            step := fn(a,i){a+i+len(bias)};
            (fold(step,0,range(0,3)),fold(step,0,range(1,1)),fold(step,0,[0,1,2]))
        }
    "#;
    assert_eq!(run(captured, Some(2)), "(9, 0, 9)\n");
}

#[test]
fn published_variants_keep_shared_children_alive_across_parallel_constructor_changes() {
    let src = include_str!("fixtures/shared_tree.eidos");
    let expected = "(Branch([40, 2], Empty, Empty), Leaf([40, 2]), Branch([1], Leaf([40, 2]), Leaf([40, 2])))\n";
    assert_eq!(eidosc::interpret(src, "main").unwrap(), expected);
    assert_eq!(run(src, None), expected);
}

#[test]
fn fused_range_transforms_allocate_only_the_result_and_retain_its_managed_fields() {
    let cases = [
        ("range(1,4).map(x => [x])", 4, "[[1], [2], [3]]\n"),
        ("map(x => (),range(0,3))", 1, "[(), (), ()]\n"),
        (
            "map(x=>x,range(2147483645,2147483647))",
            1,
            "[2147483645, 2147483646]\n",
        ),
        (
            "map(x=>x,range(-2147483648,-2147483646))",
            1,
            "[-2147483648, -2147483647]\n",
        ),
        (
            "{ z := [7]; (range(1,3).map(i=>(i,z)),z) }",
            2,
            "([(1, [7]), (2, [7])], [7])\n",
        ),
        ("filter(x => trace(x)>0,range(3,-2))", 1, "[]\n"),
        (
            "filter(x => trace(x)>0,range(trace(-2),trace(3)))",
            1,
            "-2\n3\n-2\n-1\n0\n1\n2\n[1, 2]\n",
        ),
    ];
    for (expression, allocations, expected) in cases {
        let src = format!("main :: () => {expression};");
        let p = CheckedProgram::analyze(&src).unwrap();
        assert!(!p.ir().contains("call @range "));
        assert_eq!(p.interpret("main").unwrap(), expected);
        assert_eq!(run(&src, Some(allocations)), expected);
    }
    let shared = "main :: () {xs:=range(0,3);(xs.map(x=>[x]),xs)}";
    assert_eq!(run(shared, Some(5)), "([[0], [1], [2]], [0, 1, 2])\n");
}

#[test]
fn managed_array_reads_borrow_through_patterns_or_move_a_last_owned_item() {
    let borrowed = r#"
        width :: Array(Array(i32)) -> Array(i32) -> i32 -> i32 {
            (xs,alt,i) => len(get(xs,i) orelse (get(xs,0) orelse alt))
        }
        main :: () {
            xs := [[1,2],[3]];
            alt := [0];
            (width(xs,alt,1),width(xs,alt,-1),xs,alt)
        }
    "#;
    assert_eq!(
        measured(borrowed, Some(4), Some(0)),
        "(1, 2, [[1, 2], [3]], [0])\n"
    );
    let owned = r#"
        main :: () {
            xs := [([1],Some([2])),([3],None)];
            get(xs,0)
        }
    "#;
    assert_eq!(
        measured(owned, Some(4), Some(0)),
        "Some(([1], Some([2])))\n"
    );
}

#[test]
fn managed_array_reads_keep_shared_arrays_and_escaping_items_alive() {
    let source = r#"
        selectOne :: Array(Array(i32)) -> Option(Array(i32)) { (xs) => get(xs,0) }
        main :: () {
            xs := [[42],[7,8]];
            ys := xs;
            _ := get(xs,0);
            (get(xs,1),selectOne(ys),get(xs,2),xs)
        }
    "#;
    assert_eq!(
        measured(source, Some(3), Some(2)),
        "(Some([7, 8]), Some([42]), None, [[42], [7, 8]])\n"
    );
}

#[test]
fn tail_comparisons_keep_non_regular_declarations_allocation_free() {
    let source = r#"
        Nest :: union(a) { Stop, Next(a, Nest((a,a))) }
        @noalloc same :: Nest(i32) -> Nest(i32) -> bool { (x,y) => x == y }
        main :: () => same(Next(42, Next((1,2), Stop)), Next(42, Next((1,3), Stop)));
    "#;
    assert_eq!(measured(source, Some(4), Some(0)), "false\n");

    let source = r#"
        Loop :: union { End, Start(Wrapper(Loop)) }
        Wrapper :: union(a) { Wrap(a), More(Wrapper(a)) }
        @noalloc same :: Loop -> Loop -> bool { (x,y) => x == y }
        main :: () => same(Start(More(Wrap(End))),Start(More(Wrap(End))));
    "#;
    assert_eq!(measured(source, Some(6), Some(0)), "true\n");
}

#[test]
fn noalloc_checks_every_path_to_a_stored_type_parameter() {
    for source in [
        "Nest :: union(a) { End, Step(Nest((a,a)),a) } @noalloc eq :: Nest(i32) -> Nest(i32) -> bool { (x,y) => x == y }",
        "Loop :: union { End, Start(Wrapper(Loop)) } Wrapper :: union(a) { Hold(a,i32), More(Wrapper(a)), Wrap(a) } @noalloc eq :: Loop -> Loop -> bool { (x,y) => x == y }",
        "Tree :: union(a) { Leaf(a), Branch(Tree(a),Tree(a)) } Nest :: union(a) { Stop, Next(a,Nest((a,a))) } @noalloc eq :: Nest(Tree(i32)) -> Nest(Tree(i32)) -> bool { (x,y) => x == y }",
    ] {
        let err = eidosc::check(source).unwrap_err();
        assert_eq!(err.code, "E601");
        assert!(err.message.contains("structural comparison"), "{err:?}");
    }
}

#[test]
fn named_and_positional_readers_preserve_distinct_sibling_fields() {
    let positional = r#"
        Record :: union { Record(usize, usize, Text) }
        readPair :: match { (Record(a,b,s)) => (a,b,s), }
    "#;
    let named = r#"
        @derive(Accessors)
        Record :: union { Record(start: usize, arity: usize, label: Text) }
        readPair :: (r) => (Record.start(r), Record.arity(r), Record.label(r));
    "#;
    let program = r#"
        update :: match { (Record(a,b,_), label) => Record(a,b,label), }
        main :: () {
            r := Record(11,42,"old");
            readPair(update(r,"new")) == (11,42,"new") && readPair(r) == (11,42,"old")
        }
    "#;
    for readers in [positional, named] {
        let src = format!("{readers}{program}");
        assert_eq!(measured(&src, Some(0), Some(0)), "true\n");
        let swapped = src.replace("Record(a,b,label)", "Record(b,a,label)");
        assert_eq!(measured(&swapped, Some(0), Some(0)), "false\n");
    }
}

#[test]
fn indexed_fallible_traversals_account_for_the_intermediate_array() {
    // Leave out trace IO, but keep the same callbacks and error representation.
    let (operations, _) = include_str!("fixtures/indexed_errors.eidos")
        .split_once("at :: Array")
        .unwrap();
    let operations = operations.replace("_ := trace(i);", "");
    for (call, allocations) in [
        ("composed(xs)", 6),
        ("mapped(xs)", 7),
        ("indexed(checkByte, xs, 0, [])", 6),
    ] {
        for alias in ["", " && Array.get(xs,0) == Some(65)"] {
            let src = format!(
                "{operations}main :: () {{ xs: Array(u8) = [65,66,67]; result := {call}; \
                 result == Ok([65,66,67]){alias} }}"
            );
            assert_eq!(measured(&src, Some(allocations), Some(0)), "true\n");
        }
    }
}

#[test]
fn fallible_visitors_do_not_build_output_or_pair_arrays() {
    let src = r#"
        visit :: i32 -> Result(Text,i32) { (x) => Ok(x+1) }
        add :: (i32,i32,i32) -> Result(Text,i32) {
            ((s,x,y)) => Ok(s + x - y),
        }
        main :: () {
            xs := range(0,100000);
            a := Array.tryForEach(visit,xs);
            b := Array.tryFold2(add,42,xs,xs);
            (a,b,Array.get(xs,99999))
        }
    "#;
    assert_eq!(
        measured(src, Some(1), None),
        "(Ok(()), Ok(42), Some(99999))\n"
    );
}

#[test]
fn array_try_map_uses_one_result_buffer_and_constant_stack_space() {
    let src = r#"
        inc :: i32 -> Result(Text,i32) { (x) => Ok(x+1) }
        last :: match { (Err(_)) => None, (Ok(xs)) => Array.get(xs,99999) }
        main :: () => last(Array.tryMap(inc,range(0,100000)));
    "#;
    assert_eq!(measured(src, Some(2), Some(0)), "Some(100000)\n");
}

#[test]
fn indexed_replacement_skips_the_overwritten_edge_and_checks_before_copying() {
    let unique = "main :: () => Array.replace([[1],[2],[3]],1,[42]);";
    assert_eq!(
        measured(unique, Some(5), Some(0)),
        "Some([[1], [42], [3]])\n"
    );
    let shared = "main :: () { xs := [[1],[2],[3]]; (Array.replace(xs,1,[42]),xs) }";
    // One extra reference to xs and two to retained children. The child
    // being replaced must not be retained and immediately released.
    assert_eq!(
        measured(shared, Some(6), Some(3)),
        "(Some([[1], [42], [3]]), [[1], [2], [3]])\n"
    );
    for i in ["3", "18446744073709551615"] {
        let source =
            format!("main :: () {{ xs := [[1],[2],[3]]; (Array.replace(xs,{i},[42]),xs) }}");
        assert_eq!(
            measured(&source, Some(5), Some(1)),
            "(None, [[1], [2], [3]])\n"
        );
    }
}

#[test]
fn plain_array_updates_preserve_element_stride_and_shared_storage() {
    for source in [
        r#"main :: () { xs:=[(),()]; (Array.replace(xs,1,()),Array.append(xs,()),xs) }"#,
        r#"main :: () { xs:=[(true,1),(false,2),(true,42)]; (Array.replace(xs,0,(false,7)),Array.append(xs,(false,3)),xs) }"#,
        r#"main :: () { xs:Array(Simd(i32,4))=[splat(1),splat(2)]; ys:= Array.replace(xs,0,splat(42)) orelse []; (xs.map(lanes),ys.map(lanes)) }"#,
        r#"main :: () { xs:=[true,false,true]; (Array.replace(xs,1,true),Array.append(xs,false),xs) }"#,
        r#"main :: () { xs:=Text.bytes("hello"); ys:=Array.replace(xs,0,72) orelse []; (Text.fromBytes(ys),Text.fromBytes(xs)) }"#,
    ] {
        assert_eq!(
            run(source, None),
            eidosc::interpret(source, "main").unwrap()
        );
    }
}

#[test]
fn same_index_update_can_move_an_exclusive_nested_array_across_failure_edges() {
    let source = "main :: () => Array.modify(row=>Array.append(row,42),0,[[1],[2]]);";
    assert_eq!(measured(source, Some(3), Some(0)), "Some([[1, 42], [2]])\n");
    let missing = source.replace(",0,", ",2,");
    assert_eq!(measured(&missing, Some(3), Some(0)), "None\n");
    let shared = r#"
        main :: () {
            xs := [[1],[2]];
            (Array.modify(row=>Array.append(row,42),0,xs),xs)
        }
    "#;
    assert_eq!(
        measured(shared, Some(5), Some(3)),
        "(Some([[1, 42], [2]]), [[1], [2]])\n"
    );
}

#[test]
fn early_element_transfer_requires_matching_indices_and_no_intervening_observer() {
    for action in [
        "Array.replace(xs,j,new)",
        "match { (true) => Array.replace(xs,i,new), (false) => Some(xs) }(b)",
        "match { (true) => Array.replace(xs,i,new), (false) => Array.replace(xs,j,new) }(b)",
        "Array.replace(xs,i,Array.append(new,len(Array.get(xs,i) orelse [])))",
        "Array.replace(xs,i,Array.get(xs,i) orelse new)",
        "match { (true) => Array.replace(xs,i,new), (false) => Array.replace(xs,i,old) }(b)",
        "Some(match { (true) => (Array.replace(xs,i,new) orelse []), (false) => xs }(b))",
    ] {
        let source = format!(
            r#"
            edit :: Array(Array(i32)) -> usize -> usize -> bool -> Option(Array(Array(i32))) {{
                (xs,i,j,b) => {{
                    old := Array.get(xs,i)?;
                    new := Array.append(old,42);
                    {action}
                }}
            }}
            main :: () => (edit([[1],[2]],0,1,true),edit([[1],[2]],0,1,false));
        "#
        );
        let expected = eidosc::interpret(&source, "main").unwrap();
        assert_eq!(run(&source, None), expected, "{action}");
    }
}

#[test]
fn noalloc_requires_a_single_proven_target_across_joins() {
    let source = r#"
        inc :: i32 -> i32 { (x) => x+1 }
        alloc :: i32 -> i32 { (x) => get([x],0) orelse 0 }
        @noalloc pub useIt :: bool -> i32 -> i32 {
            (b,n) => {
                f := match { (true) => inc, (false) => inc }(b);
                f(n)
            }
        }
        main :: () => (useIt(true,41),useIt(false,1));
    "#;
    assert_eq!(run(source, Some(0)), "(42, 2)\n");
    for bad in [
        source.replace("(false) => inc", "(false) => alloc"),
        source.replace("=> inc", "=> alloc"),
        "@noalloc pub invoke :: (i32 -> i32) -> i32 -> i32 { (f,n) => f(n) }".into(),
        "@noalloc pub same :: Queue.Queue(i32) -> Queue.Queue(i32) -> bool { (x,y) => x == y }"
            .into(),
    ] {
        assert_eq!(eidosc::check(&bad).unwrap_err().code, "E601", "{bad}");
    }
}

#[test]
fn text_replace_allocates_only_the_modified_output() {
    assert_eq!(
        run(
            r#"main :: () => (Text.replace("x","y","aaa"), Text.replace("a","a","aaa"));"#,
            Some(0)
        ),
        "(\"aaa\", \"aaa\")\n"
    );
    for (pattern, replacement, original, expected) in [
        ("a", "::", "aaaaaa", "::::::::::::"),
        ("aa", "b", "aaaaa", "bba"),
        ("", "·", "海🌱", "·海·🌱·"),
        ("海", "!", "a海海", "a!!"),
        (",", "", "a,b,c", "abc"),
    ] {
        let source =
            format!(r#"main :: () => Text.replace("{pattern}","{replacement}","{original}");"#);
        assert_eq!(run(&source, Some(1)), format!("\"{expected}\"\n"));
    }
    assert_eq!(
        run(
            r#"
        main :: () {
            x := Text.concat(["a","b"]);
            (Text.replace("missing", "y",x), Text.replace(x,x,x),x)
        }
    "#,
            Some(2)
        ),
        "(\"ab\", \"ab\", \"ab\")\n"
    );
}

#[test]
fn forward_list_map_borrows_shared_suffix_and_reuses_unique_cells() {
    let source = include_str!("fixtures/forward_list.eidos");
    let unique = source.replace("(checksum(ys), checksum(xs))", "checksum(ys)");
    for (src, cells, expected) in [
        (source, 2097152, "(839385088, 285736960)\n"),
        (unique.as_str(), 1048576, "839385088\n"),
    ] {
        let program = CheckedProgram::analyze(src).unwrap();
        let ir = program.compile_llvm(Some("main"), None).unwrap().source;
        assert!(ir.contains("define internal ptr @list.map."));
        assert!(!ir.contains("List.mapInto"));
        assert_eq!(measured(src, Some(cells), Some(0)), expected);
    }
}

#[test]
fn forward_list_map_keeps_managed_payloads_and_callbacks_alive() {
    let source = include_str!("fixtures/forward_ownership.eidos");
    let expected =
        "1\n2\n([[1, 2], [2, 2], [3, 4, 2]], [2, 2, 3], [1, 2], [[2], [3, 4]], [5, 6])\n";
    assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
    assert_eq!(run(source, None), expected);
}

#[test]
fn forward_list_map_handles_empty_and_borrowed_managed_values() {
    let source = r#"
        empty :: () -> List(Text) { () => Nil }
        main :: () {
            xs := Cons("a", Cons("海",Nil));
            a := xs.map(Text.bytes);
            b := xs.map(x => x);
            c := a.map(Array.size);
            d := empty().map(Text.byteLength);
            (List.toArray(b), List.toArray(c), List.toArray(d))
        }
    "#;
    let expected = "([\"a\", \"海\"], [1, 3], [])\n";
    assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
    assert_eq!(run(source, None), expected);
}

#[test]
fn adjacent_scalar_maps_and_folds_eliminate_only_single_use_spines() {
    let source = r#"
        @tailrec
        build :: i32 -> List(i32) -> List(i32) {
            (0, xs) => xs, (n, xs) => build(n-1,Cons(n,xs)),
        }
        count :: List(i32) -> i32 {
            (xs) => List.foldLeft(fn(a,x){a + x},0,xs),
        }
        main :: () {
            xs := build(1000,Nil);
            sum := count(xs.map(x=>x+1));
            squares := List.foldLeft(fn(a,x){a+x},0,xs.map(x=>x*x));
            (sum,squares,count(xs))
        }
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    let ir = program.compile_llvm(Some("main"), None).unwrap().source;
    assert!(ir.contains("define internal i32 @list.fold."));
    assert!(!ir.contains("@list.map."));
    let expected = "(501500, 333833500, 500500)\n";
    assert_eq!(measured(source, Some(1000), Some(0)), expected);
    assert_eq!(program.interpret("main").unwrap(), expected);
}

#[test]
fn list_fusion_preserves_separate_effectful_passes_and_escaping_maps() {
    let source = r#"
        main :: () {
            xs := Cons(1,Cons(2,Nil));
            a := List.foldLeft(fn(s,x){trace(s+x)},10,mapEffect(x=>trace(x+1),xs));
            ys := xs.map(x=>x+1);
            b := List.foldLeft(fn(s,x){s+x},0,ys);
            (a,b,List.toArray(ys))
        }
    "#;
    let expected = "2\n3\n12\n15\n(15, 5, [2, 3])\n";
    assert_eq!(run(source, None), expected);
    assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
}

#[test]
fn forward_mapping_does_not_change_published_or_captured_nodes() {
    let source = include_str!("fixtures/parallel_list.eidos");
    let expected = "([[0, 4], [1, 4], [2, 3, 4]], [[1, 5], [2, 3, 5]], [[1], [2, 3]])\n";
    assert_eq!(run(source, None), expected);
    assert_eq!(eidosc::interpret(source, "main").unwrap(), expected);
}

#[test]
fn borrow_test_queue_front_without_retaining_each_node() {
    let source = r#"
        @tailrec
        enqueue :: i32 -> Queue.Queue(i32) -> Queue.Queue(i32) {
            (0, q) => q,
            (n, q) => enqueue(n - 1, Queue.enqueue(q, n)),
        }
        @tailrec
        drain :: Queue.Queue(i32) -> i32 -> i32 {
            (q, s) => match {
                (None) => s,
                (Some((x, next))) => drain(next, s * 31 + x),
            }(Queue.dequeue(q)),
        }
        main :: () => drain(enqueue(131072, Queue.empty()), 0);
    "#;
    assert_eq!(measured(source, Some(131072), Some(0)), "33488896\n");
}

#[test]
fn borrow_test_managed_patterns_keep_the_owner_until_the_branch() {
    let source = r#"
        extract :: List(List(i32)) -> Option(i32) -> Option(List(i32)) {
            (Cons(Nil, _), _) => None,
            (Cons(xs, _), ok) => { _ := ok?; Some(xs) },
            (_, _) => None,
        }
        main :: () {
            xs := Cons(Cons(42, Nil), Nil);
            (extract(xs, None), extract(xs, Some(1)), extract(Cons(Nil, Nil), Some(2)), xs)
        }
    "#;
    // Both calls that inspect xs may borrow the root. Each must acquire
    // the nested list before returning it or exiting through the failed ?.
    assert_eq!(
        measured(source, Some(3), Some(2)),
        eidosc::interpret(source, "main").unwrap()
    );
}
