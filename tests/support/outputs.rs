use eidosc::{Build, CheckedProgram, Emit};
use std::process::Command;

pub fn outputs(source: &str) -> Vec<String> {
    let program = CheckedProgram::analyze(source).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut results = vec![program.interpret("main").unwrap().trim().to_owned()];
    for backend in ["llvm", "rust"] {
        let build = Build {
            emit: Emit::Exe,
            output: tmp
                .path()
                .join(backend)
                .with_extension(Emit::Exe.extension()),
            links: vec![],
            native_cpu: false,
            scalar: false,
        };
        if backend == "llvm" {
            build
                .write_llvm(&program.compile_llvm(Some("main"), None).unwrap())
                .unwrap();
        } else {
            build
                .write(&program.compile(Some("main")).unwrap())
                .unwrap();
        }
        let output = Command::new(build.output).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        results.push(String::from_utf8(output.stdout).unwrap().trim().to_owned());
    }
    results
}
