use eidosc::{check, signature};
#[path = "support/inference.rs"]
mod inference;
fn ok(s: &str) {
    check(s).unwrap_or_else(|e| panic!("{}", e.render("test", s)));
    inference::compare(s, None);
}
fn bad(s: &str, code: &str) {
    assert_eq!(check(s).unwrap_err().code, code, "{s}");
    inference::compare(s, Some(code));
}
#[test]
fn record_updates_require_a_visible_single_constructor_and_named_fields() {
    let record = "Box :: union(a) { Box(value: a) } main :: () => Box(true) with";
    for (edits, code) in [
        ("{}", "E001"),
        ("{ value = true, value = false }", "E001"),
        ("{ unknown = false }", "E101"),
        ("{ value = 2 }", "E202"),
    ] {
        bad(&format!("{record} {edits};"), code);
    }
    bad(
        "Flag :: union { On(x: i32), Off } main :: () => On(2) with { x = 1 };",
        "E101",
    );
    bad(
        "Lib :: module { pub Key :: opaque union { Key(secret: i32) }
         pub key :: () -> Key { () => Key(11) } }
         main :: () => Lib.key() with { secret = 0 };",
        "E401",
    );
    ok(
        "Lib :: module { pub Key :: opaque union { Key(secret: i32) }
        pub key :: () -> Key { () => Key(11) with { secret = 0 } } }
        main :: () => Lib.key();",
    );
    ok("with :: (x) => x; main :: () => with(42);");
}
#[test]
fn core() {
    ok("add :: i32 -> i32 -> i32 { (x,y) => x+y } main :: () => add(1)(2);");
    ok("main :: () { (lo,hi) := (1,3); [lo,hi].map(x => x * 2).map(add(1)) } add :: (x,y) => x+y;");
    bad("x :: (z) => z(z);", "E202");
    bad("f :: match { (Cons(x,_)) => x }", "E102");
    bad("f :: match { (x,y) => x, (x) => x }", "E101");
    bad("f :: (x,x) => x;", "E103");
    bad("f :: i32 -> i32 { (x) => trace(x) }", "E304");
    bad("f :: (x) => map(trace, x);", "E304");
    bad("f :: (a,b) -> b { (x,y) => y }", "E101");
    bad(
        "f :: (a,b) -> b { ((x,y)) => y } main :: () => f(1,2);",
        "E202",
    );
}
#[test]
fn examples() {
    for source in [
        include_str!("../README.md"),
        include_str!("../design/language.md"),
        include_str!("../design/native.md"),
    ] {
        let mut all = String::new();
        for part in source.split("```text").skip(1) {
            let snippet = part.split("```").next().unwrap().trim();
            if !snippet.starts_with("T ::=") {
                all.push_str(snippet);
                all.push('\n')
            }
        }
        ok(&all)
    }
}
#[test]
fn quantified_types_do_not_escape_into_the_surrounding_scope() {
    let prelude = "both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1),f(true)) }";
    for body in [
        "bad :: (x) => both(y => x);",
        "bad :: (f) => both(f);",
        "bad :: (x) => both(y => { z := x(y); y });",
        "bad :: (x) => both(y => { z := (y,x); x });",
    ] {
        bad(&format!("{prelude} {body}"), "E303");
    }
    for binder in ["a,a", "Type", "i32"] {
        bad(
            &format!("bad :: (forall {binder}. a -> a) -> bool {{ (_) => true }}"),
            "E301",
        );
    }
    ok(&format!(
        "{prelude} forward :: (forall x. x -> x) -> (i32,bool) {{ (f) => both(f) }}"
    ));
}
#[path = "support/kinds.rs"]
mod kinds;

#[test]
fn higher_kind_equations_preserve_domains_and_reject_cycles() {
    let defs = kinds::PROGRAM;
    ok(defs);
    assert_eq!(
        eidosc::interpret(defs, "main").unwrap().trim(),
        "(true, Some(7), Higher(Wrap(Some(1))))"
    );
    for src in kinds::REJECTED {
        bad(src, "E301");
    }
}
#[test]
fn generics() {
    let s = "add :: i32 -> i32 -> i32 { (x,y) => x+y } calibrate :: (n, xs) => xs.map(add(n));";
    assert!(signature(s, "calibrate").unwrap().contains("i32"));
    ok(
        "id :: (x) => x; both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1), f(true)) } main :: () => both(id);",
    );
    bad(
        "both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1), f(true)) } main :: () => both(fn(x) {x+1});",
        "E303",
    );
    bad("impl Functor(i32) {}", "E301");
    bad(
        "@derive(Functor) Sink :: union(a){ Sink(a -> i32) }",
        "E501",
    );
}

