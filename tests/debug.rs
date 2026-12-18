use eidosc::Project;
use std::{path::Path, process::Command};

fn run(program: &str, args: &[&str], file: &Path) -> String {
    let output = command(program).args(args).arg(file).output().unwrap();
    assert!(
        output.status.success(),
        "{}: {}",
        program,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}
const COMPILER: &str = env!("CARGO_BIN_EXE_eidosc");
fn command(program: &str) -> Command {
    if program == COMPILER
        && let Some(exe) = std::env::var_os("EIDOS_TEST_NATIVE")
    {
        return Command::new(exe);
    }
    Command::new(program)
}
const VALUES: &str = "tests/fixtures/debug_values.eidos";

#[test]
fn numeric_and_sequence_examples_have_verified_cross_target_debug_info() {
    let dir = tempfile::tempdir().unwrap();
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        for source in [
            "examples/integer_bytes.eidos",
            "tests/fixtures/max_integer.eidos",
            "tests/fixtures/integer_layout.eidos",
            "examples/bigint.eidos",
            "examples/decimal.eidos",
            "examples/sequence.eidos",
        ] {
            let stem = Path::new(source).file_stem().unwrap().to_str().unwrap();
            let file = dir.path().join(format!("{target}-{stem}.o"));
            run(
                COMPILER,
                &[
                    "build", source, "--entry", "main", "-g", "--target", target, "--emit", "obj",
                    "-o",
                ],
                &file,
            );
            let report = run("llvm-dwarfdump", &["--verify"], &file);
            assert!(report.contains("No errors"), "{target} {source}: {report}");
            if source.ends_with("integer_layout.eidos") {
                let info = run("llvm-dwarfdump", &["--debug-info"], &file);
                // The 8192-byte u65535 follows a 48-byte u257 slot.
                // Neither the sign bit nor unused padding is a field.
                check_record_layout(
                    &info,
                    "Storage.Row.Storage.Row",
                    8304,
                    &[0, 4, 16, 32, 48, 96, 8288],
                );
            }
        }
    }
}

fn check_record_layout(info: &str, name: &str, bytes: usize, offsets: &[u32]) {
    let record = info
        .split("DW_TAG_structure_type")
        .skip(1)
        .find(|entry| {
            entry
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("\"{name}\""))
        })
        .unwrap();
    assert!(
        record.contains(&format!("DW_AT_byte_size\t(0x{bytes:02x})")),
        "{record}"
    );
    let positions = record
        .lines()
        .filter_map(|line| line.split_once("DW_AT_data_member_location"))
        .map(|(_, s)| {
            u32::from_str_radix(s.trim().trim_start_matches("(0x").trim_end_matches(')'), 16)
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(positions, offsets, "{record}");
}

#[test]
fn dwarf_layout_tracks_padding_vector_alignment_and_recursive_storage() {
    let dir = tempfile::tempdir().unwrap();
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let file = dir.path().join("values.o");
        run(
            COMPILER,
            &[
                "build", VALUES, "--entry", "main", "-g", "--target", target, "--emit", "obj", "-o",
            ],
            &file,
        );
        assert!(run("llvm-dwarfdump", &["--verify"], &file).contains("No errors"));
        let info = run("llvm-dwarfdump", &["--debug-info"], &file);
        for (name, bytes, offsets) in [
            ("Packet", 24, &[0, 8, 16][..]),
            ("(u7, u24, i65, u257, u8)", 96, &[0, 4, 16, 32, 80][..]),
            ("(Packet, Option(i32))", 32, &[0, 24][..]),
            ("(u8, Simd(f32, 3), u16)", 48, &[0, 16, 32][..]),
            ("List(i32).Cons", 12, &[0, 4][..]),
            ("List(i32)", 16, &[0, 4][..]),
            ("List(i32).storage", 40, &[0, 8, 16, 24][..]),
            ("Array(i32).storage", 32, &[0, 8, 16, 24, 32][..]),
        ] {
            check_record_layout(&info, name, bytes, offsets);
        }
        assert!(info.contains("List(i32).Cons") && info.contains("List(i32).storage *"));
    }
}

