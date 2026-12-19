use eidosc::{check, signature};

#[test]
fn missing_public_signature_is_anchored_to_the_name() {
    for source in [
        "pub inc :: (x) => x;",
        "pub inc :: (x) => x;\nmain :: () => inc(1);",
        "// 👋\r\nmain :: () => inc(1);\r\npub inc :: (x) => x;",
    ] {
        let error = check(source).unwrap_err();
        assert_eq!(error.code, "E003");
        assert_eq!(error.at, source.find("pub inc").unwrap() + 4);
        assert!(error.render("input.eidos", source).ends_with("    ^~~"));
    }
}

#[test]
fn invalid_application_syntax_explains_the_replacement() {
    for (src, code, hints) in [
        ("main :: () => add 1 2;", "E001", &["f(x, y)"][..]),
        (
            "bad :: match { | (true) => 1 | (false) => 2 }",
            "E002",
            &["(pattern) =>", "comma"],
        ),
        (
            "bad :: fn(a,b) -> c { (x,y) => x }",
            "E003",
            &["A -> B -> C", "(A, B) -> C"],
        ),
        (
            "bad :: (x:a,y:b) -> c { (x,y) => x }",
            "E003",
            &["A -> B -> C", "(A, B) -> C"],
        ),
    ] {
        let error = check(src).unwrap_err();
        assert_eq!(error.code, code);
        for hint in hints {
            assert!(error.message.contains(hint), "{error}");
        }
    }
}

#[test]
fn argument_grouping_hints_follow_the_declared_arrows() {
    let defs = "
        add :: i32 -> i32 -> i32 { (x,y) => x+y }
        sumPair :: (i32,i32) -> i32 { ((x,y)) => x+y }
        triple :: (i32,i32,i32) -> i32 { ((x,y,z)) => x+y+z }
    ";
    for (call, code, fix) in [
        ("add((1,2))", "E202", "add(x, y)"),
        ("sumPair(1,2)", "E201", "sumPair((x, y))"),
        ("sumPair(1)", "E202", "sumPair((x, y))"),
        ("sumPair(true)", "E202", "sumPair((x, y))"),
        ("triple(1,2,3)", "E201", "triple((x, y, z))"),
    ] {
        let error = check(&format!("{defs} main :: () => {call};")).unwrap_err();
        assert_eq!(error.code, code);
        assert!(error.message.contains(fix), "{call}: {error}");
    }
    for call in ["sumPair((1,2),3)", "add(1,2,3)", "sumPair((true,2))"] {
        let error = check(&format!("{defs} main :: () => {call};")).unwrap_err();
        assert!(!error.message.contains("use "), "{call}: {error}");
    }
}

#[test]
fn allocation_errors_include_the_reachable_path() {
    let source = "
        build :: match { (0) => [42], (x) => build(x-1) }
        middle :: (x) => build(x);
        @noalloc top :: (x) => middle(x);";
    let error = check(source).unwrap_err();
    assert_eq!(error.code, "E601");
    assert!(error.message.contains("top -> middle -> build"), "{error}");
    assert_eq!(error.at, source.find("[42]").unwrap());
    for source in [
        "@noalloc guarded :: match { (x) if (len([x])==1) => true, (_) => false }",
        "@noalloc make :: i32 -> i32 -> i32 { (x) => y => x+y }",
        "@noalloc apply :: (i32 -> i32) -> i32 { (f) => f(1) }",
        "@noalloc reduce :: (i32 -> i32 -> i32) -> Array(i32) -> i32 { (f,xs) => fold(f,0,xs) }",
        "@noalloc escape :: Array(i32) -> (i32,i32 -> i32 -> i32) { (xs) => { f := fn(a,b){a+b+len(xs)}; (fold(f,0,xs),f) } }",
        "@noalloc curried :: Array(i32) -> i32 { (xs) => fold(a => b => a+b,0,xs) }",
        "@noalloc choose :: Option(i32) -> Array(i32) { (value) => [value orelse 1] }",
    ] {
        assert_eq!(check(source).unwrap_err().code, "E601");
    }
    check("@noalloc twice :: Array(i32) -> i32 { (xs) => { f := fn(a,b){a+b}; fold(f,0,xs)+fold(f,0,xs) } }").unwrap();
    check(
        "@noalloc count :: List(i32) -> i32 -> i32 { (Nil,n)=>n, (Cons(_,xs),n)=>count(xs,n+1) }",
    )
    .unwrap();
}

