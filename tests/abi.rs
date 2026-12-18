use std::process::Command;

#[test]
fn triangle_keeps_native_handles_and_bindings_private() {
    let source = include_str!("../examples/triangle/main.eidos");
    eidosc::check(source).unwrap();
    for call in [
        "Triangle.GetLastError()",
        "Triangle.window()",
        "Triangle.device()",
        "Triangle.release(0)",
        "Triangle.storage()",
    ] {
        let probe = format!("{source}\nprobe :: () => unsafe {{ {call} }};");
        let err = eidosc::check(&probe).unwrap_err();
        assert_eq!(err.code, "E401");
        assert!(err.message.contains("private"), "{}", err.message);
    }
}

#[test]
fn native_calls_require_a_typed_private_declaration_and_unsafe_scope() {
    for src in [
        r#"@vtable(65536) extern "C" call: usize ->{FFI} i32;"#,
        r#"@vtable(1) extern "C" call: i32 ->{FFI} i32;"#,
        r#"@vtable(1) pub extern "C" call: usize ->{FFI} i32;"#,
        r#"@indirect @vtable(1) extern "C" call: usize ->{FFI} i32;"#,
        r#"@indirect extern "C" call: u32 ->{FFI} i32;"#,
        r#"@byRef extern "C" call: usize ->{FFI} i32;"#,
        r#"@indirect extern "C" call: usize ->{FFI} i32; main :: () => call(1);"#,
        r#"@utf16z("x") pub name :: () ->{IO} usize;"#,
        r#"@utf16z("a\0b") name :: () ->{IO} usize;"#,
        r#"@utf8z("a\0b") name :: () ->{IO} usize;"#,
        r#"@utf8z("x") name :: () ->{IO} usize; main :: () => name();"#,
        "main :: () => Memory.withView(1, 8, fn(view) { Memory.viewRead8(view, 0) });",
    ] {
        assert_eq!(eidosc::check(src).unwrap_err().code, "E401", "{src}");
    }
    for body in ["view", "Some(view)", "fn(n) { Memory.viewRead8(view, n) }"] {
        let src =
            format!("main :: () => unsafe {{ Memory.withView(1, 8, fn(view) {{ {body} }}) }};");
        assert_eq!(eidosc::check(&src).unwrap_err().code, "E402", "{src}");
    }
}

#[test]
fn c_interfaces_reject_ambiguous_or_unrepresentable_layouts() {
    assert_eq!(
        eidosc::check(r#"extern "C" value: i32;"#).unwrap_err().code,
        "E003"
    );
    for source in [
        r#"extern "C" call: (i32 -> i32) ->{FFI} i32;"#,
        r#"extern "C" call: Type ->{FFI} i32;"#,
        r#"extern "C" call: i32 -> () ->{FFI} i32;"#,
        "@repr(C) pub Empty :: union { Empty }",
        "@repr(C) pub Record :: union { Record((),u8) }",
        "@repr(C) pub A :: union { A(B) } @repr(C) pub B :: union { B(A) }",
        "@repr(C) pub A :: union { A(Array(i32)) }",
    ] {
        assert_eq!(eidosc::check(source).unwrap_err().code, "E401", "{source}");
    }
    eidosc::check(
        "Records :: module {
        @repr(C) pub A :: union { A(B,B) }
        @repr(C) pub B :: union { B(i32) }
    }",
    )
    .unwrap();
}

#[test]
fn c_abi_roundtrip() {
    roundtrip("examples/ffi/layout", "rust", "(7, 42)");
    roundtrip("examples/ffi/layout", "llvm", "(7, 42)");
}
#[test]
fn direct_native_registers_and_indirect_aggregates() {
    roundtrip("tests/fixtures/abi_records", "llvm", "1");
}
fn roundtrip(base: &str, backend: &str, expected: &str) {
    let dir = tempfile::tempdir().unwrap();
    let obj = dir.path().join("layout.o");
    let clang = std::env::var_os("CLANG").unwrap_or_else(|| "clang".into());
    let status = Command::new(clang)
        .args(["-std=c11", "-c", &format!("{base}.c"), "-o"])
        .arg(&obj)
        .status()
        .expect("C ABI tests require clang");
    assert!(status.success());
    let output = Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
    .args([
        "run",
        &format!("{base}.eidos"),
        "--backend",
        backend,
        "--link",
    ])
    .arg(obj)
    .output()
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), expected);
}
