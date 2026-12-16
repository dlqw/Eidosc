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
        .replace("@eidos_rt_try_open(", "@observed_try_open(")
        .replace("@eidos_rt_try_close(", "@observed_try_close(")
        .replace("@eidos_rt_open(", "@observed_open(")
        .replace("@eidos_rt_close(", "@observed_close(");
    let mut cfg = config(dir, "llvm");
    if fail {
        unit.source = unit
            .source
            .replace("@observed_try_close(", "@fail_close(")
            .replace("@eidos_rt_write(", "@fail_write(")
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

#[test]
fn structured_file_errors_and_positions_agree_across_backends() {
    let source = r#"
    main :: () {
        paths := args();
        path := get(paths,0) orelse "";
        missing := get(paths,1) orelse "";
        bad := File.readAllText(missing);
        invalid := File.readAllText("");
        nullPath := File.readAllBytes("bad\0name");
        write := File.writeAllBytes(path, [195,169,255,7,8]);
        bytes := File.readAllBytes(path);
        invalidText := File.tryWithRead(path,f=>{
            text := File.tryReadText(f)?;
            Ok(trace(text))
        });
        exists := File.tryWithCreate(path, f => trace(File.tryWriteText(f,"oops")));
        negative := File.tryWithRead(path, f => File.tryReadBytes(f,18446744073709551615));
        zero := File.tryWithRead(path,f=>File.tryReadBytes(f,0));
        empty := File.tryWithRead(path,f=>File.tryFoldBytes(f,0,fn(n,b){Ok(n+len(b))},0));
        ok := File.writeAllText(path,"天气");
        text := File.readAllText(path);
        ((bad,invalid,nullPath,write,bytes,invalidText),(exists,negative,zero,empty,ok,text))
    }
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let paths = ["天气.bin", "missing"].map(|s| dir.join(s).to_str().unwrap().to_string());
    let expected = "((Err(NotFound), Err(InvalidPath), Err(InvalidPath), Ok(()), Ok([195, 169, 255, 7, 8]), Err(InvalidUtf8(2))), (Err(AlreadyExists), Err(InvalidCount), Ok([]), Err(InvalidCount), Ok(()), Ok(\"天气\")))\n";
    assert_eq!(
        program.interpret_with_args("main", &paths).unwrap(),
        expected
    );
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    assert_eq!(run(&rust, &paths, None), expected);
    assert_eq!(
        run(&observe(dir, &program), &paths, Some("12 8 8")),
        expected
    );
}
#[test]
fn structured_fold_short_circuits_and_borrows_outer_stream() {
    let source = r#"
    collect :: Array(Array(u8)) -> Array(u8) -> Result(File.Error, Array(Array(u8))) {
        (s,b) => Ok(Array.append(s,b))
    }
    main :: () {
        paths := args();
        path := get(paths,0) orelse "";
        to := get(paths,1) orelse "";
        step := get([collect],0) orelse collect;
        saved := File.tryWithRead(path,f=>File.tryFoldBytes(f,2,step,[]));
        copy := File.tryWithRead(path,f=>File.tryWithWrite(to,out=>
            File.tryFoldBytes(f,2,fn(n,b){
                _ := File.tryWriteBytes(out,b)?;
                Ok(n+Array.size(b))
            },0)));
        stop := File.tryWithRead(path,f=>{
            failed := File.tryFoldBytes(f,2,fn(n,b){match {
                (0) => Ok(n+len(b)),
                (_) => Err(File.WriteFailed),
            }(n)},0);
            rest := File.tryReadBytes(f,2)?;
            Ok((failed,rest))
        });
        (saved,copy,stop)
    }
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let paths = ["data", "copy"].map(|s| dir.join(s).to_str().unwrap().to_string());
    fs::write(&paths[0], [1, 2, 3, 4, 5]).unwrap();
    let expected = "(Ok([[1, 2], [3, 4], [5]]), Ok(5), Ok((Err(WriteFailed), [5])))\n";
    assert_eq!(
        program.interpret_with_args("main", &paths).unwrap(),
        expected
    );
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    assert_eq!(run(&rust, &paths, None), expected);
    assert_eq!(
        run(&observe(dir, &program), &paths, Some("4 4 4")),
        expected
    );
    assert_eq!(fs::read(&paths[1]).unwrap(), [1, 2, 3, 4, 5]);
}
#[test]
fn structured_failures_release_managed_payloads_and_preserve_first_error() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("source");
    fs::write(&path, [1, 2, 3, 4, 5]).unwrap();
    let source = format!(
        r#"
        main :: () {{
            path := {:?};
            a := File.tryWithRead(path,f=>File.tryFoldBytes(f,2,fn(s,b){{Ok(Array.append(s,b))}},[]));
            b := File.readAllBytes(path);
            c := File.writeAllText(path,"abc");
            (a,b,c)
        }}
    "#,
        path.to_str().unwrap()
    );
    let program = CheckedProgram::analyze(&source).unwrap();
    let build = stream_build(dir, &program, true);
    let result = Command::new(&build.output).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        "(Err(ReadFailed), Err(CloseFailed), Err(WriteFailed))"
    );
    let events = String::from_utf8_lossy(&result.stderr);
    assert!(events.lines().any(|l| l == "3 3 3"), "{events}");
    let counts = events
        .lines()
        .find(|l| *l != "3 3 3")
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>();
    assert_eq!(counts[0], counts[1]);
}
#[test]
fn structured_scopes_reject_handle_escape() {
    for name in [
        "File.tryWithRead",
        "File.tryWithWrite",
        "File.tryWithCreate",
    ] {
        assert_eq!(
            check(&format!(r#"main :: () => {name}("x", file => Ok(file));"#))
                .unwrap_err()
                .code,
            "E402"
        );
    }
}

#[test]
fn system_directories_and_environment_agree_across_backends() {
    let source = r#"
        main :: () {
            ps := args();
            dir := Array.get(ps,0) orelse "";
            path := Array.get(ps,1) orelse "";
            created := Directory.create(dir);
            second := Directory.create(dir);
            before := Directory.list(dir);
            written := File.writeAllText(path,"data");
            active := Directory.removeEmpty(dir);
            inside := Directory.list(dir);
            invalid := Directory.list(path);
            file := File.readAllText(path);
            removed := File.remove(path);
            empty := Directory.removeEmpty(dir);
            missing := Directory.list(dir);
            env := Env.lookup("EIDOS_TEST_MISSING_416AA29B");
            bad := Env.get("a=b");
            current := Result.map(s=>Text.byteLength(s)>0,Directory.current());
            ((created,second,before,written),(active,inside,invalid,file),(removed,empty,missing,env,bad,current))
        }
    "#;
    let p = CheckedProgram::analyze(source).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let root = dir.join("目录 🌙");
    let paths = [root.clone(), root.join("数据 🦀.txt")].map(|p| p.to_str().unwrap().to_string());
    let expected = "((Ok(()), Err(AlreadyExists), Ok([]), Ok(())), (Err(NotEmpty), Ok([\"数据 🦀.txt\"]), Err(NotDirectory), Ok(\"data\")), (Ok(()), Ok(()), Err(NotFound), Ok(None), Err(InvalidName), Ok(true)))\n";
    assert_eq!(p.interpret_with_args("main", &paths).unwrap(), expected);
    let rust = config(dir, "rust");
    rust.write(&p.compile(Some("main")).unwrap()).unwrap();
    assert_eq!(run(&rust, &paths, None), expected);
    assert_eq!(run(&observe(dir, &p), &paths, Some("2 2 2")), expected);
    assert!(!root.exists());
}

#[test]
fn system_environment_handles_long_unicode_and_missing_values() {
    let source = r#"main :: () => (Env.get("EIDOS_TEST_VALUE"),Env.lookup("EIDOS_TEST_EMPTY"),Env.get("EIDOS_TEST_MISSING"),Env.get("x\0y"));"#;
    let p = CheckedProgram::analyze(source).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let value = "🏔茶水".repeat(300);
    for backend in ["llvm", "rust"] {
        let build = config(dir, backend);
        if backend == "llvm" {
            build
                .write_llvm(&p.compile_llvm(Some("main"), None).unwrap())
                .unwrap()
        } else {
            build.write(&p.compile(Some("main")).unwrap()).unwrap()
        }
        let result = Command::new(&build.output)
            .env("EIDOS_TEST_VALUE", &value)
            .env("EIDOS_TEST_EMPTY", "")
            .env_remove("EIDOS_TEST_MISSING")
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(
            String::from_utf8(result.stdout).unwrap().trim(),
            format!("(Ok(\"{value}\"), Ok(Some(\"\")), Err(NotFound), Err(InvalidName))")
        );
    }
    assert_eq!(
        check(r#"main :: () => Directory.readNames(".");"#)
            .unwrap_err()
            .code,
        "E401"
    );
    assert!(check(r#"main :: () => @eval(Env.get("PATH"));"#).is_err());
}

#[test]
fn system_process_preserves_argument_boundaries_and_exit_status() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let child = dir
        .join("child with spaces")
        .with_extension(Emit::Exe.extension());
    let helper = dir.join("child.rs");
    fs::write(
        &helper,
        r##"fn main(){
        let args:Vec<_>=std::env::args().skip(1).collect();
        assert_eq!(args,["","x y","qu\"ote","你好🌙","\\","back\\\"slash","; & | $","a b\\",""]);
        std::process::exit(37);
    }"##,
    )
    .unwrap();
    assert!(
        Command::new("rustc")
            .arg(&helper)
            .arg("-o")
            .arg(&child)
            .status()
            .unwrap()
            .success()
    );
    let source = r#"
        main :: () {
            program := Array.get(args(),0) orelse "";
            missing := Array.get(args(),1) orelse "";
            (Process.run(program,["","x y","qu\"ote","你好🌙","\\","back\\\"slash","; & | $","a b\\",""]),
             Process.run(missing,[]), Process.run(program,["bad\0arg"]),Process.run("",[]))
        }
    "#;
    let program = CheckedProgram::analyze(source).unwrap();
    let paths =
        [child, dir.join("missing-program-123.exe")].map(|p| p.to_str().unwrap().to_owned());
    let expected = "(Ok(Exited(37)), Err(NotFound), Err(InvalidArgument), Err(InvalidArgument))\n";
    assert_eq!(
        program.interpret_with_args("main", &paths).unwrap(),
        expected
    );
    let rust = config(dir, "rust");
    rust.write(&program.compile(Some("main")).unwrap()).unwrap();
    assert_eq!(run(&rust, &paths, None), expected);
    let llvm = config(dir, "llvm");
    llvm.write_llvm(&program.compile_llvm(Some("main"), None).unwrap())
        .unwrap();
    assert_eq!(run(&llvm, &paths, None), expected);
    assert_eq!(
        check(r#"main :: () => Process.invoke("x");"#)
            .unwrap_err()
            .code,
        "E401"
    );
}

#[test]
fn exact_capacity_does_not_resize_and_probe_preserves_byte_order() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("boundary.bin");
    let source = format!(
        r#"
        main :: () => File.tryWithRead({:?}, file=>{{
            bytes := File.tryReadBytes(file,8193)?;
            after := File.tryReadBytes(file,1)?;
            Ok((Array.size(bytes),Array.get(bytes,4096),Array.get(bytes,8192),Array.get(after,0)))
        }});
    "#,
        path.to_str().unwrap()
    );
    let program = CheckedProgram::analyze(&source).unwrap();
    let mut unit = program.compile_llvm(Some("main"), None).unwrap();
    unit.source = unit.source.replace("@realloc(", "@observed_file_resize(");
    let obj = tmp.path().join("file.o");
    assert!(
        Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args(["-c", "tests/fixtures/count_file.c", "-o"])
            .arg(&obj)
            .status()
            .unwrap()
            .success()
    );
    let mut build = config(tmp.path(), "limits");
    build.links.push(obj);
    build.write_llvm(&unit).unwrap();
    for (size, resizes, answer) in [
        (4095, 0, "Ok((4095, None, None, None))"),
        (4096, 0, "Ok((4096, None, None, None))"),
        (4097, 1, "Ok((4097, Some(80), None, None))"),
        (8192, 1, "Ok((8192, Some(80), None, None))"),
        (8193, 2, "Ok((8193, Some(80), Some(160), None))"),
        (8194, 2, "Ok((8193, Some(80), Some(160), Some(161)))"),
    ] {
        fs::write(
            &path,
            (0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>(),
        )
        .unwrap();
        let result = Command::new(&build.output).output().unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), answer);
        assert_eq!(
            String::from_utf8(result.stderr).unwrap().lines().count(),
            resizes,
            "{size}"
        );
    }
    fs::write(&path, vec![1; 4096]).unwrap();
    let fault = stream_build(tmp.path(), &program, true);
    let result = Command::new(&fault.output).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("ReadFailed")
    );
}
