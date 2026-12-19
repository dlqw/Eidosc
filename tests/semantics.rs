use eidosc::{Build, CheckedProgram, Emit};
use std::process::Command;

#[test]
fn record_updates_keep_source_order_and_short_circuit_before_later_fields() {
    let sample = r#"(Packet(11, 42, ["kept"]), Packet(21, 7, ["kept"]), Packet(3, 7, ["new"]))"#;
    agrees(
        include_str!("fixtures/record_updates.eidos"),
        &format!(
            "1\n3\n4\n8\n(Packet(4, 3, \"kept\"), {sample}, {sample}, None, Some(Packet(8, 5, \"kept\")))"
        ),
    );
}

#[test]
fn derived_updates_keep_the_input_and_only_evaluate_operands_once() {
    let sample = r#"(11, 7, ["a", "b"], ["a", "b"], ["new"], Pair(3, 9))"#;
    agrees(
        include_str!("fixtures/derived_updates.eidos"),
        &format!("1\n3\n(3, {sample}, {sample})"),
    );
}

#[test]
fn fallible_visitors_stop_at_the_first_error_and_the_shorter_input() {
    agrees(
        include_str!("fixtures/array_visits.eidos"),
        "1\n-2\n4\n5\n6\n-7\n9\n11\n(Ok(()), Err(-2), Ok(()), Err(\"b\"), Ok(19), Ok(21), Ok(10), Ok(23))",
    );
}

#[test]
fn numeric_mapping_preserves_aliases_and_non_vector_tails() {
    agrees(
        r#"
        transform :: Array(i32) -> Array(i32) {
            (xs) => xs.map(x => x * 2 + 1),
        }
        main :: () {
            original := range(0,11);
            shared := transform(original);
            unique := transform(range(0,11));
            (original, shared, unique == shared, transform([]), transform([42]))
        }
        "#,
        "([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], [1, 3, 5, 7, 9, 11, 13, 15, 17, 19, 21], true, [], [85])",
    );
}

#[test]
fn persistent_containers_agree_at_compile_time_and_runtime() {
    let src = include_str!("fixtures/containers.eidos").replace(
        "main :: () => sample();",
        "main :: () => (sample(), @eval(sample()));",
    );
    let expected =
        "([(1, 3), (2, 6), (3, 9), (5, 15), (6, 18)], Some(12), None, [2, 3, 4], true, [2, 3, 4])";
    agrees(&src, &format!("({expected}, {expected})"));
    agrees(
        r#"
        test :: Queue.Queue(i32) -> (usize, Array(i32), bool) {
            (q) => (Queue.size(q), Queue.toArray(q), Queue.dequeue(q) == None),
        }
        main :: () {
            s := Set.insert(Set.empty(), "海");
            t := Set.remove(s, "海");
            m := Dict.insert(Dict.empty(), 1.0, "a");
            n := Dict.insert(m, 0.0 / 0.0, "b");
            (test(Queue.empty()), Set.size(s), Set.contains(t, "海"), Set.size(t), Dict.size(n), Dict.get(n, 1.0))
        }
        "#,
        r#"((0, [], true), 1, false, 0, 1, Some("a"))"#,
    );
}

#[test]
fn ordered_map_matches_a_btree_after_mixed_updates_and_deletions() {
    let mut model = std::collections::BTreeMap::new();
    let mut steps = vec![];
    let mut seed = 32_u32;
    for i in 0..500 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let key = (seed >> 16) % 79;
        if seed.is_multiple_of(3) {
            model.remove(&key);
            steps.push(format!("({key},None)"));
        } else {
            model.insert(key, i);
            steps.push(format!("({key},Some({i}))"));
        }
    }
    let pairs: Vec<_> = model.into_iter().collect();
    agrees(
        &format!(
            r#"
        apply :: Dict.Map(i32,i32) -> (i32,Option(i32)) -> Dict.Map(i32,i32) {{
            (m,(k,None)) => Dict.remove(m,k),
            (m,(k,Some(v))) => Dict.insert(m,k,v),
        }}
        main :: () {{
            tree := fold(apply, Dict.empty(), [{}]);
            cleared := fold(Dict.remove, tree, range(0,79));
            (Dict.size(tree), Dict.entries(tree), Dict.size(cleared), Dict.entries(cleared))
        }}
        "#,
            steps.join(",")
        ),
        &format!("({}, {pairs:?}, 0, [])", pairs.len()),
    );
}

#[test]
fn checked_and_saturating_operations_preserve_width_and_signedness() {
    let mut definitions = String::new();
    let mut calls = vec![];
    let mut expected = vec![];
    for t in [
        "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize",
    ] {
        let bits = t[1..].parse::<u32>().unwrap_or(64);
        let signed = t.starts_with('i');
        let top = 1i128 << (bits - u32::from(signed));
        let (min, max) = (if signed { -top } else { 0 }, top - 1);
        definitions.push_str(&format!(
            "@noalloc test{t} :: {t} -> {t} -> (Option({t}), Option({t}), Option({t}), {t}, {t}, {t}, Option({t})) {{
                (lo,hi) => (checkedAdd(hi,1),checkedSub(lo,1),checkedMul(hi,hi),
                saturatingAdd(hi,1),saturatingSub(lo,1),saturatingMul(hi,hi),checkedMul(hi,1))
            }}\n"));
        calls.push(format!("test{t}({min},{max})"));
        expected.push(format!(
            "(None, None, None, {max}, {min}, {max}, Some({max}))"
        ));
    }
    agrees(
        &format!("{definitions} main :: () => ({});", calls.join(",")),
        &format!("({})", expected.join(", ")),
    );
}

#[test]
fn checked_vectors_and_fused_rounding_agree_with_constant_evaluation() {
    agrees(
        r#"
        vectors :: Simd(i16,3) -> Simd(i16,3) -> (Array(i16),Array(i16),Array(i16)) {
            (a,b) => (lanes(checkedAdd(a,b) orelse splat(1)),lanes(saturatingMul(a,b)),lanes(saturatingAdd(a,b)))
        }
        test :: () {
            x := load([-32768,3,32767],0) orelse splat(0);
            vectors(x,splat(2))
        }
        fused :: f32 -> f32 -> f32 -> bool {
            (x,y,z) => (x*y+z)==0.0 && fma(x,y,z)<0.0
        }
        check64 :: Simd(f64,2) -> Array(f64) {
            (x) => lanes(fma(x,splat(3.0),splat(1.0)))
        }
        main :: () => (test(), @eval(test()), fused(1.0000001192092896,0.9999998807907104,-1.0),
                       check64(splat(2.0)), @eval(check64(splat(2.0))));
    "#,
        "(([1, 1, 1], [-32768, 6, 32767], [-32766, 5, 32767]), ([1, 1, 1], [-32768, 6, 32767], [-32766, 5, 32767]), true, [7.0, 7.0], [7.0, 7.0])",
    );
}

#[test]
fn scoped_parallelism_preserves_aliases_nested_joins_and_argument_order() {
    agrees(
        include_str!("../examples/parallel.eidos"),
        "(49995000, 50005000, Some(0))",
    );
    agrees(
        r#"
        make :: (n) { x := trace(n); fn() { x } }
        main :: () {
            task := Parallel.join(make(1));
            (task(make(2)),Parallel.join(fn() { Parallel.join(fn(){3},fn(){4}) },fn(){"five"}),
             @eval(Parallel.join(fn(){6},fn(){7})))
        }
    "#,
        "1\n2\n((1, 2), ((3, 4), \"five\"), (6, 7))",
    );
    assert_eq!(
        eidosc::check("main :: () => Parallel.join(fn(){ trace(1) },fn(){2});")
            .unwrap_err()
            .code,
        "E304"
    );
}

#[test]
fn numeric_constraints_remain_distinct_from_user_protocols() {
    let definitions = "
        Integer :: protocol(a: Type) { unwrap: a -> i32; }
        impl Integer(bool) { unwrap :: match { (true) => 1, (false) => 0 } }
        fma :: (x,y,z) => x+y+z;";
    agrees(
        &format!("{definitions} main :: () => (unwrap(true),fma(2,3,4),checkedAdd(2,3));"),
        "(1, 9, Some(5))",
    );
    let bad = format!("{definitions} main :: () => checkedAdd(true,true);");
    let error = eidosc::check(&bad).unwrap_err();
    assert!(error.message.contains("Integer(bool)") && !error.message.contains('#'));
    eidosc::check("mix :: a -> a -> a where Integer(a) { (x,y) => saturatingAdd(x,y)+y }").unwrap();
}

#[test]
fn arithmetic_constraints_partial_application_and_effect_order() {
    agrees(
        r#"
        times :: a -> a -> a where Integer(a) { (x,y) => saturatingMul(x,y) }
        narrow :: i8 -> i8 -> i8 { (x,y) => times(x,y) }
        main :: () {
            add := checkedAdd(trace(1));
            (add(trace(2)),add(trace(3)),narrow(-128,-1),narrow(-128,2),fma(trace(1.0),trace(2.0),trace(3.0)))
        }
    "#,
        "1\n2\n3\n1.0\n2.0\n3.0\n(Some(3), Some(4), 127, -128, 5.0)",
    );
    for expr in [
        "checkedAdd(1.0,2.0)",
        "saturatingMul(true,true)",
        "fma(1,2,3)",
        "checkedSub(\"a\",\"b\")",
    ] {
        assert_eq!(
            eidosc::check(&format!("main :: () => {expr};"))
                .unwrap_err()
                .code,
            "E303"
        );
    }
}

#[test]
fn shadowed_globals_remain_distinct_during_inlining_and_macro_expansion() {
    agrees(
        r#"
        add :: (x,y) => x+y;
        twice :: (f,x) => f(f(x));
        g :: (twice) => twice(add(1),40);
        apply :: (f,x) => add(1,f(x));
        hidden :: macro Syntax(Expr) -> Syntax(Expr) { (n) => quote { add(1,$n) } }
        main :: () {
            add := fn(x,y){ x-y };
            (g(fn(f,x){f(x)}), @hidden(41), add(42,1), apply(add(40),1))
        }
    "#,
        "(41, 42, 41, 40)",
    );
}

fn agrees(source: &str, expected: &str) {
    let p = CheckedProgram::analyze(source).unwrap();
    assert_eq!(p.interpret("main").unwrap().trim(), expected);
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("test")
        .with_extension(Emit::Exe.extension());
    let build = Build {
        emit: Emit::Exe,
        output: path.clone(),
        native_cpu: false,
        scalar: false,
        links: vec![],
    };
    for backend in ["llvm", "rust"] {
        if backend == "llvm" {
            build
                .write_llvm(&p.compile_llvm(Some("main"), None).unwrap())
                .unwrap();
        } else {
            build.write(&p.compile(Some("main")).unwrap()).unwrap();
        }
        let native = Command::new(&path).output().unwrap();
        assert!(native.status.success());
        assert_eq!(
            String::from_utf8(native.stdout)
                .unwrap()
                .replace("\r\n", "\n")
                .trim(),
            expected,
            "{backend}"
        );
    }
}
#[test]
fn independent_effect_rows_merge_without_equating_the_callbacks() {
    agrees(
        "fuse :: (f,g,x) => g(f(x));
        inc :: (x) => x + 1;
        main :: () => (fuse(trace,inc,41),fuse(inc,trace,41));",
        "41\n42\n(42, 42)",
    );
    agrees(
        "call :: (i32 ->{IO} i32) -> i32 ->{IO} i32 { (f,n) => f(n) }
        inc :: (x) => x+1;
        main :: () => call(inc, 2);",
        "3",
    );
    agrees(
        "run :: (i32 ->{IO, ..e} i32) -> i32 ->{IO, ..e} i32 { (f,n) => f(n) }
        main :: () => run(trace,1);",
        "1\n1",
    );
    agrees(
        "ignore :: (i32 ->{e} i32) -> i32 ->{e} i32 { (_,n) => n }
        main :: () => ignore(trace,1);",
        "1",
    );
    for source in [
        "fuse :: (f,g,x) => g(f(x)); inc :: (x) => x+1; pure :: () -> i32 { () => fuse(inc,trace,1) }",
        "call :: (i32 -> i32) -> i32 { (f) => f(2) } main :: () => call(trace);",
        "call :: (i32 ->{FFI} i32) -> i32 ->{FFI} i32 { (f,x) => f(x) } main :: () => call(trace,3);",
    ] {
        assert_eq!(eidosc::check(source).unwrap_err().code, "E304");
    }
}

