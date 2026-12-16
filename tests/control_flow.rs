use eidosc::interpret;
fn runs(source: &str, expected: &str) {
    assert_eq!(interpret(source, "main").unwrap().trim(), expected)
}
#[test]
fn guards_and_nested_fallthrough_preserve_the_scrutinee() {
    runs("choose :: match {
        (Cons(Some(a),xs)) if (a > 10 && a < 20) => xs,
        (Cons(Some(a),xs)) => Cons(Some(a+1),xs),
        (xs) => xs
    }
    main :: () { t := Cons(None,Nil); (choose(Cons(Some(12),t)),choose(Cons(Some(4),t)),choose(t)) }",
    "(Cons(None, Nil), Cons(Some(5), Cons(None, Nil)), Cons(None, Nil))")
}
#[test]
fn callback_return_and_short_circuit_have_distinct_successors() {
    runs("main :: () {
        read := fn(v) { x := v?; Some(trace(x)) };
        (read(None) orelse trace(7),read(Some(42)) orelse trace(8),false && trace(true),true || trace(false))
    }","7\n42\n(7, 42, false, true)")
}
#[test]
fn propagation_preserves_the_error_type_and_rejects_other_containers() {
    for src in [
        "bad :: Result(Text,i32) -> Result(bool,i32) { (v) => Ok(v?) }",
        "bad :: (xs) => [xs?];",
        "bad :: (x) => x?;",
    ] {
        assert!(eidosc::check(src).is_err(), "{src}");
    }
}
#[test]
fn early_error_changes_the_success_type_and_skips_later_arguments() {
    runs(
        "step :: Result(Text,i32) ->{IO} Result(Text,(i32,i32,i32)) {
        (x) => Ok((trace(1),x?,trace(3)))
    }
    main :: () => (step(Err(\"bad\")),step(Ok(2)));",
        "1\n1\n3\n(Err(\"bad\"), Ok((1, 2, 3)))",
    )
}
#[test]
fn nested_closures_capture_lexical_bindings() {
    runs(
        "main :: () {
        saved := 7;
        make := fn(x) { y => (saved, x, y) };
        saved := 99;
        (make(1)(2), make(true)(false), saved)
    }",
        "((7, 1, 2), (7, true, false), 99)",
    )
}
#[test]
fn mutually_recursive_tail_calls_have_constant_machine_stack() {
    runs(
        "even :: i32 -> bool { (0) => true, (n) => odd(n-1) }
    odd :: i32 -> bool { (0) => false, (n) => even(n-1) }
    main :: () => even(10001);",
        "false",
    )
}
#[test]
fn dynamic_evidence_distinguishes_integer_widths() {
    runs(
        "Width :: protocol(a: Type) { width: a -> i32; }
    impl Width(i32) { width :: (_) => 32; }
    impl Width(u8) { width :: (_) => 8; }
    byte :: () -> u8 { () => 7 }
    main :: () => [@pack(Width,byte()),@pack(Width,42)].map(width);",
        "[8, 32]",
    )
}
