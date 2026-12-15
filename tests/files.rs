use eidosc::{Build, CheckedProgram, Emit, check};
use std::{fs, path::Path, process::Command};

#[path = "support/allocator.rs"]
mod allocator;

fn config(dir: &Path, name: &str) -> Build {
    Build {
        output: dir.join(name).with_extension(Emit::Exe.extension()),
        emit: Emit::Exe,
        links: vec![],
        native_cpu: false,
        scalar: false,
    }
}
fn observe(dir: &Path, program: &CheckedProgram) -> Build {
    stream_build(dir, program, false)
}
fn stream_build(dir: &Path, program: &CheckedProgram, fail: bool) -> Build {
    let mut unit = program.compile_llvm(Some("main"), None).unwrap();
    if cfg!(feature = "asan-tests") {
        unit.enable_address_sanitizer().unwrap()
    }
    unit.source = unit
        .source
        .replace("@eidos_rt_open(", "@observed_open(")
        .replace("@eidos_rt_close(", "@observed_close(");
    let mut cfg = config(dir, "llvm");
    if fail {
        unit.source = unit
            .source
            .replace("@eidos_rt_read_block(", "@fail_second_read(");
        cfg.links.push(allocator::instrument(&mut unit, dir, false));
    }
    let helper = dir.join("file.o");
    assert!(
        Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args(["-c", "tests/fixtures/count_file.c", "-o"])
            .arg(&helper)
            .status()
            .unwrap()
            .success()
    );
    cfg.links.push(helper);
    cfg.write_llvm(&unit).unwrap();
    cfg
}
fn run(build: &Build, paths: &[String], counts: Option<&str>) -> String {
    let result = Command::new(&build.output).args(paths).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    if let Some(counts) = counts {
        assert_eq!(String::from_utf8_lossy(&result.stderr).trim(), counts)
    }
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn closes_each_open_file_once_including_early_returns_and_failed_reads() {
    let source = r#"
        first :: Text ->{IO} Option(Option(Text)) {
            (path) => File.withRead(path, file => {
                text := File.readText(file)?;
                Some(text)
            })
        }
        main :: () {
            paths := args();
            good := get(paths,0) orelse "";
            bad := get(paths,1) orelse "";
            missing := get(paths,2) orelse "";
            capture := [1,2];
            noFile := File.withRead(missing, file => trace(len(capture)));
            invalid := File.withWrite("bad\0name", file => trace(42));
            (first(good),first(bad),noFile,invalid)
        }
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    assert!(program.signature("main").unwrap().contains("IO"));
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let paths = ["天气 🌙.txt", "invalid.txt", "absent.txt"]
        .map(|name| dir.join(name).to_str().unwrap().to_owned());
    let s = format!("{}🌙\0\r\n终", "x".repeat(4095));
    fs::write(&paths[0], &s).unwrap();
    fs::write(&paths[1], [0xff, 0x80]).unwrap();
    let expected = format!("(Some(Some({s:?})), Some(None), None, None)\n");
    assert_eq!(
        program.interpret_with_args("main", &paths).unwrap(),
        expected
    );
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    assert_eq!(run(&rust, &paths, None), expected);
    assert_eq!(
        run(&observe(dir, &program), &paths, Some("4 2 2")),
        expected
    );
}

#[test]
fn nested_scopes_copy_text_and_preserve_cursor_order() {
    let source = r#"
        main :: () {
            paths := args();
            from := get(paths,0) orelse "";
            to := get(paths,1) orelse "";
            File.withRead(from,input => File.withWrite(to,output => {
                first := File.readText(input)?;
                last := File.readText(input)?;
                wrote := File.writeText(output,first);
                Some((wrote,File.writeText(output,"!"),last))
            }))
        }
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let paths = ["in.txt", "副本.txt"].map(|name| dir.join(name).to_str().unwrap().to_owned());
    let text = "hello\r\n🐱\0";
    fs::write(&paths[0], text).unwrap();
    let expected = "Some(Some(Some((true, true, \"\"))))\n";
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    let llvm = observe(dir, &program);
    for mode in 0..3 {
        fs::write(&paths[1], "original text that must be truncated").unwrap();
        let out = match mode {
            0 => program.interpret_with_args("main", &paths).unwrap(),
            1 => run(&rust, &paths, None),
            _ => run(&llvm, &paths, Some("2 2 2")),
        };
        assert_eq!(out, expected);
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), format!("{text}!"));
    }
}