#[test]
fn quantified_callbacks_share_effects_across_argument_groups() {
    let source = r#"
        use :: (forall a. a ->{e} a) -> (forall b. b ->{e} b) ->{e} (i32, bool) {
            (f,g) => (f(42),g(true))
        }
        three :: (forall f,a. (forall b. b ->{e} b) -> f(a) ->{e} f(a)) ->
            (forall c. c ->{e} c) ->{e} (Array(i32),Option(bool)) {
            (k,f) => (k(f,[42]),k(f,Some(true)))
        }
    "#;
    agrees(
        &format!(
            "{source} main :: () {{
        a := use(x=>x);
        b := use(trace);
        (use(x=>x,trace),use(trace,x=>x),a(trace),b(x=>x),use(x=>x)(trace),
            three(fn(id,x){{id(x)}})(trace))
    }}"
        ),
        "true\n42\ntrue\n42\ntrue\n[42]\nSome(true)\n((42, true), (42, true), (42, true), (42, true), (42, true), ([42], Some(true)))",
    );
    for call in ["use(x=>x,trace)", "use(trace,x=>x)", "use(x=>x)(trace)"] {
        let bad = format!("{source} main :: () -> (i32,bool) {{ () => {call} }}");
        assert_eq!(eidosc::check(&bad).unwrap_err().code, "E304");
    }
}

#[test]
fn direct_and_passed_functions_agree_on_grouping_and_effect_order() {
    agrees(
        r#"
        add :: i32 -> i32 -> i32 { (x,y) => x+y }
        answer :: () => 42;
        zipWith :: (a -> b -> c) -> List(a) -> List(b) -> List(c) {
            (_,Nil,_) => Nil,
            (_,Cons(_,_),Nil) => Nil,
            (f,Cons(x,xs),Cons(y,ys)) => Cons(f(x,y),zipWith(f,xs,ys)),
        }
        pairSum :: i32 -> i32 ->{IO} i32 { (x,y) => trace(x+y) }
        stage :: i32 ->{IO} i32 -> i32 { (x) => add(trace(x)) }
        invoke :: (f) => f(trace(2),trace(3));
        main :: () {
            saved := answer;
            (saved(),answer(),answer(()),zipWith(add,Cons(1,Nil),Cons(2,Nil)),
             pairSum(trace(2),trace(3)),stage(trace(2),trace(3)),
             invoke(pairSum),invoke(stage))
        }
        "#,
        "2\n3\n5\n2\n2\n3\n2\n3\n5\n2\n2\n3\n(42, 42, 42, Cons(3, Nil), 5, 5, 5, 5)",
    );
}

#[test]
fn chained_sugar_and_explicit_bindings_keep_the_same_trace() {
    agrees(
        r#"
        add :: (x,y) => x+y;
        measure :: (x) => ((x-1,x+1),0);
        step :: () { _ := trace(9); add(1) }
        example :: () {
            ((lo,hi),_) := measure(trace(2));
            [lo,hi].map(x=>x*2).map(step())
        }
        expanded :: () {
            unpack := match {
                (((lo,hi),_)) => {
                    input := [lo,hi];
                    doubled := map(fn(x) { x*2 }, input);
                    map(step(),doubled)
                },
            };
            unpack(measure(trace(2)))
        }
        main :: () => (example(),expanded());
        "#,
        "2\n9\n2\n9\n([3, 7], [3, 7])",
    );
}

#[test]
fn partial_argument_groups_do_not_start_any_of_the_three_bodies() {
    agrees(
        r#"
        short :: (x,y) => trace(x+y);
        block :: (x,y) { trace(x+y) }
        branch :: match { (x,y) => trace(x+y) }
        main :: () {
            a := short(trace(1));
            b := block(trace(2));
            c := branch(trace(3));
            _ := trace(0);
            (a(10),b(20),c(30),a(40))
        }
        "#,
        "1\n2\n3\n0\n11\n22\n33\n41\n(11, 22, 33, 41)",
    )
}

#[test]
fn parser_combinators_preserve_results_at_compile_time() {
    agrees(
        r#"
        decode :: (xs) => Parser.parseAll(Parser.many(Parser.token(3)),xs);
        main :: () => (@eval(decode([3,3])),decode([3,3]),@eval(decode([3,4])),decode([3,4]));
        "#,
        "(Some([3, 3]), Some([3, 3]), None, None)",
    );
    let impure = "main :: () => Parser.parseAll(Parser.satisfy(x=>trace(x)>0),[3]);";
    assert_eq!(eidosc::check(impure).unwrap_err().code, "E304");
}

#[test]
fn chains_evaluate_receiver_first() {
    agrees(
        "read :: () { _ := trace(1); [40] } step :: () { _ := trace(2); x => x + 2 } main :: () => read().map(step());",
        "1\n2\n[42]",
    )
}
#[test]
fn local_polymorphic_partial() {
    agrees(
        "first :: (x,y) => x; main :: () { f := first(42); (f(1), f(true)) }",
        "(42, 42)",
    )
}
#[test]
fn open_effect_row() {
    agrees(
        "observe :: (i32 ->{e} i32) -> i32 ->{IO, ..e} i32 { (f, x) => trace(f(x)) } main :: () => observe(trace,3);",
        "3\n3\n3",
    )
}
#[test]
fn nested_derivation() {
    agrees(
        "@derive(Functor) Wrap :: union(a) { Wrap(List(Option(a))) } main :: () => map(x => x+1, Wrap(Cons(Some(1), Nil)));",
        "Wrap(Cons(Some(2), Nil))",
    )
}
#[test]
fn macro_hygiene() {
    agrees(
        "dup :: macro Syntax(Expr) -> Syntax(Expr) { (input) => quote { saved := $input; (saved,saved) } } main :: () { saved := 7; @dup(trace(saved)) }",
        "7\n(7, 7)",
    )
}
#[test]
fn saturation_runs_body_before_next_argument() {
    agrees(
        "add :: (x,y) => x+y; stage :: (x) => add(trace(x)); pair :: (x,y) => trace(x+y); main :: () => (stage(trace(2),trace(3)), pair(trace(2))(trace(3)));",
        "2\n2\n3\n2\n3\n5\n(5, 5)",
    )
}
#[test]
fn masks_select_each_lane() {
    agrees(
        "choose :: Simd(i32,4) -> Simd(i32,4) -> Simd(i32,4) { (x,y) => select(x < y, x, y) } main :: () => lanes(choose(load([2,4,1,6],0) orelse splat(0),splat(3)));",
        "[2, 3, 1, 3]",
    )
}

#[test]
fn macro_resolves_nested_calls_and_patterns_at_definition_site() {
    agrees(
        r#"
        M :: module {
            pub Item :: union { Item(i32) }
            pub adjust :: i32 -> i32 { (x) => x+10 }
            pub helper :: macro Syntax(Expr) -> Syntax(Expr) {
                (x) => quote { match { (Item(z)) => adjust(z) }(Item($x)) }
            }
            pub outer :: macro Syntax(Expr) -> Syntax(Expr) {
                (x) => quote { saved := @helper($x); (saved, $x) }
            }
        }
        Item :: union { Item(Text) }
        helper :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { 0 } }
        adjust :: (x) => x+1;
        main :: () { saved := 5; @M.outer(adjust(saved)) }
    "#,
        "(16, 6)",
    );
}

#[test]
fn derive_maps_every_occurrence_in_visible_products_and_sums() {
    agrees(
        r#"
        Pair :: union(a,b) { Both(a,b), Left(a), EmptyPair }
        @derive(Functor) Frame :: union(a) { Frame(Pair(a,Option(a)), (a,Text,a), Option(Pair(a,a))) }
        main :: () => map(x => x+1, Frame(Both(1,Some(2)), (3,"tag",4), Some(Left(5))));
    "#,
        "Frame(Both(2, Some(3)), (4, \"tag\", 5), Some(Left(6)))",
    );
}

#[test]
fn derive_maps_recursive_fields_and_constrained_constructors() {
    agrees(
        r#"
        @derive(Functor) Tree :: union(a) { Leaf(a), Fork(Tree(a),Tree(a)) }
        @derive(Functor) Branch :: union(f,a) { Branch(f(a), f(a)) }
        main :: () => map(x => x+1, Branch(Leaf(1),Fork(Leaf(2), Leaf(3))));
    "#,
        "Branch(Leaf(2), Fork(Leaf(3), Leaf(4)))",
    );
}

#[test]
fn syntax_functions_compose_checked_quotes_before_runtime() {
    agrees(
        r#"
        plusOne :: macro Syntax(Expr) -> Syntax(Expr) {
            (x) => quote { $x + 1 }
        }
        choose :: macro Syntax(Expr) -> Syntax(Expr) {
            (x) if (Syntax.isLiteral(x)) => plusOne(x),
            (x) => { f := quote { fn(y) { y * 2 } }; Syntax.apply(f, x) }
        }
        main :: () => (@choose(4), @choose(trace(5)));
    "#,
        "5\n(5, 10)",
    );
}

#[test]
fn token_macros_split_top_level_groups_and_keep_caller_scope() {
    agrees(
        r#"
        pair :: macro Syntax(Tokens) -> Syntax(Expr) {
            (tokens) => match {
                (None) => Syntax.error(tokens, "expected a semicolon"),
                (Some((l,r))) => {
                    x := Syntax.parse(l);
                    y := Syntax.parse(r);
                    quote { ($x,$y) }
                },
            }(Syntax.split(tokens,";"))
        }
        main :: () {
            x := 12;
            @pair{ { x := 7; (x, "a;b") }; @pair{ x; (x+1) * 2 } }
        }
    "#,
        r#"((7, "a;b"), (12, 26))"#,
    );
}

#[test]
fn standard_do_uses_protocol_short_circuit_and_lexical_shadowing() {
    agrees(
        r#"
        step :: (x) => @do{
            n <- parseInt(x);
            n <- Some(n+2);
            Some(n*3)
        };
        main :: () => (step("4"),step("invalid"),@do{
            n <- Err("failed");
            Ok(n/0)
        });
    "#,
        r#"(Some(18), None, Err("failed"))"#,
    );
}

#[test]
fn quoted_token_groups_keep_spliced_identifiers_hygienic() {
    agrees(
        r#"
        add :: macro Syntax(Expr) -> Syntax(Expr) {
            (x) => quote { @do{ n <- Some(2); Some(n+$x) } }
        }
        main :: () { n := 40; @add(n) }
    "#,
        "Some(42)",
    );
}

#[test]
fn reflected_kinds_and_fields_select_the_qualified_constructor() {
    agrees(
        r#"
        Data :: module {
            pub Box :: union(f,a) { Value(f(a)), Empty }
        }
        Value :: union { Value(Text) }
        wrap :: macro Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr) {
            (ty, x) => match {
                (Declaration(_, Cons((_, ArrowKind(ValueKind, ValueKind)), _),
                    Cons(Constructor(_, make, Cons(AppliedType(NamedType(_),NamedType(_)),Nil)),_)))
                    => Syntax.apply(make,x),
                (_) => quote { 0 },
            }(Syntax.reflect(ty))
        }
        main :: () => @wrap(Data.Box, Some(trace(21)));
    "#,
        "21\nValue(Some(21))",
    );
}

#[test]
fn a_user_declaration_macro_registers_a_checked_instance() {
    agrees(
        r#"
        Label :: protocol(a: Type) { label: a -> Text; }
        autoLabel :: macro Declaration(Syntax(Expr)) -> Implementation(Syntax(Expr)) {
            (Declaration(_,_,_)) => {
                method := quote { fn(x) { @typeName(x) } };
                Implementation("Label",Nil,Cons(("label",method),Nil))
            }
        }
        @derive(autoLabel) Packet :: union(a) { Packet(a) }
        main :: () => label(Packet(1));
    "#,
        r#""Packet(i32)""#,
    );
}