#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn codeview_records_include_fields_and_stack_locations() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("locals.exe");
    run(COMPILER, &["build", VALUES, "-g", "-o"], &file);
    let out = Command::new(&file).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), "Some(7)");
    let dump = run(
        "llvm-pdbutil",
        &["dump", "-types", "-symbols", "-modi=0"],
        &file.with_extension("pdb"),
    );
    for text in [
        "(Packet, Option(i32))",
        "List(i32).Cons",
        "Array(i32).storage",
        "S_DEFRANGE_FRAMEPOINTER_REL",
    ] {
        assert!(dump.contains(text), "{text}");
    }
    for (field, offset) in [("_1", 8), ("_1", 24), ("_2", 16), ("_2", 32)] {
        assert!(
            dump.lines()
                .any(|s| s.contains(&format!("name = `{field}`"))
                    && s.contains(&format!("offset = {offset},")))
        );
    }
}
#[test]
fn elf_objects_carry_verified_line_tables_and_scalar_locations() {
    let dir = tempfile::tempdir().unwrap();
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let file = dir.path().join("weather.o");
        run(
            COMPILER,
            &[
                "build",
                "examples/weather",
                "-g",
                "--target",
                target,
                "--emit",
                "obj",
                "--no-cache",
                "-o",
            ],
            &file,
        );
        let verify = run("llvm-dwarfdump", &["--verify"], &file);
        assert!(verify.contains("No errors"), "{verify}");
        let dump = run("llvm-dwarfdump", &["--debug-info", "--debug-line"], &file);
        for expected in [
            "Units.celsius",
            "fahrenheit",
            "DW_AT_location",
            "Station.readings",
            "station.eidos",
            "temperatures.eidos",
        ] {
            assert!(dump.contains(expected), "{expected}: {dump}");
        }
    }
}

#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn windows_pdb_survives_the_staging_directory() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("weather output.exe");
    for _ in 0..2 {
        run(
            COMPILER,
            &[
                "build",
                "examples/weather",
                "--locked",
                "--debug",
                "--cache-dir",
                dir.path().to_str().unwrap(),
                "-o",
            ],
            &file,
        );
        let exe = Command::new(&file).output().unwrap();
        assert!(exe.status.success());
        assert_eq!(
            String::from_utf8(exe.stdout).unwrap().trim(),
            r#"(("daily", "°C"), [0, 10, 20, 30])"#
        );
        let info = run("llvm-readobj", &["--coff-debug-directory"], &file);
        let pdb = file.with_extension("pdb");
        assert!(info.contains(&pdb.display().to_string()), "{info}");
        let dump = run("llvm-pdbutil", &["dump", "-symbols", "-l", "-modi=0"], &pdb);
        for expected in [
            "main.eidos",
            "Units.celsius",
            "fahrenheit",
            "S_DEFRANGE",
            "temperatures.eidos",
        ] {
            assert!(dump.contains(expected), "{expected}: {dump}");
        }
    }
}

#[test]
fn debug_records_compose_with_sanitizer_and_tail_calls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("测试 debug.eidos");
    std::fs::write(&path,"@tailrec\npub count :: i32 -> i32 {\n    (0) => 42,\n    (n) => count(n - 1),\n}\nmain :: () => count(10000);").unwrap();
    let p = Project::open(&path).unwrap();
    let program = p.analyze().unwrap();
    let normal = program.compile_llvm(Some("main"), None).unwrap();
    assert!(!normal.source.contains("!dbg"));
    let mut unit = program.compile_llvm_debug(Some("main"), None, &p).unwrap();
    assert!(unit.source.contains("musttail call"));
    assert!(unit.source.contains("!DILocation(line: 4,"));
    unit.enable_address_sanitizer().unwrap();
    assert!(unit.source.contains("sanitize_address !dbg"));
    eidosc::Build {
        emit: eidosc::Emit::Object,
        output: dir.path().join("count.o"),
        links: vec![],
        native_cpu: false,
        scalar: false,
    }
    .write_llvm(&unit)
    .unwrap();
}

const LOOPS: &str = "tests/fixtures/vector_report.eidos";

#[test]
fn numeric_maps_load_and_store_the_same_slot_only_on_the_unique_path() {
    let program =
        eidosc::CheckedProgram::analyze(include_str!("fixtures/vector_report.eidos")).unwrap();
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let native = std::env::var_os("EIDOS_TEST_NATIVE").is_some();
        let ir = if native {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("map.ll");
            run(
                COMPILER,
                &["build", LOOPS, "--target", target, "--emit", "llvm", "-o"],
                &path,
            );
            std::fs::read_to_string(path).unwrap()
        } else {
            program.compile_llvm(None, Some(target)).unwrap().source
        };
        let (_, body) = ir
            .split_once("br i1 %unique, label %inplace.test, label %start")
            .unwrap();
        let input = if native { "%y" } else { "%xs" };
        let (unique, shared) = body.split_once(&format!("ret ptr {input}")).unwrap();
        assert!(unique.contains("load float, ptr %slot"));
        assert!(unique.contains("store float %updated, ptr %slot"));
        assert!(!unique.contains(" = call ptr @"));
        let (copy, _) = shared.split_once("ret ptr %result").unwrap();
        if native {
            let allocator = copy
                .split_once("%result = call ptr @")
                .unwrap()
                .1
                .split_once("(i64 %n)")
                .unwrap()
                .0;
            assert!(ir.contains(&format!("define internal ptr @{allocator}(i64 %n)")));
            assert!(ir.contains(&format!("@{allocator}.destroy(")));
        } else {
            assert!(copy.contains("@array.new"));
        }
        assert!(copy.contains(&format!("@array.consumed(ptr {input}, i1 false)")));
    }
}

