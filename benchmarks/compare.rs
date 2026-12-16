//! Compile separate kernels, verify every sample, and archive the objects,
//! compiler identities, machine code, raw observations and nearest ranks.
use eidosc::{Build, Emit, Project};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};
mod budget;
mod build_cost;
mod memory;
mod vectors;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const CASES: [&str; 5] = [
    "repeatTwice",
    "readings",
    "repeatLocal",
    "readingsDirect",
    "rangeChecksum",
];
const LANGUAGES: [(&str, &str); 4] = [
    ("eidos", "eidos.o"),
    ("c", "c.o"),
    ("rust", "rust.o"),
    ("haskell", "Kernels.o"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Experiment {
    Kernels,
    LinuxVectors,
    Builds,
    Budget,
}
struct Settings {
    experiment: Experiment,
    dir: PathBuf,
    n: usize,
    warm: usize,
    count: usize,
}

// Arm Linux often reports numeric MIDR fields instead of a model name.
fn linux_cpu(info: &str) -> Option<String> {
    let mut fields = Vec::new();
    for line in info.lines().take_while(|line| !line.trim().is_empty()) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if !value.trim().is_empty()
            && matches!(
                key.trim(),
                "model name"
                    | "CPU implementer"
                    | "CPU architecture"
                    | "CPU variant"
                    | "CPU part"
                    | "CPU revision"
                    | "Hardware"
                    | "Model"
            )
        {
            fields.push(format!("{} {}", key.trim(), value.trim()));
        }
    }
    (!fields.is_empty()).then(|| fields.join(", "))
}

#[test]
fn linux_cpu_identifies_the_first_core_without_exposing_serial_numbers() {
    assert_eq!(
        linux_cpu("processor: 0\nmodel name\t: Xeon\n\nprocessor: 1\nmodel name: other").unwrap(),
        "model name Xeon"
    );
    assert_eq!(
        linux_cpu("CPU implementer : 0x41\nCPU part: 0xd0c\nSerial: private").unwrap(),
        "CPU implementer 0x41, CPU part 0xd0c"
    );
    assert!(linux_cpu("processor: 0\nFeatures: fp asimd").is_none());
}

impl Settings {
    fn parse() -> Result<Self> {
        let mut args = env::args().skip(1).peekable();
        let experiment = match args
            .next_if(|s| matches!(s.as_str(), "builds" | "budget" | "linux-vectors"))
            .as_deref()
        {
            Some("builds") => Experiment::Builds,
            Some("budget") => Experiment::Budget,
            Some("linux-vectors") => Experiment::LinuxVectors,
            _ => Experiment::Kernels,
        };
        let builds = matches!(experiment, Experiment::Builds | Experiment::Budget);
        let root = args.next().unwrap_or_else(|| "target/benchmarks".into());
        let n = args
            .next()
            .map_or(Ok(if builds { 32 } else { 1 << 20 }), |s| s.parse())?;
        let warm = args.next().map_or(Ok(5), |s| s.parse())?;
        let count = args.next().map_or(Ok(31), |s| s.parse())?;
        if args.next().is_some()
            || !(1..=if builds { 256 } else { 100_000_000 }).contains(&n)
            || !(1..=10000).contains(&count)
            || warm > 10000
        {
            return Err(
                "usage: compare [builds|budget|linux-vectors] [output-parent [size [warmups [samples]]]]".into(),
            );
        }
        fs::create_dir_all(&root)?;
        let dir = tempfile::Builder::new()
            .prefix(match experiment {
                Experiment::Builds => "builds-",
                Experiment::Budget => "budget-",
                Experiment::Kernels => "comparison-",
                Experiment::LinuxVectors => "linux-vectors-",
            })
            .tempdir_in(root)?
            .keep();
        Ok(Self {
            experiment,
            dir,
            n,
            warm,
            count,
        })
    }
    fn invoke(&self, cmd: &mut Command) -> Result<String> {
        let result = cmd.current_dir(&self.dir).output()?;
        if !result.status.success() {
            return Err(format!(
                "{cmd:?}\n{}\n{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            )
            .into());
        }
        Ok(String::from_utf8_lossy(&result.stdout).into_owned())
    }
    fn tool(&self, name: &str, args: &[&str]) -> Result<String> {
        self.invoke(Command::new(name).args(args))
    }
    fn identity(&self) -> Result<Value> {
        let cpu = env::var("PROCESSOR_IDENTIFIER")
            .ok()
            .or_else(|| linux_cpu(&fs::read_to_string("/proc/cpuinfo").ok()?))
            .or_else(|| {
                self.tool("sysctl", &["-n", "machdep.cpu.brand_string"])
                    .ok()
            })
            .ok_or("unidentified CPU")?;
        let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
        let mut metadata = json!({"cpu":cpu,"host":env!("EIDOS_HOST_TARGET"),"os":env::consts::OS,
            "toolchains":{"eidosc":env!("CARGO_PKG_VERSION"),"clang":self.tool(&clang,&["--version"])?,
             "rust":self.tool("rustc",&["-vV"])?,
             "llvm-objdump":self.tool("llvm-objdump",&["--version"])?},
            "warmups":self.warm,"validation_runs":1,"samples":self.count,
            "integer_model":"32-bit wrapping","percentile":"nearest rank",
            "eidos_flags":["-O3","-ffp-contract=off"],"target_cpu":"compiler default"});
        if cfg!(target_os = "linux") {
            metadata["kernel"] = json!(self.tool("uname", &["-smr"])?.trim());
            metadata["cpu_affinity"] = json!(
                fs::read_to_string("/proc/self/status")?
                    .lines()
                    .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
                    .map(str::trim)
            );
        }
        Ok(metadata)
    }
    fn compile(&self) -> Result<()> {
        let mut metadata = self.identity()?;
        metadata["elements"] = json!(self.n);
        metadata["toolchains"]["ghc"] = json!(self.tool("ghc", &["--info"])?);
        for name in [
            "kernels.eidos",
            "kernels.c",
            "kernels.rs",
            "Kernels.hs",
            "harness.c",
            "lists.eidos",
            "memory.c",
            "timing.h",
        ] {
            let file = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("benchmarks")
                .join(name);
            fs::copy(&file, self.dir.join(name))?;
            metadata["inputs"][name] = json!(blake3::hash(&fs::read(file)?).to_hex().to_string());
        }
        let begin = Instant::now();
        let project = Project::open(self.dir.join("kernels.eidos"))?;
        let program = project.analyze()?;
        let unit = program.compile_llvm(None, None)?;
        fs::write(self.dir.join("eidos.ll"), &unit.source)?;
        Build {
            emit: Emit::Object,
            output: self.dir.join("eidos.o"),
            links: vec![],
            scalar: false,
            native_cpu: false,
        }
        .write_llvm(&unit)?;
        metadata["eidos_object_ms"] = json!(begin.elapsed().as_secs_f64() * 1e3);
        let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
        let mut calls = vec![];
        let mut build = |tool: &str, args: &[&str]| -> Result<()> {
            let begin = Instant::now();
            self.tool(tool, args)?;
            calls.push(
                json!({"program":tool,"args":args,"elapsed_ms":begin.elapsed().as_secs_f64()*1e3}),
            );
            Ok(())
        };
        build(
            &clang,
            &["-O3", "-ffp-contract=off", "-c", "kernels.c", "-o", "c.o"],
        )?;
        build(&clang, &["-O3", "-c", "harness.c", "-o", "main.o"])?;
        for language in ["eidos", "c"] {
            build(
                &clang,
                &[
                    "main.o",
                    &format!("{language}.o"),
                    "-o",
                    &executable(language),
                ],
            )?;
        }
        build(
            &clang,
            &["-O3", "-DRUST_DRIVER", "-c", "harness.c", "-o", "driver.o"],
        )?;
        build(
            "rustc",
            &[
                "--edition",
                "2024",
                "-Copt-level=3",
                "-Ccodegen-units=1",
                "--emit=obj,link",
                "--crate-name=rust",
                "-Clink-arg=driver.o",
                "kernels.rs",
            ],
        )?;
        build(
            "ghc",
            &[
                "--make",
                "-O2",
                "-no-hs-main",
                "-optc-DHASKELL",
                "-optc-O3",
                "Kernels.hs",
                "harness.c",
                "-o",
                &executable("haskell"),
            ],
        )?;
        metadata["commands"] = json!(calls);
        let driver = self.tool("llvm-objdump", &["-dr", "--no-show-raw-insn", "driver.o"])?;
        fs::write(self.dir.join("driver.asm"), driver)?;
        for (name, object) in LANGUAGES {
            let asm = self.tool("llvm-objdump", &["-dr", "--no-show-raw-insn", object])?;
            if CASES
                .iter()
                .any(|case| !asm.contains(&format!("ed_{case}")))
            {
                return Err(format!("{name} symbols missing from object").into());
            }
            fs::write(self.dir.join(format!("{name}.asm")), asm)?;
            metadata["object_bytes"][name] = json!(self.dir.join(object).metadata()?.len());
        }
        fs::write(
            self.dir.join("metadata.json"),
            serde_json::to_vec_pretty(&metadata)?,
        )?;
        Ok(())
    }
    fn measure(&self) -> Result<()> {
        let mut raw = fs::File::create(self.dir.join("samples.tsv"))?;
        writeln!(
            raw,
            "language\tcase\tsample\tseed\tresult\tticks\tfrequency\titerations"
        )?;
        let mut report = String::from(
            "language\tcase\tp50_ns\tp95_ns\tp50_ns_per_element\tp95_ns_per_element\n",
        );
        let mut reference = BTreeMap::new();
        for (language, _) in LANGUAGES {
            let path = self.dir.join(executable(language)).canonicalize()?;
            let output = self.invoke(
                Command::new(path)
                    .env("EIDOS_BENCH_N", self.n.to_string())
                    .env("EIDOS_BENCH_WARMUP", self.warm.to_string())
                    .env("EIDOS_BENCH_REPEATS", self.count.to_string()),
            )?;
            let mut times = BTreeMap::<&str, Vec<f64>>::new();
            for line in output.lines() {
                let parts = line.split_whitespace().collect::<Vec<_>>();
                let [case, index, seed, result, elapsed, hz, batch] = parts.as_slice() else {
                    return Err(format!("invalid sample {line}").into());
                };
                let series = times.entry(case).or_default();
                if index.parse::<usize>()? != series.len() {
                    return Err("missing sample".into());
                }
                if reference
                    .insert(format!("{case}/{index}"), format!("{seed}/{result}"))
                    .is_some_and(|prev| prev != format!("{seed}/{result}"))
                {
                    return Err("cross-language result mismatch".into());
                }
                let (ticks, frequency, iterations) = (
                    elapsed.parse::<u64>()?,
                    hz.parse::<u64>()?,
                    batch.parse::<u64>()?,
                );
                if ticks == 0 || frequency == 0 || iterations == 0 {
                    return Err(format!("unresolved timing in {language}: {line}").into());
                }
                series.push(ticks as f64 * 1e9 / frequency as f64 / iterations as f64);
                writeln!(raw, "{language}\t{}", parts.join("\t"))?;
            }
            for case in CASES {
                let series = times.get_mut(case).ok_or("missing benchmark")?;
                if series.len() != self.count {
                    return Err("incorrect sample count".into());
                }
                series.sort_by(f64::total_cmp);
                let (median, p95) = (rank(series, 50), rank(series, 95));
                report.push_str(&format!(
                    "{language}\t{case}\t{median:.3}\t{p95:.3}\t{:.10}\t{:.10}\n",
                    median / self.n as f64,
                    p95 / self.n as f64
                ));
            }
        }
        fs::write(self.dir.join("summary.tsv"), &report)?;
        print!("{report}");
        Ok(())
    }
}
fn executable(language: &str) -> String {
    format!("{language}{}", env::consts::EXE_SUFFIX)
}
fn rank(sorted: &[f64], percent: usize) -> f64 {
    sorted[(percent * sorted.len()).div_ceil(100) - 1]
}
fn main() -> Result<()> {
    let settings = Settings::parse()?;
    println!("{}", settings.dir.display());
    match settings.experiment {
        Experiment::Builds => return settings.build_cost(),
        Experiment::Budget => return settings.budget(),
        Experiment::LinuxVectors => return settings.vectors(),
        Experiment::Kernels => {}
    }
    settings.compile()?;
    settings.memory()?;
    settings.measure()?;
    settings.vectors()
}
