use eidosc::{check, interpret};

#[test]
fn derived_updates_preserve_fields_and_visibility() {
    let module = r#"Lib :: module {
        @derive(Accessors, Updates)
        pub Key :: opaque union { Key(secret: i32) }
        pub read :: Key -> i32 { (x) => Key.secret(Key.withSecret(x, 42)) }
        pub key :: () -> Key { () => Key(11) }
    }"#;
    let valid = format!("{module} main :: () => Lib.read(Lib.key());");
    assert_eq!(interpret(&valid, "main").unwrap().trim(), "42");
    let hidden = format!("{module} main :: () => Lib.Key.withSecret(Lib.key(), 0);");
    assert_eq!(check(&hidden).unwrap_err().code, "E401");
    for (source, code) in [
        ("@derive(Updates) Flag :: union { On, Off }", "E501"),
        (
            "@derive(Updates) Box :: union(a) { Box(value: a) }
             main :: () => Box.withValue(Box(true), 2);",
            "E202",
        ),
    ] {
        assert_eq!(check(source).unwrap_err().code, code);
    }
}

#[test]
fn generated_code_keeps_caller_permissions() {
    for (declarations, call) in [
        (
            "hidden :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { $x } }",
            "@M.hidden(0)",
        ),
        (
            "secret :: (x) => x; pub leak :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { secret($x) } }",
            "@M.leak(1)",
        ),
        (
            "pub Port :: opaque union { Port(u16) } pub leak :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { Port($x) } }",
            "@M.leak(80)",
        ),
        (
            "pub escalate :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { unsafe { $x } } }",
            "@M.escalate(1)",
        ),
    ] {
        let source = format!("M :: module {{ {declarations} }} main :: () => {call};");
        let e = check(&source).unwrap_err();
        assert_eq!(e.code, "E401", "{e}");
        assert_eq!(e.at, source.find(call).unwrap());
    }
    check("wrap :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { unsafe { $x } } } main :: () => unsafe { @wrap(1) };").unwrap();
}

#[test]
fn errors_identify_callers_definitions_and_spliced_source() {
    let source = "inner :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { missing($x) } }
outer :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { @inner($x) } }
main :: () => @outer(7);";
    let e = check(source).unwrap_err();
    assert_eq!(e.code, "E200");
    assert_eq!(e.at, source.find("@outer").unwrap());
    let rendered = e.render("test", source);
    assert!(
        rendered.contains("@inner defined at test:1:1"),
        "{rendered}"
    );
    assert!(
        rendered.contains("@outer defined at test:2:1"),
        "{rendered}"
    );
    let source = source
        .replace("missing($x)", "$x")
        .replace("@outer(7)", "@outer(@outer(missing))");
    let e = check(&source).unwrap_err();
    assert_eq!(e.at, source.find("missing").unwrap());
}

#[test]
fn reject_invalid_templates_before_invocation() {
    for s in [
        "bad :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { $y } }",
        "bad :: macro Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr) { (x,x) => quote { $x } }",
    ] {
        assert_eq!(check(s).unwrap_err().code, "E502");
    }
    let s = "bad :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { fn (y,y) { $x } } } main :: () => @bad(7);";
    assert_eq!(check(s).unwrap_err().code, "E103");
}

#[test]
fn recursive_expansion_is_bounded_and_reproducible() {
    for (body, limit) in [("@bad($x)", "depth"), ("@bad(($x,$x))", "nodes")] {
        let source = format!(
            "bad :: macro Syntax(Expr) -> Syntax(Expr) {{ (x) => quote {{ {body} }} }} main :: () => @bad(7);"
        );
        let report = || {
            let e = check(&source).unwrap_err();
            assert_eq!(e.code, "E503");
            assert!(e.message.contains(limit));
            e.render("loop", &source)
        };
        let first = report();
        assert!(first.contains("@bad defined at loop:1:1"));
        assert_eq!(first, report());
    }
    assert_eq!(interpret("id :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { $x } } main :: () => @id(@id(3));","main").unwrap().trim(),"3");
}

#[test]
fn derive_reports_the_field_and_respects_visibility() {
    for (source, field, code) in [
        (
            "@derive(Functor) Sink :: union(a) { Good, Sink(Text, a -> i32) }",
            "a ->",
            "E501",
        ),
        (
            "P :: module { pub Pair :: opaque union(a,b) { Pair(a,b) } } @derive(Functor) Wrap :: union(a) { Wrap(P.Pair(a,a)) }",
            "P.Pair",
            "E401",
        ),
    ] {
        let e = check(source).unwrap_err();
        assert_eq!(e.code, code, "{e}");
        assert_eq!(e.at, source.find(field).unwrap());
    }
}