#[test]
fn optimized_loop_remarks_preserve_positions_without_debug_storage() {
    let dir = tempfile::tempdir().unwrap();
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let output = dir.path().join("loops.ll");
        let result = command(COMPILER)
            .args([
                "emit",
                LOOPS,
                "--target",
                target,
                "--vector-report",
                "--cache-stats",
                "--cache-dir",
            ])
            .arg(dir.path().join("cache"))
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        let report = String::from_utf8(result.stderr).unwrap();
        assert!(result.status.success(), "{report}");
        assert!(report.contains("LLVM cache disabled for --vector-report"));
        assert!(!dir.path().join("cache").exists());
        assert!(
            report
                .lines()
                .any(|s| s.contains("vector_report.eidos:2:")
                    && s.contains("[-Rpass=loop-vectorize]")),
            "{report}"
        );
        assert!(report.contains("src/llvm/rc.ll:"), "{report}");
        assert!(!report.contains("-ffast-math"));
        let ir = std::fs::read_to_string(output).unwrap();
        assert!(ir.contains("emissionKind: NoDebug"));
        assert!(!ir.contains("DILocalVariable"));
        assert!(!ir.contains("%local."));
    }
}

#[test]
fn vector_report_is_separate_from_program_output_and_rejects_disabled_modes() {
    let output = command(COMPILER)
        .args(["run", LOOPS, "--vector-report"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "15.0");
    let report = String::from_utf8(output.stderr).unwrap();
    assert!(report.contains("[-Rpass-analysis=loop-vectorize]"));
    for args in [&["--debug"][..], &["--scalar"], &["--backend", "rust"]] {
        let output = command(COMPILER)
            .args(["run", LOOPS, "--vector-report"])
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("--vector-report requires")
        );
    }
}

#[test]
fn memory_report_tracks_codegen_sites_without_modifying_the_module() {
    use eidosc::LlvmOptions;
    for (file, sites) in [
        (
            "examples/lists.eidos",
            &[
                "bumpHead @",
                "reuse candidate",
                "move field or retain if shared",
                "static node",
                "retain List(i32)",
            ][..],
        ),
        (
            "examples/parallel.eidos",
            &[
                "heap environment captures=1",
                "inline environment",
                "stack context Parallel.join",
                "array update map",
                "heap array range",
            ],
        ),
        (
            "tests/fixtures/shared_read.eidos",
            &[
                "borrow element",
                "discard element",
                "move element or retain if shared",
                "retain element",
            ],
        ),
        (
            "examples/updates.eidos",
            &[
                "array update Array.replace",
                "array update Array.append",
                "move element or retain if shared",
            ],
        ),
        (
            "examples/dictionaries.eidos",
            &["heap receiver", "forward receiver"],
        ),
    ] {
        let project = Project::open(file).unwrap();
        let mut program = project.analyze().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let output = folder.path().join("module.ll");
        let cli = |budget: &str, flags: &[&str]| {
            let r = command(COMPILER)
                .args([
                    "build",
                    file,
                    "--emit",
                    "llvm",
                    "--specialization-budget",
                    budget,
                ])
                .args(flags)
                .arg("-o")
                .arg(&output)
                .output()
                .unwrap();
            assert!(
                r.status.success(),
                "{file}: {}",
                String::from_utf8_lossy(&r.stderr)
            );
            (
                std::fs::read_to_string(&output).unwrap(),
                String::from_utf8(r.stderr).unwrap(),
            )
        };
        for specialization_budget in [0, 4096] {
            if std::env::var_os("EIDOS_TEST_NATIVE").is_some() {
                let limit = specialization_budget.to_string();
                let (plain, empty) = cli(&limit, &[]);
                let (observed, report) = cli(&limit, &["--memory-report"]);
                assert!(empty.is_empty(), "{empty}");
                assert_eq!(plain, observed);
                for site in sites {
                    assert!(report.contains(site), "{site} in {report}");
                }
            }
            let options = LlvmOptions {
                specialization_budget,
                ..Default::default()
            };
            let report = LlvmOptions {
                memory_sources: Some(&project),
                ..options
            };
            let plain = program.compile_llvm_with(Some("main"), options).unwrap();
            let observed = program.compile_llvm_with(Some("main"), report).unwrap();
            assert!(plain.memory_report.is_empty());
            assert_eq!(plain.source, observed.source);
            for site in sites {
                assert!(
                    observed.memory_report.contains(site),
                    "{site} in {}",
                    observed.memory_report
                );
            }
        }
        if std::env::var_os("EIDOS_TEST_NATIVE").is_some() {
            let (_, report) = cli("4096", &["--memory-report", "--no-node-reuse"]);
            assert!(!report.contains("reuse candidate"), "{report}");
        }
        program.disable_node_reuse().unwrap();
        let report = program
            .compile_llvm_with(
                Some("main"),
                LlvmOptions {
                    memory_sources: Some(&project),
                    ..Default::default()
                },
            )
            .unwrap()
            .memory_report;
        assert!(!report.contains("reuse candidate"), "{report}");
    }
}

