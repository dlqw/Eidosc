#[path = "support/allocator.rs"]
mod allocator;
use eidosc::{Build, CheckedProgram, Emit, LlvmOptions, LlvmUnit, Project};
use std::process::Command;

fn unit(program: &CheckedProgram, budget: usize) -> LlvmUnit {
    program
        .compile_llvm_with(
            Some("main"),
            LlvmOptions {
                specialization_budget: budget,
                ..Default::default()
            },
        )
        .unwrap()
}

fn run(unit: LlvmUnit, expected: &str) {
    execute(unit, expected, false)
}
fn balanced(unit: LlvmUnit, expected: &str) {
    execute(unit, expected, true)
}
fn execute(mut unit: LlvmUnit, expected: &str, count: bool) {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join("program")
        .with_extension(Emit::Exe.extension());
    if cfg!(feature = "asan-tests") {
        unit.enable_address_sanitizer().unwrap();
    }
    Build {
        output: exe.clone(),
        emit: Emit::Exe,
        links: if count {
            vec![allocator::instrument(&mut unit, dir.path(), false)]
        } else {
            vec![]
        },
        native_cpu: false,
        scalar: false,
    }
    .write_llvm(&unit)
    .unwrap();
    let result = Command::new(exe).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    if count {
        let report = String::from_utf8(result.stderr).unwrap();
        let counts = report
            .split_whitespace()
            .map(|s| s.parse::<usize>().unwrap())
            .collect::<Vec<_>>();
        assert!(
            matches!(counts.as_slice(),[allocated,released] if *allocated>0 && allocated==released),
            "{report}"
        );
    }
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n")
            .trim(),
        expected.trim()
    );
}

#[test]
fn quantified_effect_variance_preserves_the_indirect_calling_convention() {
    let source = include_str!("fixtures/ranked_effects.eidos");
    let expected = "true\n42\n(11, 42, 42, 11, 42, ([42], Some(true)))";
    let program = CheckedProgram::analyze(source).unwrap();
    assert_eq!(program.interpret("main").unwrap().trim(), expected);
    reference_backend(&program, expected);
    for budget in [0, 4096] {
        balanced(unit(&program, budget), expected);
    }
}

#[test]
fn indirect_callbacks_drop_shared_captures_on_failed_guards_and_early_returns() {
    let src = r#"
        project :: (xs,position) => fn(fallback) { get(xs,position) orelse fallback };
        attempt :: (actions,index,extra) {
            f := get(actions,index)?;
            item := f(Nil);
            match {
                (Cons(x,tail)) if (x>0) => {
                    n := extra?;
                    Some(Cons(x+n,tail))
                },
                (_) => None,
            }(item)
        }
        main :: () {
            tail := Cons(7,Nil);
            values := [Cons(2,tail), Cons(0,tail)];
            left := project(values,0);
            right := project(values,1);
            calls := [left,right,left];
            (attempt(calls,3,Some(1)),attempt(calls,1,Some(1)),
             attempt(calls,0,None),attempt(calls,2,Some(40)),left(Nil),values)
        }
    "#;
    let expected = "(None, None, None, Some(Cons(42, Cons(7, Nil))), Cons(2, Cons(7, Nil)), [Cons(2, Cons(7, Nil)), Cons(0, Cons(7, Nil))])";
    assert_eq!(eidosc::interpret(src, "main").unwrap().trim(), expected);
    let program = CheckedProgram::analyze(src).unwrap();
    reference_backend(&program, expected);
    for budget in [0, 4096] {
        balanced(unit(&program, budget), expected);
    }
}

fn native_instance(source: &str, budget: usize, expected: &str) -> Option<String> {
    let driver = std::env::var_os("EIDOS_TEST_NATIVE")?;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("example.eidos");
    let ir = dir.path().join("module.ll");
    std::fs::write(&file, source).unwrap();
    for action in ["run", "build"] {
        let mut cmd = Command::new(&driver);
        cmd.arg(action)
            .arg(&file)
            .arg("--specialization-budget")
            .arg(budget.to_string());
        if action == "build" {
            cmd.args(["--emit", "llvm", "-o"]).arg(&ir);
        }
        let result = cmd.output().unwrap();
        assert!(
            result.status.success(),
            "{cmd:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        if action == "run" {
            assert_eq!(
                String::from_utf8_lossy(&result.stdout)
                    .replace("\r\n", "\n")
                    .trim(),
                expected.trim()
            );
        }
    }
    Some(std::fs::read_to_string(ir).unwrap())
}

#[test]
fn equal_layouts_share_code_but_select_their_own_protocol_entries() {
    let source = r#"
        Scale :: protocol(a: Type) { scale: a -> i32; }
        One :: union { One(i32) }
        Two :: union { Two(i32) }
        Three :: union { Three(i32) }
        impl Scale(One) { scale :: match { (One(n)) => n + 1 } }
        impl Scale(Two) { scale :: match { (Two(n)) => n + 2 } }
        impl Scale(Three) { scale :: match { (Three(n)) => n + 3 } }
        sum :: a -> i32 where Scale(a) { (x) => scale(x) + scale(x) }
        main :: () => (sum(One(5)),sum(Two(5)),sum(Three(5)));
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    let expected = program.interpret("main").unwrap();
    assert_eq!(expected.trim(), "(12, 14, 16)");
    for budget in [0, 1, 3] {
        let unit = unit(&program, budget);
        let ir = &unit.source;
        assert_eq!(
            ir.matches("define internal void @worker.").count(),
            usize::from(budget < 3)
        );
        assert_eq!(
            ir.matches(" = private constant [3 x ptr]").count(),
            3 - budget
        );
        if let Some(ir) = native_instance(source, budget, &expected) {
            assert_eq!(
                ir.matches("define internal void @worker.").count(),
                usize::from(budget < 3)
            );
            assert_eq!(
                ir.matches(" = private constant [3 x ptr]").count(),
                3 - budget
            );
        }
        run(unit, &expected);
    }
}

#[test]
fn descriptors_preserve_constant_stack_and_reference_ownership_for_wide_returns() {
    let source = r#"
        @tailrec
        loop :: i32 -> a -> (a,a,a,a) {
            (0,x) => (x,x,x,x),
            (n,x) => loop(n-1,x),
        }
        main :: () => (loop(1000000,[1,2]),loop(1000000,"abc"));
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    for budget in [0, 1, 4096] {
        let unit = unit(&program, budget);
        assert_eq!(
            unit.source.matches("define internal void @worker.").count(),
            1
        );
        assert!(unit.source.contains("br label %again"));
        let expected = r#"(([1, 2], [1, 2], [1, 2], [1, 2]), ("abc", "abc", "abc", "abc"))"#;
        if let Some(ir) = native_instance(source, budget, expected) {
            assert_eq!(ir.matches("define internal void @worker.").count(), 1);
            assert!(ir.contains("br label %again"));
        }
        run(unit, expected);
    }
}