#[test]
fn macro_code_is_type_checked_pure_and_bounded() {
    for body in [
        "trace(x)",
        "7",
        "quote { $missing }",
        "readFile(x)",
        "args()",
    ] {
        let s = format!("bad :: macro Syntax(Expr) -> Syntax(Expr) {{ (x) => {body} }}");
        let e = check(&s).unwrap_err();
        assert_eq!(e.code, "E502", "{s}: {e}");
    }
    let s = "loop :: macro Syntax(Expr) -> Syntax(Expr) { (x) => loop(x) } main :: () => @loop(0);";
    let e = check(s).unwrap_err();
    assert_eq!(e.code, "E503", "{e}");
    assert!(e.render("input", s).contains("@loop defined at input:1:1"));
}

#[test]
fn token_macro_diagnostics_preserve_offsets() {
    for (source, part, code) in [
        ("main :: () => @do{ a := 7; Some(a) };", "a :=", "E502"),
        (
            "main :: () => @do{ (x,y) <- Some(7); Some(x) };",
            "(x,y)",
            "E502",
        ),
        ("main :: () => @do{ x <- Some(7]; Some(x) };", "]", "E001"),
        (
            "main :: () => @do{ x <- Some(7); Some(missing) };",
            "missing",
            "E200",
        ),
        ("main :: () => @do(42);", "42", "E502"),
    ] {
        let e = check(source).unwrap_err();
        assert_eq!(e.code, code, "{e}");
        assert_eq!(e.at, source.find(part).unwrap(), "{e}");
    }
}

#[test]
fn deeply_nested_standard_macro_runs_on_the_cli_stack() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("sequence.eidos");
    let source = format!(
        "main :: () => @do{{ n <- Some(0); {} Some(n) }};",
        "n <- Some(n+1);".repeat(96)
    );
    std::fs::write(&input, source).unwrap();
    let result = std::process::Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
    .arg("interpret")
    .arg(&input)
    .output()
    .unwrap();
    assert!(
        result.status.success(),
        "{}: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "Some(96)");
    for backend in ["llvm", "rust"] {
        let path = dir
            .path()
            .join(backend)
            .with_extension(std::env::consts::EXE_EXTENSION);
        let build = std::process::Command::new(
            std::env::var_os("EIDOS_TEST_NATIVE")
                .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
        )
        .arg("build")
        .arg(&input)
        .args(["--backend", backend, "-o"])
        .arg(&path)
        .output()
        .unwrap();
        assert!(
            build.status.success(),
            "{backend} {}: {}",
            build.status,
            String::from_utf8_lossy(&build.stderr)
        );
        let result = std::process::Command::new(path).output().unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "Some(96)");
    }
}

#[test]
fn m01_opaque_constructors_are_private_to_direct_and_reflected_access() {
    let inspect = r#"
        firstConstructor :: macro Syntax(Expr) -> Syntax(Expr) {
            (ty) => match {
                (Declaration(_,_,Cons(Constructor(_,make,_),_))) => make,
                (_) => quote { 0 }
            }(Syntax.reflect(ty))
        }
    "#;
    let port = "Port :: module {pub Port :: opaque union { Port(u16) }}";
    for code in [
        "Port.Port(0)",
        "@firstConstructor(Port.Port)(0)",
        "match { (Port.Port(x)) => x }",
    ] {
        let s = format!("{port} {inspect} main :: () => {code};");
        let e = check(&s).unwrap_err();
        assert_eq!(e.code, "E401", "{code}: {e}");
    }
    let local = format!(
        "{inspect} Port :: module {{ pub Port :: opaque union {{ Port(u16) }} make :: () => @firstConstructor(Port)(80); }}"
    );
    check(&local).unwrap();
}

#[test]
fn declaration_macros_use_normal_overlap_kind_and_method_checks() {
    let overlap = "@derive(Functor) Wrap :: union(a) { Wrap(a) } impl Functor(Wrap) { map :: match { (f,Wrap(x)) => Wrap(f(x)) } }";
    assert_eq!(check(overlap).unwrap_err().code, "E302");
    assert_eq!(
        check("@derive(Functor) Unit :: union { Unit }")
            .unwrap_err()
            .code,
        "E501"
    );
    for (method, expected) in [
        ("fn(x) { true }", "E202"),
        ("fn(x) { missing }", "E200"),
        ("fn(x) { unsafe { 0 } }", "E401"),
    ] {
        let source = format!(
            r#"
            Size :: protocol(a: Type) {{ size: a -> i32; }}
            makeSize :: macro Declaration(Syntax(Expr)) -> Implementation(Syntax(Expr)) {{
                (d) => Implementation("Size", Nil, Cons(("size",quote {{ {method} }}),Nil))
            }}
            @derive(makeSize) Data :: union {{ Data }}
        "#
        );
        let e = check(&source).unwrap_err();
        assert_eq!(e.code, expected, "{e}");
    }
}