#[test]
fn memory_report_is_independent_of_program_output_and_object_cache() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("values.eidos");
    std::fs::write(&file, "main :: () { xs := [1,2]; (xs,xs) }").unwrap();
    let mut reports = vec![];
    for status in ["miss", "hit"] {
        let output = command(COMPILER)
            .arg("run")
            .arg(&file)
            .args(["--memory-report", "--cache-stats", "--cache-dir"])
            .arg(folder.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            "([1, 2], [1, 2])"
        );
        let report = String::from_utf8(output.stderr).unwrap();
        assert!(
            report.contains("values.eidos:1:") && report.contains("retain Array(i32)"),
            "{report}"
        );
        assert!(report.contains(&format!("LLVM cache {status}")), "{report}");
        reports.push(report.split("LLVM cache").next().unwrap().to_owned());
    }
    assert_eq!(reports[0], reports[1]);
    let invalid = command(COMPILER)
        .arg("interpret")
        .arg(file)
        .arg("--memory-report")
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("--memory-report requires"));
}

#[test]
fn debug_locations_end_at_last_use_and_at_branch_specific_drops() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("ranges.eidos");
    std::fs::write(
        &file,
        r#"
        @repr(C)
        pub Point :: union { Point(horizontal:i32, vertical:i32) }
        pub choose :: bool -> Text -> Point -> i32 {
            (flag,text,point) => match {
                (Point(a,b)) => {
                    pair := (a,b);
                    (x,y) := pair;
                    unused := Text.concat([text,"!"]);
                    match {
                        (true) => x + len(Text.bytes(text)),
                        (false) => y,
                    }(flag)
                },
            }(point),
        }
        main :: () => choose(true,"a",Point(41,3));
    "#,
    )
    .unwrap();
    let p = Project::open(&file).unwrap();
    let ir = p
        .analyze()
        .unwrap()
        .compile_llvm_debug(Some("main"), None, &p)
        .unwrap()
        .source;
    let ir = if std::env::var_os("EIDOS_TEST_NATIVE").is_some() {
        let ll = tmp.path().join("ranges.ll");
        run(
            COMPILER,
            &[
                "build",
                file.to_str().unwrap(),
                "-g",
                "--emit",
                "llvm",
                "-o",
            ],
            &ll,
        );
        std::fs::read_to_string(ll).unwrap()
    } else {
        ir
    };
    let id = |name: &str| {
        ir.lines()
            .find(|line| line.contains(&format!("!DILocalVariable(name: \"{name}\"")))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
    };
    let text = id("text");
    let pair = id("pair");
    assert!(
        ir.matches(&format!("#dbg_value(ptr poison, {text},"))
            .count()
            >= 2
    );
    assert!(ir.contains(&format!("poison, {pair},")));
    assert!(ir.contains("!DIExpression(DW_OP_deref)"));
    assert!(!ir.contains("!DILocalVariable(name: \"unused\""));
    assert!(ir.contains("DW_TAG_member, name: \"horizontal\""));
    let obj = tmp.path().join("ranges.o");
    run(
        COMPILER,
        &[
            "build",
            file.to_str().unwrap(),
            "-g",
            "--target",
            "x86_64-unknown-linux-gnu",
            "--emit",
            "obj",
            "-o",
        ],
        &obj,
    );
    assert!(run("llvm-dwarfdump", &["--verify"], &obj).contains("No errors"));
}