#[test]
fn protocol_parameters_do_not_capture_instance_parameters() {
    for implementation in [
        "@derive(Functor) Pair :: union(a,b) { Pair(a,b) }",
        "Pair :: union(a,b) { Pair(a,b) } impl Functor(Pair(a)) { map :: match { (g,Pair(v,x)) => Pair(v,g(x)) } }",
    ] {
        agrees(
            &format!(r#"{implementation} main :: () => map(x => x+1, Pair("tag",1));"#),
            r#"Pair("tag", 2)"#,
        );
    }
}

#[test]
fn typed_macros_receive_bound_values_in_source_order() {
    agrees(
        r#"
        selectTyped :: macro Typed(a) -> Typed(i32) -> Typed(i32) {
            (x,y) => match {
                (NamedType("Text")) => quote { $y + $y },
                (_) => quote { 0 }
            }(Syntax.typeOf(x))
        }
        main :: () => (@selectTyped(trace("a"),trace(3)), @selectTyped(trace(4),trace(5)));
    "#,
        "\"a\"\n3\n4\n5\n(6, 0)",
    );
}

#[test]
fn standard_typed_macro_eliminates_reflection_but_keeps_the_argument() {
    let s = r#"
        make :: i32 ->{IO} Simd(i32,8) { (x) => splat(trace(x)) }
        main :: () => @lanesOf(make(2));
    "#;
    agrees(s, "2\n8");
    let p = CheckedProgram::analyze(s).unwrap();
    assert!(!p.expanded().contains("@lanesOf"));
    assert!(!p.ir().contains("Syntax."));
    for source in [
        "main :: () => @lanesOf(7);",
        "main :: () => @lanesOf(splat(1));",
    ] {
        assert_eq!(eidosc::check(source).unwrap_err().code, "E502");
    }
}

#[test]
fn constants_reify_only_the_active_variant_and_nested_fields() {
    let s = r#"
        M :: module {
            pub Tree :: opaque union(a) { End, Fork(a, Tree(a)) }
            pub make :: i32 -> Tree(Option(i32)) {
                (n) => Fork(Some(n),Fork(None,End))
            }
            pub inspect :: Tree(Option(i32)) -> Option(i32) {
                (Fork(Some(n),Fork(None,End))) => Some(n),
                (_) => None
            }
        }
        main :: () {
            (tree, values) := @eval((M.make(7), [parseInt("1"), parseInt("bad")]));
            (tree, M.inspect(tree), values)
        }
    "#;
    agrees(s, "(<opaque>, Some(7), [Some(1), None])");
    let p = CheckedProgram::analyze(s).unwrap();
    assert!(!p.ir().contains("call @M.make"));
}

#[test]
fn vector_and_mask_constants_are_materialized_without_runtime_loads() {
    let s = r#"
        make :: i32 -> Simd(i32,4) {
            (n) => load([n,2,3,4],0) orelse splat(0)
        }
        main :: () {
            xs := @eval(make(1));
            m := @eval(make(1) < splat(3));
            lanes(select(m,xs,splat(0)))
        }
    "#;
    agrees(s, "[1, 2, 0, 0]");
    let p = CheckedProgram::analyze(s).unwrap();
    let ir = p.compile_llvm(Some("main"), None).unwrap().source;
    assert!(ir.contains("insertelement <4 x i1>"));
}

#[test]
fn compile_time_and_runtime_calls_share_generic_specializations() {
    agrees(
        r#"
        twice :: (x) => x+x;
        narrow :: i8 -> i8 { (x) => twice(x) }
        describe :: (x) => @typeName(x);
        main :: () => (@eval(narrow(100)), narrow(100),
                       @eval(describe(1)),describe(1),
                       @eval(@eval(2+3)*2));
    "#,
        r#"(-56, -56, "i32", "i32", 10)"#,
    );
}

#[test]
fn constant_non_finite_numbers_and_signed_zero_survive_reification() {
    agrees(
        r#"
        main :: () => (@eval(1.0/0.0), @eval(0.0/0.0), @eval(-0.0));
    "#,
        "(inf, NaN, -0.0)",
    );
}

#[test]
fn nested_declarations_cannot_suppress_the_prelude_instance() {
    agrees(
        r#"
        Local :: module {
            pub Functor :: protocol(f: Type -> Type) { size: f(i32) -> i32; }
            impl Functor(Option) {
                size :: match { (Some(n)) => n, (None) => 0 }
            }
        }
        Other :: module {
            pub Option :: union(a) { Value(a) }
            impl Functor(Option) {
                map :: match { (f, Value(x)) => Value(f(x)) }
            }
        }
        main :: () => (Local.size(Some(7)), map(x => x+1, Some(2)), map(x => x+2, Other.Value(3)));
        "#,
        "(7, Some(3), Value(5))",
    );
}

#[test]
fn module_qualified_methods_have_distinct_dictionaries_and_dynamic_slots() {
    agrees(
        r#"
        A :: module {
            pub Score :: protocol(a: Type) { score: a -> i32; }
            impl Score(i32) { score :: (n) => n+10; }
            pub run :: dyn Score -> i32 { (value) => score(value) }
        }
        B :: module {
            pub Score :: protocol(a: Type) { score: a -> i32; }
            impl Score(i32) { score :: (n) => n+20; }
        }
        main :: () => (A.score(1), B.score(2), A.run(@pack(A.Score,3)), B.score(@pack(B.Score,4)));
    "#,
        "(11, 22, 13, 24)",
    );
}

#[test]
fn recursive_comparisons_agree_on_booleans_records_and_vector_fields() {
    agrees(
        r#"
        a :: match { (x,y,true) => x == y, (x,y,false) => b(x,y,true) }
        b :: (x,y,z) => a(x,y,z);
        smaller :: (x,y) => x < y;
        test :: Simd(i32,4) -> Simd(i32,4) -> (bool,bool,bool) {
            (x,y) => (a(Some([x]),Some([x]),false),b((x,y),(y,x),true),a(x<y,x!=y,true))
        }
        main :: () => (test(splat(1),splat(2)), smaller(false,true), true >= false);
        "#,
        "((true, false, true), true, true)",
    );
}

#[test]
fn callbacks_preserve_effects_and_do_not_reuse_closed_handles() {
    agrees(
        r#"
        test :: i32 ->{FFI} Option((Option(i32),bool,Option(i32),bool)) {
            (n) => {
                k := Callback.register(x => x+n)?;
                before := Callback.invoke(k,2);
                done := Callback.unregister(k);
                after := Callback.invoke(k,3);
                Some((before,done,after,Callback.unregister(k)))
            }
        }
        main :: () => (test(40), Callback.withRegistered(x => trace(x), k => Callback.invoke(k,7)));
    "#,
        "7\n(Some((Some(42), true, None, false)), Some(Some(7)))",
    );
}

#[test]
fn polymorphic_recursion_uses_a_fresh_instance_for_declared_signatures() {
    agrees(
        r#"
        rotate :: a -> b -> i32 -> Text {
            (x,_,0) => show(x),
            (x,y,n) => rotate(y,x,n-1)
        }
        forward :: (x,y,n) => through(x,y,n);
        through :: a -> b -> i32 -> Text {
            (x,_,0) => show(x),
            (x,y,n) => forward(y,x,n-1)
        }
        main :: () => (rotate(1,true,2),rotate(1,true,3),through([2],false,3),forward([2],false,4));
    "#,
        r#"("1", "true", "false", "[2]")"#,
    );
    let err = eidosc::check(
        "
        flip :: a -> b -> i32 -> bool where Equatable(a) {
            (x,_,0) => x==x,
            (x,y,n) => flip(y,x,n-1)
        }",
    )
    .unwrap_err();
    assert_eq!(err.code, "E303");
    assert!(err.message.contains("Equatable"));
}

#[test]
fn shared_callback_rows_accumulate_effects_in_both_argument_orders() {
    let support = r#"
        combine :: (i32 ->{e} i32) -> (i32 ->{e} i32) -> i32 ->{e} i32 {
            (f,g,x) => f(g(x))
        }
        inc :: (x) => x+1;
        foreignFx :: i32 ->{FFI} i32 { (x) => x+3 }
        viaFirst :: (f,x) => combine(f,trace,x);
        viaLast :: (f,x) => combine(trace,f,x);
        viaPartial :: (f,x) => { p := combine(f); p(trace,x) };
        viaDeclared :: (i32 ->{e} i32) -> i32 ->{IO,..e} i32 {
            (f,x) => { p := combine(f); p(trace,x) }
        }
    "#;
    let main = r#"
        main :: () {
            f := combine(inc);
            g := combine(trace);
            (combine(inc,trace,1),combine(trace,inc,2),
             f(trace,3),f(inc,4),g(foreignFx,5),g(inc,6),
             viaFirst(foreignFx,7),viaLast(foreignFx,8),
             viaPartial(foreignFx,9),viaDeclared(foreignFx,10),
             combine(inc)(trace)(11))
        }
    "#;
    agrees(
        &format!("{support}{main}"),
        "1\n3\n3\n8\n7\n7\n11\n9\n10\n11\n(2, 3, 4, 6, 8, 7, 10, 11, 12, 13, 12)",
    );
    for body in [
        "bad :: () -> i32 { () => combine(inc,trace,1) }",
        "bad :: () ->{IO} i32 { () => combine(trace,foreignFx,1) }",
        "bad :: () ->{FFI} i32 { () => combine(foreignFx,trace,1) }",
        "bad :: () ->{IO} i32 { () => viaPartial(foreignFx,1) }",
        "bad :: () -> i32 { () => { g := combine(inc); g(trace,1) } }",
    ] {
        assert_eq!(
            eidosc::check(&format!("{support}{body}")).unwrap_err().code,
            "E304",
            "{body}"
        );
    }
}

#[test]
fn quantified_rows_are_fresh_in_direct_and_indirect_calls() {
    let source = r#"
        apply :: (i32 ->{r} i32) -> i32 ->{r} i32 { (f,x) => f(x) }
        observe :: (i32 ->{q} i32) -> i32 ->{IO, ..q} i32 { (f,x) => trace(f(x)) }
        inc :: (n) => n+1;
        use :: (forall e. (i32 ->{e} i32) -> i32 ->{e} i32) ->{IO} (i32,i32) {
            (h) => (h(inc,1),h(trace,41))
        }
        read :: (forall e. (i32 ->{e} i32) -> i32 ->{IO, ..e} i32) ->{IO} (i32,i32) {
            (h) => (h(inc,2),h(trace,42))
        }
        main :: () {
            run := use;
            (use(apply),run(apply),read(observe))
        }
    "#;
    agrees(source, "41\n41\n3\n42\n42\n((2, 41), (2, 41), (3, 42))");
    assert_eq!(
        eidosc::check(&source.replace("->{r}", "->{IO}"))
            .unwrap_err()
            .code,
        "E303"
    );
    assert_eq!(
        eidosc::check(&source.replace("->{IO} (i32,i32)", "-> (i32,i32)"))
            .unwrap_err()
            .code,
        "E304"
    );
}

#[test]
fn returned_functions_join_effects_without_running_either_branch_early() {
    let defs = r#"
        id :: (x) => x;
        inc :: (x) => x+1;
        declared :: bool -> i32 ->{IO} i32 {
            (true) => trace,
            (false) => inc
        }
        inferred :: match { (false) => id, (true) => trace }
    "#;
    agrees(
        &format!(
            "{defs} {}",
            r#"
        main :: () {
            f := inferred(false);
            g := inferred(true);
            _ := trace(0);
            (f(true),f(1),g(42),g(false),declared(false,1),declared(true,2))
        }
    "#
        ),
        "0\n42\nfalse\n2\n(true, 1, 42, false, 2, 2)",
    );
    for main in [
        "bad :: () -> i32 { () => inferred(false,1) }",
        "bad :: () -> i32 -> i32 { () => trace }",
        "bad :: () -> i32 ->{FFI} i32 { () => trace }",
    ] {
        assert_eq!(
            eidosc::check(&format!("{defs} {main}")).unwrap_err().code,
            "E304"
        );
    }
}

#[test]
fn higher_order_branch_arguments_must_be_valid_for_all_alternatives() {
    let defs = r#"
        pure :: (i32 -> i32) -> i32 { (f) => f(1) }
        noisy :: (i32 ->{IO} i32) ->{IO} i32 { (f) => trace(f(2)) }
        inc :: (x) => x+1;
        left :: match { (true) => noisy, (false) => pure }
        right :: match { (false) => pure, (true) => noisy }
    "#;
    agrees(
        &format!(
            "{defs} main :: () => (left(false,inc),left(true,inc),right(false,inc),right(true,inc));"
        ),
        "3\n3\n(2, 3, 2, 3)",
    );
    for bad in [
        "bad :: () => left(true,trace);",
        "bad :: () => right(false,trace);",
        "bad :: () -> i32 { () => left(false,inc) }",
        "bad :: () -> i32 { () => { f := Some(inc) orelse trace; f(1) } }",
        "bad :: () -> i32 { () => { f := get([inc,trace],0) orelse inc; f(1) } }",
        "bad :: () -> i32 { () => { f : i32 ->{IO} i32 = inc; f(1) } }",
        "bad :: () { f : i32 -> i32 = trace; f(1) }",
    ] {
        assert_eq!(
            eidosc::check(&format!("{defs} {bad}")).unwrap_err().code,
            "E304",
            "{bad}"
        );
    }
}

#[test]
fn quantified_effect_inclusion_never_solves_a_rigid_tail() {
    let defs = r#"
        id :: (x) => x;
        both :: (forall a. a ->{IO} a) ->{IO} (i32,bool) { (f) => (f(42),f(true)) }
        every :: (forall e. i32 ->{e} i32) -> i32 { (f) => f(1) }
    "#;
    agrees(
        &format!("{defs} main :: () => (both(id),both(trace),every(id));"),
        "42\ntrue\n((42, true), (42, true), 1)",
    );
    for arg in ["trace", "fn(x) { trace(x) }"] {
        let bad = format!("{defs} main :: () => every({arg});");
        assert_eq!(eidosc::check(&bad).unwrap_err().code, "E303");
    }
}

#[test]
fn alternative_polymorphic_functions_keep_the_effect_of_the_supplied_callback() {
    let defs = r#"
        first :: (f,x) => f(x);
        second :: (f,x) => f(x);
        choose :: match { (true) => first, (false) => second }
        inc :: (x) => x+1;
        pure :: (i32 -> i32) -> i32 -> i32 { (f,x) => f(x) }
        logger :: (i32 ->{IO} i32) -> i32 ->{IO} i32 { (f,x) => f(x) }
        quiet :: () -> i32 { () => choose(true,inc,41) }
    "#;
    let main = r#"
        main :: () {
            a := get([first,second],1) orelse first;
            b := Some(second) orelse first;
            c := Some(first) orelse logger;
            (quiet(),choose(false,trace,1),a(trace,2),b(trace,3),c(trace,4),a(inc,5))
        }
    "#;
    agrees(&format!("{defs} {main}"), "1\n2\n3\n4\n(42, 1, 2, 3, 4, 6)");
    for bad in [
        "bad :: () -> i32 { () => choose(false,trace,1) }",
        "bad :: () { f := Some(first) orelse pure; f(trace,1) }",
        "bad :: () { f := Some(pure) orelse second; f(trace,1) }",
        "bad :: () -> i32 { () => { f := get([first,second],0) orelse first; f(trace,1) } }",
    ] {
        assert_eq!(
            eidosc::check(&format!("{defs} {bad}")).unwrap_err().code,
            "E304",
            "{bad}"
        );
    }
}

#[test]
fn standard_syntax_macros_preserve_order_hygiene_and_short_circuiting() {
    agrees(
        include_str!("../examples/comprehensions.eidos"),
        "1\n2\n[(2, 1), (3, 1), (3, 2)]",
    );
    agrees(
        r#"
        capture :: macro Syntax(Expr) -> Syntax(Expr) {
            (input) => quote { @collect{ x <- [1,2]; $input + x } }
        }
        main :: () {
            x := 40;
            acc := 0;
            xs := @capture(x);
            append := Array.append(xs);
            ys := @collect{ x <- [1,2]; x <- range(x,x+2); x+acc };
            (@when(trace(false), 1/0, trace(x)),ys,xs,append(43),append(44),
             @eval(@collect{ x <- range(0,5); if x%2==0; x*x }))
        }
    "#,
        "false\n40\n(40, [1, 2, 2, 3], [41, 42], [41, 42, 43], [41, 42, 44], [0, 4, 16])",
    );
}

#[test]
fn sequential_folds_and_filters_propagate_effects_only_at_saturation() {
    agrees(
        r#"
        main :: () {
            keep := filter(fn(x){ trace(x)>0 });
            sum := fold(fn(acc,x){trace(acc+x)},0);
            _ := trace(9);
            total := sum(keep([1,0,2]));
            (total,@collect{ x <- [1,2]; if trace(x>1); trace(x+40) })
        }
    "#,
        "9\n1\n0\n2\n1\n3\nfalse\ntrue\n42\n(3, [42])",
    );
    for source in [
        "pure :: () -> Array(i32) { () => @collect{ x <- [1,2]; trace(x) } }",
        "main :: () => @eval(@collect{ x <- [1,2]; trace(x) });",
        "main :: () => Parallel.join(fn(){filter(fn(x){trace(x)>0},[1])},fn(){0});",
    ] {
        assert_eq!(eidosc::check(source).unwrap_err().code, "E304", "{source}");
    }
}

#[test]
fn text_unicode_boundaries_and_empty_patterns_agree_at_both_stages() {
    agrees(
        r#"
        cut :: Text -> Array(Option(Text)) {
            (s) => [Text.slice(s,0,0), Text.slice(s,0,1), Text.slice(s,2,3), Text.slice(s,3,7),
                Text.slice(s,7,7), Text.slice(s,7,3), Text.slice(s,0,8),
                Text.slice(s,18446744073709551615,18446744073709551615)]
        }
        main :: () {
            s := "海🌱";
            (cut(s), cut(s) == @eval(cut("海🌱")), Text.split("", s), Text.split("", ""),
             Text.lines(""), Text.lines("a\r\n\nb\r"), Text.join(",", []), Text.isEmpty(Text.trim("　 \t")),
             @eval(Text.replace("aa", "c","aaaaa")), Text.concat(["x", "\0", "y"]),
             Text.scalarCount("é"), Text.byteLength("é"),
             @eval(Text.fromBytes([0,10,226,152,128])), @eval(Text.fromBytes([237,160,128])))
        }
    "#,
        r#"([Some(""), None, None, Some("🌱"), Some(""), None, None, None], true, ["", "海", "🌱", ""], ["", ""], [], ["a", "", "b\r"], "", true, "cca", "x\0y", 2, 3, Some("\0\n☀"), None)"#,
    );
}

#[test]
fn text_predicates_and_join_keep_argument_order() {
    agrees(
        r#"
        @noalloc check :: Text -> (bool,bool,bool,bool,usize,usize) {
            (s) => (Text.startsWith("a",s), Text.endsWith("海",s), Text.contains("🌱",s),
                    Text.contains("🪴",s), Text.byteLength(s), Text.scalarCount(s))
        }
        main :: () {
            s := Text.join(trace("🌱"), [trace("a"),trace("海")]);
            (check(s), Text.split(trace("🌱"), trace(s)), Text.slice(trace(s),trace(1),trace(5)))
        }
    "#,
        "\"🌱\"\n\"a\"\n\"海\"\n\"🌱\"\n\"a🌱海\"\n\"a🌱海\"\n1\n5\n((true, true, true, false, 8, 3), [\"a\", \"海\"], Some(\"🌱\"))",
    );
}

#[test]
fn text_join_accounts_for_separators_before_allocating_at_compile_time() {
    let src =
        r#"main :: () => @eval(Text.join("abcdefghijklmnopqrst",range(0,6000).map(x=>"x")));"#;
    let error = CheckedProgram::analyze(src).err().unwrap();
    assert_eq!(error.code, "E503");
    assert!(error.message.contains("125980"), "{}", error.message);
}

#[test]
fn unrelated_protocol_implementations_can_receive_a_dynamic_object() {
    agrees(
        r#"
        P :: protocol(a: Type){ read:a -> i32; }
        Q :: protocol(a: Type){ next:a -> i32; }
        impl P(i32){ read :: (x)=>x; }
        impl Q(dyn P){ next :: (p)=>read(p)+1; }
        go :: (x) => next(x);
        repack :: (x) => @pack(Q,x);
        @noalloc same :: dyn P -> dyn P { (x) => @pack(P,x) }
        main :: () {
            p := @pack(P,41);
            (next(p),go(p),next(@pack(Q,p)),next(repack(p)),read(same(p)), @eval(next(@pack(P,41))))
        }
    "#,
        "(42, 42, 42, 42, 41, 42)",
    );
}

#[test]
fn dynamic_protocol_methods_require_closed_receiver_effects() {
    let src = "P :: protocol(a:Type){ read:a ->{e} i32; } impl P(i32){read :: (x)=>x;} main :: () => read(@pack(P,7));";
    let error = eidosc::check(src).unwrap_err();
    assert_eq!(error.code, "E301");
    assert!(error.message.contains("closed effects"));
    agrees(
        &src.replace("{e}", "{IO}").replace("=>x;", "=>trace(x);"),
        "7\n7",
    );
}

#[test]
fn derived_accessors_and_json_agree_in_all_execution_modes() {
    agrees(
        r#"
        @derive(Accessors, Serialize)
        Row :: union(a) { Row(label: Text, items: Array(a)) }
        @derive(Serialize)
        Tree :: union { Leaf(i32), Node(Tree,Tree) }
        make :: () => Row("海\n\"\\\0", [Node(Leaf(1), Leaf(2))]);
        main :: () {
            value := make();
            expected := "{\"Row\":{\"label\":\"海\\u000a\\\"\\\\\\u0000\",\"items\":[{\"Node\":{\"field0\":{\"Leaf\":{\"field0\":1}},\"field1\":{\"Leaf\":{\"field0\":2}}}}]}}";
            (Row.label(value) == "海\n\"\\\0", len(Row.items(value)),
              serialize(value) == expected, @eval(serialize(make())) == expected,
              serialize([true,false]) == "[true,false]",serialize(1.25) == "1.25")
        }
    "#,
        "(true, 1, true, true, true, true)",
    );
}

#[test]
fn opaque_values_are_hidden_even_in_nested_results_and_traces() {
    agrees(
        r#"
        Port :: module {
            pub Port :: opaque union { Port(u16) }
            pub create :: () -> Port { () => Port(80) }
        }
        main :: () {
            p := trace(Port.create());
            (Some(p), show([p]), show(Set.insert(Set.empty(), 4)), @eval(show(Port.create())))
        }
    "#,
        "<opaque>\n(Some(<opaque>), \"[<opaque>]\", \"<opaque>\", \"<opaque>\")",
    );
}

#[test]
fn logical_container_equality_ignores_shape_and_preserves_values() {
    agrees(
        r#"
        sample :: () {
            a := fold(Set.insert, Set.empty(), [1,2,3,4]);
            b := fold(Set.insert, Set.empty(), [4,3,2,1]);
            m := fold(fn(t,k) { Dict.insert(t,k,k) }, Dict.empty(), [1,2,3,4]);
            n := fold(fn(t,k) { Dict.insert(t,k,k) }, Dict.empty(), [4,3,2,1]);
            q := fold(Queue.enqueue, Queue.empty(), [1,2,3]);
            r := match {
                (None) => Queue.empty(),
                (Some((_, rest))) => Queue.enqueue(rest,3),
            }(Queue.dequeue(fold(Queue.enqueue, Queue.empty(), [0,1,2])));
            (a == b, m == n, q == r, [Some(q)] == [Some(r)], Set.insert(Set.remove(a,2),2) == b,
             m != Dict.insert(n,2,0), a != Set.remove(b,1), q != fold(Queue.enqueue,Queue.empty(),[1,3,2]))
        }
        main :: () => (sample(), @eval(sample()));
    "#,
        &format!(
            "({0}, {0})",
            "(true, true, true, true, true, true, true, true)"
        ),
    );
}

#[test]
fn scoped_callback_tokens_cannot_be_stored_captured_or_returned() {
    for body in ["k", "Some(k)", "x => Callback.invokeScoped(k,x)", "show(k)"] {
        let src = format!("main :: () => Callback.withScoped(x => x+1, k => {body});");
        assert_eq!(eidosc::check(&src).unwrap_err().code, "E402", "{src}");
    }
    agrees(
        r#"
        main :: () => Callback.withScoped(x => x+1, k => {
            v := Callback.invokeScoped(k,41)?;
            Callback.withScoped(x => x+v, inner => Callback.invokeScoped(inner,0))
        });
    "#,
        "Some(Some(Some(42)))",
    );
}

#[test]
fn recursive_constraints_preserve_nested_quantified_effects() {
    let defs = r#"
        run :: (forall a. a ->{e} a) -> i32 -> List(i32) ->{e} bool {
            (_,0,xs) => xs == Nil,
            (f,n,xs) => step(f,n,xs)
        }
        step :: (forall b. b ->{e} b) -> i32 -> List(i32) ->{e} bool {
            (f,n,xs) => {
                _ := f(n);
                _ := f(xs == Nil);
                run(f,n-1,xs)
            }
        }
    "#;
    for call in ["run(trace,2,Nil)", "run(trace)(2,Nil)", "run(trace,2)(Nil)"] {
        agrees(
            &format!("{defs} main :: () => {call};"),
            "2\ntrue\n1\ntrue\ntrue",
        );
        let bad = format!("{defs} main :: () -> bool {{ () => {call} }}");
        let error = eidosc::check(&bad).unwrap_err();
        assert_eq!(error.code, "E304");
        assert!(error.at >= defs.len());
    }
}

#[test]
fn container_equality_handles_empty_large_and_nonreflexive_values() {
    agrees(
        r#"
        main :: () {
            q := fold(Queue.enqueue, Queue.empty(), range(0,256));
            m := fold(fn(tree,x) { Dict.insert(tree,x,x) }, Dict.empty(),range(0,128));
            nan := Queue.enqueue(Queue.empty(),0.0/0.0);
            (q == q, m != Dict.insert(m,0,7), m != Dict.empty(), q != Queue.empty(),
             nan == nan, [m] == [m], [q] == [q])
        }
    "#,
        "(true, true, true, true, false, true, true)",
    );
}

#[test]
fn integer_widths_across_native_backends() {
    agrees("
        twice :: UInt(n) -> UInt(n) { (x) => x + x }
        next :: u24 -> u24 { (x) => x + 1 }
        lower :: i7 -> i7 { (x) => x - 1 }
        sample :: u257 -> (u257,u257,u257,Option(u257),u257) {
            (x) => (x*x, x/3, x%3, checkedMul(x,x), saturatingMul(x,x))
        }
        f :: UInt(7) -> u7 { (x) => twice(x) }
        main :: () => (f(100),next(16777215), lower(-64), sample(340282366920938463463374607431768211456));",
        "(72, 0, 63, (115792089237316195423570985008687907853269984665640564039457584007913129639936, 113427455640312821154458202477256070485, 1, Some(115792089237316195423570985008687907853269984665640564039457584007913129639936), 115792089237316195423570985008687907853269984665640564039457584007913129639936))");
}

#[test]
fn signed_wide_and_unaligned_integer_storage() {
    agrees("
        min :: i65 -> bool { (-18446744073709551616) => true, (_) => false }
        signed :: i65 -> (i65,i65,i65,Option(i65),i65,bool) {
            (x) => (x / 3, x % 3, x * 2, checkedMul(x,2), saturatingMul(x,2), min(x))
        }
        sum :: i1 -> i1 { (x) => x + x }
        array :: Array((u7, i65)) -> Array((u7, i65)) {
            (xs) => xs.map(match { ((x,y)) => (x+1, y-1) })
        }
        main :: () => (signed(-18446744073709551616), sum(-1), array([(127,0), (1,18446744073709551615)]));",
        "((-6148914691236517205, -1, 0, None, -18446744073709551616, true), 0, [(0, -1), (2, 18446744073709551614)])");
}

#[test]
fn integer_literals_at_an_abstract_width_must_fit_every_instance() {
    agrees(
        "
        inc :: UInt(n) -> UInt(n) { (x) => x + 1 }
        negative :: Int(n) -> bool { (x) => x < 0 }
        one :: u1 -> u1 { (x) => inc(x) }
        many :: u257 -> u257 { (x) => inc(x) }
        test :: i65 -> bool { (x) => negative(x) }
        main :: () => (one(1), many(41), test(-1), @eval(many(9)));",
        "(0, 42, true, 10)",
    );
    assert!(eidosc::check("inc :: Int(n) -> Int(n) { (x) => x + 1 }").is_err());
    assert!(eidosc::check("inc :: UInt(n) -> UInt(n) { (x) => x + 2 }").is_err());
}

#[test]
fn maximum_width_wraps_and_formats_in_all_backends() {
    let maximum = (num_bigint::BigInt::from(1) << 65535usize) - 1;
    agrees(
        "
        previous :: u65535 -> u65535 { (x) => x - 1 }
        main :: () => previous(0);",
        &format!("{maximum}"),
    );
}

#[test]
fn scalar_conversion_and_endian_roundtrips() {
    agrees(
        include_str!("fixtures/scalars.eidos"),
        "((1, -25, -26, 30, -62, -8, 0, -1, 7), (None, 16777087, 0, -129, -64), (None, 0, 16777215, 16777216, 63), ([86, 52, 18], [18, 52, 86], Some(1193046), Some(1193046), Some(-1), None), (-18446744073709551616, 127, 63, 0), (-18446744073709551616, 127, 63, 0))",
    );
}

#[test]
fn scalar_generic_casts_and_partial_application() {
    agrees(
        include_str!("fixtures/generic_bits.eidos"),
        "((-18, None, 8, [1, 247], -5, 0), (246, Some(123), -124, [0, 123], 61, 0))",
    );
}

#[test]
fn scalar_shift_sign_padding_and_conversion_limits() {
    agrees("
    @noalloc
    wide :: i257 -> usize -> (i257, i257, u7, Option(i65), u65) {
        (x,n) => (Int.shiftLeft(x,n), Int.shiftRight(x,n), Int.wrapCast(x), Int.checkedCast(x), Int.saturatingCast(x))
    }
    native :: i32 -> (i32,u8,Option(u64),i64,i32,i32) {
        (x) => (Int.bitNot(x), Int.wrapCast(x), Int.checkedCast(x), Int.wrapCast(x), Int.shiftLeft(x, 32), Int.shiftRight(x, 32))
    }
    narrow :: u1 -> (u1,u1,u1) {
        (x) => (Int.shiftLeft(x,0), Int.shiftRight(x,1), Int.bitNot(x))
    }
    main :: () => (wide(-18446744073709551617,3), wide(-1,257), native(-3), narrow(1));",
    "((-147573952589676412936, -2305843009213693953, 127, None, 0), (0, -1, 127, Some(-1), 0), (2, 253, None, -3, 0, -1), (1, 0, 0))");
}

#[test]
fn scalar_decoding_validates_size_and_padding_before_use() {
    agrees("
    parse :: Array(u8) -> (Option(i9),Option(u9), Array(u8)) {
        (xs) => (Int.fromBytesBE(xs), Int.fromBytesLE(xs), xs)
    }
    decode :: Array(u8) -> Option(i65) {
        (xs) => Int.fromBytesLE(xs)
    }
    main :: () => (parse([]), parse([0]), parse([1,1]), parse([2,0]), parse([1,2]), parse([1,2,0]), decode([0,0,0,0,0,0,0,0,1]));",
    "((None, None, []), (None, None, [0]), (Some(-255), Some(257), [1, 1]), (None, Some(2), [2, 0]), (Some(-254), None, [1, 2]), (None, None, [1, 2, 0]), Some(-18446744073709551616))");
}

#[test]
fn scalar_cast_preserves_the_sign_across_machine_word_boundaries() {
    agrees(
        "
    cast :: u128 -> (Option(i128),i128,i128,u257) {
        (x) => (Int.checkedCast(x),Int.wrapCast(x),Int.saturatingCast(x),Int.wrapCast(x))
    }
    main :: () => cast(340282366920938463463374607431768211455);",
        "(None, -1, 170141183460469231731687303715884105727, 340282366920938463463374607431768211455)",
    );
}

#[test]
fn scalar_decimal_result_matches_constant_evaluation() {
    let values = "(Ok(-64), Err(Overflow(2)), Err(Overflow(2)), Err(EmptyInput), Err(InvalidDigit(1)), Err(InvalidDigit(1)), Err(NegativeUnsigned), Ok(63), Ok(340282366920938463463374607431768211456))";
    agrees(
        include_str!("fixtures/parse_integer.eidos"),
        &format!("({values}, {values})"),
    );
}

#[test]
fn scalar_parse_error_patterns_and_preserved_input() {
    agrees(
        r#"
    parse :: Text -> Result(Int.ParseError,u24) { (s) => Int.parse(s) }
    describe :: Result(Int.ParseError,u24) -> usize {
        (result) => match {
            (Ok(x)) => Int.wrapCast(x),
            (Err(Int.EmptyInput)) => 10,
            (Err(Int.InvalidDigit(index))) => index,
            (Err(Int.Overflow(index))) => 100 + index,
            (Err(Int.NegativeUnsigned)) => 11
        }(result)
    }
    test :: Text -> (usize,Text) { (s) => (describe(parse(s)),s) }
    main :: () => (test("16777216"), test("12!"),test("-2"),test(""),test("+00042"));
    "#,
        r#"((107, "16777216"), (2, "12!"), (11, "-2"), (10, ""), (42, "+00042"))"#,
    );
}

#[test]
fn scalar_derived_serialization_preserves_all_decimal_digits() {
    agrees(
        r#"
    @derive(Serialize)
    Packet :: union { Packet(lo:i7, hi:Array(u257), offset:isize, count:usize) }
    packet :: () -> Packet { () => Packet(-64,[340282366920938463463374607431768211456], -1, 1) }
    main :: () {
        expected := "{\"Packet\":{\"lo\":-64,\"hi\":[340282366920938463463374607431768211456],\"offset\":-1,\"count\":1}}";
        (serialize(packet()) == expected, @eval(serialize(packet())) == expected)
    }
    "#,
        "(true, true)",
    );
}

#[test]
fn scalar_reflection_uses_the_concrete_canonical_name() {
    agrees(
        r#"
        inspect :: macro Typed(a) -> Typed(bool) {
            (x) => match {
                (NamedType("u257")) => quote { true },
                (_) => quote { false }
            }(Syntax.typeOf(x))
        }
        describe :: UInt(n) -> Text { (x) => @typeName(x) }
        wide :: () -> UInt(257) { () => 42 }
        narrow :: () -> u7 { () => 7 }
        main :: () => (@inspect(wide()), @inspect(narrow()), describe(wide()), @eval(describe(narrow())));
    "#,
        r#"(true, false, "u257", "u7")"#,
    );
}

#[test]
fn scalar_maximum_width_shift_and_wire_representation() {
    agrees(
        include_str!("fixtures/max_integer.eidos"),
        "((65535, 8192, Some(-1), Some(-1)), (65535, 8192, Some(-1), Some(-1)))",
    );
}

#[test]
fn mixed_integer_record_in_union_array_across_modules() {
    agrees(
        include_str!("fixtures/integer_layout.eidos"),
        "(([false, false, true], true, false), ([false, false, true], true, false))",
    );
}

#[test]
fn scalar_maximum_width_signed_division() {
    agrees(
        include_str!("fixtures/wide_division.eidos"),
        "((true, Some(-1), true, Some(0)), (true, Some(-1), true, Some(0)))",
    );
}

#[test]
fn scalar_integer_bytes_example_matches_documentation() {
    agrees(
        include_str!("../examples/integer_bytes.eidos"),
        "([18, 52, 86], Some(1193046), (None, 86, 255))",
    );
}

#[test]
fn bigint_runtime_exceeds_the_largest_fixed_width() {
    let source = format!(
        r#"
        main :: () {{
            match {{
                (Ok(x)) => {{
                    y := BigInt.add(x,BigInt.fromInt(1));
                    (Text.byteLength(BigInt.toText(y)), serialize(y) == "1{}",
                     BigInt.isZero(BigInt.subtract(y,y)), BigInt.toText(x) == "{}")
                }},
                (Err(_)) => (0,false,false,false)
            }}(BigInt.parse("{}"))
        }}"#,
        "0".repeat(20000),
        "9".repeat(20000),
        "9".repeat(20000)
    );
    agrees(&source, "(20001, true, true, true)");
}

#[test]
fn bigint_signed_arithmetic_matches_independent_reference() {
    use num_bigint::BigInt;
    let mut pairs = vec![];
    for (x, y) in [
        (0, 0i64),
        (0, -1),
        (1, 0),
        (2, 3),
        (1_000_000_000, 1),
        (-5, 2),
        (i64::MIN, -1),
        (1_000_000_000_000_000_001, -1_000_000_000_000_000_000),
    ] {
        pairs.push((BigInt::from(x), BigInt::from(y)));
    }
    // Divisors near a normalization boundary can overestimate a quotient
    // digit by two. Also exercise prefixes shorter than the divisor.
    let base = BigInt::from(1_000_000_000u64);
    for leading in [1u64, 2, 499_999_999, 500_000_000, 999_999_999] {
        let divisor = BigInt::from(leading) * &base + (&base - 1u8);
        for offset in [-1, 0, 1] {
            let dividend = &divisor * (&base - 1u8) + BigInt::from(offset);
            pairs.push((dividend.clone(), divisor.clone()));
            pairs.push((-dividend, -divisor.clone()));
        }
        pairs.push((divisor.clone(), &divisor * &base));
    }
    let mut state = 0xd52a5b0468ad0ce3u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        BigInt::from(state as i64)
    };
    for i in 0..24 {
        let a = (next() << (i * 13usize)) + next();
        let b = (next() << (i * 3usize)) + next();
        pairs.push((a, b));
    }
    let mut values = Vec::new();
    let mut expected = Vec::new();
    for (a, b) in pairs {
        values.push(format!("(\"{a}\",\"{b}\")"));
        let (q, r) = if b == BigInt::from(0) {
            ("zero".to_string(), "zero".to_string())
        } else {
            ((&a / &b).to_string(), (&a % &b).to_string())
        };
        expected.push(format!(
            "(\"{}\", \"{}\", \"{}\", \"{q}\", \"{r}\", {})",
            &a + &b,
            &a - &b,
            &a * &b,
            a.cmp(&b) as i32
        ));
    }
    let source = format!(
        "{}\nmain :: () => map(calculate, [{}]);",
        include_str!("fixtures/bigint_math.eidos"),
        values.join(",")
    );
    agrees(&source, &format!("[{}]", expected.join(", ")));
}