#[test]
fn typed_macros_cannot_guess_their_inputs_or_outputs() {
    for (signature, body, call, code) in [
        (
            "Typed(a) -> Typed(i32)",
            "quote { 1 }",
            "f :: (x) => @m(x);",
            "E502",
        ),
        (
            "Typed(i32) -> Typed(b)",
            "quote { $x }",
            "main :: () => @m(7);",
            "E502",
        ),
        (
            "Typed(i32) -> Typed(i32)",
            "quote { true }",
            "main :: () => @m(7);",
            "E202",
        ),
        (
            "Typed(i32) -> Typed(i32)",
            "quote { @m($x) }",
            "main :: () => @m(7);",
            "E503",
        ),
        (
            "Typed(i32) -> Typed(i32)",
            "quote { 0 }",
            "main :: () -> i32 { () => @m(trace(7)) }",
            "E304",
        ),
    ] {
        let s = format!("m :: macro {signature} {{ (x) => {body} }} {call}");
        let e = check(&s).unwrap_err();
        assert_eq!(e.code, code, "{s}: {e}");
    }
}

#[test]
fn quoted_protocol_methods_are_bound_in_the_defining_module() {
    let source = r#"
        Format :: module {
            pub Label :: protocol(a: Type) { label: a -> Text; }
            impl Label(i32) { label :: (x) => "inside"; }
            pub show :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { label($x) } }
        }
        label :: (x) => "outside";
        main :: () => @Format.show(42);
    "#;
    assert_eq!(interpret(source, "main").unwrap().trim(), r#""inside""#)
}

#[test]
fn qualified_derive_and_typed_graph_expansions_use_their_libraries() {
    let source = r#"
        Label :: protocol(a: Type) { label: a -> Text; }
        Derive :: module {
            pub auto :: macro Declaration(Syntax(Expr)) -> Implementation(Syntax(Expr)) {
                (Declaration(_,_,_)) => Implementation("Label", Nil, Cons(("label",quote { fn(x) { "derived" } }),Nil))
            }
        }
        @derive(Derive.auto)
        Packet :: union { Packet }
        insert :: macro Typed(i32) -> Typed(Option(i32)) {
            (x) => quote { (g,n) := Graph.insert(Graph.empty(), $x); Graph.get(g,n) }
        }
        main :: () => (label(Packet),@insert(42));
    "#;
    assert_eq!(
        interpret(source, "main").unwrap().trim(),
        r#"("derived", Some(42))"#
    );
    eidosc::CheckedProgram::analyze(source)
        .unwrap()
        .compile_llvm(Some("main"), None)
        .unwrap();
}

#[test]
fn constants_cannot_capture_a_shadowed_runtime_name() {
    let s = "x :: (v) => v; bad :: (x) => @eval(x(1));";
    assert_eq!(check(s).unwrap_err().code, "E504");
    let s = "loop :: i32 -> i32 { (x) => loop(x) } main :: () => @eval(loop(1));";
    assert_eq!(check(s).unwrap_err().code, "E503");
}

#[test]
fn evaluation_limit_reports_exclusive_helper_cost_at_the_invocation() {
    let src = r#"
        spin :: macro Syntax(Expr) -> Syntax(Expr) { (x) => spin(x) }
        wrap :: macro Syntax(Expr) -> Syntax(Expr) { (x) => spin(x) }
        main :: () => @wrap(7);
    "#;
    let e = check(src).unwrap_err();
    assert_eq!(e.code, "E503");
    assert_eq!(e.at, src.find("@wrap").unwrap());
    assert!(e.message.contains("of 100000 steps"));
    assert!(e.message.contains("most evaluation steps: wrap -> spin"));
    assert!(e.render("input", src).contains("@wrap defined at input:3:"));
    let bulk = r#"
        many :: macro Syntax(Expr) -> Syntax(Expr) { (x) => { _ := range(0,100001); x } }
        main :: () => @many(1);
    "#;
    let e = check(bulk).unwrap_err();
    assert_eq!(e.code, "E503");
    assert!(e.message.contains("requested 100001"));
}

#[test]
fn alternating_typed_and_untyped_expansions_share_one_depth_limit() {
    let src = r#"
        a :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { @b($x) } }
        b :: macro Typed(i32) -> Typed(i32) { (x) => quote { @a($x) } }
        main :: () => @a(7);
    "#;
    let e = check(src).unwrap_err();
    assert_eq!(e.code, "E503");
    assert!(e.message.contains("depth exceeds 48"));
    let report = e.render("input", src);
    assert_eq!(report.matches("expanded from @a").count(), 25);
    assert_eq!(report.matches("expanded from @b").count(), 24);
}

