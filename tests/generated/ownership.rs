//! A separate vector model for recursive data. A rewrite may duplicate,
//! permute or drop managed fields. The retained suffix remains observable.
use super::{CheckedProgram, Engine, Seed, run};
use std::fmt::Write;

fn cons(items: &[String], tail: &str) -> String {
    items
        .iter()
        .rev()
        .fold(tail.to_owned(), |xs, x| format!("Cons({x}, {xs})"))
}

struct Rule {
    depth: usize,
    indices: Vec<usize>,
}
impl Rule {
    fn new(seed: &mut Seed, depth: usize) -> Self {
        let indices = (0..seed.next(depth + 3))
            .map(|_| seed.next(depth))
            .collect();
        Self { depth, indices }
    }

    fn apply(&self, items: &[String]) -> String {
        if items.len() < self.depth {
            return cons(items, "Nil");
        }
        let mut result = self.select(items);
        result.extend_from_slice(&items[self.depth..]);
        cons(&result, "Nil")
    }

    fn select(&self, items: &[String]) -> Vec<String> {
        self.indices.iter().map(|&n| items[n].clone()).collect()
    }

    fn emit(&self, source: &mut String) {
        let vars = (0..self.depth).map(|i| format!("v{i}")).collect::<Vec<_>>();
        let result = cons(&self.select(&vars), "tail");
        let pattern = cons(&vars, "tail");
        writeln!(
            source,
            "edit{} :: List(Array(i32)) -> List(Array(i32)) {{
            ({pattern}) => {result}, (xs) => xs
        }}",
            self.depth
        )
        .unwrap();
    }
}

#[test]
fn changing_prefixes_preserves_all_retained_suffixes_with_and_without_reuse() {
    let mut rng = Seed::new();
    let mut source = String::new();
    let mut expected = Vec::new();
    for depth in 1..=8 {
        let rule = Rule::new(&mut rng, depth);
        rule.emit(&mut source);
        for variant in 0..8 {
            let length = match variant {
                0 => depth - 1,
                1 => depth,
                _ => depth + rng.next(4),
            };
            let n = match variant {
                2 => 0,      // shared root
                3 => length, // private prefix
                _ => rng.next(length + 1),
            };
            let fields = (0..length)
                .map(|_| format!("[{}]", rng.next(65536)))
                .collect::<Vec<_>>();
            let suffix = cons(&fields[n..], "Nil");
            let input = cons(&fields[..n], "saved");
            let id = expected.len();
            writeln!(
                source,
                "sample{id} :: () {{ saved := {suffix}; (edit{depth}({input}),saved) }}"
            )
            .unwrap();
            expected.push(format!("({}, {suffix})", rule.apply(&fields)));
        }
    }
    let calls = (0..expected.len())
        .map(|i| format!("sample{i}()"))
        .collect::<Vec<_>>();
    writeln!(source, "main :: () => [{}];", calls.join(",")).unwrap();
    let oracle = format!("[{}]\n", expected.join(", "));
    let mut program = CheckedProgram::analyze(&source).unwrap();
    assert_eq!(run(&program, Engine::Rust).unwrap(), oracle);
    for reuse in [true, false] {
        if !reuse {
            program.disable_node_reuse().unwrap();
        }
        for engine in [Engine::Interpreter, Engine::Llvm(0), Engine::Llvm(4096)] {
            let actual = run(&program, engine).unwrap();
            assert_eq!(actual, oracle, "{engine:?} reuse={reuse}");
        }
    }
}

#[test]
fn indexed_reads_keep_nested_aliases_live_after_updates_and_failure() {
    let mut rng = Seed::new();
    let mut source = String::from(
        r#"
        item :: Array(Array(i32)) -> i32 -> Array(i32) {
            (xs,index) => get(xs,index) orelse []
        }
        apply :: Array(Array(i32)) -> i32 -> i32 -> Array(i32) {
            (xs,i,n) => Array.append(item(xs,i),n)
        }
        size :: Array(Array(i32)) -> Array(i32) -> i32 -> i32 {
            (xs,fallback,i) => len(get(xs,i) orelse fallback)
        }
    "#,
    );
    let mut expected = vec![];
    for id in 0..48 {
        let length = rng.next(7);
        let mut fields: Vec<Vec<usize>> = vec![];
        let mut literals: Vec<String> = vec![];
        for i in 0..length {
            if i > 0 && rng.next(2) == 0 {
                let k = rng.next(i);
                fields.push(fields[k].clone());
                literals.push(literals[k].clone());
            } else {
                fields.push((0..rng.next(5)).map(|_| rng.next(4096)).collect());
                literals.push(format!("part{i}"));
            }
        }
        let index = match id % 6 {
            0 => -1,
            1 => length as i32,
            2 => 0,
            3 => length as i32 - 1,
            _ => rng.next(length.max(1)) as i32,
        };
        let n = rng.next(65536);
        let selected = fields.get(index as usize);
        let width = selected.map_or(1, Vec::len);
        let mut updated = selected.cloned().unwrap_or_default();
        updated.push(n);
        // Keep the source observable on alternating paths. Both paths
        // read through a partially applied function before the update.
        let keep = (id / 6) % 2 == 0;
        let original = if keep { "xs" } else { "[]" };
        let saved = if keep { fields.as_slice() } else { &[] };
        let result = selected.map_or_else(|| "None".into(), |x| format!("Some({x:?})"));
        let replacement = if id % 2 == 0 {
            // Both the input and the replacement can own the same child.
            fields.first().cloned().unwrap_or_default()
        } else {
            updated.clone()
        };
        let edited = selected.map(|_| {
            let mut copy = fields.clone();
            copy[index as usize] = replacement;
            copy
        });
        let at = index as usize;
        let operation = if id % 2 == 0 {
            format!("Array.replace(xs,{at},item(xs,0))")
        } else {
            format!("Array.modify(row=>Array.append(row,{n}),{at},xs)")
        };
        expected.push(format!(
            "({width}, {result}, {updated:?}, {edited:?}, {saved:?}, [0])"
        ));
        writeln!(source,"sample{id} :: () -> (i32, Option(Array(i32)), Array(i32), Option(Array(Array(i32))), Array(Array(i32)), Array(i32)) {{ () => {{").unwrap();
        for (i, part) in fields.iter().enumerate() {
            if literals[i] == format!("part{i}") {
                writeln!(source, "part{i} := {part:?};").unwrap();
            }
        }
        writeln!(
            source,
            "xs := [{}]; fallback := [0]; read := get(xs);
            (size(xs,fallback,{index}), read({index}), apply(xs,{index},{n}), {operation}, {original},fallback)
        }} }}",
            literals.join(",")
        )
        .unwrap();
    }
    let calls = (0..expected.len())
        .map(|i| format!("sample{i}()"))
        .collect::<Vec<_>>();
    writeln!(source, "main :: () => [{}];", calls.join(",")).unwrap();
    let oracle = format!("[{}]\n", expected.join(", "));
    let program = CheckedProgram::analyze(&source).unwrap();
    for engine in [
        Engine::Interpreter,
        Engine::Llvm(0),
        Engine::Llvm(4096),
        Engine::Rust,
    ] {
        assert_eq!(run(&program, engine).unwrap(), oracle, "{engine:?}");
    }
}