#[test]
fn bigint_casts_and_constant_evaluation_preserve_signed_minima() {
    agrees(
        r#"
    test :: i65 -> (Text,Option(i65),Option(u7),u7,i7) {
        (v) => {
            x := BigInt.fromInt(v);
            (BigInt.toText(x), BigInt.checkedCast(x), BigInt.checkedCast(x), BigInt.saturatingCast(x), BigInt.wrapCast(x))
        }
    }
    main :: () => (test(-18446744073709551616), test(16777215), @eval(test(-3)),test(0));"#,
        r#"(("-18446744073709551616", Some(-18446744073709551616), None, 0, 0), ("16777215", Some(16777215), None, 127, -1), ("-3", Some(-3), None, 0, -3), ("0", Some(0), Some(0), 0, 0))"#,
    );
}

#[test]
fn bigint_example_and_errors_are_portable() {
    agrees(
        include_str!("../examples/bigint.eidos"),
        r#"Ok(("10000000000000000000200000000000000000001", Ok(("3333333333333333333400000000000000000000", "1"))))"#,
    );
    agrees(
        r#"
    main :: () {
        x := BigInt.fromInt(-5);
        y := BigInt.fromInt(2);
        (map(BigInt.toText, BigInt.parse("-00000")), BigInt.parse(""), BigInt.parse("1+"), BigInt.parse("-"),
            map(BigInt.toText, BigInt.divide(x,y)),map(BigInt.toText, BigInt.remainder(x,y)),
            BigInt.isNegative(BigInt.negate(BigInt.zero())), BigInt.toText(BigInt.abs(x)))
    }"#,
        r#"(Ok("0"), Err(EmptyInput), Err(InvalidDigit(1)), Err(InvalidDigit(1)), Ok("-2"), Ok("-1"), false, "5")"#,
    );
    assert!(eidosc::check("main :: () => BigInt.Parts(true,[]);").is_err());
}