#[test]
fn dependencies_respect_stages_and_discarded_syntax() {
    let source = include_str!("../examples/staged.eidos");
    let p = eidosc::CheckedProgram::analyze(source).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), "1\n(42, 6)");
    assert!(p.signature("scale").is_ok());
    for name in ["addOne", "adjust", "fixed"] {
        assert!(p.signature(name).is_err(), "{name}");
    }
    p.compile_llvm(Some("main"), None).unwrap();

    let src = r#"
        skip :: macro Syntax(Expr) -> Syntax(Expr) { (_) => quote { 42 } }
        m :: macro Syntax(Expr) -> Syntax(Expr) { (x) => Syntax.integer(@skip(@m(7))) }
        main :: () => @m(0);
    "#;
    assert_eq!(interpret(src, "main").unwrap().trim(), "42");
    let cycle = src.replace("(_) => quote { 42 }", "(x) => x");
    let e = check(&cycle).unwrap_err();
    assert_eq!(e.code, "E502");
    assert_eq!(e.at, cycle.find("@m(7)").unwrap());
    assert!(e.message.contains("m -> m"));
}

#[test]
fn compiler_discovers_dependencies_introduced_by_earlier_macros() {
    let src = r#"
        step :: (x) => x+1;
        one :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { @two($x) } }
        two :: macro Syntax(Expr) -> Syntax(Expr) {
            (x) => { k := Syntax.integer(@when(true,40,7)); quote { step($k)+$x } }
        }
        three :: macro Syntax(Expr) -> Syntax(Expr) { (x) => Syntax.integer(@one(1)) }
        main :: () => @three(0);
    "#;
    assert_eq!(interpret(src, "main").unwrap().trim(), "42");
    let typed = r#"
        increment :: macro Typed(i32) -> Typed(i32) { (x) => quote { $x + 1 } }
        number :: macro Syntax(Expr) -> Syntax(Expr) { (x) => Syntax.integer(@increment(41)) }
        main :: () => @number(0);
    "#;
    assert_eq!(interpret(typed, "main").unwrap().trim(), "42");
}

#[test]
fn stage_cycles_show_the_actual_path_without_forbidding_ordinary_recursion() {
    let src = r#"
        Code :: module {
            pub make :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(compute(3)) }
            compute :: (x) => next(x);
            next :: (n) => @make(n);
        }
        main :: () => @Code.make(0);
    "#;
    let err = check(src).unwrap_err();
    assert_eq!(err.code, "E502");
    assert_eq!(err.at, src.find("@make(n)").unwrap());
    assert!(
        err.message
            .contains("Code.make -> Code.compute -> Code.next -> Code.make"),
        "{err}"
    );
    let valid = src.replace(
        "next :: (n) => @make(n);",
        "next :: match { (0) => 42, (n) => compute(n-1) }",
    );
    assert_eq!(interpret(&valid, "main").unwrap().trim(), "42");
    let shadow = src.replace(
        "compute :: (x) => next(x);",
        "compute :: (x) { next := fn(n){ n+39 }; next(x) }",
    );
    assert_eq!(interpret(&shadow, "main").unwrap().trim(), "42");
    let impure = valid.replace("compute(n-1)", "trace(n)");
    assert_eq!(check(&impure).unwrap_err().code, "E502");
}

#[test]
fn typed_expansions_participate_in_dependency_discovery_and_diagnostics() {
    let src = r#"
        step :: (x) => @when(true, x+1, 0);
        increment :: macro Typed(i32) -> Typed(i32) { (x) => quote { step($x) } }
        number :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(@increment(41)) }
        main :: () => @number(0);
    "#;
    assert_eq!(interpret(src, "main").unwrap().trim(), "42");
    let cycle = src.replace("@when(true, x+1, 0)", "@number(x)");
    let err = check(&cycle).unwrap_err();
    assert_eq!(err.code, "E502");
    assert!(err.message.contains("number -> step -> number"), "{err}");
    for (expr, msg) in [
        ("true", "expected i32, found bool"),
        ("@number($x)", "number -> number"),
    ] {
        let bad = src.replace("step($x)", expr);
        let err = check(&bad).unwrap_err();
        let report = err.render("typed.eidos", &bad);
        assert_eq!(err.code, "E502");
        assert!(
            report.contains(msg) && report.contains("expanded from @increment"),
            "{report}"
        );
    }
    let later = src.replace("step($x)", "@adjust($x)")
        + r#"
        adjust :: macro Syntax(Expr) -> Syntax(Expr) {
            (x) => { n:=Syntax.integer(@when(true,1,0)); quote { $x+$n } }
        }
    "#;
    assert_eq!(interpret(&later, "main").unwrap().trim(), "42");
}