#[test]
fn republishing_worker_results_keeps_closures_and_dynamic_receivers_live() {
    let mut rng = Seed::new();
    let (definitions, _) = include_str!("../fixtures/republish.eidos")
        .split_once("main ::")
        .unwrap();
    let mut inputs = vec![];
    let mut outputs = vec![];
    for case in 0..32 {
        let xs = (0..case % 9)
            .map(|_| rng.next(100) as i32)
            .collect::<Vec<_>>();
        let k = rng.next(1000) as i32;
        let n = rng.next(1000) as i32;
        let mut indices = || {
            (0..rng.next(12))
                .map(|_| rng.next(6) as i32 - 1)
                .collect::<Vec<_>>()
        };
        let (first, second) = (indices(), indices());
        inputs.push(format!("({xs:?}, {k}, {n}, {first:?}, {second:?})"));

        // A task returns both an interface and a function capturing that
        // same interface. Only the function adds the captured offset.
        let append = |offset, x| {
            let mut result = xs.clone();
            result.extend([offset, x]);
            result
        };
        let mapped = |indices: Vec<i32>| {
            indices
                .into_iter()
                .map(|i| {
                    let offset = if matches!(i, 0 | 2) { k } else { n };
                    append(offset, i + offset)
                })
                .collect::<Vec<_>>()
        };
        let left = (mapped(first), append(n, k));
        let right = (mapped(second), append(k, n));
        outputs.push(format!(
            "{:?}",
            (left, right, xs.clone(), append(k, n + k), append(n, k + n))
        ));
    }
    let source = format!(
        "{definitions}main :: () => map(exercise, [{}]);",
        inputs.join(",")
    );
    let program = CheckedProgram::analyze(&source).unwrap();
    let oracle = format!("[{}]\n", outputs.join(", "));
    for engine in [
        Engine::Interpreter,
        Engine::Llvm(0),
        Engine::Llvm(4096),
        Engine::Rust,
    ] {
        assert_eq!(run(&program, engine).unwrap(), oracle, "{engine:?}");
    }
}

#[test]
fn nested_shared_graphs_survive_scoped_callback_success_and_early_exit() {
    let mut rng = Seed::new();
    let mut cases = vec![];
    let mut expected = vec![];
    for _ in 0..32 {
        let xs = (0..rng.next(10)).map(|_| rng.next(100)).collect::<Vec<_>>();
        let i = rng.next(12);
        let j = rng.next(5);
        cases.push(format!("({xs:?},{i},{j})"));
        let captured = if j < 3 { xs.get(i) } else { None };
        let result = captured.map_or("None".into(), |n| format!("Some({n})"));
        expected.push(format!("(Some({result}), {xs:?})"));
    }
    let program = CheckedProgram::analyze(&format!(
        r#"
        exercise :: (Array(i32), i32, i32) ->{{FFI}} (Option(Option(i32)),Array(i32)) {{
            ((xs,i,j)) => {{
                shared := [xs,xs];
                graph := [shared,shared,shared];
                value := Callback.withScoped(k => get(graph,k), token => {{
                    row := Callback.invokeScoped(token,j)??;
                    list := get(row,1)?;
                    get(list,i)
                }});
                (value,xs)
            }}
        }}
        main :: () => fold(fn(out,item) {{ Array.append(out,exercise(item)) }},[],[{}]);
    "#,
        cases.join(",")
    ))
    .unwrap();
    let oracle = format!("[{}]\n", expected.join(", "));
    for engine in [
        Engine::Interpreter,
        Engine::Llvm(0),
        Engine::Llvm(4096),
        Engine::Rust,
    ] {
        assert_eq!(run(&program, engine).unwrap(), oracle, "{engine:?}");
    }
}