#[test]
fn bigint_roundtrip_at_the_maximum_fixed_width() {
    agrees(
        r#"
        high :: () -> u65535 { () => Int.maxValue() }
        low :: () -> i65535 { () => Int.minValue() }
        test :: a -> bool where ScalarInteger(a) {
            (x) => match {
                (Some(y)) => x == y,
                (None) => false,
            }(BigInt.checkedCast(BigInt.fromInt(x)))
        }
        main :: () => (test(high()), test(low()));
    "#,
        "(true, true)",
    );
}

#[test]
fn decimal_precision_and_integer_casts() {
    agrees(
        include_str!("fixtures/decimal_precision.eidos"),
        r#"(Ok("-0.00012"), Ok("-12000"), Ok("1000000"), Err(ZeroPrecision), Ok(-64), Err(Overflow))"#,
    );
    agrees(
        include_str!("fixtures/decimal_rounding.eidos"),
        r#"(Ok("-2.34"), Ok("-2.36"), Ok("-0.01"), Ok("0.00"), Err(Inexact), Ok("0.666666666666667"), Ok("-66.6"), Err(DivisionByZero))"#,
    );
    agrees(
        include_str!("../examples/decimal.eidos"),
        r#"(Ok("3.33"), Ok("-0.01"), Err(InvalidDigit(3)))"#,
    );
}

