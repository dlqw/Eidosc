//! Replay type checks through a separately built Eidos compiler.
use std::process::Command;

pub fn compare(source: &str, error: Option<&str>) {
    if error != Some("E601")
        && let Some(driver) = std::env::var_os("EIDOS_TEST_INFER")
    {
        run(&driver, "infer", source, error);
    }
    if let Some(driver) = std::env::var_os("EIDOS_TEST_IR") {
        run(&driver, "ir", source, error);
    }
}

fn run(driver: &std::ffi::OsStr, phase: &str, source: &str, error: Option<&str>) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("case.eidos");
    std::fs::write(&input, source).unwrap();
    let run = Command::new(driver)
        .arg(phase)
        .arg(&input)
        .arg("--offline")
        .output()
        .unwrap();
    let stderr = String::from_utf8(run.stderr).unwrap();
    let stdout = String::from_utf8(run.stdout).unwrap();
    match error {
        Some(code) => {
            assert_eq!(run.status.code(), Some(1), "{source}\n{stdout}{stderr}");
            assert!(
                stdout.is_empty() && stderr.contains(&format!("[{code}]")),
                "{source}\nexpected {code}\n{stdout}{stderr}"
            );
        }
        None => assert!(
            run.status.success() && stderr.is_empty(),
            "{source}\n{stderr}"
        ),
    }
}
