//! Repeated paired builds. Check generated IR against fresh builds, then
//! independently validate the linked code outside the timed intervals.
use super::*;
use eidosc::{CacheStats, Session};
use std::{collections::BTreeSet, fmt::Write as _};

const MANIFEST: &str = r#"[package]
name = "measure"
version = "0.1.0"
entry = "main.eidos"

[modules]
Model = "model.eidos"
"#;
const PHASES: [&str; 3] = ["full", "unchanged", "edit"];

struct Case {
    path: PathBuf,
    count: usize,
    implementation: &'static str,
}

impl Case {
    fn prepare(settings: &Settings, count: usize, derived: bool) -> Result<Self> {
        let implementation = if derived { "derived" } else { "manual" };
        let path = settings.dir.join(format!("{implementation}-{count}"));
        fs::create_dir(&path)?;
        fs::write(path.join("Eidos.toml"), MANIFEST)?;
        let mut model = String::from("apply :: (xs) => map(x => x+1, xs);\n");
        for i in 0..count {
            if derived {
                model.push_str("@derive(Functor) ");
            }
            writeln!(model, "Slot{i} :: union(a) {{ Slot{i}(a) }}")?;
            if !derived {
                writeln!(
                    model,
                    "impl Functor(Slot{i}) {{ map :: match {{ (f,Slot{i}(x)) => Slot{i}(f(x)) }} }}"
                )?;
            }
            writeln!(
                model,
                "read{i} :: Slot{i}(i32) -> i32 {{ (Slot{i}(x)) => x }}"
            )?;
            writeln!(
                model,
                "pub run{i} :: i32 -> i32 {{ (x) => read{i}(apply(Slot{i}(x))) }}"
            )?;
        }
        fs::write(path.join("model.eidos"), model)?;
        let calls = (0..count)
            .map(|i| format!("Model.run{i}(x)"))
            .collect::<Vec<_>>()
            .join(" + ");
        for bias in [1, 2] {
            fs::write(
                path.join(format!("input{bias}.eidos")),
                format!(
                    "bias :: i32 -> i32 {{ (n) => n+{bias} }}\n@export pub sample :: i32 -> i32 {{ (n) => {{ x := bias(n); {calls} }} }}\nmain :: () => sample(11);\n"
                ),
            )?;
        }
        Ok(Self {
            path,
            count,
            implementation,
        })
    }
    fn select(&self, bias: usize) -> Result<()> {
        fs::copy(
            self.path.join(format!("input{bias}.eidos")),
            self.path.join("main.eidos"),
        )?;
        Ok(())
    }
    fn build(&self, session: &mut Session, cache: &Path) -> Result<(Sample, String)> {
        let begin = Instant::now();
        let project = Project::open(&self.path)?;
        let checked = session.analyze(&project)?;
        let analysis = begin.elapsed();
        let unit = checked.compile_llvm(None, None)?;
        let cfg = Build {
            emit: Emit::Object,
            output: self.path.join("module.o"),
            native_cpu: false,
            scalar: false,
            links: vec![],
        };
        let hit = cfg.write_llvm_cached(&unit, cache)?;
        let total = begin.elapsed();
        let sample = Sample {
            total_ns: total.as_nanos(),
            analysis_ns: analysis.as_nanos(),
            hit,
            stats: session.stats(),
            bytes: cfg.output.metadata()?.len(),
        };
        Ok((sample, unit.source))
    }
    fn oracle(&self, bias: usize) -> Result<String> {
        self.select(bias)?;
        let project = Project::open(&self.path)?;
        let program = project.analyze()?;
        let expected = (11 + bias + 1) * self.count;
        if program.interpret("main")?.trim() != expected.to_string() {
            return Err("interpreter result mismatch".into());
        }
        let reference = program.compile_llvm(None, None)?.source;
        fs::write(self.path.join(format!("reference{bias}.ll")), &reference)?;
        Ok(reference)
    }
    fn check_object(&self, bias: usize, phase: &str) -> Result<()> {
        let object = format!("{phase}.o");
        fs::copy(self.path.join("module.o"), self.path.join(&object))?;
        let oracle = format!(
            "extern int ed_sample(int);\nint main(void) {{ for(int n=-16;n<=16;++n) if(ed_sample(n)!=(n+{bias}+1)*{}) return 1; return 0; }}\n",
            self.count
        );
        let driver = format!("{phase}.c");
        let exe = executable(phase);
        fs::write(self.path.join(&driver), oracle)?;
        let clang = env::var_os("CLANG").unwrap_or_else(|| "clang".into());
        let link = Command::new(clang)
            .current_dir(&self.path)
            .args([&driver, &object, "-o", &exe])
            .output()?;
        if !link.status.success() {
            return Err(String::from_utf8_lossy(&link.stderr).into_owned().into());
        }
        if !Command::new(self.path.join(exe).canonicalize()?)
            .status()?
            .success()
        {
            return Err("native result mismatch".into());
        }
        let listing = Command::new("llvm-objdump")
            .current_dir(&self.path)
            .args(["-dr", "--no-show-raw-insn", &object])
            .output()?;
        if !listing.status.success()
            || !String::from_utf8_lossy(&listing.stdout).contains("ed_sample")
        {
            return Err("missing native benchmark symbol".into());
        }
        fs::write(self.path.join(format!("{phase}.asm")), listing.stdout)?;
        Ok(())
    }

