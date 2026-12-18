use eidosc::{Build, CheckedProgram, Emit, LlvmOptions};
use std::{collections::BTreeSet, path::Path, process::Command};

const ADJUST: &str = include_str!("../examples/freestanding/adjust.eidos");
const MANAGED: &str = include_str!("../examples/freestanding/managed.eidos");
const VIRT: &str = include_str!("../examples/freestanding/virt/main.eidos");
const SCHEDULE: &str = include_str!("../examples/freestanding/timer/schedule.eidos");
const PROCESS: &str = include_str!("../examples/freestanding/linux/process.eidos");
const ARENA: &str = include_str!("../examples/freestanding/arena.eidos");
const MEMORY: &str = include_str!("fixtures/memory.eidos");

#[test]
fn eidos_host_provides_all_heap_services_without_libc() {
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("managed.o");
    let arena = tmp.path().join("arena.o");
    let image = tmp.path().join("managed.elf");
    for target in ["aarch64-none-elf", "x86_64-unknown-none-elf"] {
        emit(MANAGED, &managed, Some(target));
        emit(ARENA, &arena, Some(target));
        assert!(undefined(&arena).is_empty());
        run(tool("LD_LLD", "ld.lld")
            .args(["--no-undefined", "-e", "ed_total"])
            .arg(&managed)
            .arg(&arena)
            .arg("-o")
            .arg(&image));
        assert!(undefined(&image).is_empty());
        // A provider can also be part of the module that needs it.
        emit(&format!("{ARENA}\n{MANAGED}"), &managed, Some(target));
        assert!(undefined(&managed).is_empty());
    }
}

#[test]
fn checked_ram_and_eidos_allocator_pass_the_host_contract() {
    let tmp = tempfile::tempdir().unwrap();
    let obj = tmp.path().join("services.o");
    let exe = tmp
        .path()
        .join("services")
        .with_extension(Emit::Exe.extension());
    emit(&format!("{ARENA}\n{MANAGED}\n{MEMORY}"), &obj, None);
    let mut clang = tool("CLANG", "clang");
    if cfg!(feature = "asan-tests") {
        clang.arg("-fsanitize=address");
    }
    run(clang
        .args([
            "-O2",
            "-DEIDOS_MEMORY_TEST",
            "-Wall",
            "-Wextra",
            "-Werror",
            "tests/fixtures/arena.c",
        ])
        .arg(obj)
        .arg("-o")
        .arg(&exe));
    run(&mut Command::new(exe));
}

#[test]
fn raw_addresses_require_authority_and_valid_declarations() {
    for src in [
        "main :: () => Memory.region(16, 16);",
        "main :: () => Memory.value;",
        "main :: () => unsafe { Memory.rawRead8(1) };",
        "main :: () => Memory.Range(16, 16);",
        "@storage(16,16) bytes :: () ->{IO} usize; main :: () => bytes();",
        "@storage(0,16) bytes :: () ->{IO} usize;",
        "@storage(16,3) bytes :: () ->{IO} usize;",
        "@storage(16,16) pub bytes :: () ->{IO} usize;",
        "@storage(16,16) bytes :: () -> usize;",
        "@linkAddress(A.b) start :: () ->{IO} usize;",
        "@linkAddress(start) @storage(16,8) bytes :: () ->{IO} usize;",
        "@host(alloc) allocate :: usize ->{IO} usize { (n) => n, }",
        "@host(alloc) @noalloc allocate :: u32 ->{IO} u32 { (n) => n, }",
        "@host(other) @noalloc other :: () ->{IO} () { () => (), }",
    ] {
        assert_eq!(eidosc::check(src).unwrap_err().code, "E401", "{src}");
    }
    let checked = CheckedProgram::analyze(ARENA).unwrap();
    assert_eq!(checked.compile_llvm(None, None).err().unwrap().code, "E620");
    assert_eq!(checked.compile(None).err().unwrap().code, "E600");
    let duplicate =
        format!("{ARENA}\n@host(abort) @noalloc stop :: () ->{{IO}} () {{ () => (), }}");
    let checked = CheckedProgram::analyze(&duplicate).unwrap();
    let err = checked
        .compile_llvm(None, Some("aarch64-none-elf"))
        .err()
        .unwrap();
    assert!(err.message.contains("duplicate host service"));
    let alloc = "@host(alloc) @noalloc reserve :: usize ->{IO} usize { (n) => Array.size([n]), }";
    assert_eq!(eidosc::check(alloc).unwrap_err().code, "E601");
}

