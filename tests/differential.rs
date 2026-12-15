use eidosc::{Build, CheckedProgram, Emit};
use std::process::Command;
#[test]
fn backends_agree() {
    for name in [
        "effects",
        "constants",
        "options",
        "builder",
        "simd",
        "readings",
        "dynamic",
        "polymorphism",
        "graph",
        "results",
    ] {
        let code = std::fs::read_to_string(format!("examples/{name}.eidos")).unwrap();
        let program = CheckedProgram::analyze(&code).unwrap();
        let expected = program.interpret("main").unwrap();
        let unit = program.compile(Some("main")).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(name).with_extension(Emit::Exe.extension());
        Build {
            emit: Emit::Exe,
            output: path.clone(),
            native_cpu: false,
            scalar: false,
            links: vec![],
        }
        .write(&unit)
        .unwrap();
        let result = Command::new(&path).output().unwrap();
        assert!(result.status.success(), "{name}");
        assert_eq!(
            String::from_utf8(result.stdout)
                .unwrap()
                .replace("\r\n", "\n"),
            expected,
            "{name}"
        );
    }
}
#[test]
fn compile_time_constants_disappear() {
    let unit = eidosc::compile(include_str!("../examples/constants.eidos"), Some("main")).unwrap();
    assert!(!unit.source.contains("ed_fib"));
    assert!(unit.source.contains("144i32"));
}
#[test]
fn known_partial_calls_do_not_allocate() {
    let unit = eidosc::compile(
        "add :: (x,y) => x+y; twice :: (f,x) => f(f(x)); main :: () => twice(add(1),40);",
        Some("main"),
    )
    .unwrap();
    assert!(!unit.source.contains("Fun::new("));
    assert!(!unit.source.contains(".call("));
}