#[test]
fn mutual_tail_calls_forward_result_storage_and_the_next_dictionary() {
    let source = r#"
        @tailrec
        first :: i32 -> a -> (bool,a,a,a) {
            (0,x) => (true,x,x,x),
            (n,x) => second(n-1,x),
        }
        second :: i32 -> a -> (bool,a,a,a) {
            (0,x) => (false,x,x,x),
            (n,x) => first(n-1,x),
        }
        main :: () => (first(1000001,[2]), second(1000001,"x"));
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    for budget in [0, 4096] {
        let unit = unit(&program, budget);
        assert_eq!(unit.source.matches("musttail call void").count(), 2);
        let expected = r#"((false, [2], [2], [2]), (true, "x", "x", "x"))"#;
        if let Some(ir) = native_instance(source, budget, expected) {
            assert_eq!(ir.matches("musttail call void").count(), 2);
        }
        run(unit, expected);
    }
}

#[test]
fn zero_budget_preserves_effects_higher_rank_arguments_and_debug_builds() {
    for source in [
        include_str!("../examples/effects.eidos"),
        include_str!("../examples/polymorphism.eidos"),
        include_str!("../examples/readings.eidos"),
        include_str!("../examples/parallel.eidos"),
        "twice :: (f,x) => f(f(x)); main :: () => twice(x => trace(x+1),40);",
    ] {
        let program = CheckedProgram::analyze(source).unwrap();
        let expected = program.interpret("main").unwrap();
        native_instance(source, 0, &expected);
        run(unit(&program, 0), &expected);
    }
    let project = Project::open("examples/graph.eidos").unwrap();
    let program = project.analyze().unwrap();
    for specialization_budget in [0, 4096] {
        let artifact = program
            .compile_llvm_with(
                Some("main"),
                LlvmOptions {
                    specialization_budget,
                    debug_sources: Some(&project),
                    ..Default::default()
                },
            )
            .unwrap();
        run(artifact, &program.interpret("main").unwrap());
    }
}

#[test]
fn allocation_proofs_and_quantified_forwarding_scale_across_independent_definitions() {
    use std::fmt::Write;
    let mut src = String::new();
    let sig = "(forall a. a -> a) -> i32";
    for i in 0..4096 {
        writeln!(src, "leaf{i} :: {sig} {{ (_) => 1 }}").unwrap();
    }
    for (source, target, count) in [
        ("leaf", "group", 256),
        ("group", "branch", 16),
        ("branch", "root", 1),
    ] {
        for i in 0..count {
            let sum = (i * 16..i * 16 + 16)
                .map(|k| format!("{source}{k}(f)"))
                .collect::<Vec<_>>()
                .join("+");
            writeln!(src, "{target}{i} :: {sig} {{ (f) => {sum} }}").unwrap();
        }
    }
    writeln!(
        src,
        "@noalloc total :: {sig} {{ (f) => root0(f) }}
        id :: (x) => x; main :: () => total(id);"
    )
    .unwrap();
    let p = CheckedProgram::analyze(&src).unwrap();
    run(unit(&p, 0), "4096");
    let bad = src.replace(
        "leaf4095 :: (forall a. a -> a) -> i32 { (_) => 1 }",
        "leaf4095 :: (forall a. a -> a) -> i32 { (_) => len([1]) }",
    );
    let error = eidosc::check(&bad).unwrap_err();
    assert_eq!(error.code, "E601");
    assert!(error.message.contains("leaf4095"), "{error:?}");
}

#[test]
fn expanding_protocol_calls_diagnose_the_offending_instantiation() {
    let src = "Step :: protocol(a: Type) { advance: a -> bool; }
        Wrap :: union(a) { Wrap(a) }
        impl Step(Wrap(a)) { advance :: (x) => advance(Wrap((x,x))); }
        main :: () => advance(Wrap(1));";
    let p = CheckedProgram::analyze(src).unwrap();
    for specialization_budget in [0, 4096] {
        let error = p
            .compile_llvm_with(
                Some("main"),
                LlvmOptions {
                    specialization_budget,
                    ..Default::default()
                },
            )
            .err()
            .unwrap();
        assert_eq!(error.code, "E600");
        assert!(error.message.contains("advance"));
    }
    let error = eidosc::check(&src.replace("main ::", "@noalloc main ::")).unwrap_err();
    assert_eq!(error.code, "E601");
    assert!(error.message.contains("advance"));
}

#[test]
fn quantified_tail_calls_preserve_adapter_layout_and_captures() {
    let src = r#"
        @tailrec
        left :: (forall a. a -> a) -> i32 -> (i32, bool) {
            (f, 0) => (f(42), false),
            (f, n) => right(f, n - 1)
        }
        right :: (forall b. b -> b) -> i32 -> (i32, bool) {
            (f, 0) => (17, f(true)),
            (f, n) => left(f, n - 1)
        }
        main :: () {
            keep := [1,2,3];
            identity := x => { _ := len(keep); x };
            (left(identity, 1000001), right(identity, 1000001))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    for limit in [0, 4096] {
        let u = unit(&p, limit);
        assert!(u.source.matches("musttail call void").count() >= 2);
        run(u, "((17, true), (42, false))");
    }
    let mismatch = src
        .replace("right(f, n - 1)", "right(x => x, n - 1)")
        .replace("left(f, n - 1)", "left(x => x, n - 1)")
        .replace("(17, f(true))", "(f(17), f(true))");
    assert_eq!(eidosc::check(&mismatch).unwrap_err().code, "E603");
}

#[test]
fn polymorphic_results_evaluate_the_producer_once_and_forward_all_requested_entries() {
    let src = r#"
        make :: (x) => y => { _ := len(x); y };
        id :: (x) => x;
        relay :: (forall a. a -> a) -> b -> b { (f) => y => f(y) }
        both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1),f(true)) }
        loop :: match { (0,x) => y => (x,y), (n,x) => loop(n-1,x) }
        main :: () {
            pair := loop(100, [42]);
            f := id(id(make([1])));
            g := relay(id);
            (pair(1),pair(true),f(3),f(false),g(9),g(true),both(trace(make(trace([7])))))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "[7]\n<function>\n(([42], 1), ([42], true), 3, false, 9, true, (1, true))";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 1, 4096] {
        run(unit(&p, budget), expected);
    }
}

#[test]
fn executable_entry_instantiates_only_unconstrained_result_parameters() {
    let p = CheckedProgram::analyze(
        "id :: (x) => x; empty :: () -> Array(a) { () => [] } main :: () => (x => id, None, Nil, empty(), trace(42));",
    )
    .unwrap();
    let sig = p.signature("main").unwrap();
    let expected = "42\n(<function>, None, Nil, [], 42)";
    p.check_entry("main").unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 4096] {
        run(unit(&p, budget), expected);
    }
    assert_eq!(p.signature("main").unwrap(), sig);
    let p = CheckedProgram::analyze("main :: () => x => x + x;").unwrap();
    for err in [
        p.check_entry("main").unwrap_err(),
        p.interpret("main").unwrap_err(),
        p.compile(Some("main")).err().unwrap(),
        p.compile_llvm(Some("main"), None).err().unwrap(),
    ] {
        assert_eq!(err.code, "E303");
        assert!(err.message.contains("main"));
    }
}

