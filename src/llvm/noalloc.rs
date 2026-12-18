//! The typed proof precedes ABI conversion and runtime generation. Check
//! the actual helper bodies as well, before they can enter the object cache.
use super::*;
use std::collections::VecDeque;
const RUNTIME: &[&str] = include!(concat!(env!("OUT_DIR"), "/runtime_noalloc.rs"));

impl Backend<'_> {
    pub(super) fn verify_noalloc(&self) -> Result<()> {
        let roots = self.jobs.iter().filter_map(|(key, symbol)| {
            let f = self.world.functions.get(&key.body)?;
            f.head
                .has("noalloc")
                .then_some((symbol.as_str(), key.body.as_str(), f.head.at))
        });
        verify(&self.output, roots)
    }
}

// Only the compiler's canonical, single-line call and descriptor emitters
// feed this pass. Unrecognized call targets fail closed.
fn verify<'a>(
    source: &'a str,
    roots: impl Iterator<Item = (&'a str, &'a str, usize)>,
) -> Result<()> {
    let mut queue = VecDeque::new();
    let mut parents = Map::new();
    for (symbol, name, at) in roots {
        parents.insert(symbol, None);
        queue.push_back((symbol, name, at));
    }
    if queue.is_empty() {
        return Ok(());
    }
    let mut calls: Map<&str, Vec<&str>> = Map::new();
    let mut visitors = Vec::new();
    let mut current = None;
    for line in source.lines().map(str::trim) {
        if let Some(line) = line.strip_prefix("define ") {
            let Some((_, rest)) = line.split_once('@') else {
                continue;
            };
            let Some((symbol, args)) = rest.split_once('(') else {
                continue;
            };
            calls.entry(symbol).or_default();
            current = Some(symbol);
            if args.starts_with("ptr %cell, ptr %rest, ptr %visit)") {
                visitors.push(symbol);
            }
        } else if line == "}" {
            current = None;
        } else if let Some((entry, slots)) = line
            .strip_prefix("@dict.")
            .and_then(|s| s.split_once(" = private constant "))
        {
            // A shared worker uses a different immutable table per entry.
            // Follow tail descriptors through their own entries, including
            // recursive components, without joining unrelated instances.
            let edges = calls.entry(entry).or_default();
            for slot in slots.split("ptr @").skip(1) {
                let target = slot.split([',', ']']).next().unwrap();
                edges.push(target.strip_prefix("dict.").unwrap_or(target));
            }
        } else if let Some(symbol) = current {
            let instruction = line.split_once(" = ").map_or(line, |(_, rhs)| rhs);
            let instruction = instruction
                .strip_prefix("tail ")
                .or_else(|| instruction.strip_prefix("musttail "))
                .unwrap_or(instruction);
            let Some(call) = instruction.strip_prefix("call ") else {
                continue;
            };
            // Only these internal wrappers contain compiler-selected single
            // instructions. An indirect call elsewhere must still fail closed.
            if call.contains(" asm sideeffect ")
                && symbol
                    .strip_prefix("hardware.")
                    .is_some_and(crate::hardware::is_operation)
            {
                continue;
            }
            let target = call
                .split_once('(')
                .and_then(|(head, _)| head.split_whitespace().last())
                .unwrap_or("<unknown>");
            let edges = calls.entry(symbol).or_default();
            if let Some(name) = target.strip_prefix('@') {
                edges.push(name);
            } else if symbol == "rc.drain" && target == "%destroy" {
                edges.push("<destructors>");
            } else if target == "%visit" && visitors.last() == Some(&symbol) {
                edges.push("rc.release");
            } else if !(symbol.starts_with("worker.") && target.starts_with("%callee")) {
                edges.push(target);
            }
        }
    }
    calls.insert("<destructors>", visitors);
    while let Some((symbol, root, at)) = queue.pop_front() {
        if let Some(edges) = calls.get(symbol) {
            for &child in edges {
                if let std::collections::btree_map::Entry::Vacant(slot) = parents.entry(child) {
                    slot.insert(Some(symbol));
                    queue.push_back((child, root, at));
                }
            }
        } else if !RUNTIME.contains(&symbol)
            && !symbol.starts_with("llvm.")
            && !matches!(
                symbol,
                "free"
                    | "eidos_host_free"
                    | "eidos_host_abort"
                    | "memcmp"
                    | "memcpy"
                    | "memmove"
                    | "memset"
            )
        {
            let mut path = vec![symbol];
            let mut cursor = symbol;
            while let Some(parent) = parents[cursor] {
                path.push(parent);
                cursor = parent;
            }
            path.reverse();
            return Err(Error::new(
                "E601",
                at,
                format!(
                    "allocation cannot be excluded in {root} after lowering: {}",
                    path.join(" -> ")
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(source: &str) -> Result<()> {
        verify(source, std::iter::once(("root", "example", 37)))
    }

    #[test]
    fn follows_failure_edges_helpers_and_recursive_descriptors() {
        let source = r#"
define i32 @root() {
  %r = call i32 @entry.0()
  ret i32 %r
}
@dict.entry.0 = private constant [3 x ptr] [ptr @worker.0, ptr @dict.entry.0, ptr @helper]
define internal i32 @entry.0() {
  call void @worker.0(ptr @dict.entry.0)
  ret i32 1
}
define internal void @worker.0(ptr %dictionary) {
  call void %callee1()
  ret void
}
define internal void @helper() {
  br i1 %ok, label %done, label %fail
fail:
  %p = tail call ptr @host.resize(ptr null, i64 32)
done:
  ret void
}
define internal ptr @host.resize(ptr %p, i64 %n) {
  %r = call ptr @eidos_host_realloc(ptr %p, i64 %n)
  ret ptr %r
}"#;
        let error = check(source).unwrap_err();
        assert_eq!((error.code, error.at), ("E601", 37));
        assert!(
            error
                .message
                .contains("entry.0 -> helper -> host.resize -> eidos_host_realloc")
        );
        check(&source.replace("ptr @helper]", "ptr @root]")).unwrap();
        assert!(check(&source.replace("@host.resize(ptr null", "%unknown(ptr null")).is_err());
    }

    #[test]
    fn follows_generated_destructors_even_when_the_drop_is_indirect() {
        let source = r#"
define void @root() {
  call void @rc.drain(ptr %p)
}
define internal void @rc.drain(ptr %first) {
  %rest = call ptr %destroy(ptr %cell, ptr %work, ptr @rc.release)
}
define internal ptr @destroy.env.0(ptr %cell, ptr %rest, ptr %visit) {
  %p = call ptr @malloc(i64 16)
}"#;
        assert!(
            check(source)
                .unwrap_err()
                .message
                .contains("destroy.env.0 -> malloc")
        );
    }
}
