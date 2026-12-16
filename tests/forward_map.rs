#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn forward_map_preserves_shared_suffixes_and_effect_order() {
    let source = include_str!("fixtures/forward_ownership.eidos");
    for answer in outputs(source) {
        assert_eq!(
            answer.replace("\r\n", "\n"),
            "1\n2\n([[1, 2], [2, 2], [3, 4, 2]], [2, 2, 3], [1, 2], [[2], [3, 4]], [5, 6])"
        );
    }
}

#[test]
fn empty_and_changing_payload_types() {
    let source = r#"
        apply :: List(i32) -> List(Array(i32)) {
            (xs) => xs.map(x => [x,x+1]),
        }
        main :: () {
            xs := apply(Cons(1,Cons(2,Nil)));
            (List.toArray(xs.map(a => Array.append(a,3))),
             List.toArray(apply(Nil)),List.toArray(xs))
        }
    "#;
    for answer in outputs(source) {
        assert_eq!(answer, "([[1, 2, 3], [2, 3, 3]], [], [[1, 2], [2, 3]])");
    }
}

#[test]
fn long_lists_keep_a_bounded_stack_in_both_native_backends() {
    let source = include_str!("fixtures/forward_list.eidos").replace("1048576", "65536");
    let checksum =
        |delta: i32| (1i32..=65536).fold(0i32, |s, v| s.wrapping_mul(31).wrapping_add(v + delta));
    let expected = format!("({}, {})", checksum(1), checksum(0));
    for answer in outputs(&source) {
        assert_eq!(answer, expected);
    }
}

#[test]
fn list_nodes_change_layout_across_maps_and_preserve_published_suffixes() {
    let source = include_str!("fixtures/mixed_list.eidos");
    for answer in outputs(source) {
        assert_eq!(
            answer,
            "(Cons(65535, Cons(-65536, Nil)), Cons(16777215, Cons(404, Nil)), [16777215, 404], Cons(404, Cons(16777215, Nil)), true, true, [1.25, -3.5], Cons(65535, Nil), Cons(8589934591, Nil))"
        );
    }
    let program = eidosc::CheckedProgram::analyze(source).unwrap();
    let ir = program.compile_llvm(Some("main"), None).unwrap().source;
    for elem in ["i17", "i24", "float"] {
        assert!(
            ir.contains(&format!("{{i32, {{}}, <{{{elem}, ptr}}>}}")),
            "{elem}"
        );
    }
    for elem in ["i16", "i33", "i65"] {
        assert!(
            ir.contains(&format!("{{i32, {{}}, {{{elem}, ptr}}}}")),
            "{elem}"
        );
    }
}