#[test]
fn staged_protocol_calls_select_only_required_dictionaries() {
    let src = r#"
        Wrap :: union(a) { Wrap(a) }
        Measure :: protocol(a: Type) { measure: a -> i32; }
        impl Measure(i32) { measure :: (x) => @when(true, inc(x), 0); }
        impl Measure(Wrap(t)) where Measure(t) {
            measure :: match { (Wrap(x)) => measure(x) }
        }
        impl Measure(bool) { measure :: (_) => @answer(2); }
        inc :: (x) => x+1;
        generic :: (x) => measure(x);
        answer :: macro Syntax(Expr) -> Syntax(Expr) {
            (_) => Syntax.integer(measure(41))
        }
        main :: () => (@answer(0), measure(true), measure(41));
    "#;
    for code in [
        "measure(41)",
        "generic(41)",
        "measure(@pack(Measure, 41))",
        "@eval(measure(41))",
        "measure(Wrap(Wrap(41)))",
        "measure(@pack(Measure, Wrap(Wrap(41))))",
        "fold(fn(s,x){s+measure(x)},0,[20,20])",
    ] {
        let p = eidosc::CheckedProgram::analyze(&src.replacen("measure(41)", code, 1)).unwrap();
        assert_eq!(
            p.interpret("main").unwrap().trim(),
            "(42, 42, 42)",
            "{code}"
        );
        p.compile_llvm(Some("main"), None).unwrap();
    }
    let cycle = src.replace("@when(true, inc(x), 0)", "@answer(x)");
    let err = check(&cycle).unwrap_err();
    assert_eq!(err.code, "E502");
    assert!(
        err.message
            .contains("answer -> Measure(i32).measure -> answer"),
        "{err}"
    );
}

#[test]
fn staged_ir_trampolines_mutual_calls_and_profiles_tail_cycles() {
    let src = r#"
        even :: match { (0) => 42, (x) => odd(x-1) }
        odd :: match { (0) => 0, (x) => even(x-1) }
        answer :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(even(2000)) }
        main :: () => @answer(0);
    "#;
    assert_eq!(interpret(src, "main").unwrap().trim(), "42");
    let err = check(&src.replace("2000", "2000000")).unwrap_err();
    assert_eq!(err.code, "E503");
    assert!(
        err.message.contains("of 100000 steps")
            && err.message.contains("most evaluation steps: answer ->"),
        "{err}"
    );
    assert!(err.message.len() < 350);
}

#[test]
fn runtime_names_do_not_capture_the_reflection_library() {
    let source = include_str!("../examples/reflection.eidos");
    let p = eidosc::CheckedProgram::analyze(source).unwrap();
    assert_eq!(
        p.interpret("main").unwrap().trim(),
        "(Constructor(42), 7, Raw(Expr(5)), Declaration)"
    );
    assert!(!p.ir().contains("#reflection."));
    p.compile_llvm(Some("main"), None).unwrap();
    let shadowed = r#"
        Implementation :: union { Implementation }
        Size :: protocol(a: Type) { size: a -> i32; }
        deriveSize :: macro Declaration(Syntax(Expr)) -> Implementation(Syntax(Expr)) {
            (_) => Implementation("Size", Nil, Cons(("size",quote { fn(x){ 1 } }),Nil))
        }
        @derive(deriveSize) Item :: union { Item }
        main :: () => size(Item);
    "#;
    assert_eq!(check(shadowed).unwrap_err().code, "E502");
    let explicit = shadowed.replace("=> Implementation(", "=> Reflection.Implementation(");
    assert_eq!(interpret(&explicit, "main").unwrap().trim(), "1");
}

#[test]
fn compile_time_traversals_pay_for_shared_subtrees_and_array_copies() {
    let defs = r#"
        Tree :: union { Leaf, Fork(Tree,Tree) }
        double :: match {
            (0,t) => t,
            (n,t) => double(n-1,Fork(t,t)),
        }
        tree :: () => double(32,Leaf);
    "#;
    for expr in [
        "show(tree())",
        "tree()==tree()",
        r#"show(show(show(show(show(show(show(show(show(show(show(show(show(show(show(show(show(show("x"))))))))))))))))))"#,
    ] {
        let src = format!("{defs} main :: () => @eval({expr});");
        let e = check(&src).unwrap_err();
        assert_eq!(e.code, "E503", "{e}");
        assert!(e.message.contains("of 100000 steps"), "{e}");
    }
    let via_macro = format!(
        r#"{defs}
        render :: macro Syntax(Expr) -> Syntax(Expr) {{ (_) => Syntax.text(show(tree())) }}
        main :: () => @render(0);
    "#
    );
    let err = check(&via_macro).unwrap_err();
    assert_eq!(err.code, "E503");
    assert_eq!(err.at, via_macro.find("@render").unwrap());
    assert!(
        err.message.contains("most evaluation steps: render"),
        "{err}"
    );
    let copy = "main :: () => @eval({ a:=range(0,60000); len(Array.append(a,1))+len(a) });";
    assert_eq!(check(copy).unwrap_err().code, "E503");
    let unique = copy.replace("+len(a)", "");
    assert_eq!(interpret(&unique, "main").unwrap().trim(), "60001");
    let small = format!("{defs} main :: () => @eval(show(double(2,Leaf)));");
    assert_eq!(
        interpret(&small, "main").unwrap().trim(),
        r#""Fork(Fork(Leaf, Leaf), Fork(Leaf, Leaf))""#
    );
}