#[test]
fn polymorphic_results_cross_indirect_calls_and_composite_storage() {
    let src = r#"
        make :: (x) => y => (x,y);
        pass :: (f,x) => f(x);
        first :: match { ((x,_)) => x }
        head :: match { (Cons(x,_),_) => x, (Nil,f) => f }
        through :: (x,index) => get([x],index) orelse x;
        id :: (x) => x;
        both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1),f(true)) }
        main :: () {
            build := make;
            p := build([10]);
            q := pass(make,[20]);
            r := pass(x => y => (x,y),[30]);
            s := first((make([40]),"unused"));
            t := through(make([50]), 1);
            u := get([make([60]),make([70])], 1) orelse make([80]);
            v := head(Cons(make([90]),Nil),make([100]));
            (p(1),p(false),q(2),q(true),r(3),r(false),s(4),s(true),
             t(5),t(false),u(6),u(true),v(7),v(false),
             both(get(trace([id]),0) orelse id))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = concat!(
        "[<function>]\n(([10], 1), ([10], false), ([20], 2), ([20], true), ",
        "([30], 3), ([30], false), ([40], 4), ([40], true), ([50], 5), ",
        "([50], false), ([70], 6), ([70], true), ([90], 7), ([90], false), (1, true))"
    );
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 1, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn tuple_bindings_generalize_functions_and_keep_the_producer_shared() {
    let src = r#"
        make :: (x) => y => (x,y);
        pair :: (xs) => (make(xs), (x => x+x, x => x));
        main :: () {
            data := trace([1,2]);
            (f,(twice,id)) := pair(data);
            (f(1), f(true), twice(21),twice(1.25), id(false),id(5))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "[1, 2]\n(([1, 2], 1), ([1, 2], true), 42, 2.5, false, 5)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
    let bad = src.replace("twice(21)", "twice(true)");
    assert_eq!(eidosc::check(&bad).unwrap_err().code, "E303");
    let effectful = src.replace("pair(data)", "trace(pair(data))");
    assert!(eidosc::check(&effectful).is_err());
}

#[test]
fn local_witnesses_do_not_default_quantified_uses_or_ambiguous_bounds() {
    let src = r#"
        main :: () {
            a := None;
            discard := x => x+x;
            f := x => { _ := trace(a); x };
            (f(1), f(true),len([None]), (x => true)(Nil), @typeName(None))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "None\nNone\n(1, true, 1, true, \"Option(())\")";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 4096] {
        run(unit(&p, budget), expected);
    }
    assert_eq!(
        eidosc::check("main :: () => None == None;")
            .unwrap_err()
            .code,
        "E303"
    );
}

#[test]
fn nested_captures_distinguish_ordinary_factories_from_generalized_functions() {
    let src = r#"
        make :: (x) => y => (x,y);
        pass :: (f,x) { g := fn(){ f(x) }; g() }
        main :: () {
            unused := x => x+x;
            unusedWrapper := y => unused(y);
            p := pass(make,[42]);
            xs := trace([1]);
            f := y => (xs,y);
            selectOne := fn() { get([f],0) orelse f };
            g := selectOne();
            (a,b) := (f,f);
            (p(1),p(true),g(false),g(2),a(4),a(false),b("z"),b(2.5))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "[1]\n(([42], 1), ([42], true), ([1], false), ([1], 2), ([1], 4), ([1], false), ([1], \"z\"), ([1], 2.5))";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 1, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn curried_prefixes_build_tables_before_running_saturated_bodies() {
    let src = r#"
        triple :: (x,y,z) => trace((x,y,z));
        pass :: (f,x) => f(x);
        main :: () {
            data := trace([42]);
            p := triple;
            f := pass(p,data);
            g := f(1);
            h := f(false);
            withCapture := fn(x,y) { trace((x,y,data)) };
            k := withCapture([1]);
            _ := trace(0);
            (g(1),g(true),h(2.5),h("hi"),k(3),k(false))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = concat!(
        "[42]\n0\n([42], 1, 1)\n([42], 1, true)\n([42], false, 2.5)\n([42], false, \"hi\")\n",
        "([1], 3, [42])\n([1], false, [42])\n",
        "(([42], 1, 1), ([42], 1, true), ([42], false, 2.5), ",
        "([42], false, \"hi\"), ([1], 3, [42]), ([1], false, [42]))"
    );
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 1, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn first_class_quantified_consumers_select_their_own_inputs() {
    let src = r#"
        one :: (forall a. a -> a) -> i32 { (f)=>f(12) }
        two :: (forall t. t -> t) -> i32 { (f)=>{ _ := f("z"); f(42) } }
        ignore :: (forall t. t -> t) -> i32 { (_)=>17 }
        invoke :: ((forall a. a -> a) -> i32) -> (forall y. y -> y) -> i32 {
            (g,f) => g(f)
        }
        supply :: (forall a. a -> a) -> b -> b { (f,x)=>f(x) }
        selectBoth :: (forall a. a -> a) -> (forall b. b -> b) -> (i32,bool) {
            (f,g) => (f(42),g(false))
        }
        main :: () {
            xs := trace([7]);
            id := y => { _ := len(xs); y };
            take := supply;
            partial := take(id);
            direct := supply(id);
            pair := selectBoth(id);
            skip := ignore;
            (invoke(one,id),invoke(two,id),skip(id),pair(id),
             partial(1),partial(true),direct([42]),direct(2.5))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "[7]\n(12, 42, 17, (42, false), 1, true, [42], 2.5)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 1, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn recursive_contract_is_rechecked_after_indirect_consumers_widen_the_table() {
    let src = r#"
        id :: (x) => x;
        one :: (forall a. a -> a) -> i32 { (f) => f(42) }
        @tailrec
        left :: (forall a. a -> a) -> ((forall a. a -> a) -> i32) -> i32 -> i32 {
            (f,g,0) => g(f),
            (_,g,n) => right(id,g,n-1)
        }
        right :: (forall a. a -> a) -> ((forall a. a -> a) -> i32) -> i32 -> i32 {
            (_,_,0) => 0,
            (_,g,n) => left(id,g,n-1)
        }
        main :: () => left(id,one,1000001);
    "#;
    let mismatch = CheckedProgram::analyze(src).unwrap();
    let matching =
        CheckedProgram::analyze(&src.replace("(_,_,0) => 0", "(f,g,0) => g(f)")).unwrap();
    for budget in [0, 4096] {
        let options = LlvmOptions {
            specialization_budget: budget,
            ..Default::default()
        };
        let err = mismatch
            .compile_llvm_with(Some("main"), options)
            .err()
            .unwrap();
        assert_eq!(err.code, "E603");
        let module = unit(&matching, budget);
        assert!(module.source.matches("musttail call").count() >= 2);
        run(module, "42");
    }
}

fn reference_backend(program: &CheckedProgram, expected: &str) {
    let dir = tempfile::tempdir().unwrap();
    let output = dir
        .path()
        .join("reference")
        .with_extension(Emit::Exe.extension());
    let build = Build {
        output: output.clone(),
        emit: Emit::Exe,
        links: vec![],
        native_cpu: false,
        scalar: false,
    };
    build
        .write(&program.compile(Some("main")).unwrap())
        .unwrap();
    let run = Command::new(output).output().unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(
        String::from_utf8(run.stdout)
            .unwrap()
            .replace("\r\n", "\n")
            .trim(),
        expected
    );
}

#[test]
fn pure_values_are_instantiated_without_repeating_their_producers() {
    let src = r#"
        missing :: () -> Option(a) { () => None }
        build :: (data) => (missing(), [None], Some(x => (data,x)));
        main :: () {
            source := trace([10]);
            p := build(source);
            (m,items,k) := p;
            empty := [];
            alias := empty;
            nil := Nil;
            f := k orelse (x => (source,x));
            (m orelse 7,m orelse false,f(1),f(true),
             Cons(1,nil),Cons(true,nil),
             get(items,0) orelse Some(1),get(items,0) orelse Some(true),
             get(alias,0) orelse 42,get(alias,0) orelse true)
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "[10]\n(7, false, ([10], 1), ([10], true), Cons(1, Nil), Cons(true, Nil), None, None, 42, true)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        let u = unit(&p, budget);
        balanced(u, expected);
    }
    assert!(eidosc::check(&src.replace("build(source)", "trace(build(source))")).is_err());
    assert_eq!(
        eidosc::check("main :: () { xs := []; len(xs) }")
            .unwrap_err()
            .code,
        "E303"
    );
}

#[test]
fn generalized_fields_preserve_constraints_captures_and_private_layouts() {
    let src = r#"
        Wrap :: union(a) { W(a -> a) }
        un :: match { (W(f)) => f }
        make :: (data) => W(x => { _ := len(data); x });
        main :: () {
            data := trace([1,2]);
            w := make(data);
            use := x => un(w,x);
            actions := [x => x+x];
            twice := get(actions,0) orelse (x => x);
            (use(42),use(false),twice(21),twice(1.25))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "[1, 2]\n(42, false, 42, 2.5)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
    assert_eq!(
        eidosc::check(&src.replace("twice(21)", "twice(true)"))
            .unwrap_err()
            .code,
        "E303"
    );
}

#[test]
fn recursive_value_conversion_uses_bounded_stack_and_balances_edges() {
    let src = r#"
        @tailrec fill :: match {
            (0,xs) => xs,
            (n,xs) => fill(n-1, Cons(None,xs))
        }
        @tailrec count :: match {
            (Nil,_,n) => n,
            (Cons(x,xs),z,n) => count(xs,x orelse z,n+1)
        }
        main :: () {
            xs := fill(100000,Nil);
            (count(xs,true,0),count(xs,42,0))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    reference_backend(&p, "(100000, 100000)");
    for budget in [0, 4096] {
        balanced(unit(&p, budget), "(100000, 100000)");
    }
    let small = CheckedProgram::analyze(&src.replace("100000", "128")).unwrap();
    assert_eq!(small.interpret("main").unwrap().trim(), "(128, 128)");
}

#[test]
fn local_schemes_respect_outer_variables_and_early_exit() {
    let src = r#"
        selectValue :: (v) => {
            a := v?;
            b := Some(None)?;
            Some((a,b orelse 42,b orelse true))
        };
        main :: () => (selectValue(Some(9)),selectValue(None));
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "(Some((9, 42, true)), None)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        run(unit(&p, budget), expected);
    }
    for bad in [
        "bad :: (x) => { a := Some(x); (a orelse 1,a orelse true) };",
        "bad :: (x) => { p := (x,None); (a,b) := p; (a(1),a(true),b) };",
        "bad :: () { x := trace(None); (x orelse 42,x orelse true) }",
    ] {
        assert!(eidosc::check(bad).is_err(), "{bad}");
    }
}

#[test]
fn quantified_data_is_evaluated_once_and_projects_each_consumers_fields() {
    let src = r#"
        head :: (forall a. Array(Option(a))) -> i32 {
            (xs) => (get(xs,0) orelse None) orelse 42
        }
        flag :: (forall b. Array(Option(b))) -> bool {
            (xs) => (get(xs,0) orelse None) orelse true
        }
        forward :: (forall c. Array(Option(c))) -> (i32,bool) {
            (ys) => (head(ys),flag(ys))
        }
        pick :: (forall a. Array(Option(a))) -> i32 -> i32 {
            (xs,n) => (get(xs,0) orelse None) orelse n
        }
        use :: (forall a. Option(a -> a)) -> (i32,bool) {
            (v) => { k := v orelse (x => x); (k(42),k(false)) }
        }
        main :: () {
            i := head;
            b := flag;
            g := use;
            data := trace([1]);
            f := pick(trace([None]));
            (i(trace([None])), b([None]), forward([None]), f(2), f(42),
             g(Some(x => { _ := len(data); x })))
        }
    "#;
    let expected = "[1]\n[None]\n[None]\n(42, true, (42, true), 2, 42, (42, false))";
    let p = CheckedProgram::analyze(src).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
    assert_eq!(
        eidosc::check(&src.replace("b([None])", "b([Some(true)])"))
            .unwrap_err()
            .code,
        "E303"
    );
}

#[test]
fn effect_widening_preserves_polymorphic_arrays_joins_and_closed_values() {
    let src = r#"
        id :: (x) => x;
        keep :: (f) => f;
        main :: () {
            a := [trace,id];
            b := get(a,0) orelse id;
            c := Some(id) orelse trace;
            d := Some(trace) orelse id;
            f : i32 ->{IO} i32 = keep(id);
            _ := trace(0);
            (b(4),b(false),c(true),c(5),d(6),d(true),f(42))
        }
    "#;
    let expected = "0\n4\nfalse\n6\ntrue\n(4, false, true, 5, 6, true, 42)";
    let p = CheckedProgram::analyze(src).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
    reference_backend(&p, expected);
}

#[test]
fn nested_quantifiers_keep_partial_result_tables_across_each_prefix() {
    let src = r#"
        id :: (x) => x;
        invoke :: (forall a. a -> a) -> i32 -> a ->{IO} a {
            (f,n,x) => { _ := trace(n); f(x) }
        }
        higher :: (forall b. (forall b. b -> b) -> i32 -> b ->{IO} b) ->{IO} (i32,bool) {
            (k) => { q := k(id); p := q(7); _ := trace(0); (p(42),p(true)) }
        }
        factory :: (forall a. a -> a) -> a -> a { (f) => fn(x) { f(x) } }
        use :: (forall b. (forall c. c -> c) -> b -> b) -> (i32,bool) {
            (k) => { f := k(id); (f(1),f(false)) }
        }
        main :: () {
            indirect := higher;
            (indirect(invoke),use(factory))
        }
    "#;
    let expected = "0\n7\n7\n((42, true), (1, false))";
    let p = CheckedProgram::analyze(src).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
    reference_backend(&p, expected);
}

#[test]
fn self_tail_call_through_partial_alias_keeps_constant_stack_in_both_backends() {
    let p = CheckedProgram::analyze(
        r#"
        @tailrec loop :: match {
            (0,x) => x,
            (n,x) => { f := loop(n-1); f(x+1) }
        }
        main :: () => loop(1000000,0);
    "#,
    )
    .unwrap();
    run(unit(&p, 0), "1000000");
    reference_backend(&p, "1000000");
}

#[test]
fn curried_lambdas_own_each_argument_on_every_invocation() {
    let src = r#"
        main :: () {
            extend := fn(xs,x) { Array.append(xs,x) };
            f := extend([1,2]);
            xs := List.fromArray(["a","b"]);
            (f(3), f(4),List.toArray(xs),List.find(x=>x=="b",xs),xs.map(x=>[x]))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = p.interpret("main").unwrap();
    reference_backend(&p, expected.trim_end());
    for budget in [0, 4096] {
        balanced(unit(&p, budget), &expected);
    }
}

#[test]
fn nested_anonymous_match_returns_to_the_enclosing_tail_loop() {
    let p = CheckedProgram::analyze(
        r#"
        @tailrec loop :: i32 -> i32 -> i32 {
            (n,x) => {
                again := loop(n-1);
                match {
                    (true) => x,
                    (false) => again(x+1),
                }(n==0)
            }
        }
        main :: () => loop(1000000,0);
    "#,
    )
    .unwrap();
    run(unit(&p, 0), "1000000");
    reference_backend(&p, "1000000");
}

#[test]
fn fused_range_callbacks_preserve_open_effects_function_results_and_indirect_calls() {
    let src = r#"
        reduce :: (step,init) => fold(step,init,range(0,3));
        main :: () {
            bias := [20,22];
            step := a => b => trace(a+b+len(bias));
            a := reduce(step,1);
            k := fold(fn(f,i){x => f(x)+i}, x=>x, range(0,3));
            (a,k(39))
        }
    "#;
    let program = CheckedProgram::analyze(src).unwrap();
    let expected = "3\n6\n10\n(10, 42)";
    assert_eq!(program.interpret("main").unwrap().trim(), expected);
    reference_backend(&program, expected);
    for budget in [0, 4096] {
        balanced(unit(&program, budget), expected);
    }
}

#[test]
fn fused_range_transforms_support_indirect_callbacks_and_returned_closures() {
    let src = r#"
        collectRange :: (f,lo,hi) => map(f,range(lo,hi));
        selectRange :: (p,hi) => filter(p,range(0,hi));
        main :: () {
            offset := [1,2];
            actions := collectRange(x => y => x+y+len(offset),1,3);
            (actions.map(f=>f(2)),collectRange(x=>[x],0,3),selectRange(x=>trace(x)>0,3))
        }
    "#;
    let program = CheckedProgram::analyze(src).unwrap();
    let expected = "0\n1\n2\n([5, 6], [[0], [1], [2]], [1, 2])";
    assert_eq!(program.interpret("main").unwrap().trim(), expected);
    reference_backend(&program, expected);
    for budget in [0, 4096] {
        balanced(unit(&program, budget), expected);
    }
}

#[test]
fn method_constraints_survive_forwarding_local_aliases_and_repacking() {
    let p = CheckedProgram::analyze(include_str!("../examples/constraints.eidos")).unwrap();
    let expected = "(42, 24, 42, 6, true, 42, 2.5)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn managed_array_reads_preserve_published_aliases_and_captured_inputs() {
    for (source, expected) in [
        (
            include_str!("fixtures/republish.eidos"),
            "(([[40, 2, 1, 1], [40, 2, 2, 3]], [40, 2, 2, 1]), ([[40, 2, 1, 3], [40, 2, 2, 5]], [40, 2, 1, 2]), [40, 2], [40, 2, 1, 3], [40, 2, 2, 3])",
        ),
        (
            include_str!("fixtures/shared_read.eidos"),
            "(2, [40, 2, 0], [7, 1], Some([40, 2]), [[40, 2], [7]], [0])",
        ),
        (
            r#"
            main :: () {
                xs := [[40,2],[7]];
                selectItem := get(xs);
                (map(selectItem,[0,1,0,-1,2]),selectItem(1),xs)
            }
        "#,
            "([Some([40, 2]), Some([7]), Some([40, 2]), None, None], Some([7]), [[40, 2], [7]])",
        ),
        (
            r#"
            update :: (xs) => Array.append(get(xs,1) orelse [],8);
            main :: () {
                xs := [[42],[7]];
                (update(xs), xs, update([[1],[9]]))
            }
        "#,
            "([7, 8], [[42], [7]], [9, 8])",
        ),
    ] {
        let p = CheckedProgram::analyze(source).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            balanced(unit(&p, budget), expected);
        }
    }
}

#[test]
fn quantified_method_parameters_follow_the_implementation_and_anonymous_consumers() {
    let source = include_str!("../examples/consumers.eidos");
    let p = CheckedProgram::analyze(source).unwrap();
    let expected = "(([41, 42], true), ([41, 42], true), ([0], false), ([40, 2], true), ([40, 2], false), ([40, 2], true))";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn explicit_nested_quantifiers_contextualize_each_lambda_without_changing_effects() {
    for (source, expected) in [
        (
            r#"
            go :: ((forall a. a->a) ->{IO} (i32,bool)) ->{IO} (i32,bool) { (k) => k(x=>x) }
            main :: () => go({ n:=trace(42); fn(f){ g:=f; (g(n),trace(g(true))) } });
        "#,
            "42\ntrue\n(42, true)",
        ),
        (
            r#"
            go :: (i32 -> (forall a. a->a) -> (i32,bool)) -> (i32,bool) { (k) => k(42,x=>x) }
            main :: () => go(n=>f=>(f(n),f(false)));
        "#,
            "(42, false)",
        ),
        (
            r#"
            go :: (forall b. (forall a. a->a) -> b -> b) -> (i32,bool) {
                (k) => (k(x=>x,42),k(x=>x,true))
            }
            main :: () => go(fn(f,x){ _:= f(1); _:= f(true); f(x) });
        "#,
            "(42, true)",
        ),
        (
            r#"
            Run :: protocol(t:Type) { runIt: (forall a. a->a) -> t -> (i32,bool); }
            impl Run(bool) { runIt :: (f,b) => (f(1),f(b)); }
            impl Run(i32) { runIt :: (f,n) => (f(n),false); }
            id :: (x)=>x;
            forward :: (forall b. b->b) -> t -> (i32,bool) where Run(t) { (f,x) => runIt(f,x) }
            main :: () => (forward(id,true),forward(id,42));
        "#,
            "((1, true), (42, false))",
        ),
    ] {
        let p = CheckedProgram::analyze(source).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            run(unit(&p, budget), expected);
        }
    }
}

#[test]
fn quantified_fields_share_storage_across_recursive_data_patterns_and_partial_constructors() {
    for (src, expected, allocates) in [
        (
            include_str!("../examples/quantified_fields.eidos"),
            "((42, true), 42, [40, 2], Box(42, <function>, None), Step(<function>, Step(<function>, Stop)))",
            true,
        ),
        (
            r#"
            Store :: union { Store((forall a. a->a),i32) }
            first :: Store -> i32 { (Store(f,n)) => f(n) }
            second :: Store -> bool { (Store(f,_)) => f(true) }
            main :: () {
                xs := [1];
                make := Store(x=>{ _:=len(xs);x });
                value := make(42);
                (first(value),second(value),value,xs)
            }
        "#,
            "(42, true, Store(<function>, 42), [1])",
            true,
        ),
        (
            r#"
            Store :: union { Store((forall a. Option(a)),(forall b. b->b)) }
            main :: () => Store(None,x=>x);
        "#,
            "Store(None, <function>)",
            false,
        ),
        (
            r#"
            Box :: union(t) { Box((forall a. a->(a,t))) }
            apply :: Box(Array(i32)) -> ((i32,Array(i32)),(bool,Array(i32))) {
                (Box(k)) => (k(1),k(true))
            }
            main :: () { xs := [42]; apply(Box(x=>(x,xs))) }
        "#,
            "((1, [42]), (true, [42]))",
            true,
        ),
    ] {
        let p = CheckedProgram::analyze(src).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            if allocates {
                balanced(unit(&p, budget), expected);
            } else {
                run(unit(&p, budget), expected);
            }
        }
    }
}

#[test]
fn local_universal_annotations_instantiate_values_without_repeating_effects() {
    let src = r#"
        apply :: (forall a. a->a) -> (i32,bool) { (f)=>(f(42),f(true)) }
        main :: () {
            id : (forall a. a->a) = { _:=trace(1); x=>x };
            wider : (forall a. a->{IO} a) = x=>x;
            report : (forall a. a->{IO} a) = x=>trace(x);
            missing : (forall a. Option(a)) = None;
            (apply(id),id(7),wider(42),wider(false),report(missing orelse 3),report(missing orelse true))
        }
    "#;
    let expected = "1\n3\ntrue\n((42, true), 7, 42, false, 3, true)";
    let p = CheckedProgram::analyze(src).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        run(unit(&p, budget), expected);
    }
}

#[test]
fn quantified_tuples_keep_their_explicit_fields_through_destructuring_and_return() {
    let source = include_str!("fixtures/quantified_tuple.eidos");
    let expected = "(([40, 2], true), 42, false, (<function>, [40, 2]))";
    let p = CheckedProgram::analyze(source).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
    for (source, expected) in [
        (
            "apply :: ((forall a. a->a) -> (i32,bool), i32) -> (i32,bool) { ((k,_))=>k(x=>x) }
          main :: () => apply((f=>(f(1),f(true)),42));",
            "(1, true)",
        ),
        (
            "Wrapped :: union { Wrapped(((forall a. a->a),i32)) }
          apply :: Wrapped -> (i32,bool) { (Wrapped((k,n)))=>(k(n),k(true)) }
          main :: () => apply(Wrapped((x=>x,42)));",
            "(42, true)",
        ),
        (
            "make :: i32 -> ((forall a. Option(a)),i32) { (n) => (None,n) }
          main :: () -> ((forall b. Option(b)),i32) { () => make(42) }",
            "(None, 42)",
        ),
    ] {
        let p = CheckedProgram::analyze(source).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            run(unit(&p, budget), expected);
        }
    }
}

#[test]
fn generalized_products_preserve_free_parameters_in_quantified_fields() {
    let tuple =
        include_str!("fixtures/quantified_tuple.eidos").replace("forall item.", "forall unused.");
    for (source, expected) in [
        (
            tuple.as_str(),
            "(([40, 2], true), 42, false, (<function>, [40, 2]))",
        ),
        (
            include_str!("fixtures/open_fields.eidos"),
            "((42, true), (false, [40, 2]), (42, true))",
        ),
    ] {
        let program = CheckedProgram::analyze(source).unwrap();
        assert_eq!(program.interpret("main").unwrap().trim(), expected);
        reference_backend(&program, expected);
        for budget in [0, 4096] {
            balanced(unit(&program, budget), expected);
        }
    }
}

#[test]
fn quantified_tuple_aliases_are_packaged_once_before_projection() {
    let src = r#"
        usePair :: ((forall x.x->x),i32) -> (i32,bool) { ((f,n)) => (f(n),f(false)) }
        duplicate :: (x) => (x,x);
        main :: () {
            t := (x=>x,42);
            (f,n) : ((forall a.a->{IO}a),i32) = t;
            s := ((x=>x,None),n);
            ((g,v),m) : (((forall a.a->a),(forall a.Option(a))),i32) = s;
            (id,k) : ((forall a.a->a),i32->i32) = duplicate(x=>x);
            (usePair({_:=trace(1);t}), f(m), f(true), g(v orelse m), g(v orelse false), id(true), k(m))
        }
    "#;
    let expected = "1\n((42, false), 42, true, 42, false, true, 42)";
    let p = CheckedProgram::analyze(src).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        run(unit(&p, budget), expected);
    }
}

#[test]
fn quantified_results_retain_captures_and_open_at_each_use() {
    let p = CheckedProgram::analyze(include_str!("fixtures/quantified_results.eidos")).unwrap();
    let expected = "((42, [40, 2]), (true, [40, 2]), (42, false), 42, true, 2, false, (true, 42))";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn universal_results_preserve_evaluation_order_and_tail_forwarding() {
    for (src, expected) in [
        (
            "make :: i32 ->{IO} (forall a.a->a) { (n) => { _:=trace(n); x=>x } } main :: () { f := make(1); (f(42),f(true),make(2,trace(3)),make(4)(trace(5))) }",
            "1\n2\n3\n4\n5\n(42, true, 3, 5)",
        ),
        (
            "a :: i32 -> (forall x.x->x) { (0)=>x=>x, (n)=>a(n-1) } main :: () { k:=a(100000);(k(42),k(false)) }",
            "(42, false)",
        ),
        (
            "none :: () -> (forall a.Option(a)) { () => None } main :: () -> (forall b.Option(b)) { () => none() }",
            "None",
        ),
        (
            "choose :: bool -> (forall t.t->{IO}t) { (true)=>trace,(false)=>x=>x } main :: () { f:=choose(true); g:=choose(false); (f(42),g(true)) }",
            "42\n(42, true)",
        ),
        (
            "make :: i32 -> (forall a.a->a) { (n)=>x=>x } use :: (forall a.a->a)->i32 { (f)=>f(42) } main :: () {f:=make(1); (use(make(2)),f(true))}",
            "(42, true)",
        ),
        (
            "head :: (forall a.Array(a))->(i32,bool){(xs)=>(get(xs,0) orelse 42,get(xs,0) orelse true)} main :: () => head([]);",
            "(42, true)",
        ),
        (
            "main :: () { xs:(forall a.Array(a))=[]; (get(xs,0) orelse 42,get(xs,0) orelse true) }",
            "(42, true)",
        ),
    ] {
        let p = CheckedProgram::analyze(src).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            run(unit(&p, budget), expected);
        }
    }
}

#[test]
fn quantified_nominal_layouts_do_not_depend_on_local_variable_numbers() {
    for (src, expected) in [
        (
            "Holder :: union(t) { Wrap(t->t) } bundle :: () -> (forall a.Holder(a)) { () => Wrap(x=>x) } read :: match { (Wrap(f),x)=>f(x) } use :: (forall a.Holder(a)) -> (i32,bool) { (v)=>{ h:=v; (read(h,42),read(h,true)) } } main :: () { t:=bundle(); (use(t),use(bundle())) }",
            "((42, true), (42, true))",
        ),
        (
            "Chain :: union(a){ End, Link(a->a,Chain(a)) } chain :: () -> (forall a.Chain(a)) { () => Link(x=>x,Link(x=>x,End)) } run :: match { (End,n)=>n,(Link(f,xs),n)=>run(xs,f(n)) } main :: () { t:=chain();v:=t;(run(v,[42]),run(v,true)) }",
            "([42], true)",
        ),
        (
            "Pair :: union(a,b) { P(a->b,b->a) } make :: () -> (forall a.Pair(a,a)) { () => P(x=>x,x=>x) } run :: match { (P(f,g),x)=>g(f(x)) } main :: () { t:=make();v:=t;(run(v,42),run(v,true)) }",
            "(42, true)",
        ),
        (
            "Maker :: union(a,b){ Wrap(a->a,b->b) } make :: () -> (forall a,b.Maker(a,b)) { () => Wrap(x=>x,x=>x) } run :: match { (Wrap(f,g),x,y)=>(f(x),g(y)) } main :: () { t:=make();v:=t;(run(v,42,true),run(v,false,[1,2])) }",
            "((42, true), (false, [1, 2]))",
        ),
    ] {
        let p = CheckedProgram::analyze(src).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            run(unit(&p, budget), expected);
        }
    }
}

#[test]
fn non_regular_nodes_generate_only_concrete_display_and_comparison_steps() {
    let src = include_str!("fixtures/nested_types.eidos");
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "(Next([1], Next(([2], [3]), Stop)), Earlier(Earlier(Earlier(Start, Some(None)), Some(20)), 22), true, false, true, true)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
    let p = CheckedProgram::analyze(
        "Nest :: union(a) { Stop, Next(a,Nest((a,a))) } main :: () -> Nest(i32) { () => Stop }",
    )
    .unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), "Stop");
    reference_backend(&p, "Stop");
    run(unit(&p, 0), "Stop");
}

#[test]
fn free_constructor_names_inside_local_schemes_are_resolved_before_codegen() {
    // A mutation of Option in the tuple fixture left a free unary constructor.
    let src = r#"
        keep :: t -> t { (x) => { y:t=x; y } }
        main :: () {
            (fallback,n): ((forall a. f(a)), i32) = (None,42);
            identity: a -> a = x=>x;
            (identity(keep(fallback orelse n)),identity(fallback orelse true))
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "(42, true)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        run(unit(&p, budget), expected);
    }
}

#[test]
fn growing_phantom_types_compare_by_shape() {
    let p = CheckedProgram::analyze(
        r#"
        Nest :: union(a) { Empty, More(Nest(Array(a))) }
        test :: Nest(i32) -> bool { (v) => v == v }
        different :: Nest(i32) -> Nest(i32) -> bool { (a,b) => a != b }
        main :: () => (test(More(Empty)),different(More(Empty),More(More(Empty))));
    "#,
    )
    .unwrap();
    let expected = "(true, true)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn non_regular_conversions_propagate_tags_through_aliases() {
    for (src, expected) in [
        (
            "Nest :: union(a,b) { Stop, Next(a,Nest((a,a),b->b)) } main :: () -> (Nest(i32,bool),Nest(i32,Text)) { () => {v:=Next(1,Stop); (v,v)} }",
            "(Next(1, Stop), Next(1, Stop))",
        ),
        (
            "Nest :: union(a) { Stop, Next(a,Nest((a,a))) } main :: () -> (Nest(Option(i32)),Nest(Option(bool))) { () => { v:=Next(None,Next((None,None),Stop)); w:=v; (w,w) } }",
            "(Next(None, Next((None, None), Stop)), Next(None, Next((None, None), Stop)))",
        ),
    ] {
        let p = CheckedProgram::analyze(src).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            balanced(unit(&p, budget), expected);
        }
    }
}