#[test]
fn tail_contract_checks_every_member_of_a_recursive_group() {
    let good = "
        @tailrec even :: i32 -> bool { (0) => true, (n) => odd(n-1) }
        odd :: i32 -> bool { (0) => false, (n) => even(n-1) }";
    check(good).unwrap();
    let bad = good.replace("even(n-1)", "even(n-1) == true");
    let error = check(&bad).unwrap_err();
    assert_eq!(error.code, "E603");
    assert!(error.message.contains("odd -> even"));
    let mismatch = "
        @tailrec first :: i32 -> i32 { (0) => 1, (n) => other(n-1,1) }
        other :: i32 -> i32 -> i32 { (n,_) => first(n) }";
    assert_eq!(check(mismatch).unwrap_err().code, "E603");
    let incompatible = "
        @tailrec first :: i32 -> f32 -> i32 { (0,_) => 1, (n,_) => other(n-1,1) }
        other :: i32 -> u32 -> i32 { (n,_) => first(n,1.0) }";
    assert_eq!(check(incompatible).unwrap_err().code, "E603");
    check(&incompatible.replace("f32", "i32").replace("1.0", "1")).unwrap();
}

#[test]
fn diagnostics_have_source_locations() {
    for (code, program) in [
        ("E001", "main :: () => add 1 2;"),
        ("E002", "bad :: match { | n => n }"),
        ("E003", "bad :: fn(i32) -> i32 { (x) => x }"),
        ("E003", "bad :: (x:i32) -> i32 { (x) => x }"),
        ("E101", "bad :: match { (x) => x, (x,y) => x }"),
        ("E102", "bad :: match { (x) if (x == x) => x }"),
        ("E201", "bad :: () => true(1);"),
        ("E202", "bad :: i32 -> i32 { (_) => 2147483648 }"),
        ("E301", "bad :: Simd(i32, 0) -> i32 { (_) => 0 }"),
        ("E301", "bad :: () => splat(1);"),
        (
            "E302",
            "impl Functor(Option) { map :: (g,x) => None; } impl Functor(Option) { map :: (g,x) => None; }",
        ),
        ("E303", "bad :: () => [];"),
        ("E304", "bad :: () -> i32 { () => Some(1) orelse trace(2) }"),
        (
            "E305",
            "bad :: match { (a) if (Some(true)?) => a, (a) => a }",
        ),
        (
            "E401",
            "Port :: module {pub Port :: opaque union {Port(u16)}} main :: () => Port.Port(10);",
        ),
        ("E401", "extern \"C\" send: Array(i32) ->{FFI} i32;"),
        (
            "E401",
            "extern \"C\" read: () ->{FFI} i32; main :: () => read();",
        ),
        (
            "E401",
            "Private :: union { One } pub expose :: () -> Private { () => One }",
        ),
        (
            "E501",
            "@derive(Functor) Sink :: union(a) { Sink(a -> i32) }",
        ),
        (
            "E502",
            "bad :: macro Syntax(Expr) -> Syntax(Expr) { (x) => readFile(x) }",
        ),
        (
            "E503",
            "bad :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { @bad($x) } } main :: () => @bad(7);",
        ),
        ("E504", "bad :: (x) => @eval(x);"),
        ("E601", "@noalloc bad :: (x) => [x];"),
        ("E601", "@noalloc bad :: () => Text.trim(\" abc \");"),
        (
            "E601",
            "@noalloc bad :: match { (Nil) => Nil, (Cons(x,xs)) => Cons(x+1,xs) }",
        ),
        ("E603", "@tailrec bad :: (x) => x + bad(x);"),
    ] {
        let e = check(program).expect_err(program);
        assert_eq!(e.code, code, "{program}: {e}");
        assert!(e.render("bad.eidos", program).contains('^'));
    }
}
#[test]
fn private_regions() {
    for body in [
        "_ := [b];",
        "_ := fn(x) { push(b, x) };",
        "_ := (b, true);",
        "_ := @typeName(b);",
    ] {
        let s = format!("main :: () => buildArray(b => {{ {body} push(b,1) }});");
        assert_eq!(check(&s).unwrap_err().code, "E402", "{s}")
    }
    let pack = "
        P :: protocol(a: Type) { val: a -> i32; }
        impl P(Builder(i32)) { val :: (_) => 42; }
        main :: () => buildArray(b => { _ := @pack(P,b); push(b,1) });";
    let err = check(pack).unwrap_err();
    assert_eq!(err.code, "E402");
    assert_eq!(err.at, pack.find("b); push").unwrap());
}
#[test]
fn warning_does_not_hide_type() {
    let code = "first :: match { (x) => x, (42) => 0 }";
    assert_eq!(check(code).unwrap()[0].code, "W103");
    assert_eq!(signature(code, "first").unwrap(), "i32 -> i32")
}
#[test]
fn higher_kinds_are_inferred() {
    assert_eq!(
        signature(include_str!("../examples/readings.eidos"), "calibrate").unwrap(),
        "i32 -> f(i32) -> f(i32) where Functor(f)"
    )
}
#[test]
fn type_grammar() {
    for (source, expected) in [
        ("f :: a -> b -> a { (x,y) => x }", "a -> b -> a"),
        ("f :: a -> (b -> a) { (x,y) => x }", "a -> b -> a"),
        ("f :: (a,b) -> a { ((x,y)) => x }", "(a, b) -> a"),
        (
            "f :: (a -> b) -> a -> b { (g,x) => g(x) }",
            "(a -> b) -> a -> b",
        ),
    ] {
        assert_eq!(signature(source, "f").unwrap(), expected)
    }
}