#[test]
fn constant_and_macro_limits_account_for_the_content_of_shared_strings() {
    let literal = "字".repeat(400);
    let shared =
        format!(r#"main :: () => @eval({{ s := "{literal}"; range(0,100).map(_ => s) }});"#);
    let err = check(&shared).unwrap_err();
    assert_eq!(err.code, "E503", "{err}");
    assert!(err.message.contains("constant text"), "{err}");
    let repeated = format!(
        r#"
        repeat :: macro Syntax(Expr) -> Syntax(Expr) {{ (x) => quote {{ @repeat(($x,$x)) }} }}
        main :: () => @repeat("{literal}");
    "#
    );
    let err = check(&repeated).unwrap_err();
    assert_eq!(err.code, "E503", "{err}");
    assert!(
        err.message.contains("spelling") && err.message.contains("@repeat"),
        "{err}"
    );
}

#[test]
fn staged_method_demands_are_specific_to_each_receiver_and_method() {
    let source = r#"
        Metric :: protocol(a: Type) { first: a -> i32; second: a -> i32; }
        impl Metric(i32) { first :: (v) => v; second :: (_) => @ans(0); }
        impl Metric(bool) { first :: (_) => @ans(0); second :: (_) => 2; }
        W :: union(a) { W(a) }
        impl Metric(W(a)) where Metric(a) {
            first :: match { (W(x)) => first(x) }
            second :: match { (W(x)) => second(x) }
        }
        useFirst :: (x) => first(x);
        useSecond :: (y) => second(y);
        relay :: (v) => useFirst(v);
        pass :: (x) => x;
        wrap :: (x) => @pack(Metric,x);
        apply :: (f,x) => f(x);
        sumPair :: match { (W((a, b))) => first(a)+second(b) }
        viaAlias :: (x) { f := first; f(x) }
        ans :: macro Syntax(Expr) -> Syntax(Expr) { (_) => BODY }
        main :: () => (@ans(0),second(0),first(false));
    "#;
    for body in [
        "Syntax.integer(useFirst(40)+useSecond(true))",
        "Syntax.integer(first(40)+useSecond(true))",
        "Syntax.integer(viaAlias(40)+useSecond(true))",
        "Syntax.integer(useFirst(W(W(40)))+useSecond(W(true)))",
        "Syntax.integer(first(@pack(Metric,40))+second(@pack(Metric,true)))",
        "Syntax.integer(useFirst(@pack(Metric,W(W(40))))+useSecond(@pack(Metric,W(true))))",
        "{ a := @pack(Metric,40); b := @pack(Metric,true); Syntax.integer(relay(a)+useSecond(b)) }",
        "{ a := first; b := second; Syntax.integer(a(40)+b(true)) }",
        "{ (a,b) := (@pack(Metric,40),@pack(Metric,true)); Syntax.integer(first(a)+second(b)) }",
        "{ pair := (@pack(Metric,40),@pack(Metric,true)); (a,b) := pair; Syntax.integer(first(a)+second(b)) }",
        "Syntax.integer(match { ((a,b)) => first(a)+second(b) }((@pack(Metric,40),@pack(Metric,true))))",
        "Syntax.integer(match { (W(a), W(b)) => first(a)+second(b) }(W(@pack(Metric,40)),W(@pack(Metric,true))))",
        "{ f := x => first(x); g := y => second(y); Syntax.integer(f(@pack(Metric,40))+g(@pack(Metric,true))) }",
        "{ a := first; b := second; Syntax.integer(a(@pack(Metric,40))+b(@pack(Metric,true))) }",
        "Syntax.integer(first(Some(@pack(Metric,40)) orelse @pack(Metric,0))+second(@pack(Metric,true)))",
        "Syntax.integer(first(get([@pack(Metric,40)],0) orelse @pack(Metric,0))+second(@pack(Metric,true)))",
        "Syntax.integer(first(@pack(Metric,@pack(Metric,40)))+second(@pack(Metric,true)))",
        "{ f := x => x; Syntax.integer(first(f(@pack(Metric,40)))+second(f(@pack(Metric,true)))) }",
        "Syntax.integer(first(pass(@pack(Metric,40)))+second(pass(@pack(Metric,true))))",
        "Syntax.integer(sumPair(W((@pack(Metric,40),@pack(Metric,true)))))",
        "{ f := x => W(x); g := match { (W(x)) => x }; Syntax.integer(first(g(f(@pack(Metric,40))))+second(g(f(@pack(Metric,true))))) }",
        "{ a := @pack(Metric,40); f := _ => a; Syntax.integer(first(f(0))+second(@pack(Metric,true))) }",
        "Syntax.integer(first(get(Array.append([],@pack(Metric,40)),0) orelse @pack(Metric,0))+second(@pack(Metric,true)))",
        "{ xs := Array.replace([wrap(0)],0,wrap(40)) orelse []; Syntax.integer(first(get(xs,0) orelse wrap(0))+second(wrap(true))) }",
        "Syntax.integer(first(wrap(40))+second(wrap(true)))",
        "{ f := x => @pack(Metric,x); Syntax.integer(first(f(40))+second(f(true))) }",
        "Syntax.integer(apply(first,@pack(Metric,40))+apply(second,@pack(Metric,true)))",
        "Syntax.integer((get([@pack(Metric,40)].map(first),0) orelse 0)+second(@pack(Metric,true)))",
        "Syntax.integer(first(@pack(Metric,40))+fold(fn(x,y){x+second(y)},0,[@pack(Metric,true)]))",
        "Syntax.integer(apply(first,wrap(40))+apply(second,wrap(true)))",
        "{ f := fn(g,x){g(x)}; Syntax.integer(f(first,@pack(Metric,40))+f(second,@pack(Metric,true))) }",
        "Syntax.integer(apply(x => first(x),wrap(40))+apply(x => second(x),wrap(true)))",
        "Syntax.integer((get([wrap(40)].filter(x=>first(x)==40).map(first),0) orelse 0)+second(wrap(true)))",
        "{ (f,g) := (first,second); Syntax.integer(f(wrap(40))+g(wrap(true))) }",
        "Syntax.integer(apply(apply(x=>x,first),wrap(40))+apply(second,wrap(true)))",
        "Syntax.integer(apply(first,apply(wrap,40))+apply(second,apply(wrap,true)))",
        "{ xs := [wrap(40),wrap(true)]; Syntax.integer(first(get(xs,0) orelse wrap(0))+second(get(xs,1) orelse wrap(false))) }",
    ] {
        let program = source.replace("BODY", body);
        assert_eq!(
            eidosc::interpret(&program, "main").unwrap().trim(),
            "(42, 42, 42)",
            "{body}"
        );
    }
    for body in [
        "Syntax.integer(useSecond(40))",
        "Syntax.integer(useSecond(@pack(Metric,40)))",
        "{ f := second; Syntax.integer(f(40)) }",
        "Syntax.integer(second(pass(@pack(Metric,40))))",
        "{ a := first; b := second; Syntax.integer(b(@pack(Metric,40))) }",
        "{ f := x => second(x); Syntax.integer(f(@pack(Metric,40))) }",
        "Syntax.integer(second(get([@pack(Metric,40)],0) orelse @pack(Metric,true)))",
        "Syntax.integer(match { ((a,b)) => second(a)+second(b) }((@pack(Metric,40),@pack(Metric,true))))",
        "{ a := @pack(Metric,40); f := _ => a; Syntax.integer(second(f(0))) }",
        "Syntax.integer(second(wrap(40)))",
        "{ f := x => @pack(Metric,x); Syntax.integer(second(f(40))+second(f(true))) }",
        "Syntax.integer(apply(second,@pack(Metric,40))+apply(second,@pack(Metric,true)))",
        "Syntax.integer((get([@pack(Metric,40)].map(second),0) orelse 0)+second(@pack(Metric,true)))",
        "Syntax.integer(fold(fn(x,y){x+second(y)},0,[@pack(Metric,40)]))",
        "Syntax.integer((get([wrap(40)].filter(x=>second(x)==40).map(first),0) orelse 0)+second(wrap(true)))",
        "Syntax.integer(apply(second,wrap(40))+apply(second,wrap(true)))",
        "Syntax.integer(apply(x => second(x),wrap(40))+apply(x => second(x),wrap(true)))",
        "Syntax.integer(apply(apply(x=>x,second),wrap(40))+apply(second,wrap(true)))",
        "Syntax.integer(apply(second,apply(wrap,40))+apply(second,apply(wrap,true)))",
        "{ xs := [wrap(40),wrap(true)]; Syntax.integer(first(get(xs,1) orelse wrap(0))+second(get(xs,0) orelse wrap(false))) }",
    ] {
        let err = eidosc::check(&source.replace("BODY", body)).unwrap_err();
        assert_eq!(err.code, "E502", "{err:?}");
        assert!(err.message.contains("Metric(i32).second"), "{err:?}");
    }
}

#[test]
fn macros_and_constant_evaluation_use_the_same_list_library() {
    let src = r#"
        total :: macro Syntax(Expr) -> Syntax(Expr) {
            (_) => Syntax.integer(List.foldLeft(fn(s,x){s+x},0,List.fromArray([1,20,21])))
        }
        main :: () => (@total(0),@eval(List.toArray(List.fromArray([1,2,3]).map(x=>x+1))));
    "#;
    assert_eq!(
        eidosc::interpret(src, "main").unwrap().trim(),
        "(42, [2, 3, 4])"
    );
}

#[test]
fn method_constraints_are_checked_during_expansion_and_constant_evaluation() {
    let declarations = r#"
        Box :: union(a) { Box(a) }
        Metric :: protocol(a:Type) { measure:a->i32; }
        impl Metric(Box(a)) where Num(a) { measure :: (_) => 42; }
        Readable :: protocol(t:Type) { read:t->i32 where Metric(t); }
        impl Readable(Box(a)) { read :: (x) => measure(x); }
        pass :: (x)=>read(x);
        calc :: macro Syntax(Expr) -> Syntax(Expr) {
            (_) => Syntax.integer(pass(@pack(Readable,Box(1))))
        }
        main :: () => (@calc(0), @eval(pass(@pack(Readable,Box(2)))));
    "#;
    assert_eq!(interpret(declarations, "main").unwrap().trim(), "(42, 42)");
    for (literal, code) in [("Box(1)", "E502"), ("Box(2)", "E303")] {
        let invalid = declarations.replace(literal, "Box(true)");
        let error = check(&invalid).unwrap_err();
        assert_eq!(error.code, code);
        assert!(
            error.message.contains("no instance for Num(bool)"),
            "{error:?}"
        );
        if code == "E502" {
            assert!(error.message.contains("[E303]"));
        }
    }
}

#[test]
fn derive_tracks_variance_through_nested_arguments_and_collections() {
    for field in [
        "a -> a",
        "i32 -> (a -> i32)",
        "((a -> i32) -> i32) -> i32",
        "(Array(a), i32) -> bool",
        "Array(a -> bool)",
    ] {
        let source = format!("@derive(Functor) Sink :: union(a) {{ Sink(Text, {field}) }}");
        let error = check(&source).unwrap_err();
        assert_eq!(error.code, "E501", "{field}");
        assert_eq!(error.at, source.find(field).unwrap(), "{field}");
    }

    let source = r#"
        @derive(Functor)
        Consumer :: union(a) { Consumer(Array(a -> i32) -> i32) }
        call :: match { (Consumer(f), x) => f(x) }
        main :: () {
            c := Consumer(fs => (get(fs, 0) orelse (x => 0))(20));
            mapped := map(x => [x + 1], c);
            call(mapped, [xs => 2 * (get(xs, 0) orelse 0)])
        }
    "#;
    assert_eq!(interpret(source, "main").unwrap().trim(), "42");
}

#[test]
fn derived_composition_cannot_hide_the_original_arrow_effect() {
    let source = r#"
        @derive(Functor)
        Read :: union(a) { Read(i32 ->{IO} a) }
        extract :: match { (Read(f)) => f }
        mapped :: () -> Read(i32) {
            () => map(x => x+1, Read(trace))
        }
        main :: () -> i32 { () => extract(mapped(),41) }
    "#;
    assert_eq!(check(source).unwrap_err().code, "E304");
    let allowed = source.replace("main :: () -> i32", "main :: () ->{IO} i32");
    assert_eq!(interpret(&allowed, "main").unwrap().trim(), "41\n42");
}

#[test]
fn constant_replacement_accounts_for_shared_copy_work_only_after_bounds_check() {
    let src =
        "main :: () => @eval({xs:=range(0,60000); len(Array.replace(xs,0,2) orelse [])+len(xs)});";
    assert_eq!(check(src).unwrap_err().code, "E503");
    let invalid = src.replace("xs,0,2", "xs,60000,2");
    assert_eq!(interpret(&invalid, "main").unwrap().trim(), "60000");
}

#[test]
fn projections_and_serializers_respect_representation_and_blame_fields() {
    let source = r#"Lib :: module {
        @derive(Accessors)
        pub Key :: opaque union { Key(secret: i32) }
        pub read :: Key -> i32 { (x) => Key.secret(x) }
        pub key :: () -> Key { () => Key(42) }
    } main :: () => Lib.read(Lib.key());"#;
    assert_eq!(interpret(source, "main").unwrap().trim(), "42");
    let hidden = source.replace("Lib.read(", "Lib.Key.secret(");
    assert_eq!(check(&hidden).unwrap_err().code, "E401");
    for (source, code, at) in [
        (
            "@derive(Accessors) Both :: union { Yes, No }",
            "E501",
            "Both",
        ),
        ("Row :: union { Row(x: i32, x: bool) }", "E001", "x: bool"),
        ("Row :: union { Row(i32, field0: bool) }", "E001", "field0"),
        (
            "@derive(Serialize) Row :: union { Row(x: i32, action: i32 -> i32) }",
            "E501",
            "action",
        ),
        (
            "Other :: union { Other } @derive(Serialize) Row :: union { Row(x: i32, item: Other) }",
            "E303",
            "item",
        ),
    ] {
        let e = check(source).unwrap_err();
        assert_eq!((e.code, e.at), (code, source.find(at).unwrap()), "{e:?}");
        if code == "E303" {
            assert!(e.render("test", source).contains("@Serialize"));
        }
    }
}