#[test]
fn recursive_function_fields_follow_captures_and_quantified_results() {
    let src = include_str!("fixtures/nested_functions.eidos");
    let inferred = src.replace("() -> (forall a. Stages(a))", "match");
    let free = src.replace("forall a. Stages(a)", "forall a. Stages(b)");
    let expected =
        "(((40, 2), (2, 40)), ((true, false), (false, true)), (([1], [2, 3]), ([2, 3], [1])))";
    for text in [src, inferred.as_str(), free.as_str()] {
        let p = CheckedProgram::analyze(text).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            balanced(unit(&p, budget), expected);
        }
    }
}

#[test]
fn parser_combinators_backtrack_and_release_captured_tokens() {
    let checks = r#"
        stuck :: Array(i32) -> usize -> Option((i32,usize)) { (_,i) => Some((3,i)) }
        past :: Array(i32) -> usize -> Option((i32,usize)) { (_,_) => Some((3,9)) }
        back :: Array(i32) -> usize -> Option((i32,usize)) { (_,_) => Some((3,0)) }
        main :: () {
            input := [7,7,8];
            sevens := Parser.many(Parser.token(7));
            (Parser.run(sevens,input,0),Parser.parseAll(sevens,[]),
             Parser.parseAll(sevens,input),Parser.run(stuck,input,4),
             Parser.many(stuck,input,0),Parser.many(past,input,0),
             Parser.many(back,input,1),Parser.run(back,input,1),Parser.run(past,input,0))
        }
    "#;
    for (src, expected) in [
        (
            include_str!("../examples/parsers.eidos"),
            r#"(Some(["b", "c"]), None, Some(42), None)"#,
        ),
        (
            checks,
            "(Some(([7, 7], 2)), Some([]), None, None, None, None, None, None, None)",
        ),
    ] {
        let p = CheckedProgram::analyze(src).unwrap();
        assert_eq!(p.interpret("main").unwrap().trim(), expected);
        reference_backend(&p, expected);
        for budget in [0, 4096] {
            balanced(unit(&p, budget), expected);
        }
    }
    let long = "main :: () => match { (Some(xs)) => len(xs), (None) => 0 }(Parser.parseAll(Parser.many(Parser.satisfy(x=>x>=0)),range(0,100000)));";
    balanced(
        unit(&CheckedProgram::analyze(long).unwrap(), 4096),
        "100000",
    );
}

