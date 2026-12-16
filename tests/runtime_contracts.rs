#[path = "../runtime/noalloc.rs"]
mod noalloc;

#[test]
fn verify_the_compiled_runtime_and_reject_a_hidden_allocator_or_unknown_callback() {
    let path = std::path::Path::new(env!("OUT_DIR"))
        .join(env!("EIDOS_HOST_TARGET"))
        .join("eidos_format.ll");
    let ir = std::fs::read_to_string(path).unwrap();
    noalloc::verify(&ir, noalloc::ROOTS).unwrap();
    for call in ["@malloc(i64 32)", "%callback(ptr @memcmp)", "@unknown()"] {
        let mut altered = ir.clone();
        let header = altered.find("@eidos_rt_utf8(").unwrap();
        let start = header + altered[header..].find('{').unwrap() + 1;
        altered.insert_str(start, "\n  call void @internal_helper()");
        altered.push_str(&format!(
            "\ndefine internal void @internal_helper() {{\n  %p = call ptr {call}\n  ret void\n}}\n"
        ));
        let err = noalloc::verify(&altered, noalloc::ROOTS).unwrap_err();
        assert!(
            err.starts_with("eidos_rt_utf8 -> internal_helper -> "),
            "{err}"
        );
    }
}