#[test]
fn region_checks_reject_null_empty_and_wrapping_extents() {
    let src = "main :: () => unsafe {
        (Memory.region(0, 1), Memory.region(1, 0), Memory.region(18446744073709551615, 2))
    };";
    assert_eq!(
        eidosc::interpret(src, "main").unwrap().trim(),
        "(None, None, None)"
    );
}

#[test]
fn virt_firmware_links_with_only_the_stack_entry_and_eidos() {
    let tmp = tempfile::tempdir().unwrap();
    let boot = tmp.path().join("boot.o");
    let start = tmp.path().join("start.o");
    let image = tmp.path().join("virt.elf");
    emit(VIRT, &boot, Some("aarch64-none-elf"));
    assert!(undefined(&boot).is_empty());
    run(tool("CLANG", "clang")
        .args([
            "--target=aarch64-none-elf",
            "-c",
            "examples/freestanding/virt/start.S",
            "-o",
        ])
        .arg(&start));
    run(tool("LD_LLD", "ld.lld")
        .args(["--no-undefined", "-T", "examples/freestanding/virt/virt.ld"])
        .arg(start)
        .arg(boot)
        .arg("-o")
        .arg(&image));
    assert!(undefined(&image).is_empty());
    let asm = run(tool("LLVM_OBJDUMP", "llvm-objdump").arg("-d").arg(&image));
    for mnemonic in ["wfi", "dmb", "yield", "msr", "ldr", "str"] {
        assert!(asm.split_whitespace().any(|w| w == mnemonic), "{asm}");
    }
    boot_guest(
        "QEMU_SYSTEM_AARCH64",
        &["-M", "virt", "-cpu", "cortex-a53", "-serial", "stdio"],
        &image,
        b"Eidos\n",
    );
}

fn boot_guest(var: &str, machine: &[&str], image: &Path, expected: &[u8]) {
    if let Some(qemu) = std::env::var_os(var) {
        use std::time::{Duration, Instant};
        let uart = image.with_extension("log");
        let mut child = Command::new(qemu)
            .args(machine)
            .args([
                "-display",
                "none",
                "-monitor",
                "none",
                "-no-reboot",
                "-no-shutdown",
                "-nic",
                "none",
                "-kernel",
            ])
            .arg(image)
            .stdin(std::process::Stdio::null())
            .stdout(std::fs::File::create(&uart).unwrap())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if child.try_wait().unwrap().is_some()
                || std::fs::metadata(&uart).is_ok_and(|file| file.len() >= expected.len() as u64)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        // The guest enters an idle loop after the last byte.
        let _ = child.kill();
        child.wait().unwrap();
        assert_eq!(std::fs::read(uart).unwrap(), expected, "{var}");
    }
}

