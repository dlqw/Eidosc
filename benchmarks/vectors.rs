use super::*;
use eidosc::CheckedProgram;
use std::collections::BTreeSet;

mod linux;
use linux::Linux;

impl Settings {
    fn vector_kernel(&self, mode: &str, guest: Option<&Linux>) -> Result<Command> {
        let stem = format!("vector_{mode}");
        let object = format!("{stem}.o");
        let binary = if guest.is_some() {
            stem.clone()
        } else {
            executable(&stem)
        };
        let mut src = fs::read_to_string(self.dir.join("adjust.eidos"))?;
        let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
        let mut link = guest.map_or_else(|| Command::new(clang), Linux::linker);
        link.args([
            "-O3",
            "-ffp-contract=off",
            "-fno-vectorize",
            "-fno-slp-vectorize",
        ]);
        if mode == "explicit" {
            src.push('\n');
            src.push_str(&fs::read_to_string(self.dir.join("affine.eidos"))?);
            link.arg("-DEXPLICIT");
        }
        let mut unit =
            CheckedProgram::analyze(&src)?.compile_llvm(None, guest.map(|g| g.triple.as_str()))?;
        unit.source.push('\n');
        unit.source
            .push_str(&fs::read_to_string(self.dir.join("array_access.ll"))?);
        fs::write(self.dir.join(format!("{stem}.ll")), &unit.source)?;
        Build {
            emit: Emit::Object,
            output: self.dir.join(&object),
            native_cpu: false,
            links: vec![],
            scalar: mode == "scalar",
        }
        .write_llvm(&unit)?;
        let asm = self.tool("llvm-objdump", &["-dr", "--no-show-raw-insn", &object])?;
        fs::write(self.dir.join(format!("{stem}.asm")), asm)?;
        link.args(["vectors.c", &object, "-o", &binary]);
        fs::write(
            self.dir.join(format!("{stem}.txt")),
            format!("link = {link:?}\nscalar = {}\n", mode == "scalar"),
        )?;
        self.invoke(&mut link)?;
        if let Some(guest) = guest {
            let mut cmd = guest.command(self)?;
            cmd.arg(format!("./{binary}"));
            Ok(cmd)
        } else {
            let mut cmd = Command::new(self.dir.join(binary).canonicalize()?);
            cmd.env("EIDOS_BENCH_WARMUP", self.warm.to_string())
                .env("EIDOS_BENCH_REPEATS", self.count.to_string());
            Ok(cmd)
        }
    }

    pub(super) fn vectors(&self) -> Result<()> {
        let guest = (self.experiment == Experiment::LinuxVectors)
            .then(|| Linux::detect(self))
            .transpose()?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks");
        let metadata_path = self.dir.join("metadata.json");
        let mut metadata: Value = serde_json::from_slice(&fs::read(&metadata_path)?)?;
        for file in [
            "timing.h",
            "vectors.c",
            "adjust.eidos",
            "affine.eidos",
            "array_access.ll",
        ] {
            fs::copy(root.join(file), self.dir.join(file))?;
            metadata["inputs"][file] = json!(
                blake3::hash(&fs::read(self.dir.join(file))?)
                    .to_hex()
                    .to_string()
            );
        }
        fs::write(metadata_path, serde_json::to_vec_pretty(&metadata)?)?;
        let mut raw = fs::File::create(self.dir.join("vectors.tsv"))?;
        writeln!(raw, "mode\telements\tsample\titerations\tticks\tfrequency")?;
        let mut report = String::from(
            "mode\telements\ttail_elements\tp50_ns\tp95_ns\tp50_ns_per_element\tp95_ns_per_element\n",
        );
        let mut lengths = BTreeSet::from([0, 1, 2, 3, 4, 5, 9, self.n]);
        for size in [1024, 65536, self.n / 4 * 4] {
            lengths.extend(size..=(size + 3).min(100_000_000));
        }
        for mode in ["scalar", "auto", "explicit"] {
            let mut cmd = self.vector_kernel(mode, guest.as_ref())?;
            let output = self.invoke(cmd.args(lengths.iter().map(usize::to_string)))?;
            let mut samples = output.lines();
            for &n in &lengths {
                let mut times = Vec::with_capacity(self.count);
                for i in 0..self.count {
                    let line = samples.next().ok_or("incomplete vector run")?;
                    let [steps, ticks, hz] = sample(line, n, i)?;
                    times.push(ticks as f64 * 1e9 / hz as f64 / steps as f64);
                    writeln!(raw, "{mode}\t{n}\t{i}\t{steps}\t{ticks}\t{hz}")?;
                }
                times.sort_by(f64::total_cmp);
                let per_element = |v: f64| {
                    if n == 0 {
                        "NA".into()
                    } else {
                        format!("{:.5}", v / n as f64)
                    }
                };
                let (median, p95) = (rank(&times, 50), rank(&times, 95));
                report.push_str(&format!(
                    "{mode}\t{n}\t{}\t{median:.3}\t{p95:.3}\t{}\t{}\n",
                    n % 4,
                    per_element(median),
                    per_element(p95)
                ));
            }
            if samples.next().is_some() {
                return Err("extra vector samples".into());
            }
        }
        fs::write(self.dir.join("vector_summary.tsv"), &report)?;
        print!("{report}");
        Ok(())
    }
}

fn sample(line: &str, n: usize, expected: usize) -> Result<[u64; 3]> {
    let parts = line
        .split_whitespace()
        .map(str::parse::<u64>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let &[length, index, steps, ticks, hz] = parts.as_slice() else {
        return Err("invalid vector sample".into());
    };
    if length != n as u64 || index != expected as u64 || steps == 0 || ticks == 0 || hz == 0 {
        return Err(format!("inconsistent vector timer or sample: {line}").into());
    }
    Ok([steps, ticks, hz])
}

#[test]
fn samples_identify_the_input_and_measure_a_resolved_interval() {
    assert_eq!(sample("9 0 128 100 1000", 9, 0).unwrap(), [128, 100, 1000]);
    for line in [
        "9 0 1 1",
        "4 0 1 1 1",
        "9 1 1 1 1",
        "9 0 0 1 1",
        "9 0 1 0 1",
        "9 0 1 1 0",
    ] {
        assert!(sample(line, 9, 0).is_err(), "{line}");
    }
}