#[test]
fn decimal_large_scales_serialization_and_errors() {
    agrees(
        r#"
        test :: Text -> Text -> Result(Decimal.Error, (Text,Text,Text,Text,i32,usize,Text)) {
            (a,b) => {
                x := Decimal.parse(a)?;
                y := Decimal.parse(b)?;
                product := Decimal.multiply(x,y)?;
                Ok((serialize(Decimal.add(x,y)), serialize(Decimal.subtract(x,y)), serialize(product),
                    BigInt.toText(Decimal.coefficient(product)), Decimal.compare(x,y), Decimal.scale(product),
                    serialize(Decimal.abs(Decimal.negate(x)))))
            }
        }
        main :: () => (test("00010000000000000000000000000000.000", "-0.00000000000000000000000000010"),
            @eval(test("-0.00","0.0")),Decimal.parse(""), Decimal.parse("-"), Decimal.parse("2."),
            Decimal.parse(".1"), Decimal.parse("12海"), Decimal.parse("1..4"),
            Decimal.rescale(Decimal.fromInt(0), Int.maxValue(), Decimal.Exact));
    "#,
        r#"(Ok(("9999999999999999999999999999.99999999999999999999999999990", "10000000000000000000000000000.00000000000000000000000000010", "-1.00000000000000000000000000000000", "-100000000000000000000000000000000", 1, 32, "10000000000000000000000000000.000")), Ok(("0.00", "0.00", "0.000", "0", 0, 3, "0.00")), Err(EmptyInput), Err(InvalidDigit(1)), Err(InvalidDigit(2)), Err(InvalidDigit(0)), Err(InvalidDigit(2)), Err(InvalidDigit(2)), Err(ScaleOverflow))"#,
    );
}

#[test]
fn decimal_rounding_modes_match_signed_rational_oracle() {
    let cases = [
        (-21i32, 10),
        (-15, 10),
        (-5, 10),
        (0, 10),
        (5, 10),
        (15, 10),
        (25, 10),
        (9, -10),
        (-30, -10),
        (999, 10),
        (13, 7),
        (-33, -13),
    ];
    let mut expected = Vec::new();
    let mut inputs = Vec::new();
    for (n, d) in cases {
        inputs.push(format!("({n},{d})"));
        let q = n / d;
        let rem = (n % d).abs();
        let sign = n.signum() * d.signum();
        let mut row = Vec::new();
        for increment in [
            false,
            true,
            sign < 0,
            sign > 0,
            rem * 2 >= d.abs(),
            rem * 2 > d.abs(),
            rem * 2 > d.abs() || (rem * 2 == d.abs() && q % 2 != 0),
            false,
        ] {
            if row.len() == 7 && rem != 0 {
                row.push("Err(Inexact)".to_string());
                continue;
            }
            let value = if increment && rem != 0 { q + sign } else { q };
            row.push(format!("Ok(\"{value}\")"));
        }
        expected.push(format!("[{}]", row.join(", ")));
    }
    let mut source = r#"
        test :: (i32, i32) -> Array(Result(Decimal.Error,Text)) {
            ((a,b)) => {
                x := Decimal.fromInt(a);
                y := Decimal.fromInt(b);
                modes := [Decimal.TowardZero, Decimal.AwayFromZero, Decimal.Floor, Decimal.Ceiling,
                          Decimal.HalfUp, Decimal.HalfDown, Decimal.HalfEven, Decimal.Exact];
                map(mode => map(Decimal.toText,Decimal.divide(x,y,0,mode)), modes)
            }
        }
        main :: () => map(test, ["#
        .to_string();
    source.push_str(&inputs.join(","));
    source.push_str("]);");
    agrees(&source, &format!("[{}]", expected.join(", ")));
}

#[test]
fn combinators_propagate_effects_only_on_the_selected_branch() {
    agrees(
        include_str!("fixtures/option_result.eidos"),
        "12\n7\n4\n\"missing\"\n7\n(0, 12, None, Some(7), Err(\"missing\"), Ok(4), Ok(4), Err(\"missing\"), 4, 7)",
    );
    agrees(
        include_str!("../examples/traverse.eidos"),
        "1\n2\n3\n4\n5\n([1, 2], Cons(3, Cons(4, Nil)), Some(5), Err(\"missing\"), [6, 7])",
    );
    assert!(eidosc::check("main :: () => map(trace, [1,2]);").is_err());
    assert!(
        eidosc::check("f :: Array(i32) -> Array(i32) { (xs) => mapEffect(trace, xs) }").is_err()
    );
}

#[test]
fn combinators_preserve_error_order_and_transpose_nested_shapes() {
    agrees(
        r#"
        ok :: i32 -> Result(Text,i32) { (n) => Ok(n) }
        err :: Text -> Result(Text,i32) { (s) => Err(s) }
        none :: () -> Option(i32) { () => None }
        data :: () => (Option.zip(Some(1), Some("x")), Option.zipWith(fn(x,y) {x+y}, Some(1),none()),
            Result.zip(err("left"),err("right")), Result.zipWith(fn(x,y) {x+y}, ok(4), ok(5)),
            Option.transpose(Some(err("bad"))), Result.transpose(Option.toResult("bad",Some(none()))),
            Result.error(err("missing")), Result.toOption(err("missing")),
            Result.flatten(Ok(ok(3))), Option.flatten(Some(Some(4))),
            Option.isNone(none()), Option.isSome(none()), Result.isOk(ok(1)), Result.isErr(err("e")),
            Option.unwrapOr(5,none()), Result.unwrapOr(6,err("e")));
        main :: () => (data(),@eval(data()));
    "#,
        &{
            let expected = r#"(Some((1, "x")), None, Err("left"), Ok(9), Err("bad"), None, Some("missing"), None, Ok(3), Some(4), true, false, true, true, 5, 6)"#;
            format!("({expected}, {expected})")
        },
    );
}

#[test]
fn combinators_compose_with_question_mark_and_lazy_recovery() {
    agrees(
        r#"
        step :: i32 ->{IO} Option(i32) { (x) => Some(trace(x+1)) }
        test :: Option(i32) ->{IO} Result(Text,i32) {
            (input) => {
                x := Option.andThen(step, Option.filter(x => trace(x)>0,input));
                n := Option.toResultElse(fn() { trace("empty") },x)?;
                Result.andThen(fn(y) { Ok(trace(y+1)) },Ok(n))
            }
        }
        fallback :: Text ->{IO} Result(Text,i32) { (msg) => { message := trace(msg); Ok(0) } }
        main :: () => (test(Some(1)),test(Some(0)),Result.orElse(fallback,test(None)),
            Option.orElse(fn() { Some(trace(7)) },Some(5)));
    "#,
        "1\n2\n3\n0\n\"empty\"\n\"empty\"\n\"empty\"\n(Ok(3), Err(\"empty\"), Ok(0), Some(5))",
    );
}

#[test]
fn sequence_arrays_and_lists_agree_across_empty_and_unequal_inputs() {
    let row = format!("[{}]", ["true"; 21].join(", "));
    agrees(
        include_str!("fixtures/sequence.eidos"),
        &format!("({row}, {row}, {row})"),
    );
}

#[test]
fn sequence_stability_and_single_evaluation_order() {
    agrees(
        include_str!("../examples/sequence.eidos"),
        "(([3, 2], [1, 4, 1, 0]), [0, 3, 5, 6, 10, 11, 11], [(1, [3, 1, 1]), (0, [2, 4, 0])], [2, 4, 0, 3, 1, 1], [0, 1, 1, 2, 3, 4])",
    );
    agrees(
        include_str!("fixtures/sequence_effects.eidos"),
        "1\n2\n3\n1\n1\n2\n3\n1\n2\n3\n4\n4\n3\n2\n1\n1\n2\n3\n4\n1\n2\n3\n(([1, 2], [3, 4]), true, false, [2, 4, 1, 3], [-2, 3, -1, 4, 0], [(1, [1, 3]), (0, [2, 4])], [1, 2])",
    );
}

#[test]
fn sequence_nan_keys_and_duplicate_keys_do_not_lose_inputs() {
    agrees(
        r#"
        key :: i32 -> f64 {
            (0) => 0.0/0.0,
            (3) => 0.0/0.0,
            (2) => -0.0,
            (1) => 0.0,
            (_) => -1.0,
        }
        test :: () {
            xs := [0,1,2,3,4,1];
            (Array.sortBy(key,xs),map(match { ((_,items)) => items }, Array.groupBy(key,xs)))
        }
        main :: () => (test(), @eval(test()));
    "#,
        "(([4, 1, 2, 1, 0, 3], [[0], [1, 2, 1], [3], [4]]), ([4, 1, 2, 1, 0, 3], [[0], [1, 2, 1], [3], [4]]))",
    );
}

#[test]
fn sequence_sort_and_group_match_a_stable_host_reference() {
    let mut seed = 0x11f9075u32;
    let xs = (0..193i32)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed % 17) as i32 - 8, i)
        })
        .collect::<Vec<_>>();
    let mut groups: Vec<(i32, Vec<i32>)> = vec![];
    for &(key, index) in &xs {
        if let Some((_, items)) = groups.iter_mut().find(|(k, _)| *k == key) {
            items.push(index);
        } else {
            groups.push((key, vec![index]));
        }
    }
    let mut sorted = xs.clone();
    sorted.sort_by_key(|&(k, _)| k);
    let source = format!(
        r#"
        key :: (i32,i32) -> i32 {{ ((k,_)) => k }}
        main :: () {{
            xs := {xs:?};
            groups := Array.groupBy(key,xs);
            (Array.sortBy(key,xs),map(match {{ ((k,items)) => (k,map(match {{ ((_,i)) => i }},items)) }}, groups))
        }}
    "#
    );
    agrees(&source, &format!("({sorted:?}, {groups:?})"));
}