#[test]
fn changing_recursive_arguments_survive_cross_module_partial_application() {
    let p = CheckedProgram::analyze(include_str!("fixtures/open_recursion.eidos")).unwrap();
    let expected = "(true, false, false, false)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn non_regular_higher_kinds_preserve_fixed_and_varying_arguments() {
    let src = include_str!("fixtures/nested_constructors.eidos");
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "(false, true, false, true)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn array_visitors_short_circuit_without_leaking_partial_output() {
    let p = CheckedProgram::analyze(include_str!("fixtures/array_effects.eidos")).unwrap();
    let expected = "1\n2\n0\n1\n2\n0\n1\n2\n(Err(0), Err(13), Some(2), Ok([]), Ok(10), None)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn array_indices_are_pointer_sized_and_search_respects_both_boundaries() {
    let src = r#"
        @noalloc pick :: Array(Array(Text)) -> usize -> Option(Array(Text)) {
            (xs,i) => Array.get(xs,i)
        }
        main :: () {
            xs := [["a"],["b"]];
            (
                pick(xs,0),pick(xs,4294967296),pick(xs,18446744073709551615),pick(xs,1),
                Array.partitionPoint(x=>x<5, []),
                Array.partitionPoint(x=>x<5, [1,3,4]),
                Array.partitionPoint(x=>x<5, [7,8]),
                Array.partitionPoint(x=>x<=2, [1,2,2,2,3,4]),
                @eval(Array.get([42],18446744073709551615)),
                @eval(Array.partitionPoint(x=>x<2, [1,2,2,2,3,4]))
            )
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = r#"(Some(["a"]), None, None, Some(["b"]), 0, 3, 0, 4, None, 1)"#;
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn pure_universal_results_generalize_free_parameters_independently() {
    let src = r#"
        make :: () -> (forall a. (a,b) -> (b,a)) {
            () => match { ((x,y)) => (y,x) }
        }
        missing :: () -> (forall a. Option(b)) { () => None }
        main :: () {
            f := make();
            opt := missing();
            (f((42,true)), f((false,7)), opt orelse 42, opt orelse true)
        }
    "#;
    let p = CheckedProgram::analyze(src).unwrap();
    let expected = "((true, 42), (7, false), 42, true)";
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    reference_backend(&p, expected);
    for budget in [0, 4096] {
        run(unit(&p, budget), expected);
    }
}

#[test]
fn multiple_effect_tails_keep_partial_application_constraints() {
    let source = include_str!("fixtures/effect_union.eidos");
    let program = CheckedProgram::analyze(source).unwrap();
    let expected = "42\n43\n44\n45\n46\n47\n49\n50\n(42, 43, 44, 45, 46, 47, 49, 49, 50)";
    assert_eq!(program.interpret("main").unwrap().trim(), expected);
    reference_backend(&program, expected);
    for budget in [0, 4096] {
        balanced(unit(&program, budget), expected);
    }
}

#[test]
fn derived_functions_run_only_at_their_original_application_boundaries() {
    for (source, expected) in [
        (
            include_str!("../examples/derived_functions.eidos"),
            "7\n1\n9\n0\n(Some(40), None, 42, Some(10))",
        ),
        (
            r#"
            @derive(Functor)
            Staged :: union(a) { Staged(i32 ->{IO} i32 ->{IO} a) }
            call :: match { (Staged(f),x) => f(x) }
            main :: () {
                w := Staged(x => { n := trace(x); y => trace(n+y) });
                t := map(v => v + 1,w);
                _ := trace(0);
                p := call(t,40);
                _ := trace(1);
                (p(1),p(2))
            }
        "#,
            "0\n40\n1\n41\n42\n(42, 43)",
        ),
    ] {
        let program = CheckedProgram::analyze(source).unwrap();
        assert_eq!(program.interpret("main").unwrap().trim(), expected);
        reference_backend(&program, expected);
        for budget in [0, 4096] {
            balanced(unit(&program, budget), expected);
        }
    }
}

#[test]
fn indexed_replacement_handles_partial_application_publication_and_evaluation_order() {
    for (source, expected) in [
        (
            include_str!("../examples/updates.eidos"),
            "42\n(Some([[10], [20, 42]]), None, Some([[41], [20]]), Some([[10], [20, 7]]), [[10], [20]])",
        ),
        (
            "main :: () { update := Array.replace([[1],[2]],0); (update([40]), update([42])) }",
            "(Some([[40], [2]]), Some([[42], [2]]))",
        ),
        (
            "main :: () => Array.replace([trace(1)],trace(1),trace(42));",
            "1\n1\n42\nNone",
        ),
        (
            "main :: () { fs:=[x=>x+1,x=>x+2]; r:=Array.replace(fs,1,x=>x*2) orelse []; ((get(r,1) orelse (x=>0))(21),(get(fs,1) orelse (x=>0))(21)) }",
            "(42, 23)",
        ),
    ] {
        let program = CheckedProgram::analyze(source).unwrap();
        assert_eq!(program.interpret("main").unwrap().trim(), expected);
        reference_backend(&program, expected);
        for budget in [0, 4096] {
            balanced(unit(&program, budget), expected);
        }
    }
}

#[test]
fn cross_module_ranked_indirect_calls_preserve_both_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str, source: &str| std::fs::write(dir.path().join(path), source).unwrap();
    write(
        "Eidos.toml",
        "[package]\nname='ranked'\nversion='1.0.0'\nentry='main.eidos'\n[modules]\nLib='lib.eidos'\n",
    );
    write(
        "lib.eidos",
        r#"
        pub left :: (forall a. a -> a) -> (Array(i32),Option(bool)) {
            (f) => (f([1,2]), Some(f(true)))
        }
        pub right :: (forall a. a -> a) -> (Array(i32),Option(bool)) {
            (f) => ([f(3),4],f(Some(false)))
        }
    "#,
    );
    write(
        "main.eidos",
        r#"
        choose :: bool -> (forall a. a -> a) -> (Array(i32),Option(bool)) {
            (true) => Lib.left,
            (false) => Lib.right,
        }
        main :: () => (choose(true,x => x),choose(false,x => x));
    "#,
    );
    let program = Project::open(dir.path()).unwrap().analyze().unwrap();
    let expected = "(([1, 2], Some(true)), ([3, 4], Some(false)))";
    assert_eq!(program.interpret("main").unwrap().trim(), expected);
    reference_backend(&program, expected);
    for budget in [0, 4096] {
        let start = std::time::Instant::now();
        let llvm = unit(&program, budget);
        eprintln!(
            "budget={budget} llvm_bytes={} compile_us={}",
            llvm.source.len(),
            start.elapsed().as_micros()
        );
        balanced(llvm, expected);
    }
}

#[test]
fn arbitrary_precision_shared_values_and_early_returns_balance_allocations() {
    let source = r#"
        scaled :: Text -> Result(Decimal.Error,(Text,Text,Text)) {
            (s) => {
                a := Decimal.parse(s)?;
                b := Decimal.multiply(a, Decimal.fromInt(2))?;
                c := Decimal.divide(a, Decimal.fromInt(8), 3, Decimal.Exact)?;
                Ok((serialize(a),serialize(b),serialize(c)))
            }
        }
        check :: Text -> Result(Int.ParseError, (Text,Text,Result(BigInt.DivisionError,Text))) {
            (s) => {
                x := BigInt.parse(s)?;
                y := BigInt.add(x, BigInt.fromInt(1));
                Ok((serialize(x), serialize(y), map(serialize, BigInt.divide(y,BigInt.zero()))))
            }
        }
        main :: () => (scaled("12.504"),scaled("0.001"),scaled("-123456789012345678901.2!"),
                       check("999999999999999999999999999"),check("1234567890123456789012345678!"));
    "#;
    let p = CheckedProgram::analyze(source).unwrap();
    let expected = r#"(Ok(("12.504", "25.008", "1.563")), Err(Inexact), Err(InvalidDigit(24)), Ok(("999999999999999999999999999", "1000000000000000000000000000", Err(DivisionByZero))), Err(InvalidDigit(28)))"#;
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    for budget in [0, usize::MAX] {
        balanced(unit(&p, budget), expected);
    }
}

#[test]
fn sequence_grouping_and_stable_sort_preserve_shared_values() {
    let source = r#"
        key :: Text -> usize { (s) => Text.byteLength(s) }
        main :: () {
            x := Text.concat(["a","b"]);
            xs := [x, "c", "de", x];
            ys := List.fromArray(xs);
            (Array.sortBy(key,xs), Array.groupBy(key,xs), List.toArray(List.sortBy(key,ys)),
             List.toArray(List.drop(1,ys)), xs)
        }
    "#;
    let expected = r#"(["c", "ab", "de", "ab"], [(2, ["ab", "de", "ab"]), (1, ["c"])], ["c", "ab", "de", "ab"], ["c", "de", "ab"], ["ab", "c", "de", "ab"])"#;
    let program = CheckedProgram::analyze(source).unwrap();
    assert_eq!(program.interpret("main").unwrap().trim(), expected);
    for budget in [0, usize::MAX] {
        balanced(unit(&program, budget), expected);
    }
}
