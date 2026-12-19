use eidosc::Project;
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::Command,
    thread,
};

fn compiler() -> Command {
    Command::new(
        std::env::var_os("EIDOS_TEST_NATIVE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into()),
    )
}

fn package(name: &str, body: &str, extra: &str) -> String {
    json!({"Eidos.toml":format!("[package]\nname='{name}'\nversion='1.2.0'\nentry='src/lib.eidos'\n{extra}"),"src/lib.eidos":body}).to_string()
}
fn index(body: &str) -> String {
    json!({"1.0.0": "0".repeat(64),"1.2.0":blake3::hash(body.as_bytes()).to_string(),"2.0.0":"0".repeat(64)}).to_string()
}

// A client that rejects the index may never request the bundle.
fn accept(listener: &TcpListener) -> std::net::TcpStream {
    use std::time::{Duration, Instant};
    listener.set_nonblocking(true).unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(15)))
                    .unwrap();
                return stream;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("missing registry request: {e}"),
        }
    }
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
            let mut stream = accept(&listener);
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
    let native = std::env::var_os("EIDOS_TEST_NATIVE").is_some();
    let p = if native {
        let output = compiler().arg("lock").arg(root).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let actual = fs::read(root.join("Eidos.lock")).unwrap();
        let loaded = Project::offline(root, true).unwrap();
        loaded.write_lock().unwrap();
        assert_eq!(fs::read(root.join("Eidos.lock")).unwrap(), actual);
        loaded
    } else {
        Project::for_update(root).unwrap()
    };
    server.join().unwrap();
    assert_eq!(p.analyze().unwrap().interpret("main").unwrap().trim(), "42");
    p.write_lock().unwrap();
    Project::open(root).unwrap().verify_lock().unwrap();
    Project::offline(root, true).unwrap().verify_lock().unwrap();
    let output = compiler()
        .arg("interpret")
        .arg(root)
        .args(["--offline", "--locked"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "42");
    if native {
        for action in ["lock", "check"] {
            let result = compiler()
                .arg(action)
                .arg(root)
                .arg("--offline")
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
        }
    }
    let sub = |p| fs::read_dir(p).unwrap().next().unwrap().unwrap().path();
    let cache = sub(root.join("target/eidos-registry")).join("child");
    let dir = fs::read_dir(cache)
        .unwrap()
        .map(|x| x.unwrap().path())
        .find(|p| p.is_dir())
        .unwrap();
    fs::write(dir.join("1.2.0/src/lib.eidos"), "pub value :: () => 0;").unwrap();
    if native {
        let changed = compiler()
            .arg("check")
            .arg(root)
            .arg("--offline")
            .output()
            .unwrap();
        assert!(!changed.status.success());
        assert!(
            String::from_utf8_lossy(&changed.stderr).contains("modified registry"),
            "{changed:?}"
        );
    }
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
        (good.replace(r"\n", r"\u000a"), 0, "checksum"),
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
        let err = if std::env::var_os("EIDOS_TEST_NATIVE").is_some() {
            let result = compiler().arg("lock").arg(tmp.path()).output().unwrap();
            assert!(!result.status.success());
            let offline = compiler()
                .arg("check")
                .arg(tmp.path())
                .arg("--offline")
                .output()
                .unwrap();
            assert!(!offline.status.success());
            assert!(
                String::from_utf8_lossy(&offline.stderr).contains("offline"),
                "{offline:?}"
            );
            String::from_utf8(result.stderr).unwrap()
        } else {
            Project::for_update(tmp.path()).err().unwrap()
        };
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
fn native_loopback_registry_decodes_chunked_utf8_and_rejects_unsafe_origins() {
    if std::env::var_os("EIDOS_TEST_NATIVE").is_none() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let write_manifest = |url: &str| {
        fs::write(root.join("Eidos.toml"),format!("[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\nregistry='{url}'\n[dependencies]\nLib={{package='lib',version='1'}}")).unwrap()
    };
    fs::write(root.join("main.eidos"), "main :: () => Lib.answer();").unwrap();
    for url in [
        "http://remote.invalid",
        "http://127.0.0.1.evil.invalid",
        "https://me@localhost",
        "https://localhost/?x",
        "https://localhost/#frag",
        "http://[::2]",
    ] {
        write_manifest(url);
        let result = compiler()
            .arg("check")
            .arg(root)
            .arg("--offline")
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("HTTPS registry"),
            "{url} {result:?}"
        );
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    write_manifest(&format!("http://{}/reg/", listener.local_addr().unwrap()));
    let body = package("lib", "pub answer :: () -> Text { () => \"海🌊\" }", "");
    let task = thread::spawn(move || {
        for data in [index(&body), body] {
            let mut stream = accept(&listener);
            let reader = BufReader::new(&stream);
            for line in reader.lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            let mut chunks =
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
                    .to_vec();
            for byte in data.bytes() {
                chunks.extend_from_slice(b"1;x=y\r\n");
                chunks.push(byte);
                chunks.extend_from_slice(b"\r\n");
            }
            chunks.extend_from_slice(b"0\r\nExample: ok\r\n\r\n");
            stream.write_all(&chunks).unwrap();
        }
    });
    let output = compiler().arg("lock").arg(root).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    task.join().unwrap();
    let reply = compiler()
        .arg("interpret")
        .arg(root)
        .args(["--offline", "--locked"])
        .output()
        .unwrap();
    assert!(reply.status.success(), "{reply:?}");
    assert_eq!(String::from_utf8(reply.stdout).unwrap(), "\"海🌊\"\n");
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
    let label = "海🙂\n\r\t\u{8}\u{c}\"\\\u{1f}";
    fs::write(root.join("label.txt"), label).unwrap();
    fs::write(root.join("ignored.txt"), "not a package input").unwrap();
    let dest = root.join("registry");
    let pack = || {
        compiler()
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
    assert_eq!(files["label.txt"], label);
    // Insert the keys in reverse order and check all bytes against serde_json.
    let mut expected = serde_json::Map::new();
    for key in ["label.txt", "hello.eidos", "Eidos.toml"] {
        expected.insert(
            key.to_owned(),
            json!(fs::read_to_string(root.join(key)).unwrap()),
        );
    }
    assert_eq!(bytes, serde_json::to_vec(&expected).unwrap());
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(dest.join("hello/index.json")).unwrap()).unwrap();
    assert_eq!(index["1.2.0"], blake3::hash(&bytes).to_string());
    if std::env::var_os("EIDOS_TEST_NATIVE").is_some() {
        let reference = root.join("reference");
        let output = Command::new(env!("CARGO_BIN_EXE_eidosc"))
            .arg("package")
            .arg(root)
            .arg("-o")
            .arg(&reference)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        for key in ["hello/1.2.0.json", "hello/index.json"] {
            assert_eq!(
                fs::read(dest.join(key)).unwrap(),
                fs::read(reference.join(key)).unwrap()
            );
        }
    }
    fs::write(root.join("label.txt"), "changed").unwrap();
    assert!(!pack().status.success());
    assert_eq!(fs::read(bundle).unwrap(), bytes);
}

#[test]
fn independent_publishers_share_the_index_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let registry = root.join("registry");
    let mut jobs = Vec::new();
    for patch in 0..4 {
        let src = root.join(format!("v{patch}"));
        fs::create_dir(&src).unwrap();
        fs::write(
            src.join("Eidos.toml"),
            format!("[package]\nname='demo'\nversion='1.0.{patch}'\nentry='lib.eidos'"),
        )
        .unwrap();
        fs::write(src.join("lib.eidos"), format!("main :: () => {patch};")).unwrap();
        let mut cmd = if patch % 2 == 0 {
            compiler()
        } else {
            Command::new(env!("CARGO_BIN_EXE_eidosc"))
        };
        jobs.push(
            cmd.arg("package")
                .arg(src)
                .arg("-o")
                .arg(&registry)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }
    for job in jobs {
        let result = job.wait_with_output().unwrap();
        assert!(result.status.success(), "{result:?}");
    }
    let folder = registry.join("demo");
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join("index.json")).unwrap()).unwrap();
    for patch in 0..4 {
        let version = format!("1.0.{patch}");
        let bytes = fs::read(folder.join(format!("{version}.json"))).unwrap();
        assert_eq!(index[&version], blake3::hash(&bytes).to_string());
    }
}