#[test]
fn text_replace_preserves_non_overlapping_utf8_and_argument_effects() {
    agrees(
        r#"
        compare :: Text -> Text -> Text -> bool {
            (p,r,s) => Text.replace(p,r,s) == Text.join(r,Text.split(p,s))
        }
        cases :: () => (compare("","",""),compare("", "0",""),compare("", "·","海🌱"),
            compare("a", "","aaaa"),compare("\0", "🪴","a\0x\0"),compare("海","海","海"),
            compare("aa","cc","aaa"),compare("ab","c","xx"),compare("🌱","蓝","🌱🌱海"));
        main :: () {
            s := Text.concat(["a","aaa","a"]);
            f := Text.replace("aa","b");
            (cases(), @eval(cases()), Text.replace(trace("a"),trace("b"),trace(s)), f(s), s)
        }
    "#,
        "\"a\"\n\"b\"\n\"aaaaa\"\n((true, true, true, true, true, true, true, true, true), (true, true, true, true, true, true, true, true, true), \"bbbbb\", \"bba\", \"aaaaa\")",
    );
    let source = format!(
        r#"main :: () => @eval(Text.replace("", "{}", "{}"));"#,
        "a".repeat(500),
        "b".repeat(500)
    );
    assert_eq!(eidosc::check(&source).unwrap_err().code, "E503");
    assert!(
        eidosc::check(r#"@noalloc f :: Text -> Text { (s) => Text.replace("a","b",s) }"#).is_err()
    );
}

#[test]
fn parser_errors_retain_farthest_position_and_labels_during_backtracking() {
    agrees(
        r#"
        parse :: (xs) => Parser.tryParseAll(Parser.tryMany(Parser.tryChoice(
            Parser.tryPair(Parser.tryToken(1),Parser.label("two",Parser.tryToken(2))),
            Parser.tryPair(Parser.tryToken(1),Parser.label("three",Parser.tryToken(3)))
        )),xs);
        main :: () => (parse([1,3,1,2]),parse([1,3,1,4]),@eval(parse([1,3,1,4])),
            parse([1]),parse([4]),Parser.tryRun(Parser.tryToken(2),[1],1),
            Parser.tryParseAll(Parser.tryChoice(Parser.tryToken(2),Parser.tryBind(Parser.tryToken(1),x=>Parser.tryToken(x+1))),[1,4]));
    "#,
        "(Ok([(1, 3), (1, 2)]), Err(At(3, Expected(\"two\"))), Err(At(3, Expected(\"two\"))), Err(At(1, Expected(\"two\"))), Err(At(0, TrailingInput)), Err(At(1, EndOfInput)), Err(At(1, UnexpectedToken)))",
    );
}

#[test]
fn parser_invalid_cursors_are_fatal_even_inside_choice_and_repetition() {
    agrees(
        r#"
        stuck :: (xs,i) => Ok((42,i));
        past :: (xs,i) => Ok((42,Array.size(xs)+1));
        back :: Array(i32) -> usize -> Result(Parser.Error,(i32,usize)) { (xs,i) => Ok((42,0)) }
        bad :: Array(i32) -> usize -> Result(Parser.Error,(i32,usize)) {
            (xs,i) => Err(Parser.At(i+7,Parser.UnexpectedToken))
        }
        main :: () => (
            Parser.tryRun(Parser.tryMany(stuck),[1],0),
            Parser.tryChoice(past,Parser.tryToken(1),[1],0),
            Parser.tryRun(back,[1],1),
            Parser.tryRun(bad,[1],0),
            Parser.tryRun(Parser.tryToken(1),[1],2),
            Parser.tryParseAll(Parser.tryMap(x=>x+2,Parser.tryBind(Parser.tryToken(2),x=>Parser.tryToken(x+1))),[2,3]),
            Parser.tryParseAll(Parser.fromOption("legacy",Parser.token(1)),[0]));
    "#,
        "(Err(At(0, NoProgress)), Err(At(0, InvalidCursor(2))), Err(At(1, InvalidCursor(0))), Err(At(0, InvalidCursor(7))), Err(At(2, InvalidPosition)), Ok(5), Err(At(0, Expected(\"legacy\"))))",
    );
    assert_eq!(
        eidosc::check("main :: () => Parser.tryParseAll(Parser.trySatisfy(x=>trace(x)>0),[3]);")
            .unwrap_err()
            .code,
        "E304"
    );
}

#[test]
fn collection_checked_keys_distinguish_nan_missing_and_signed_zero() {
    let program = CheckedProgram::analyze(
        r#"
        main :: () {
            m := Dict.insert(Dict.empty(),0.0,"ok");
            s := fold(Set.insert,Set.empty(),[1.0,2.0]);
            t := Dict.insert(Dict.empty(),3,true);
            (Dict.size(m),Set.size(s),Dict.size(t))
        }
    "#,
    )
    .unwrap();
    let warnings = program.warnings();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().all(|w| w.code == "W104"));
    assert!(warnings.iter().any(|w| w.message.contains("Set.tryInsert")));
    assert!(
        warnings
            .iter()
            .any(|w| w.message.contains("Dict.tryInsert"))
    );
    agrees(
        r#"
        main :: () {
            nan := 0.0 / 0.0;
            m := Result.unwrapOr(Dict.empty(), Dict.fromArray([(0.0,"first"),(-0.0,"second")]));
            s := Result.unwrapOr(Set.empty(), Set.fromArray([1.0,2.0]));
            ((Dict.tryGet(m,0.0), Dict.tryGet(m,1.0), Dict.tryGet(m,nan), Dict.size(m)),
             (Result.map(Dict.size,Dict.tryInsert(m,nan,"x")), Result.map(Dict.size,Dict.tryRemove(m,nan)),
              Result.map(Set.size,Set.tryInsert(s,nan)), Set.tryContains(s,nan), Result.map(Set.size,Set.tryRemove(s,nan))),
             (Result.map(Dict.size,Dict.fromArray([(1.0,3),(nan,4)])), Result.map(Set.size,Set.fromArray([nan])), Set.size(s)))
        }
    "#,
        r#"((Ok(Some("second")), Ok(None), Err(InvalidKey), 1), (Err(InvalidKey), Err(InvalidKey), Err(InvalidKey), Err(InvalidKey), Err(InvalidKey)), (Err(InvalidKey), Err(InvalidKey), 2))"#,
    );
}

#[test]
fn collection_ordered_operations_preserve_inputs_and_effect_order() {
    agrees(
        r#"
        main :: () {
            a := Result.unwrapOr(Dict.empty(), Dict.fromArray([(3,30),(1,10),(2,20)]));
            b := Result.unwrapOr(Dict.empty(), Dict.fromArray([(2,22),(4,44)]));
            c := Dict.unionWith(fn(x,y){ x-y },a,b);
            d := Dict.mapValues(fn(k,v){ trace(k)+v },a);
            l := Result.unwrapOr(Set.empty(), Set.fromArray([3,1,2,1]));
            r := Result.unwrapOr(Set.empty(), Set.fromArray([2,4]));
            both := Set.intersection(l,r);
            ((Dict.keys(c),Dict.values(c),Dict.values(Dict.unite(a,b)),Dict.values(d)),
             (Dict.entries(Dict.intersection(a,b)),Dict.keys(Dict.difference(a,b)),Dict.values(a)),
             (Set.toArray(Set.unite(l,r)),Set.toArray(both),Set.toArray(Set.difference(l,r)),
              Set.toArray(Set.symmetricDifference(l,r)),Set.isSubset(both,l),Set.isSubset(l,r),Set.toArray(l)))
        }
    "#,
        "1\n2\n3\n(([1, 2, 3, 4], [10, -2, 30, 44], [10, 22, 30, 44], [11, 22, 33]), ([(2, 20)], [1, 3], [10, 20, 30]), ([1, 2, 3, 4], [2], [1, 3], [1, 3, 4], true, false, [1, 2, 3]))",
    );
}

#[test]
fn collection_queue_and_list_indexing_agree_at_compile_time() {
    agrees(
        r#"
        sample :: () {
            q := Queue.enqueue(Queue.fromArray([1,2]),3);
            onlyBack := Queue.enqueue(Queue.enqueue(Queue.empty(),4),5);
            values := Queue.toArray(Queue.map(x=>x*2,q));
            xs := List.fromArray(values);
            ((Queue.isEmpty(q),Queue.peek(q),Queue.peek(onlyBack),Queue.toArray(q),values),
             (List.isEmpty(xs),Array.isEmpty(values),List.size(xs),List.get(xs,1),List.get(xs,3)))
        }
        main :: () => (sample(),@eval(sample()));
    "#,
        &format!(
            "({0}, {0})",
            "((false, Some(1), Some(4), [1, 2, 3], [2, 4, 6]), (false, false, 3, Some(4), None))"
        ),
    );
}

