use std::fs;
use std::path::Path;
use std::process::{Command, Output};
fn cli(source: &str, action: &str, args: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.eidos");
    fs::write(&path, source).unwrap();
    Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
    .arg(action)
    .arg(path)
    .args(args)
    .output()
    .unwrap()
}
fn output(o: Output) -> String {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout)
        .unwrap()
        .replace("\r\n", "\n")
        .trim_end()
        .into()
}
fn run(source: &str) -> String {
    output(cli(source, "run", &[]))
}

#[test]
fn inspect_library_without_entry_point() {
    let dir = tempfile::tempdir().unwrap();
    let source = "pub inc :: i32 -> i32 { (x) => x + 1 }";
    for format in ["asm", "llvm", "rust"] {
        let file = dir.path().join(format);
        output(cli(
            source,
            "emit",
            &["--emit", format, "-o", file.to_str().unwrap()],
        ));
        assert!(fs::read_to_string(file).unwrap().contains("ed_inc"));
    }
    let failure = cli(source, "emit", &["--entry", "missing"]);
    assert!(String::from_utf8_lossy(&failure.stderr).contains("E200"));
}
#[test]
fn examples() {
    for (name, expected) in [
        ("effects", "2\n5\n6\n2\n2\n3\n7\n(5, 6, 5, (7, 7))"),
        ("lists", "(1, 2, 3, 1000000)"),
        ("options", "(Some(42), 0, Some(42), None)"),
        ("readings", "(42, [3, 7], [42, 43, 44])"),
        ("polymorphism", "((42, true), Cons(3, Nil))"),
    ] {
        let source =
            fs::read_to_string(Path::new("examples").join(format!("{name}.eidos"))).unwrap();
        assert_eq!(run(&source), expected, "{name}");
    }
}
#[test]
fn sugar() {
    assert_eq!(
        run(r#"
 parsePair :: () => Some((40,2));
 calibrated :: () { (x, y) := parsePair()?; Some(x+y) }
 main :: () {
    xs := calibrated() orelse trace(4);
    ys := None orelse trace(2);
    (xs,ys, [1,3].map(x => x*2).map(y => y+1))
 }
 "#),
        "2\n(42, 2, [3, 7])"
    );
}
#[test]
fn short_circuit() {
    assert_eq!(
        run(r#"
 f :: (x,y,z) => Some(x+y+z);
 maybe :: Option(i32) ->{IO} Option(i32) {
    (value) => f(trace(1), value?, trace(3)),
 }
 main :: () => (maybe(None),maybe(Some(2)));
 "#),
        "1\n1\n3\n(None, Some(6))"
    )
}
#[test]
fn closures() {
    assert_eq!(
        run(r#"
 make :: i32 -> i32 -> i32 { (x) => y => x+y }
 add :: (x,y) => x+y;
 main :: () {
     f := make(trace(3));
     g := add(trace(5));
     (f(2),f(4),g(2),g(4))
 }
 "#),
        "3\n5\n(5, 7, 7, 9)"
    )
}
#[test]
#[cfg(target_arch = "x86_64")]
fn simd() {
    let s = include_str!("../examples/simd.eidos");
    assert_eq!(run(s), "([3.0, 5.0, 7.0, 9.0], [3.0, 5.0, 7.0, 9.0, 11.0])");
    let failure = cli(s, "run", &["--scalar"]);
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("E602"));
    let temp = tempfile::tempdir().unwrap();
    let asm = temp.path().join("simd.s");
    output(cli(
        s,
        "emit",
        &["--emit", "asm", "-o", asm.to_str().unwrap()],
    ));
    let text = fs::read_to_string(asm).unwrap();
    for name in ["ed_affine4:", "ed_adjust:"] {
        let body = text
            .split_once(name)
            .unwrap()
            .1
            .split("ret")
            .next()
            .unwrap();
        assert!(body.contains("mulps") && body.contains("addps"), "{name}");
    }
}
#[test]
fn port() {
    assert_eq!(
        run(r#"
 Port :: module {
    pub Port :: opaque union { Port(u16) }
    pub create :: u16 -> Option(Port) { (0) => None, (n) => Some(Port(n)) }
    pub value :: Port -> u16 { (Port(n)) => n }
 }
 main :: () => map(Port.value,Port.create(80));
 "#),
        "Some(80)"
    )
}
