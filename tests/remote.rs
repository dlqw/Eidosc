use eidosc::Project;
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::Command,
    thread,
};

fn package(name: &str, body: &str, extra: &str) -> String {
    json!({"Eidos.toml":format!("[package]\nname='{name}'\nversion='1.2.0'\nentry='src/lib.eidos'\n{extra}"),"src/lib.eidos":body}).to_string()
}
fn index(body: &str) -> String {
    json!({"1.0.0": "0".repeat(64),"1.2.0":blake3::hash(body.as_bytes()).to_string(),"2.0.0":"0".repeat(64)}).to_string()
}

fn serve(
    responses: Vec<(&'static str, String, usize)>,
) -> (tempfile::TempDir, thread::JoinHandle<()>) {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    fs::write(root.path().join("Eidos.toml"),format!("[package]\nname='app'\nversion='0.1.0'\nentry='main.eidos'\nregistry='http://{}/reg'\n[dependencies]\nLib={{package='lib',version='^1'}}",listener.local_addr().unwrap())).unwrap();
    fs::write(
        root.path().join("main.eidos"),
        "main :: () => Lib.answer();",
    )
    .unwrap();
    let task = thread::spawn(move || {
        for (path, body, missing) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            assert!(
                request.starts_with(&format!("GET /reg/{path} ")),
                "{request}"
            );
            for header in reader.lines() {
                if header.unwrap().is_empty() {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len() + missing
            )
            .unwrap();
        }
    });
    (root, task)
}
#[test]
fn transitive_remote_pins_survive_offline_and_detect_cache_changes() {
    let lib = package(
        "lib",
        "pub answer :: () -> i32 { () => Child.value() }",
        "[dependencies]\nChild={package='child',version='^1'}",
    );
    let child = package("child", "pub value :: () -> i32 { () => 42 }", "");
    let (tmp, server) = serve(vec![
        ("lib/index.json", index(&lib), 0),
        ("lib/1.2.0.json", lib, 0),
        ("child/index.json", index(&child), 0),
        ("child/1.2.0.json", child, 0),
    ]);
    let root = tmp.path();
    let p = Project::for_update(root).unwrap();
    server.join().unwrap();
    assert_eq!(p.analyze().unwrap().interpret("main").unwrap().trim(), "42");
    p.write_lock().unwrap();
    Project::open(root).unwrap().verify_lock().unwrap();
    Project::offline(root, true).unwrap().verify_lock().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_eidosc"))
        .arg("interpret")
        .arg(root)
        .args(["--offline", "--locked"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "42");
    let sub = |p| fs::read_dir(p).unwrap().next().unwrap().unwrap().path();
    let cache = sub(root.join("target/eidos-registry")).join("child");
    let dir = fs::read_dir(cache)
        .unwrap()
        .map(|x| x.unwrap().path())
        .find(|p| p.is_dir())
        .unwrap();
    fs::write(dir.join("1.2.0/src/lib.eidos"), "pub value :: () => 0;").unwrap();
    assert!(
        Project::offline(root, false)
            .err()
            .unwrap()
            .contains("modified registry")
    );
}

#[test]
fn invalid_or_truncated_packages_never_publish() {
    let good = package("lib", "pub answer :: () => 1;", "");
    for (body, missing, why) in [
        (good.clone(), 5, ""),
        (good.clone() + " ", 0, "checksum"),
        (package("other", "", ""), 0, "expected registry"),
        (
            package("lib", "", "[dependencies]\nBad={path='..',version='1'}"),
            0,
            "path dependencies",
        ),
        (
            good.replace("src/lib", "../lib"),
            0,
            "invalid registry input",
        ),
    ] {
        let digest = index(if why == "checksum" { &good } else { &body });
        let (tmp, server) = serve(vec![
            ("lib/index.json", digest, 0),
            ("lib/1.2.0.json", body, missing),
        ]);
        let err = Project::for_update(tmp.path()).err().unwrap();
        assert!(err.contains(why), "{err}");
        server.join().unwrap();
        assert!(!tmp.path().join("Eidos.lock").exists());
        assert!(
            Project::offline(tmp.path(), false)
                .err()
                .unwrap()
                .contains("offline")
        );
    }
}

#[test]
fn local_package_command_publishes_only_declared_inputs_and_freezes_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("Eidos.toml"),"[package]\nname='hello'\nversion='1.2.0'\nentry='hello.eidos'\n[resources]\nlabel='label.txt'").unwrap();
    fs::write(
        root.join("hello.eidos"),
        "pub hello :: () -> i32 { () => 42 }",
    )
    .unwrap();
    fs::write(root.join("label.txt"), "海").unwrap();
    fs::write(root.join("ignored.txt"), "not a package input").unwrap();
    let dest = root.join("registry");
    let pack = || {
        Command::new(env!("CARGO_BIN_EXE_eidosc"))
            .arg("package")
            .arg(root)
            .arg("-o")
            .arg(&dest)
            .output()
            .unwrap()
    };
    for _ in 0..2 {
        let out = pack();
        assert!(
            out.status.success(),
            "{:?}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let bundle = dest.join("hello/1.2.0.json");
    let bytes = fs::read(&bundle).unwrap();
    let files: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(files.as_object().unwrap().len(), 3);
    assert_eq!(files["label.txt"], "海");
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(dest.join("hello/index.json")).unwrap()).unwrap();
    assert_eq!(index["1.2.0"], blake3::hash(&bytes).to_string());
    fs::write(root.join("label.txt"), "changed").unwrap();
    assert!(!pack().status.success());
    assert_eq!(fs::read(bundle).unwrap(), bytes);
}