#[test]
fn conditional_instances_propagate_prerequisites() {
    let defs = "
        Wrap :: union(a) { Wrap(a) }
        Measure :: protocol(a: Type) { measure: a -> i32; }
        impl Measure(i32) { measure :: (x) => x; }
        impl Measure(Wrap(t)) where Measure(t) {
            measure :: match { (Wrap(x)) => measure(x) }
        }
    ";
    let valid = format!("{defs} main :: () => measure(Wrap(Wrap(42)));");
    ok(&valid);
    assert_eq!(eidosc::interpret(&valid, "main").unwrap().trim(), "42");
    let generic = format!("{defs} apply :: (x) => measure(Wrap(x));");
    assert!(
        signature(&generic, "apply")
            .unwrap()
            .contains("where Measure(")
    );
    bad(
        &format!("{defs} main :: () => measure(Wrap(true));"),
        "E303",
    );
    bad(
        "Measure :: protocol(a: Type) { measure: a -> i32; }
         impl Measure(bool) where Measure(bool) { measure :: (_) => 1; }",
        "E303",
    );
    bad("f :: a -> a where Missing(a) { (x) => x }", "E303");
}

#[test]
fn comparisons_preserve_the_result_type_after_instantiation() {
    let same = "same :: (x,y) => x==y;";
    assert!(
        signature(same, "same")
            .unwrap()
            .contains("where Equatable(")
    );
    for src in [
        "id :: (x) => x; main :: () => same(id,id);",
        "id :: (x) => x; main :: () => same(Some([id]),Some([id]));",
        "bad :: Simd(i32,4) -> bool { (v) => same(v,v) }",
        "main :: () { cmp := fn(x,y) { x==y }; id := x => x; cmp(id,id) }",
        "Bad :: union(a) { Bad(a -> a) } Wrap :: union(f,a) { Wrap(f(a)) }
         bad :: Wrap(Bad,i32) -> bool { (x) => same(x,x) }",
        "less :: (x,y) => x<y; main :: () => less([1],[2]);",
        "main :: () => (1,2) >= (3,4);",
        "main :: () => Some(1) > Some(2);",
        "bad :: Mask(4) -> bool { (x) => x <= x }",
    ] {
        bad(&format!("{same} {src}"), "E202")
    }
    bad("same :: a -> a -> bool { (x,y) => x==y }", "E303");
    // The growing argument is phantom. Its equality proof is finite.
    ok("Nest :: union(a) { Empty, More(Nest(Array(a))) }
         test :: Nest(i32) -> bool { (v) => v == v }");
    // A higher-kinded field may require a different obligation at each depth.
    bad(
        "Nest :: union(f,a) { Empty, More(f(a), Nest(f,f(a))) }
         test :: Nest(f,i32) -> bool { (v) => v == v }",
        "E303",
    );
    ok("same :: a -> a -> bool where Equatable(a) { (x,y) => x==y }
        eq :: Array(a) -> Array(a) -> bool where StructuralEq(a) { (x,y) => same(x,y) }
        before :: a -> a -> bool where Ordered(a) { (x,y) => x < y || same(x,y) }
        both :: Simd(i32,4) -> (Mask(4),bool) { (v) => (v == v, eq([v],[v])) }");
}

#[test]
fn recursive_groups_publish_constraints_and_types_together() {
    for (op, bound, invalid) in [("x == x", "Equatable", "id"), ("x + x", "Num", "true")] {
        let group = format!(
            "a :: match {{ (x,true) => {op}, (x,false) => b(x,true) }}
            b :: (x,y) => c(x,y); c :: (x,y) => a(x,y); id :: (x) => x;"
        );
        for name in ["a", "b", "c"] {
            assert!(signature(&group, name).unwrap().contains(bound));
            let src = format!("{group} main :: () => {name}({invalid},true);");
            assert!(check(&src).is_err(), "{src}");
        }
        let valid = format!("{group} main :: () => (a(2,true), b(4,false), c(6,true));");
        ok(&valid);
    }
    ok("a :: i64 -> i64 { (x) => b(1) } b :: (x) => a(x);");
    bad(
        "a :: match { (x,true) => x == x, (x,false) => b(x,true) }
         b :: a -> bool -> bool { (x,y) => a(x,y) }",
        "E303",
    );
}

#[test]
fn callback_tokens_keep_effects_and_scoped_captures_out_of_the_abi() {
    for s in [
        "extern \"C\" bad: (i32 -> i32) ->{FFI} bool;",
        "extern \"C\" bad: Callback(a -> a) ->{FFI} bool;",
        "extern \"C\" bad: Callback(i32 ->{e} i32) ->{FFI} bool;",
        "extern \"C\" bad: Callback(i32) ->{FFI} bool;",
    ] {
        bad(s, "E401");
    }
    bad(
        "f :: Callback(i32 ->{IO} i32) ->{FFI} Option(i32) { (k) => Callback.invoke(k, 0) }",
        "E304",
    );
    bad(
        "f :: Callback(i32 -> i32) -> bool { (k) => Callback.unregister(k) }",
        "E304",
    );
    bad(
        r#"main :: () => File.withRead("path",file => Callback.register(fn() { File.readText(file) }));"#,
        "E402",
    );
    assert!(check("main :: () => @eval(Callback.register(x => x+1));").is_err());
}

#[test]
fn instance_dependencies_decrease_only_on_recursive_edges() {
    let defs = "
        Boxed :: union(a) { Boxed(a) }
        Duo :: union(a,b) { Duo(a,b) }
        P :: protocol(a: Type) { p: a -> i32; }
        Q :: protocol(a: Type) { q: a -> i32; }";
    for rule in [
        "impl P(Boxed(a)) where P(Boxed(Boxed(a))) { p :: (_) => 1; }",
        "impl P(bool) where Q(x) { p :: (_) => 1; }",
        "impl P(Boxed(t)) where Q(Boxed(t)) { p :: (_) => 1; }
         impl Q(Boxed(t)) where P(Boxed(t)) { q :: (_) => 2; }",
        "impl P(Duo(a,Boxed(b))) where P(Duo(a,a)) { p :: (_) => 1; }",
    ] {
        bad(&format!("{defs} {rule}"), "E303");
    }
    ok(&format!(
        "{defs} impl P(bool) {{ p :: (_) => 1; }}
        impl P(i32) where P(bool) {{ p :: (_) => p(true); }}
        impl P(Boxed(a)) where P(a) {{ p :: match {{ (Boxed(x)) => p(x) }} }}
        main :: () => p(Boxed(Boxed(2)));"
    ));
}

#[test]
fn checking_a_rank_two_argument_cannot_default_earlier_literals() {
    ok(
        "both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1),f(true)) }
        id :: (x) => x;
        small :: () -> (u8,(i32,bool)) { () => (255,both(id)) }
        wide :: () -> (u64,(i32,bool)) { () => (18446744073709551615,both(id)) }",
    );
    bad(
        "both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1),f(true)) }
        id :: (x) => x; bad :: () -> (u8,(i32,bool)) { () => (256,both(id)) }",
        "E202",
    );
}

#[test]
fn nominal_declarations_cannot_be_mistaken_for_quantified_variables() {
    for src in [
        "a :: union { A } main :: () => A;",
        "a :: union { A(i32) } main :: () => A(1);",
        "a :: opaque union { A(i32) }",
        "a :: protocol(t: Type) { run: t -> i32; }",
        "a :: module { pub V :: union { V } }",
        "a :: opaque (x) => x;",
    ] {
        let error = check(src).unwrap_err();
        assert_eq!(error.code, "E001", "{src}");
        if !src.contains("opaque (") {
            assert_eq!(error.at, 0);
        }
    }
    let src = include_str!("../examples/reflection.eidos").replace("\nExpr ::", "axpr ::");
    bad(&src, "E001");
    bad(
        "P :: protocol(t: Type) { run: t -> t; } impl P(i32) { run :: macro Syntax(Expr) -> Syntax(Expr) { (x) => x } }",
        "E001",
    );
    ok("A :: union(a) { A(a) } id :: a -> a { (x) => x } main :: () => id(A(42));");
}

#[test]
fn method_constraints_check_only_selected_static_methods_but_every_dynamic_slot() {
    let declarations = r#"
        Box :: union(a) { Box(a) }
        Metric :: protocol(a:Type) { measure:a->i32; }
        impl Metric(Box(a)) where Num(a) { measure :: (_) => 42; }
        Readable :: protocol(t:Type) { read:t->i32 where Metric(t); plain:t->bool; }
        impl Readable(Box(a)) { read :: (x) => measure(x); plain :: (_) => true; }
    "#;
    ok(&format!("{declarations} main :: () => plain(Box(true));"));
    for src in [
        "main :: () => read(Box(true));",
        "main :: () => plain(@pack(Readable,Box(true)));",
        "main :: () { f := read; f(Box(true)) }",
        "pass :: (v)=>read(v); transfer :: (v)=>pass(v); main :: () => transfer(Box(true));",
        "pass :: (v)=>(read(v),measure(v)); main :: () => pass(@pack(Readable,Box(1)));",
        "pass :: (v)=>@pack(Readable,v); main :: () => read(pass(Box(true)));",
        "pass :: t -> i32 where Readable(t) { (x)=>read(x) }",
    ] {
        bad(&format!("{declarations} {src}"), "E303");
    }
}

#[test]
fn method_constraints_respect_kinds_visibility_and_distinct_parameter_scopes() {
    ok(
        "P :: protocol(t:Type) { copyMap: t -> (a -> b) -> f(a) -> f(b) where Functor(f); }
        impl P(bool) { copyMap :: (_,k,xs)=> map(k,xs); }
        main :: () => copyMap(true,x => x+1,[2,3]);",
    );
    ok(
        "P :: protocol(t:Type) { useIt: t -> (forall t. t -> t) -> i32; }
        impl P(bool) { useIt :: bool -> (forall b. b -> b) -> i32 { (_,f)=>f(42) } }
        main :: () => useIt(true,x=>x);",
    );
    ok("Lib :: module { pub Index :: union { Key(i32) } pub P :: protocol(t:Type) { get:t->Index where Num(t); } }
        impl Lib.P(i32) { get :: (x)=> Lib.Key(x+x); } main :: () => Lib.get(21);");
    bad(
        "M :: module { Secret :: protocol(t:Type){ get:t->i32; }
        pub P :: protocol(t:Type) { useIt: t -> i32 where Secret(t); } }",
        "E401",
    );
    for src in [
        "P :: protocol(a:Type) { p: a -> b -> b where Num(c); }",
        "P :: protocol(a:Type) { p: a -> b -> b; } impl P(bool) { p :: bool -> x -> x where Num(x) { (_,x) => x+x } }",
        "P :: protocol(a:Type) { p: a -> b -> b; } impl P(bool) { p :: bool -> i32 -> i32 { (_,x) => x } }",
        "P :: protocol(a:Type) { p: a -> b -> b where Num(b); } impl P(bool) { p :: (_,x)=>x+x; } main :: () => p(true,false);",
    ] {
        bad(src, "E303");
    }
}

#[test]
fn quantified_callback_effects_follow_subset_and_union_for_every_io_ffi_pair() {
    // Index bits encode independent effects. Derive the expected subset
    // and union without using the compiler's effect-row operations.
    let rows = ["", "{IO}", "{FFI}", "{IO,FFI}"];
    for (a, left) in rows.iter().enumerate() {
        for (b, right) in rows.iter().enumerate() {
            let definitions = format!("
                first :: t ->{left} t {{ (x) => x }}
                second :: t ->{right} t {{ (x) => x }}
                consume :: (forall b. b ->{right} b) ->{{IO,FFI}} (i32,bool) {{
                    (f) => (f(42),f(true))
                }}
                accept :: ((forall a. a ->{left} a) ->{{IO,FFI}} (i32,bool)) ->{{IO,FFI}} (i32,bool) {{
                    (consumer) => consumer(x=>x)
                }}
                both :: (forall a. a ->{{e}} a) -> (forall b. b ->{{e}} b) ->{{e}} (i32,bool) {{
                    (f,g) => (f(42),g(true))
                }}");
            for call in ["consume(first)", "accept(consume)"] {
                let source = format!("{definitions} main :: () => {call};");
                if a & b == a {
                    ok(&source);
                } else {
                    bad(&source, "E303");
                }
            }
            let bound = |row: &str, call: &str| {
                format!("{definitions} main :: () ->{row} (i32,bool) {{ () => {call} }}")
            };
            for call in ["both(first,second)", "both(first)(second)"] {
                ok(&bound(rows[a | b], call));
                if a | b != a {
                    bad(&bound(left, call), "E304");
                }
            }
        }
    }
}

#[test]
fn nested_quantifiers_preserve_variance_and_reject_escaping_witnesses() {
    let source = include_str!("fixtures/ranked_effects.eidos")
        .split("main ::")
        .next()
        .unwrap();
    for call in [
        "loggedUse(reader)",
        "loggedUse(choose(true))",
        "loggedUse(choose(false))",
    ] {
        bad(&format!("{source} main :: () => {call};"), "E303");
    }
    let reversed = source
        .replace("b -> b", "b ->{IO} b")
        .replace("x ->{IO} x", "x -> x");
    bad(&format!("{reversed} main :: () => pass(run);"), "E303");
    for body in ["id(42)", "Some(value)", "id([value])"] {
        bad(
            &format!("{source} main :: () => run(fn(id,value){{{body}}});"),
            "E303",
        );
    }
    bad(
        &format!("{source} main :: () -> i32 {{ () => pureUse(logger) }}"),
        "E304",
    );
}

#[test]
fn contextual_quantifiers_preserve_effect_and_escape_checks() {
    let consume = "go :: ((forall a. a->a) -> (i32,bool)) -> (i32,bool) { (k) => k(x=>x) }";
    bad(
        &format!("{consume} main :: () => go(fn(f){{(f(true),f(42))}});"),
        "E202",
    );
    bad(
        &format!("{consume} main :: () => go(fn(f){{(f(42),trace(f(true)))}});"),
        "E304",
    );
    bad(
        &format!("{consume} bad :: (x)=>go(fn(f){{(f(x),f(x))}});"),
        "E202",
    );
    bad(
        "go :: (forall b. (forall a. a->a) -> b -> b) -> (i32,bool) {
            (k) => (k(x=>x,42),k(x=>x,true))
        }
        main :: () => go(fn(f,x){f(1)});",
        "E303",
    );
}

#[test]
fn local_universal_annotations_check_literals_and_captures_before_any_use() {
    for src in [
        "main :: () { k : (forall a. a->a) = x=>1; 42 }",
        "main :: () { k : (forall a. a->a) = x=>x+x; k(1) }",
        "main :: () { k : (forall a. a->a) = x=>trace(x); k(1) }",
        "bad :: (x) { k : (forall a. a->a) = y=>x; k(1) }",
        "Store :: union { Store((forall a. a->a)) } main :: () => Store(x=>1);",
        "Store :: union { Store((forall a. a->a)) } bad :: (y) => Store(x=>y);",
    ] {
        bad(src, "E303");
    }
}

#[test]
fn quantified_tuple_components_still_reject_restricted_functions_and_escapes() {
    let prelude = "apply :: ((forall a. a->a),i32) -> (i32,bool) { ((k,n))=>(k(n),k(true)) }";
    for src in [
        "bad :: (y) => apply((x=>y,42));",
        "bad :: () => apply((x=>42,42));",
        "bad :: () => apply((x=>trace(x),42));",
        "bad :: (y) { (k,n) : ((forall a. a->a),i32) = (x=>y,42); k(n) }",
        "bad :: (y) { v := (x=>y,42); (k,n) : ((forall a.a->a),i32) = v; k(n) }",
        "bad :: (y) { v := (x=>y,42); apply(v) }",
        "bad :: () { v := (x=>x+x,42); (k,n) : ((forall a.a->a),i32) = v; n }",
        "bad :: (y) { a : Array(((forall a.a->a),i32)) = [(x=>y,42)]; 42 }",
    ] {
        bad(&format!("{prelude} {src}"), "E303");
    }
}

#[test]
fn universal_results_reject_restricted_bodies_and_escaping_inputs() {
    for src in [
        "bad :: t -> (forall a.a->a) { (y) => x=>y }",
        "bad :: i32 -> (forall a.a->a) { (n) => x=>n }",
        "bad :: () -> (forall a.a->a) { () => x=>trace(x) }",
        "bad :: () -> (forall a.a->a) { () => x=>x+x }",
        "bad :: () -> (forall a.Array(a)) { () => [1] }",
        "bad :: () -> (forall a.a->a) { () => { v:=[]; x=>x } }",
    ] {
        bad(src, "E303");
    }
}

#[test]
fn local_types_respect_enclosing_parameters_and_nested_quantifiers() {
    bad(
        "test :: a->a { (x)=> { y:a=1; x } } main :: () => test(true);",
        "E303",
    );
    bad("bad :: a -> a { (x) => { k: a(i32) = None; x } }", "E301");
    ok("keep :: a -> a { (x) => { k: (forall a.a->a) = y=>y; k(x) } }");
}

#[test]
fn nested_recursion_checks_reachable_field_parameters() {
    bad(
        "Nest :: union(a) { Stop, Next(a,Nest((a,a))) } main :: () { x:=Next(x=>x,Stop); x==x }",
        "E202",
    );
    bad(
        "Flip :: union(a,b){ Last(a), More(Flip(b,(a,a))) }
        bad :: Flip(i32, i32->i32) -> bool { (xs)=>xs==xs }",
        "E202",
    );
    ok("Skip :: union(a,b){ Last(a), More(Skip((a,a),b->b)) }
        same :: Skip(i32, i32->i32) -> bool { (xs)=>xs==xs }");
}

#[test]
fn nested_higher_kinds_check_stored_parameters_of_partial_constructors() {
    let decl = "Nest :: union(f,a) { End, Step(f(a),Nest(f,f(a))) }";
    for t in ["Result(i32 -> i32),i32", "Result(Text),i32 -> i32"] {
        bad(
            &format!("{decl} same :: Nest({t}) -> bool {{ (v) => v == v }}"),
            "E202",
        );
    }
    ok(&format!(
        "{decl} Ignore :: union(a) {{ Ignored }}
        @noalloc same :: Nest(Ignore, i32 -> i32) -> bool {{ (x) => x == x }}"
    ));
}

#[test]
fn recursive_constructor_constraints_are_discharged_at_each_use() {
    let decl = "
        Nest :: union(f,a) { End, Step(f(a),Nest(f,f(a))) }
        Ignore :: union(a) { Ignored }
        Bad :: union(a) { Bad(a -> a) }
        same :: Nest(f,a) -> bool where Equatable(Nest(f,a)) { (v) => v == v }
    ";
    ok(&format!(
        "{decl} good :: Nest(Ignore,i32 -> i32) -> bool {{ (v) => same(v) }}"
    ));
    for args in ["Bad,i32", "Option,i32 -> i32", "Result(i32 -> i32),bool"] {
        bad(
            &format!("{decl} bad :: Nest({args}) -> bool {{ (v) => same(v) }}"),
            "E202",
        );
    }
    bad(
        &format!(
            "{decl} weaker :: Nest(f,a) -> bool where StructuralEq(f(a)) {{ (v) => same(v) }}"
        ),
        "E303",
    );
    bad(
        &format!(
            "{decl} @noalloc unchecked :: Nest(f,a) -> bool where Equatable(Nest(f,a)) {{ (v) => same(v) }}"
        ),
        "E601",
    );
    ok("Tree :: union(f,a) { End, Branch(f(a),Tree(f,a)) }
        good :: Tree(f,a) -> bool where StructuralEq(f(a)) { (v) => v == v }");
    ok("Fixed :: union(f,a) { End, Branch(f(a),Fixed(f,i32)) }
        good :: Fixed(f,a) -> bool where StructuralEq(f(a)), StructuralEq(f(i32)) { (v) => v == v }");
}

#[test]
fn array_visitors_preserve_the_effects_of_callbacks() {
    for call in [
        "Array.find(x=>trace(x)>0, xs)",
        "Array.tryMap(x=>Ok(trace(x)), xs)",
        "Array.tryForEach(x=>Ok(trace(x)), xs)",
        "Array.tryFold2(match { ((s,_,_))=>Ok(trace(s)) }, 0, xs, xs)",
        "Array.tryFold(fn(s,x){Ok(s+trace(x))}, 0, xs)",
    ] {
        let src = format!("impure :: () {{ xs: Array(i32) = []; _ := {call}; 42 }}");
        let p = eidosc::CheckedProgram::analyze(&src).unwrap();
        assert!(p.signature("impure").unwrap().contains("IO"));
    }
    bad("main :: () => Array.get([42],-1);", "E202");
}

#[test]
fn effectful_universal_results_keep_free_parameters_monomorphic() {
    bad(
        r#"
        make :: () ->{IO} (forall a. (a,b) -> (b,a)) {
            () => {
                _ := trace(1);
                match { ((x,y)) => (y,x) }
            }
        }
        main :: () { f := make(); (f((42,true)), f((false,7))) }
    "#,
        "E202",
    );
}

#[test]
fn joint_callback_inclusions_enforce_each_upper_bound() {
    let decl = include_str!("fixtures/effect_union.eidos")
        .split("main ::")
        .next()
        .unwrap();
    for body in [
        "route(trace, pureInput, pureInput, 1)",
        "route(trace)(pureInput)(pureInput)(1)",
        "prefix((),pureInput,pureInput,1)",
        "{ p := route(trace); q := p(pureInput); q(pureInput,1) }",
        "{ p := route(trace); q := x => p(x,pureInput,1); q(pureInput) }",
    ] {
        bad(&format!("{decl} main :: () => {body};"), "E304");
    }
    for body in [
        "{ p := route(trace); q := x => p(x,pureInput,1); q(ioInput) }",
        "{ p := route(trace); q := x => p(x,ioInput,1); q(pureInput) }",
        "{ p := route(trace); q := p(ioInput); q(pureInput,1) }",
    ] {
        ok(&format!("{decl} main :: () => {body};"));
    }
    for effect in ["IO", "FFI"] {
        bad(
            &format!(
                "{decl} main :: () ->{{{effect}}} i32 {{ () => applyAll(trace,inc,offset,1) }}"
            ),
            "E304",
        );
    }
}

#[test]
fn partial_effect_constraints_reach_declared_and_inferred_consumers() {
    let decl = include_str!("fixtures/effect_union.eidos")
        .split("main ::")
        .next()
        .unwrap();
    for (row, input) in [("{IO}", "ioInput"), ("", "pureInput")] {
        let ty = format!("((i32 -> i32) -> i32) -> ((i32 ->{row} i32) -> i32) -> i32 ->{{IO}} i32");
        for body in [
            format!("producer :: () -> {ty} {{ () => route(trace) }}"),
            format!("main :: () {{ f: {ty} = route(trace); f(pureInput,{input},1) }}"),
            format!("main :: () {{ useIt := f => f(pureInput,{input},1); useIt(route(trace)) }}"),
            format!("main :: () => choose(false,pureInput,{input},1);"),
            format!(
                "main :: () {{ g := match {{ (true) => route(inc), (false) => route(trace) }}; g(false,pureInput,{input},1) }}"
            ),
        ] {
            let source = format!("{decl} {body}");
            if row.is_empty() {
                bad(&source, "E304");
            } else {
                ok(&source);
            }
        }
    }
    for body in [
        "relay(route(trace),1)",
        "relay(choose(false),1)",
        "choose(true,ioInput,pureInput,1)",
    ] {
        bad(
            &format!("{decl} main :: () -> i32 {{ () => {body} }}"),
            "E304",
        );
    }
}

#[test]
fn indexed_replacement_cannot_hide_allocation_or_callback_effects() {
    bad(
        "@noalloc set :: Array(i32) -> Option(Array(i32)) { (xs)=>Array.replace(xs,0,42) }",
        "E601",
    );
    bad(
        "set :: Array(i32) -> Option(Array(i32)) { (xs)=>Array.modify(trace,0,xs) }",
        "E304",
    );
    bad("main :: () => Array.replace([], -1, 42);", "E202");
    ok("main :: () => @eval(Array.modify(x=>x+1,0,[41]));");
}
