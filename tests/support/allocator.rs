//! Observe the compiled program without changing its reference-counting code.
//! Allocation counters are atomic because worker threads can also allocate.
use eidosc::LlvmUnit;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub fn instrument(unit: &mut LlvmUnit, folder: &Path, retains: bool) -> PathBuf {
    unit.source = unit
        .source
        .replace("@malloc(", "@counted_alloc(")
        .replace("@free(", "@counted_free(");
    let obj = folder.join("allocator.o");
    let mut compiler = Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()));
    if retains {
        if let Some(start) = unit.source.find("define internal void @rc.increment(") {
            let body = unit.source[start..].split_once('}').unwrap().0;
            let pos = start + body.find("%new = add i64 %old, 1").expect("increment site");
            unit.source
                .insert_str(pos, "call void @counted_retain()\n  ");
            unit.source.push_str("declare void @counted_retain()\n");
        } else {
            // Scalar-only modules omit reference counting entirely.
            assert!(!unit.source.contains("@rc.dup("));
            assert!(!unit.source.contains("@rc.increment("));
        }
        compiler.arg("-DMEASURE_RETAINS");
    }
    let status = compiler
        .args(["-c", "tests/fixtures/count_alloc.c", "-o"])
        .arg(&obj)
        .status()
        .unwrap();
    assert!(status.success());
    obj
}
