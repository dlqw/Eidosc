use super::*;
/// Insert observational calls at the actual runtime operations. Reject a
/// changed runtime instead of silently collecting incomplete measurements.
fn instrument(source: &str) -> Result<String> {
    let mut text = source
        .replace("@malloc(", "@measured_alloc(")
        .replace("@free(", "@measured_free(");
    for (anchor, event) in [
        ("  %new = add i64 %old, 1", "inc"),
        ("  %new = sub i64 %old, 1", "dec"),
        (
            "  %pending = call ptr %previous(ptr %candidate, ptr null, ptr @rc.release)",
            "reuse",
        ),
    ] {
        if text.matches(anchor).count() != 1 {
            return Err(format!("ambiguous counter site: {anchor}").into());
        }
        text = text.replace(
            anchor,
            &format!("  call void @measured_{event}()\n{anchor}"),
        );
    }
    text.push_str("declare void @measured_inc()\ndeclare void @measured_dec()\ndeclare void @measured_reuse()\n");
    Ok(text)
}
impl Settings {
    pub(super) fn memory(&self) -> Result<()> {
        let source = Project::open(self.dir.join("lists.eidos"))?;
        let mut program = source.analyze()?;
        let mut rows = String::from(
            "elements\treuse_enabled\tinput\tallocations\tfrees\tincrements\tdecrements\treuse_hits\treused_fraction\tpeak_live_bytes\n",
        );
        let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
        for reuse in [true, false] {
            if !reuse {
                program.disable_node_reuse()?
            }
            let mut unit = program.compile_llvm(None, None)?;
            let mode = u8::from(reuse).to_string();
            let stem = format!("nodes{mode}");
            let obj = format!("{stem}.o");
            let binary = executable(&stem);
            fs::write(self.dir.join(format!("{stem}.ir")), program.ir())?;
            unit.source = instrument(&unit.source)?;
            fs::write(self.dir.join(format!("{stem}.ll")), &unit.source)?;
            Build {
                emit: Emit::Object,
                output: self.dir.join(&obj),
                native_cpu: false,
                scalar: false,
                links: vec![],
            }
            .write_llvm(&unit)?;
            self.tool(&clang, &["-O3", "memory.c", &obj, "-o", &binary])?;
            let listing = self.tool("llvm-objdump", &["-dr", "--no-show-raw-insn", &obj])?;
            fs::write(self.dir.join(format!("{stem}.asm")), listing)?;
            let path = self.dir.join(&binary).canonicalize()?;
            rows.push_str(
                &self
                    .invoke(Command::new(path).arg(self.n.to_string()).arg(mode))?
                    .replace("\r\n", "\n"),
            );
        }
        fs::write(self.dir.join("memory.tsv"), &rows)?;
        print!("{rows}");
        Ok(())
    }
}

#[test]
fn counters_match_the_runtime_emitted_for_both_reuse_modes() {
    let mut program = eidosc::CheckedProgram::analyze(include_str!("lists.eidos")).unwrap();
    for reuse in [true, false] {
        if !reuse {
            program.disable_node_reuse().unwrap();
        }
        let ir = program.compile_llvm(None, None).unwrap().source;
        let measured = instrument(&ir).unwrap();
        for event in ["inc", "dec", "reuse"] {
            assert_eq!(
                measured
                    .matches(&format!("call void @measured_{event}()"))
                    .count(),
                1
            );
        }
    }
}