    fn measure(&self, settings: &Settings, raw: &mut fs::File, summary: &mut String) -> Result<()> {
        let references = [self.oracle(1)?, self.oracle(2)?];
        let mut series: [Vec<Sample>; 3] = Default::default();
        for round in 0..=settings.warm + settings.count {
            let cache = tempfile::tempdir_in(&self.path)?;
            let mut session = Session::default();
            let mut full = None;
            for (index, phase) in PHASES.iter().enumerate() {
                let bias = if index == 2 { 2 } else { 1 };
                if index != 1 {
                    self.select(bias)?;
                }
                let (sample, ir) = self.build(&mut session, cache.path())?;
                if ir != references[bias - 1] {
                    return Err(
                        format!("inconsistent {phase} LLVM IR in {}", self.path.display()).into(),
                    );
                }
                let bytes = fs::read(self.path.join("module.o"))?;
                match index {
                    0 => full = Some(bytes),
                    1 if full.as_ref() != Some(&bytes) => {
                        return Err("restored object mismatch".into());
                    }
                    _ => {}
                }
                if round == 0 {
                    self.check_object(bias, phase)?;
                }
                if round > settings.warm {
                    let samples = &mut series[index];
                    sample.record(raw, self, phase, samples.len())?;
                    samples.push(sample);
                }
            }
        }
        for (phase, samples) in PHASES.iter().zip(&series) {
            summarize(summary, self, phase, samples)?;
        }
        Ok(())
    }
}
struct Sample {
    total_ns: u128,
    analysis_ns: u128,
    hit: bool,
    stats: CacheStats,
    bytes: u64,
}
impl Sample {
    fn record(&self, raw: &mut fs::File, case: &Case, phase: &str, index: usize) -> Result<()> {
        writeln!(
            raw,
            "{}\t{}\t{phase}\t{index}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            case.implementation,
            case.count,
            self.total_ns,
            self.analysis_ns,
            self.stats.parsed,
            self.stats.reused,
            u8::from(self.stats.reused_analysis),
            u8::from(self.stats.reused_macro_stage),
            self.stats.reused_derivations,
            self.stats.inferred_functions,
            self.stats.reused_functions,
            u8::from(self.hit),
            self.bytes
        )?;
        Ok(())
    }
}
fn summarize(output: &mut String, case: &Case, phase: &str, samples: &[Sample]) -> Result<()> {
    let mut times = samples
        .iter()
        .map(|s| s.total_ns as f64 / 1e6)
        .collect::<Vec<_>>();
    times.sort_by(f64::total_cmp);
    let n = samples.len() as f64;
    let reused = samples.iter().map(|s| s.stats.reused).sum::<usize>() as f64;
    let parsed = samples.iter().map(|s| s.stats.parsed).sum::<usize>() as f64;
    let analysis = samples.iter().filter(|s| s.stats.reused_analysis).count() as f64 / n;
    let inferred = samples
        .iter()
        .map(|s| s.stats.inferred_functions)
        .sum::<usize>() as f64
        / n;
    let restored = samples
        .iter()
        .map(|s| s.stats.reused_functions)
        .sum::<usize>() as f64
        / n;
    let hits = samples.iter().filter(|s| s.hit).count() as f64 / n;
    let stages = samples
        .iter()
        .filter(|s| s.stats.reused_macro_stage)
        .count() as f64
        / n;
    let derived = samples
        .iter()
        .map(|s| s.stats.reused_derivations)
        .sum::<usize>() as f64
        / n;
    let (min, max) = samples
        .iter()
        .map(|s| s.bytes)
        .fold((u64::MAX, 0), |(a, b), v| (a.min(v), b.max(v)));
    writeln!(
        output,
        "{}\t{}\t{phase}\t{:.4}\t{:.4}\t{:.5}\t{analysis:.5}\t{stages:.5}\t{derived:.2}\t{inferred:.2}\t{restored:.2}\t{hits:.5}\t{min}\t{max}",
        case.implementation,
        case.count,
        rank(&times, 50),
        rank(&times, 95),
        reused / (reused + parsed)
    )?;
    Ok(())
}
impl Settings {
    pub(super) fn build_cost(&self) -> Result<()> {
        let counts = BTreeSet::from([1, self.n.isqrt(), self.n]);
        let mut metadata = self.identity()?;
        metadata["instance_counts"] = json!(counts);
        metadata["phases"] = json!(PHASES);
        fs::write(
            self.dir.join("metadata.json"),
            serde_json::to_vec_pretty(&metadata)?,
        )?;
        let mut raw = fs::File::create(self.dir.join("builds.tsv"))?;
        writeln!(
            raw,
            "implementation\tinstances\tphase\tsample\ttotal_ns\tanalysis_ns\tparsed\treused\tanalysis_hit\tmacro_stage_hit\tderivations_reused\tfunctions_inferred\tfunctions_reused\tobject_hit\tobject_bytes"
        )?;
        let mut summary = String::from(
            "implementation\tinstances\tphase\tp50_ms\tp95_ms\tfile_reuse\tanalysis_hit_rate\tmacro_stage_hit_rate\tmean_derivations_reused\tmean_functions_inferred\tmean_functions_reused\tobject_hit_rate\tmin_bytes\tmax_bytes\n",
        );
        for count in counts {
            for derived in [false, true] {
                let case = Case::prepare(self, count, derived)?;
                case.measure(self, &mut raw, &mut summary)?;
                fs::write(self.dir.join("build_summary.tsv"), &summary)?;
            }
        }
        print!("{summary}");
        Ok(())
    }
}
