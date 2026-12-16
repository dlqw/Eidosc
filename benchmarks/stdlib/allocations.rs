//! Count allocations outside the timing experiment. Both programs run
//! the same workloads with node reuse enabled and disabled.
#[path = "../../tests/support/allocator.rs"]
mod allocator;
use eidosc::{Build, CheckedProgram, Emit};
use std::{path::PathBuf, process::Command};

fn instrument_object(unit: &mut eidosc::LlvmUnit, dir: &std::path::Path) -> Vec<PathBuf> {
    let original = dir.join("original.o");
    let observed = dir.join("observed.o");
    let counter = dir.join("count_calls.o");
    Build {
        emit: Emit::Object,
        output: original.clone(),
        native_cpu: false,
        scalar: false,
        links: vec![],
    }
    .write_llvm(unit)
    .unwrap();
    let mut redirect = Command::new("llvm-objcopy");
    let prefix = if cfg!(target_os = "macos") { "_" } else { "" };
    for name in ["malloc", "free", "realloc", "calloc"] {
        redirect
            .arg("--redefine-sym")
            .arg(format!("{prefix}{name}={prefix}counted_{name}"));
    }
    assert!(
        redirect
            .arg(original)
            .arg(&observed)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args(["-O2", "-c", "benchmarks/stdlib/count_calls.c", "-o"])
            .arg(&counter)
            .status()
            .unwrap()
            .success()
    );
    // The object already supplies main. Keep the driver's normal runtime
    // selection, but don't emit a second copy of the application.
    unit.source.clear();
    vec![observed, counter]
}

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let folder = args.next().expect("new output folder");
    let ticks = args.next().expect("clock object");
    let data = args.next().expect("16 MiB input path or --widths");
    std::fs::create_dir(&folder).unwrap();
    println!("phase,mode,reuse,allocations,frees,retains,resizes");
    if data == std::path::Path::new("--widths") {
        for (source, name, cases) in [
            (
                include_str!("classic.eidos"),
                "classic",
                &[
                    ("i32", 16777216),
                    ("i64", 16777216),
                    ("queue", 131072),
                    ("dict", 8192),
                ][..],
            ),
            (
                include_str!("extended.eidos"),
                "extended",
                &[
                    ("u24", 1048576),
                    ("u65", 65536),
                    ("u128", 65536),
                    ("u257", 65536),
                    ("u1024", 16384),
                    ("hash", 8192),
                    ("queue-fold", 131072),
                    ("list-fold", 131072),
                ][..],
            ),
        ] {
            let cases = cases
                .iter()
                .map(|&(mode, n)| (mode, n.to_string(), expected(mode, n)))
                .collect::<Vec<_>>();
            let subdir = folder.join(name);
            std::fs::create_dir(&subdir).unwrap();
            measure(source, &subdir, &ticks, &cases);
        }
        return;
    }
    let bytes = std::fs::read(&data).unwrap();
    assert_eq!(bytes.len(), 16 * 1024 * 1024);
    assert!(
        bytes
            .chunks_exact(16)
            .all(|line| line == b"abcdefgh,123456\n")
    );
    measure(
        include_str!("timed.eidos"),
        &folder,
        &ticks,
        &[
            ("array", "8388608".into(), "-2009071616".into()),
            ("unique", "1048576".into(), "839385088".into()),
            ("shared", "1048576".into(), "1125122048".into()),
            ("text", data.to_str().unwrap().into(), "17825792".into()),
        ],
    );
}

fn expected(mode: &str, n: i32) -> String {
    let fifo = matches!(mode, "queue" | "queue-fold" | "list-fold");
    if fifo || matches!(mode, "dict" | "hash") {
        return (1..=n)
            .rev()
            .fold(0i32, |acc, x| {
                acc.wrapping_mul(31).wrapping_add(x + i32::from(!fifo))
            })
            .to_string();
    }
    use num_bigint::BigInt;
    let width = mode[1..].parse::<usize>().unwrap();
    let modulus = BigInt::from(1) << width;
    let pow = BigInt::from(31).modpow(&BigInt::from(n), &(&modulus * 30));
    let mut value: BigInt = (7 * &pow + (&pow - 1) / 30) % &modulus;
    if mode.starts_with('i') && value >= (&modulus >> 1) {
        value -= &modulus;
    }
    value.to_string()
}

fn measure(
    source: &str,
    folder: &std::path::Path,
    ticks: &std::path::Path,
    cases: &[(&str, String, String)],
) {
    let mut program = CheckedProgram::analyze(source).unwrap();
    for reuse in [true, false] {
        if !reuse {
            program.disable_node_reuse().unwrap();
        }
        for phase in ["object", "ir"] {
            let mut unit = program.compile_llvm(Some("main"), None).unwrap();
            let work = folder.join(format!("{phase}-{reuse}"));
            std::fs::create_dir(&work).unwrap();
            let mut links = if phase == "object" {
                instrument_object(&mut unit, &work)
            } else {
                vec![allocator::instrument(&mut unit, &work, true)]
            };
            links.push(ticks.to_owned());
            let bin = work.join("workload").with_extension(Emit::Exe.extension());
            Build {
                emit: Emit::Exe,
                output: bin.clone(),
                native_cpu: false,
                scalar: false,
                links,
            }
            .write_llvm(&unit)
            .unwrap();
            for (name, input, expected) in cases {
                let result = Command::new(&bin)
                    .args([*name, input.as_str()])
                    .output()
                    .unwrap();
                assert!(result.status.success(), "{result:?}");
                let output = String::from_utf8(result.stdout).unwrap();
                assert_eq!(
                    output.split_whitespace().next().unwrap().trim_matches('"'),
                    expected
                );
                let counts = String::from_utf8(result.stderr).unwrap();
                let counters = counts
                    .split_whitespace()
                    .map(|s| s.parse::<u64>().unwrap())
                    .collect::<Vec<_>>();
                let [allocated, freed, other] = counters.as_slice() else {
                    panic!("unexpected counters: {counts}")
                };
                assert_eq!(allocated, freed, "{name} {reuse}");
                assert!(*allocated > 0);
                let extra = if phase == "object" {
                    format!(",{other}")
                } else {
                    format!("{other},")
                };
                println!("{phase},{name},{reuse},{allocated},{freed},{extra}");
            }
        }
    }
}
