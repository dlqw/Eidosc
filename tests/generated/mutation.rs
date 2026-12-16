use super::*;
use std::{fs, panic::catch_unwind, path::Path};

#[derive(Debug, PartialEq)]
enum Stage {
    Panic,
    Diagnostic,
    Verify,
    Format,
    Idempotence,
    Codegen(&'static str),
    Assemble,
}

type Failure = (Stage, String);

fn exercise(source: &str, folder: &Path, budget: usize) -> Result<bool, Failure> {
    let program = match CheckedProgram::analyze(source) {
        Ok(program) => program,
        Err(error) => {
            let message = error.render("input", source);
            if !message.contains(error.code) {
                return Err((Stage::Diagnostic, message));
            }
            if error.code == "E610" {
                return Err((Stage::Verify, message));
            }
            return Ok(false);
        }
    };
    let format_failure = |e: eidosc::Error| (Stage::Format, e.to_string());
    let formatted = eidosc::format_source(source).map_err(format_failure)?;
    if eidosc::format_source(&formatted).map_err(format_failure)? != formatted {
        return Err((Stage::Idempotence, formatted));
    }
    let entry = match program.check_entry("main") {
        Ok(()) => Some("main"),
        Err(e) if matches!(e.code, "E200" | "E201" | "E303") => None,
        Err(e) => return Err((Stage::Codegen(e.code), e.render("entry", source))),
    };
    let unit = program
        .compile_llvm_with(
            entry,
            eidosc::LlvmOptions {
                specialization_budget: budget,
                ..Default::default()
            },
        )
        .map_err(|e| (Stage::Codegen(e.code), e.render("mutation", source)))?;
    let ir = folder.join("mutation.ll");
    fs::write(&ir, unit.source).unwrap();
    let output = Command::new(env::var_os("LLVM_AS").unwrap_or_else(|| "llvm-as".into()))
        .arg(&ir)
        .arg("-o")
        .arg(folder.join("mutation.bc"))
        .output()
        .expect("run llvm-as");
    if !output.status.success() {
        return Err((
            Stage::Assemble,
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(true)
}

pub(super) fn verify(input: &str, folder: &Path, budget: usize) -> bool {
    let check = |text: &str| {
        catch_unwind(|| exercise(text, folder, budget))
            .unwrap_or_else(|payload| Err((Stage::Panic, reduce::panic_message(payload))))
    };
    match check(input) {
        Ok(valid) => valid,
        Err((stage, message)) => {
            let smaller = reduce::source(input, |candidate| {
                check(candidate).is_err_and(|(s, _)| s == stage)
            });
            panic!(
                "mutation failed at {stage:?} with budget {budget}\n{message}\noriginal:\n{input}\nreduced:\n{smaller}"
            );
        }
    }
}