#[test]
fn scope_checker_rejects_escape_aliasing_and_effect_erasure() {
    for expr in [
        "file",
        "[file]",
        "Some(file)",
        "fn() { File.readText(file) }",
        "fn() { File.readBytes(file,1) }",
        "File.readBytes(file)",
        "File.foldBytes(file,1,fn(s,bytes){fn(){File.readBytes(file,1)}},fn(){None})",
        "@typeName(file)",
        "{ second := file; File.readText(second) }",
    ] {
        let source = format!(r#"main :: () => File.withRead("path",file => {expr});"#);
        assert_eq!(check(&source).unwrap_err().code, "E402", "{expr}");
    }
    assert_eq!(
        check(r#"main :: () -> Option(i32) { () => File.withRead("input",file => 1) }"#)
            .unwrap_err()
            .code,
        "E304"
    );
    assert!(
        check(r#"main :: () => File.withWrite("output",file => File.readText(file));"#).is_err()
    );
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("output.txt");
    let source = format!(
        "main :: () => @eval(File.withWrite({:?},file => File.writeText(file,\"bad\")));",
        path.to_str().unwrap()
    );
    assert!(check(&source).is_err());
    assert!(!path.exists());
}

#[test]
fn byte_streams_preserve_every_byte_and_stop_at_the_requested_limit() {
    let program = CheckedProgram::analyze(include_str!("fixtures/bytes.eidos")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let paths = ["原始.bin", "副本.bin"].map(|name| dir.join(name).to_str().unwrap().to_owned());
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    let llvm = observe(dir, &program);
    for size in [0usize, 1, 4095, 4096, 4097, 8193, 131079] {
        let bytes: Vec<_> = (0..size).map(|i| i as u8).collect();
        fs::write(&paths[0], &bytes).unwrap();
        let expected = format!(
            "Some(Some(Some((None, 0, {}, {}, 0, true, true, true))))\n",
            size.min(4097),
            size.saturating_sub(4097)
        );
        for mode in 0..3 {
            fs::write(&paths[1], b"old").unwrap();
            let printed = match mode {
                0 => program.interpret_with_args("main", &paths).unwrap(),
                1 => run(&rust, &paths, None),
                _ => run(&llvm, &paths, Some("2 2 2")),
            };
            assert_eq!(printed, expected, "mode {mode} length {size}");
            assert_eq!(fs::read(&paths[1]).unwrap(), bytes);
        }
    }
}

#[test]
fn byte_read_keeps_the_remaining_utf8_and_shares_storage_with_text() {
    let program = CheckedProgram::analyze(
        r#"
        main :: () => File.withRead(get(args(),0) orelse "", f => {
            bytes := File.readBytes(f,2)?;
            text := File.readText(f)?;
            Some((bytes,Text.fromBytes(bytes),text))
        });
    "#,
    )
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let paths = [dir.join("mixed").to_str().unwrap().to_owned()];
    fs::write(&paths[0], b"\xff\x00\xe6\x9c\x88").unwrap();
    let expected = "Some(Some(([255, 0], None, \"月\")))\n";
    assert_eq!(
        program.interpret_with_args("main", &paths).unwrap(),
        expected
    );
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    assert_eq!(run(&rust, &paths, None), expected);
    assert_eq!(
        run(&observe(dir, &program), &paths, Some("1 1 1")),
        expected
    );
}

#[test]
fn folds_copy_binary_data_without_reordering_writes() {
    let program = CheckedProgram::analyze(include_str!("fixtures/stream.eidos")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let paths = ["source", "copy"].map(|name| dir.join(name).to_str().unwrap().to_owned());
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    let llvm = observe(dir, &program);
    for size in [0usize, 4096, 8193, 73728] {
        let bytes: Vec<_> = (0..size).map(|i| (i + i / 4096) as u8).collect();
        fs::write(&paths[0], &bytes).unwrap();
        for mode in 0..3 {
            fs::write(&paths[1], b"old").unwrap();
            let printed = match mode {
                0 => program.interpret_with_args("main", &paths).unwrap(),
                1 => run(&rust, &paths, None),
                _ => run(&llvm, &paths, Some("2 2 2")),
            };
            assert_eq!(printed, format!("Some(Some(Some((true, {size}))))\n"));
            assert_eq!(fs::read(&paths[1]).unwrap(), bytes);
        }
    }
}

#[test]
fn read_only_steps_reuse_one_buffer_and_consumers_keep_distinct_chunks() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("test.bin");
    let source = format!(
        r#"
        main :: () => File.withRead({:?}, f =>
            File.foldBytes(f, 2, fn(n,bytes){{n+Array.size(bytes)}},0)
        );
    "#,
        path.to_str().unwrap()
    );
    let program = CheckedProgram::analyze(&source).unwrap();
    let mut unit = program.compile_llvm(Some("main"), None).unwrap();
    if cfg!(feature = "asan-tests") {
        unit.enable_address_sanitizer().unwrap();
    }
    let mut build = config(dir, "measured");
    build
        .links
        .push(allocator::instrument(&mut unit, dir, false));
    build.write_llvm(&unit).unwrap();
    for size in [0, 1, 4, 5, 65537] {
        fs::write(&path, vec![255; size]).unwrap();
        assert_eq!(
            run(&build, &[], Some("1 1")),
            format!("Some(Some({size}))\n")
        );
    }
    fs::write(&path, [255, 128, 0, 13, 10]).unwrap();
    let source = format!(
        r#"
        count :: (n,items) => trace(n+len(items));
        main :: () {{
            p := {:?};
            step := get([count],0) orelse count;
            invalid := File.withRead(p,f=>File.foldBytes(f,0,step,trace(9)));
            sum := File.withRead(p,f=>File.foldBytes(f,2,step,0));
            saved := File.withRead(p,f=>File.foldBytes(f,2,Array.append,[]));
            (invalid,sum,saved)
        }}
    "#,
        path.to_str().unwrap()
    );
    let program = CheckedProgram::analyze(&source).unwrap();
    let expected =
        "9\n2\n4\n5\n(Some(None), Some(Some(5)), Some(Some([[255, 128], [0, 13], [10]])))\n";
    assert_eq!(program.interpret("main").unwrap(), expected);
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    assert_eq!(run(&rust, &[], None), expected);
    assert_eq!(run(&observe(dir, &program), &[], Some("3 3 3")), expected);
}

#[test]
fn read_failure_releases_owned_chunks_state_and_captures_before_close() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("data.bin");
    fs::write(&path, [1, 2, 3, 4, 5]).unwrap();
    let source = format!(
        r#"
        main :: () => File.withRead({:?},f=>{{
            xs:=[7];
            File.foldBytes(f,2,fn(s,chunk){{
                seen := trace(len(xs));
                Array.append(s,chunk)
            }},[])
        }});
    "#,
        path.to_str().unwrap()
    );
    let program = CheckedProgram::analyze(&source).unwrap();
    let build = stream_build(dir, &program, true);
    let result = Command::new(&build.output).output().unwrap();
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).replace("\r\n", "\n"),
        "1\nSome(None)\n"
    );
    let events = String::from_utf8_lossy(&result.stderr);
    let mut counts = events.lines().collect::<Vec<_>>();
    counts.sort();
    // xs, the initial state and two read buffers. Unique append grows
    // the state with realloc, so there is no fifth malloc.
    assert_eq!(counts, ["1 1 1", "4 4"]);
}

#[test]
fn exclusive_create_never_follows_existing_links_or_runs_a_failed_callback() {
    let src = r#"main :: () {
        path := get(args(),0) orelse "";
        File.withCreate(path, file => trace(File.writeText(file,"new")))
    }"#;
    let program = CheckedProgram::analyze(src).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    let llvm = observe(dir, &program);
    let input = dir.join("original");
    fs::write(&input, "original").unwrap();
    let hard = dir.join("hard");
    fs::hard_link(&input, &hard).unwrap();
    let mut aliases = vec![hard, dir.join(".").join("original")];
    let link = dir.join("symbolic");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&input, &link).unwrap();
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_file(&input, &link);
    if link.exists() {
        aliases.push(link);
    }
    for path in aliases.into_iter().chain([dir.join("new")]) {
        let exists = path.exists();
        let expected = if exists {
            "None\n"
        } else {
            "true\nSome(true)\n"
        };
        let args = [path.to_string_lossy().into_owned()];
        for build in [None, Some(&rust), Some(&llvm)] {
            let output = match build {
                None => program.interpret_with_args("main", &args).unwrap(),
                Some(cfg) => run(
                    cfg,
                    &args,
                    std::ptr::eq(cfg, &llvm).then_some(if exists { "1 0 0" } else { "1 1 1" }),
                ),
            };
            assert_eq!(output, expected);
            assert_eq!(fs::read(&input).unwrap(), b"original");
            if !exists {
                assert_eq!(fs::read(&path).unwrap(), b"new");
                fs::remove_file(&path).unwrap();
            }
        }
    }
    assert_eq!(
        check(r#"main :: () => File.withCreate("x", file => file);"#)
            .unwrap_err()
            .code,
        "E402"
    );
}
