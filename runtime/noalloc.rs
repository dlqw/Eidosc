//! Build-time audit of the optimized, single-codegen-unit runtime. The
//! compiler may trust these entry points only after this check succeeds.
use std::collections::{BTreeMap, BTreeSet};

pub const ROOTS: &[&str] = &[
    "eidos_rt_matches",
    "eidos_rt_replace_length",
    "eidos_rt_replace_copy",
    "eidos_rt_utf8",
    "eidos_rt_scalars",
    "eidos_rt_fixed",
    "eidos_rt_shift",
    "eidos_rt_parse_integer",
];

pub fn verify(ir: &str, roots: &[&str]) -> Result<(), String> {
    let mut functions = BTreeMap::new();
    let mut current = None;
    for line in ir.lines().map(str::trim) {
        if line.starts_with("define ") {
            let name = line
                .split_once('@')
                .and_then(|(_, s)| s.split_once('('))
                .ok_or(line)?
                .0;
            current = Some(name);
            functions.insert(name, Vec::new());
        } else if line == "}" {
            current = None;
        } else if let Some(name) = current {
            if line.starts_with(';') {
                continue;
            }
            let inst = line.split_once(" = ").map_or(line, |(_, op)| op);
            if !matches!(
                inst.split_whitespace().next(),
                Some("call" | "invoke" | "tail" | "musttail" | "notail" | "callbr")
            ) {
                continue;
            }
            // A direct callee is the first symbol immediately followed by
            // '('. An indirect target must not borrow the name of an argument.
            let target = inst
                .split_whitespace()
                .find_map(|word| {
                    (word.starts_with(['@', '%']))
                        .then(|| word.split_once('(').map(|x| x.0))
                        .flatten()
                })
                .and_then(|word| word.strip_prefix('@'))
                .unwrap_or("<indirect>");
            functions.get_mut(name).unwrap().push(target);
        }
    }
    let mut work = roots
        .iter()
        .map(|&root| (root, root.to_owned()))
        .collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    while let Some((name, path)) = work.pop() {
        if !seen.insert(name) {
            continue;
        }
        if let Some(edges) = functions.get(name) {
            for &child in edges {
                work.push((child, format!("{path} -> {child}")));
            }
        } else if !name.starts_with("llvm.")
            && !matches!(
                name,
                "memcmp"
                    | "bcmp"
                    | "memcpy"
                    | "memmove"
                    | "memset"
                    | "abort"
                    | "ExitProcess"
                    | "eidos_exit_group"
            )
        {
            return Err(path);
        }
    }
    Ok(())
}
