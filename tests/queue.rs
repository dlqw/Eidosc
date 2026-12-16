#[path = "support/outputs.rs"]
mod support;

#[test]
fn pattern_guards_leave_shared_queue_suffixes_and_nested_fields_live() {
    let source = include_str!("fixtures/pattern_borrow.eidos");
    for answer in support::outputs(source) {
        assert_eq!(
            answer,
            "Some(([2], [[3]], [[2], [3]], [[1], [2], [3]], None, Some(Cons(5, Nil)), Some(Cons(5, Nil)), Cons(5, Nil)))"
        );
    }
}