#[test]
fn earlier_rows_collectively_cover_nested_patterns() {
    for source in [
        "f :: match { (Some(true)) => 1, (Some(false)) => 2, (Some(x)) => 3, (None) => 4 }",
        "f :: match { (true, _) => 1, (false, true) => 2, (x, true) if (x) => 3, (_, _) => 4 }",
        "f :: match { ((_, 7)) => 1, ((true, 7)) => 2, ((x, y)) => 3 }",
        "f :: match { (Cons(_, _)) => 0, (Cons(x, Nil)) => 1, (Nil) => 2 }",
    ] {
        let warnings = check(source).unwrap();
        assert_eq!(warnings.len(), 1, "{source}");
        assert_eq!(warnings[0].code, "W103");
    }
    let guarded = "f :: match { (Some(x)) if (x) => 1, (Some(true)) => 2, (_) => 3 }";
    assert!(check(guarded).unwrap().is_empty());
}

#[test]
fn missing_patterns_reconstruct_constructor_fields_and_other_arguments() {
    for (source, witness) in [
        (
            "f :: match { (Some(true)) => 1, (None) => 0 }",
            "Some(false)",
        ),
        (
            "f :: match { (true, _) => 1, (false, false) => 2 }",
            "(false, true)",
        ),
        (
            "f :: match { ((Some(true), _)) => 1, ((None, _)) => 2 }",
            "(Some(false), _)",
        ),
        (
            "f :: match { (Cons(_, Nil)) => 1, (Nil) => 2 }",
            "Cons(_, Cons(_, _))",
        ),
    ] {
        let err = check(source).unwrap_err();
        assert_eq!(err.code, "E102");
        assert_eq!(err.message, format!("missing pattern {witness}"));
    }
}
