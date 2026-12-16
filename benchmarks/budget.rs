//! Compare independently linked objects with the same nominal types,
//! protocol implementations, external ABI and inputs at every budget.
use super::*;
use eidosc::{CheckedProgram, LlvmOptions};
use std::{collections::BTreeSet, fmt::Write as _};

fn source(count: usize) -> String {
    let mut s = String::from(
        "Step :: protocol(a: Type) { step: a -> u32 -> u32; }
        @tailrec
        repeat :: i32 -> a -> u32 -> u32 where Step(a) {
            (0,_,x) => x,
            (n,f,x) => repeat(n-1,f,step(f,x)),
        }\n",
    );
    for i in 0..count {
        let factor = 2 * i + 3;
        writeln!(
            s,
            "Op{i} :: union {{ Op{i}(u32) }}
            impl Step(Op{i}) {{
                step :: match {{ (Op{i}(seed),x) => x * {factor} + seed + {i} }}
            }}"
        )
        .unwrap();
    }
    let sum = (0..count)
        .map(|i| format!("repeat(n,Op{i}(seed),seed)"))
        .collect::<Vec<_>>()
        .join(" + ");
    writeln!(
        s,
        "@export pub sample :: u32 -> i32 -> u32 {{ (seed,n) => {sum} }}"
    )
    .unwrap();
    s
}

impl Settings {
    pub(super) fn budget(&self) -> Result<()> {
        let budgets = BTreeSet::from([0, 1, self.n / 2, self.n]);
        let mut meta = self.identity()?;
        meta["budgets"] = json!(budgets);
        meta["instances"] = json!(self.n);
        for (name, contents) in [
            ("budget.eidos", source(self.n)),
            ("budget.c", include_str!("budget.c").into()),
            ("timing.h", include_str!("timing.h").into()),
        ] {
            fs::write(self.dir.join(name), &contents)?;
            meta["inputs"][name] = json!(blake3::hash(contents.as_bytes()).to_hex().to_string());
        }
        fs::write(
            self.dir.join("metadata.json"),
            serde_json::to_vec_pretty(&meta)?,
        )?;
        let program = Project::open(self.dir.join("budget.eidos"))?.analyze()?;
        let mut raw = String::from("budget\tindex\tseed\tsteps\tresult\tticks\thz\n");
        let mut summary =
            String::from("budget\tworkers\tdescriptors\tir_bytes\tobject_bytes\tp50_ns\tp95_ns\n");
        for limit in budgets {
            self.measure_budget(&program, limit, &mut raw, &mut summary)?;
        }
        fs::write(self.dir.join("budget.tsv"), raw)?;
        fs::write(self.dir.join("budget_summary.tsv"), &summary)?;
        print!("{summary}");
        Ok(())
    }

    fn measure_budget(
        &self,
        program: &CheckedProgram,
        limit: usize,
        raw: &mut String,
        summary: &mut String,
    ) -> Result<()> {
        let unit = program.compile_llvm_with(
            None,
            LlvmOptions {
                specialization_budget: limit,
                ..Default::default()
            },
        )?;
        let stem = format!("budget-{limit}");
        let object = format!("{stem}.o");
        let exe = executable(&stem);
        fs::write(self.dir.join(format!("{stem}.ll")), &unit.source)?;
        let build = Build {
            output: self.dir.join(&object),
            emit: Emit::Object,
            links: vec![],
            native_cpu: false,
            scalar: false,
        };
        build.write_llvm(&unit)?;
        let bytes = fs::metadata(&build.output)?.len();
        let listing = self.tool("llvm-objdump", &["-dr", "--no-show-raw-insn", &object])?;
        fs::write(self.dir.join(format!("{stem}.asm")), listing)?;
        let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
        self.tool(&clang, &["-O3", "budget.c", &object, "-o", &exe])?;
        let output = self.invoke(
            Command::new(self.dir.join(exe).canonicalize()?)
                .env("EIDOS_BENCH_N", self.n.to_string())
                .env("EIDOS_BENCH_WARMUP", self.warm.to_string())
                .env("EIDOS_BENCH_REPEATS", self.count.to_string()),
        )?;
        let mut times = vec![];
        for line in output.lines() {
            let parts = line.split_whitespace().collect::<Vec<_>>();
            let [index, _, _, _, ticks, hz] = parts.as_slice() else {
                return Err("invalid budget sample".into());
            };
            if index.parse::<usize>()? != times.len() {
                return Err("incorrect sample index".into());
            }
            times.push(ticks.parse::<u64>()? as f64 * 1e9 / hz.parse::<u64>()? as f64);
            writeln!(raw, "{limit}\t{line}")?;
        }
        if times.len() != self.count {
            return Err("missing budget samples".into());
        }
        times.sort_by(f64::total_cmp);
        let workers = unit.source.matches("define internal void @worker.").count();
        let descriptors = unit
            .source
            .lines()
            .filter(|line| line.starts_with("@dict."))
            .count();
        writeln!(
            summary,
            "{limit}\t{workers}\t{descriptors}\t{}\t{bytes}\t{:.2}\t{:.2}",
            unit.source.len(),
            rank(&times, 50),
            rank(&times, 95)
        )?;
        Ok(())
    }
}
