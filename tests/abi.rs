use std::process::Command;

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
    let output = Command::new(env!("CARGO_BIN_EXE_eidosc"))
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