#[test]
fn collection_graph_operations_check_generations_and_keep_snapshot_edges() {
    agrees(
        r#"
        main :: () {
            (g1,a) := Graph.insert(Graph.empty(),1);
            (g2,b) := Graph.insert(g1,2);
            (g3,c) := Graph.insert(g2,3);
            g := Graph.connect(Graph.connect(Graph.connect(g3,a,b),a,c),c,c);
            (g4,d) := Graph.insert(Graph.remove(g,b),4);
            changed := Graph.update(Graph.update(Graph.connect(g4,a,d),b,99),c,33);
            cut := Graph.disconnect(Graph.disconnect(changed,a,b),a,c);
            flipped := Graph.transpose(cut);
            ((Graph.size(g),Graph.get(g,c),Graph.contains(g,b),Graph.hasEdge(g,a,c)),
             (Graph.nodes(cut) == [a,d,c],Graph.contains(cut,b),Graph.get(cut,d),Graph.get(cut,c),Graph.hasEdge(cut,a,d)),
             (Graph.edges(cut) == [(a,d),(c,c)], Graph.hasEdge(flipped,d,a),Graph.hasEdge(flipped,a,d),
              Graph.foldLeft(fn(n,id,v){ n+v },0,flipped)))
        }
    "#,
        "((3, Some(3), true, true), (true, false, Some(4), Some(33), true), (true, true, false, 38))",
    );
}

#[test]
fn collection_hash_collisions_update_one_key_and_retain_old_versions() {
    agrees(
        r#"
        fixed :: Text -> u64 { (_) => 7 }
        sample :: () {
            a := HashMap.tryInsert(HashMap.withHasher(fixed),"a",1)?;
            b := HashMap.tryInsert(a,"b",2)?;
            c := HashMap.tryInsert(b,"a",3)?;
            d := HashMap.tryRemove(c,"b")?;
            e := HashMap.tryRemove(d,"missing")?;
            normal := HashMap.fromArray([("a",3),("b",2)])?;
            l := HashSet.tryInsert(HashSet.withHasher(fixed),"a")?;
            r := HashSet.tryInsert(l,"b")?;
            t := HashSet.fromArray(["b","a","b"])?;
            u := HashSet.tryRemove(r,"a")?;
            Ok(((HashMap.size(b),HashMap.get(b,"a"),HashMap.get(c,"a"),HashMap.get(c,"b")),
                (HashMap.size(e),HashMap.get(e,"b"),HashMap.equal(c,normal)),
                (HashSet.size(t),HashSet.equal(r,t),HashSet.toArray(u),HashSet.contains(l,"b"))))
        }
        main :: () => (sample(),@eval(sample()));
    "#,
        &format!(
            "({0}, {0})",
            r#"Ok(((2, Some(1), Some(3), Some(2)), (1, None, true), (2, true, ["b"], false)))"#
        ),
    );
}

#[test]
fn collection_hash_signed_zero_nan_and_high_bits() {
    agrees(
        r#"
        wide :: u257 -> u257 { (x) => x }
        high :: u64 -> u64 { (x) => x }
        sample :: () {
            zeros := HashSet.fromArray([-0.0,0.0])?;
            huge := Int.shiftLeft(wide(1),256);
            values := HashMap.fromArray([(wide(1),2),(huge,3),(wide(0),4)])?;
            sign := HashMap.fromArray([(high(0),1),(high(9223372036854775808),2),(high(1),3)])?;
            rest := HashMap.tryRemove(sign,high(0))?;
            nan := 0.0 / 0.0;
            Ok(((HashSet.size(zeros),HashSet.tryContains(zeros,nan),Result.map(HashSet.size,HashSet.tryInsert(zeros,nan))),
                (HashMap.size(values),HashMap.get(values,huge),HashMap.get(values,wide(1))),
                (HashMap.size(rest),HashMap.get(rest,high(9223372036854775808)),HashMap.get(rest,high(0)))))
        }
        main :: () => sample();
    "#,
        "Ok(((1, Err(InvalidKey), Err(InvalidKey)), (3, Some(3), Some(2)), (2, Some(2), None)))",
    );
}

#[test]
fn collection_hash_randomized_operations_match_independent_map() {
    let mut seed = 79_u32;
    let mut model = std::collections::BTreeMap::new();
    let mut steps = Vec::new();
    for i in 0..480 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let key = ((seed >> 16) % 111) as i32 - 55;
        if seed.is_multiple_of(3) {
            model.remove(&key);
            steps.push(format!("({key},None)"));
        } else {
            model.insert(key, i);
            steps.push(format!("({key},Some({i}))"));
        }
    }
    let expected = model.into_iter().collect::<Vec<_>>();
    let source = format!(
        r#"
        update :: HashMap.Map(i32,i32) -> (i32,Option(i32)) -> Result(Dict.KeyError,HashMap.Map(i32,i32)) {{
            (table,(k,Some(v))) => HashMap.tryInsert(table,k,v),
            (table,(k,None)) => HashMap.tryRemove(table,k),
        }}
        main :: () {{
            items := [{}];
            table := Array.tryFold(update,HashMap.empty(),items)?;
            colliding := Array.tryFold(update,HashMap.withHasher(x=>Int.bitAnd(hash(x),7)),items)?;
            Ok((HashMap.equal(table,colliding),HashMap.size(table),Array.sortBy(match {{ ((k,_))=>k, }},HashMap.entries(table))))
        }}
    "#,
        steps.join(",")
    );
    agrees(
        &source,
        &format!("Ok((true, {}, {expected:?}))", expected.len()),
    );
}

#[test]
fn collection_hash_set_operations_and_sorted_search_boundaries() {
    agrees(
        r#"
        constant :: i32 -> u64 { (x) => 0 }
        sample :: () {
            a := Array.tryFold(HashSet.tryInsert, HashSet.withHasher(constant), [3,2,1,1])?;
            b := HashSet.fromArray([2,4])?;
            c := HashSet.unite(a,b);
            sorted := Array.sort([1,4,2,2,0]);
            nan := 0.0/0.0;
            Ok(((Array.sort(HashSet.toArray(c)),Array.sort(HashSet.toArray(HashSet.symmetricDifference(a,b))),
                HashSet.isSubset(b,c),HashSet.toArray(HashSet.intersection(a,b))),
                (Array.distinct([3,1,3,2,1]),Array.distinct([1.0,nan]),Array.reverse(sorted)),
                (Array.lowerBound(2,sorted),Array.upperBound(2,sorted),Array.binarySearch(2,sorted),
                Array.binarySearch(3,sorted),Array.lowerBound(nan,[1.0,nan]),Array.upperBound(nan,[1.0,nan]))))
        }
        main :: () => sample();
    "#,
        "Ok((([1, 2, 3, 4], [1, 3, 4], true, [2]), (Ok([3, 1, 2]), Err(InvalidKey), [4, 2, 2, 1, 0]), (2, 4, Some(2), None, 1, 2)))",
    );
}

#[test]
fn collection_integer_algorithms_preserve_checked_and_wrapping_rules() {
    agrees(
        r#"
        bit :: i1 -> i1 { (x) => x }
        small :: i7 -> i7 { (x) => x }
        wide :: u257 -> u257 { (x) => x }
        sample :: () => (
            (Int.gcd(-24,18),Int.gcd(small(-64),small(-1)),Int.gcd(small(-64),small(0)),Int.gcd(0,0)),
            (Int.lcm(-12,15),Int.lcm(small(33),small(2)),Int.lcm(0,0),Int.checkedAbs(small(-64))),
            (Int.pow(small(4),3),Int.checkedPow(small(4),3),Int.checkedPow(small(-4),3),Int.checkedPow(0,0)),
            (Int.checkedPow(bit(-1),3),Int.checkedPow(bit(-1),2),Int.checkedPow(bit(0),1),Int.checkedPow(bit(0),0)),
            (Int.sqrt(-1),Int.sqrt(0),Int.sqrt(15),Int.sqrt(16),Int.sqrt(Int.shiftLeft(wide(1),256))),
            (Ord.clamp(0,2,8),Ord.clamp(3,2,1),Ord.min(2,3),Ord.max(2,3)));
        main :: () => (sample(),@eval(sample()));
    "#,
        &format!(
            "({0}, {0})",
            "((Some(6), Some(1), None, Some(0)), (Some(60), None, Some(0), None), (-64, None, Some(-64), Some(1)), (Some(-1), None, Some(0), None), (None, Some(0), Some(3), Some(4), Some(340282366920938463463374607431768211456)), (Some(2), None, 2, 3))"
        ),
    );
}

#[test]
fn collection_integer_square_roots_match_host_across_boundaries() {
    let values = (0..=255_u128).chain([u64::MAX as u128, 1_u128 << 127, u128::MAX - 1, u128::MAX]);
    let mut inputs = vec![];
    let mut expected = vec![];
    for x in values {
        inputs.push(x.to_string());
        expected.push(format!("Some({})", x.isqrt()));
    }
    let source = format!(
        r#"
        roots :: Array(u128) -> Array(Option(u128)) {{ (xs) => map(Int.sqrt, xs) }}
        tiny :: u1 -> Option(u1) {{ (x) => Int.sqrt(x) }}
        main :: () => (tiny(0),tiny(1),roots([{}]));
    "#,
        inputs.join(",")
    );
    agrees(
        &source,
        &format!("(Some(0), Some(1), [{}])", expected.join(", ")),
    );
}

#[test]
fn path_lexical_rules_are_independent_of_host_platform() {
    agrees(
        r#"
        sample :: () => (
            (Path.normalize(Path.Posix,"/a/../../b//./c/"),Path.join(Path.Posix,"a/b","../../.."),
             Path.join(Path.Posix,"base","/other"),Path.normalize(Path.Posix,"")),
            (Path.fileName(Path.Windows,"C:\\资料/天气.csv"),Path.parent(Path.Windows,"C:\\资料/天气.csv"),
             Path.extension(Path.Posix,".gitignore"),Path.extension(Path.Posix,"archive.tar.gz")),
            (Path.isAbsolute(Path.Windows,"C:file"),Path.isAbsolute(Path.Windows,"C:/file"),
             Path.isAbsolute(Path.Windows,"\\file"),Path.isAbsolute(Path.Posix,"C:/file")),
            (Path.join(Path.Windows,"C:/base/a","../b"),Path.join(Path.Windows,"C:/a","/b"),
             Path.join(Path.Windows,"C:/a","D:other"),Path.normalize(Path.Windows,"C:foo\\..\\bar")));
        main :: () => (sample(),@eval(sample()));
    "#,
        &format!(
            "({0}, {0})",
            r#"((Ok("/b/c"), Ok(".."), Ok("/other"), Ok(".")), (Ok(Some("天气.csv")), Ok(Some("C:\\资料")), Ok(None), Ok(Some("gz"))), (Ok(false), Ok(true), Ok(false), Ok(false)), (Ok("C:\\base\\b"), Ok("C:\\b"), Ok("D:other"), Ok("C:bar")))"#
        ),
    );
}

#[test]
fn path_share_roots_and_invalid_input_are_explicit() {
    agrees(
        r#"
        main :: () => (
            (Path.normalize(Path.Windows,"//host/share/../../a"),Path.parent(Path.Windows,"//host/share/"),
             Path.join(Path.Windows,"//host/share/a","/b"),Path.fileName(Path.Posix,"/")),
            (Path.normalize(Path.Windows,"//host"),Path.normalize(Path.Windows,"//?/C:/file"),
             Path.normalize(Path.Posix,"bad\0name"),Path.normalize(Path.Windows,"9:/x"),
             Path.normalize(Path.Windows,"//host/share/a:b")));
    "#,
        r#"((Ok("\\\\host\\share\\a"), Ok(None), Ok("\\\\host\\share\\b"), Ok(None)), (Err(InvalidShare), Err(DevicePath), Err(InvalidPath), Err(InvalidPath), Err(InvalidPath)))"#,
    );
}