#[test]
fn timer_interrupts_restore_two_stacks_and_register_files() {
    for (arch, target, base) in [
        ("aarch64", "aarch64-none-elf", "0x40080000"),
        ("x86_64", "x86_64-unknown-none-elf", "0x100000"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let code = tmp.path().join("schedule.o");
        let start = tmp.path().join("start.o");
        let image = tmp.path().join("kernel.elf");
        let ir = CheckedProgram::analyze(SCHEDULE)
            .unwrap()
            .compile_llvm(None, Some(target))
            .unwrap()
            .source;
        for line in ir.lines().filter(|l| l.starts_with("define ")) {
            assert_eq!(line.contains(" noredzone"), arch == "x86_64", "{line}");
        }
        emit(SCHEDULE, &code, Some(target));
        assert!(undefined(&code).is_empty());
        run(tool("CLANG", "clang")
            .arg(format!("--target={target}"))
            .arg("-c")
            .arg(format!("examples/freestanding/timer/{arch}.S"))
            .arg("-o")
            .arg(&start));
        run(tool("LD_LLD", "ld.lld")
            .args([
                "--no-undefined",
                "-T",
                "examples/freestanding/timer/kernel.ld",
            ])
            .arg(format!("--defsym=image_base={base}"))
            .arg(start)
            .arg(code)
            .arg("-o")
            .arg(&image));
        assert!(undefined(&image).is_empty());
        if arch == "x86_64" {
            let flat = image.with_extension("bin");
            run(tool("LLVM_OBJCOPY", "llvm-objcopy")
                .args(["-O", "binary"])
                .arg(&image)
                .arg(&flat));
            boot_guest(
                "QEMU_SYSTEM_X86_64",
                &["-M", "pc", "-debugcon", "stdio", "-serial", "none"],
                &flat,
                b"OK\n",
            );
        } else {
            boot_guest(
                "QEMU_SYSTEM_AARCH64",
                &[
                    "-M",
                    "virt,gic-version=2",
                    "-cpu",
                    "cortex-a53",
                    "-serial",
                    "stdio",
                ],
                &image,
                b"OK\n",
            );
        }
    }
}

#[test]
fn native_literals_encode_non_ascii_and_terminate_exactly_once() {
    let checked = CheckedProgram::analyze(
        r#"
        @utf8z("😀") narrow :: () ->{IO} usize;
        @utf16z("😀") wide :: () ->{IO} usize;
        @export pub first :: () ->{IO} usize { () => unsafe { narrow() }, }
        @export pub second :: () ->{IO} usize { () => unsafe { wide() }, }
    "#,
    )
    .unwrap();
    let ir = checked
        .compile_llvm(None, Some("aarch64-none-elf"))
        .unwrap()
        .source;
    assert!(ir.contains("[5 x i8] [i8 240, i8 159, i8 152, i8 128, i8 0]"));
    assert!(ir.contains("[3 x i16] [i16 55357, i16 56832, i16 0]"));
}

#[test]
fn windows_process_operations_use_only_kernel32() {
    let tmp = tempfile::tempdir().unwrap();
    let code = tmp.path().join("probe.obj");
    emit_with_mode(PROCESS, &code, Some("x86_64-pc-windows-msvc"), true);
    assert_eq!(
        undefined(&code),
        BTreeSet::from(["GetCurrentProcessId".into(), "Sleep".into()])
    );
    #[cfg(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"))]
    {
        let image = tmp.path().join("probe.exe");
        run(tool("LLD_LINK", "lld-link")
            .args(["/nodefaultlib", "/entry:ed_probe", "/subsystem:console"])
            .arg(format!("/out:{}", image.display()))
            .arg(code)
            .arg("kernel32.lib"));
        let mut child = Command::new(image).spawn().unwrap();
        let pid = child.id();
        assert_eq!(child.wait().unwrap().code(), Some(pid as i32));
    }
}

#[test]
fn linux_process_operations_link_without_a_loader_or_libc() {
    for arch in ["aarch64", "x86_64"] {
        let tmp = tempfile::tempdir().unwrap();
        let code = tmp.path().join("process.o");
        let start = tmp.path().join("start.o");
        let image = tmp.path().join("process");
        let target = format!("{arch}-unknown-linux-gnu");
        emit_with_mode(PROCESS, &code, Some(&target), true);
        assert!(undefined(&code).is_empty());
        let asm = run(tool("LLVM_OBJDUMP", "llvm-objdump").arg("-d").arg(&code));
        let syscall = if arch == "x86_64" { "syscall" } else { "svc" };
        assert!(
            asm.split_whitespace().filter(|&s| s == syscall).count() >= 2,
            "{asm}"
        );
        run(tool("CLANG", "clang")
            .arg(format!("--target={target}"))
            .args(["-c", "examples/freestanding/linux/start.S", "-o"])
            .arg(&start));
        run(tool("LD_LLD", "ld.lld")
            .args(["--no-undefined", "-static"])
            .arg(start)
            .arg(code)
            .arg("-o")
            .arg(&image));
        assert!(undefined(&image).is_empty());
        let headers = run(tool("LLVM_READOBJ", "llvm-readobj")
            .args(["--program-headers", "--needed-libs"])
            .arg(&image));
        assert!(
            !headers.contains("PT_INTERP") && !headers.contains("PT_DYNAMIC"),
            "{headers}"
        );
        if cfg!(target_os = "linux") && arch == std::env::consts::ARCH {
            run(&mut Command::new(image));
        }
    }
}

#[test]
fn device_access_is_volatile_and_does_not_link_a_runtime() {
    let tmp = tempfile::tempdir().unwrap();
    let obj = tmp.path().join("io.o");
    let mut source = String::from(
        r#"
        @export @noalloc pub interrupts :: () ->{IO} () {
            () => unsafe {
                _ := Cpu.disableInterrupts();
                _ := Cpu.memoryBarrier();
                _ := Cpu.enableInterrupts();
                Cpu.waitForInterrupt()
            },
        }
    "#,
    );
    for width in [8, 16, 32, 64] {
        source.push_str(&format!(
            r#"
            @export @noalloc pub exchange{width} :: u64 -> u{width} ->{{IO}} u{width} {{
                (address, v) => unsafe {{
                    _ := Mmio.read{width}(Int.wrapCast(address));
                    _ := Mmio.write{width}(Int.wrapCast(address), v);
                    Mmio.read{width}(Int.wrapCast(address))
                }},
            }}
        "#
        ));
    }
    let checked = CheckedProgram::analyze(&source).unwrap();
    for target in ["aarch64-none-elf", "x86_64-unknown-none-elf"] {
        let ir = checked.compile_llvm(None, Some(target)).unwrap().source;
        for width in [8, 16, 32, 64] {
            assert!(ir.contains(&format!("load volatile i{width},")));
            assert!(ir.contains(&format!("store volatile i{width} ")));
        }
        emit(&source, &obj, Some(target));
        assert!(undefined(&obj).is_empty());
        let asm = run(tool("LLVM_OBJDUMP", "llvm-objdump").arg("-d").arg(&obj));
        let instructions = if target.starts_with("x86") {
            ["cli", "sti", "mfence", "hlt"]
        } else {
            ["msr", "daifset", "dmb", "wfi"]
        };
        for op in instructions {
            assert!(asm.to_ascii_lowercase().contains(op), "{asm}");
        }
    }
}

#[test]
fn port_access_is_specific_to_bare_x86() {
    let tmp = tempfile::tempdir().unwrap();
    let obj = tmp.path().join("ports.o");
    let mut src = String::new();
    for width in [8, 16, 32] {
        src.push_str(&format!(
            r#"
            @export @noalloc pub send{width} :: u16 -> u{width} ->{{IO}} u{width} {{
                (port, value) => unsafe {{
                    _ := IoPort.write{width}(port, value);
                    IoPort.read{width}(port)
                }},
            }}
        "#
        ));
    }
    emit(&src, &obj, Some("x86_64-unknown-none-elf"));
    assert!(undefined(&obj).is_empty());
    let asm = run(tool("LLVM_OBJDUMP", "llvm-objdump").arg("-d").arg(obj));
    for op in ["inb", "inw", "inl", "outb", "outw", "outl"] {
        assert!(asm.split_whitespace().any(|word| word == op), "{asm}");
    }
    let checked = CheckedProgram::analyze(&src).unwrap();
    let err = checked
        .compile_llvm(None, Some("aarch64-none-elf"))
        .err()
        .unwrap();
    assert!(err.message.contains("requires x86_64"));
}

#[test]
fn hardware_operations_cannot_escape_into_host_execution() {
    for op in [
        "Cpu.waitForInterrupt",
        "Cpu.enableInterrupts",
        "Cpu.disableInterrupts",
        "Mmio.read32",
        "Mmio.write64",
        "IoPort.read8",
        "IoPort.write16",
    ] {
        let err = eidosc::check(&format!("main :: () => {op};")).unwrap_err();
        assert_eq!(err.code, "E401", "{op}");
    }
    let checked = CheckedProgram::analyze("main :: () => unsafe { Mmio.read32(4096) };").unwrap();
    assert_eq!(checked.interpret("main").unwrap_err().code, "E504");
    assert_eq!(checked.compile(Some("main")).err().unwrap().code, "E600");
    for freestanding in [true, false] {
        let err = checked
            .compile_llvm_with(
                Some("main"),
                LlvmOptions {
                    target: Some("x86_64-unknown-linux-gnu"),
                    freestanding,
                    ..Default::default()
                },
            )
            .err()
            .unwrap();
        assert!(err.message.contains("bare-metal"));
    }
    for op in ["Process.id()", "Thread.sleepMillis(0)"] {
        let checked = CheckedProgram::analyze(&format!("main :: () => {op};")).unwrap();
        assert!(
            checked
                .compile_llvm(Some("main"), Some("aarch64-none-elf"))
                .is_err()
        );
    }
}

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn tool(var: &str, name: &str) -> Command {
    Command::new(
        std::env::var_os(var)
            .unwrap_or_else(|| format!("{name}{}", std::env::consts::EXE_SUFFIX).into()),
    )
}
fn undefined(path: &Path) -> BTreeSet<String> {
    run(tool("LLVM_NM", "llvm-nm")
        .args(["--undefined-only", "--just-symbol-name"])
        .arg(path))
    .lines()
    .map(str::to_owned)
    .collect()
}
fn emit(source: &str, path: &Path, target: Option<&str>) {
    emit_with_mode(source, path, target, target.is_none());
}
fn emit_with_mode(source: &str, path: &Path, target: Option<&str>, freestanding: bool) {
    if let Some(compiler) = std::env::var_os("EIDOS_TEST_NATIVE") {
        let input = path.with_extension("eidos");
        std::fs::write(&input, source).unwrap();
        let target = target.unwrap_or(env!("EIDOS_HOST_TARGET"));
        let mut command = Command::new(compiler);
        command
            .env("EIDOS_SYSROOT", env!("CARGO_MANIFEST_DIR"))
            .env("EIDOS_RUNTIME_ROOT", path.with_extension("absent"))
            .arg("build")
            .arg(input)
            .args([
                "--offline",
                "--no-cache",
                "--emit",
                "obj",
                "--target",
                target,
            ]);
        if freestanding || target.contains("-none") {
            command.arg("--freestanding");
        }
        run(command.arg("-o").arg(path));
        return;
    }
    let checked = CheckedProgram::analyze(source).unwrap();
    let unit = checked
        .compile_llvm_with(
            None,
            LlvmOptions {
                target,
                freestanding,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!unit.format_runtime);
    Build {
        emit: Emit::Object,
        output: path.to_owned(),
        native_cpu: false,
        scalar: false,
        links: vec![],
    }
    .write_llvm(&unit)
    .unwrap();
}

#[test]
fn no_os_targets_link_without_libc_and_only_request_reachable_services() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let math = dir.join("adjust.o");
    let managed = dir.join("managed.o");
    let arena = dir.join("arena.o");
    let image = dir.join("linked.elf");
    for target in ["x86_64-unknown-none-elf", "aarch64-none-elf"] {
        emit(ADJUST, &math, Some(target));
        assert!(undefined(&math).is_empty());
        run(tool("LD_LLD", "ld.lld")
            .args(["--no-undefined", "-e", "ed_adjust"])
            .arg(&math)
            .arg("-o")
            .arg(&image));
        assert!(undefined(&image).is_empty());
        emit(MANAGED, &managed, Some(target));
        let expected = [
            "eidos_host_abort",
            "eidos_host_alloc",
            "eidos_host_free",
            "eidos_host_realloc",
        ];
        assert_eq!(
            undefined(&managed),
            expected.into_iter().map(String::from).collect()
        );
        run(tool("CLANG", "clang")
            .arg(format!("--target={target}"))
            .args([
                "-O2",
                "-ffreestanding",
                "-fno-builtin",
                "-c",
                "examples/freestanding/arena.c",
                "-o",
            ])
            .arg(&arena));
        assert!(undefined(&arena).is_empty());
        run(tool("LD_LLD", "ld.lld")
            .args(["--no-undefined", "-e", "ed_total"])
            .arg(&managed)
            .arg(&arena)
            .arg("-o")
            .arg(&image));
        assert!(undefined(&image).is_empty());
    }
}

#[test]
fn a_c_host_observes_release_output_and_all_fatal_branches() {
    let tmp = tempfile::tempdir().unwrap();
    let obj = tmp.path().join("embedded.o");
    let exe = tmp
        .path()
        .join("test")
        .with_extension(Emit::Exe.extension());
    let src = format!(
        r#"{MANAGED}
        @export pub logValue :: i32 ->{{IO}} i32 {{ (x) => trace(x) }}
        @export pub mapped :: i32 -> i32 {{
            (x) => fold(fn(a,b){{a+b}}, 0, map(n => n+1,[x,0]))
        }}"#
    );
    emit(&src, &obj, None);
    run(tool("CLANG", "clang")
        .args(["-O2", "tests/fixtures/host.c"])
        .arg(&obj)
        .arg("-o")
        .arg(&exe));
    run(&mut Command::new(&exe));
    for fault in ["alloc", "realloc", "zero", "overflow"] {
        let status = Command::new(&exe).arg(fault).status().unwrap();
        assert_eq!(status.code(), Some(73), "{fault}");
    }
}

#[test]
fn services_cannot_be_shadowed_by_foreign_symbols() {
    let src = r#"
        extern "C" eidos_host_abort: i32 ->{FFI} i32;
        @export pub call :: i32 ->{FFI} i32 { (x) => unsafe { eidos_host_abort(1/x) } }
    "#;
    let checked = CheckedProgram::analyze(src).unwrap();
    let err = checked
        .compile_llvm(None, Some("aarch64-none-elf"))
        .err()
        .unwrap();
    assert_eq!(err.code, "E620");
    assert!(err.message.contains("eidos_host_abort"));
}

#[test]
fn example_arena_preserves_live_bytes_and_recovers_the_full_region() {
    let tmp = tempfile::tempdir().unwrap();
    let obj = tmp.path().join("managed.o");
    let exe = tmp
        .path()
        .join("arena")
        .with_extension(Emit::Exe.extension());
    emit(MANAGED, &obj, None);
    let mut clang = tool("CLANG", "clang");
    if cfg!(feature = "asan-tests") {
        clang.arg("-fsanitize=address");
    }
    run(clang
        .args([
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "tests/fixtures/arena.c",
            "examples/freestanding/arena.c",
        ])
        .arg(obj)
        .arg("-o")
        .arg(&exe));
    run(&mut Command::new(&exe));
}
