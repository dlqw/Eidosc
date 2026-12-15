//! Reproducible grammar and typed differential fuzzing. The independent
//! oracle computes values and the exact sequence of observable effects.
use eidosc::{Build, CheckedProgram, Emit};
use std::{env, fmt::Write, process::Command};

#[path = "generated/mutation.rs"]
mod mutation;
#[path = "generated/ownership.rs"]
mod ownership;
#[path = "generated/reduce.rs"]
mod reduce;

struct Seed(u64);
impl Seed {
    fn new() -> Self {
        let seed = env::var("EIDOS_TEST_SEED")
            .map_or(20261215, |x| x.parse().expect("decimal EIDOS_TEST_SEED"));
        eprintln!("EIDOS_TEST_SEED={seed}");
        Self(seed)
    }
    fn next(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as usize % limit
    }
    fn pick<'a, T>(&mut self, options: &'a [T]) -> &'a T {
        &options[self.next(options.len())]
    }
}

#[test]
fn mutate_complete_programs() {
    let corpus = [
        include_str!("../examples/options.eidos"),
        include_str!("../examples/readings.eidos"),
        include_str!("../examples/dynamic.eidos"),
        include_str!("../examples/dictionaries.eidos"),
        include_str!("../examples/polymorphism.eidos"),
        include_str!("../examples/simd.eidos"),
        include_str!("../examples/builder.eidos"),
        include_str!("../examples/graph.eidos"),
        include_str!("../examples/results.eidos"),
        include_str!("../examples/nested_calls.eidos"),
        include_str!("../examples/comprehensions.eidos"),
        include_str!("../examples/staged.eidos"),
        include_str!("../examples/reflection.eidos"),
        include_str!("../examples/collections.eidos"),
        include_str!("../examples/text.eidos"),
        include_str!("fixtures/deep_compare.eidos"),
        include_str!("fixtures/higher_order.eidos"),
        include_str!("fixtures/shared_tree.eidos"),
        include_str!("fixtures/shared_read.eidos"),
        include_str!("../examples/ranges.eidos"),
        include_str!("../examples/constraints.eidos"),
        include_str!("../examples/consumers.eidos"),
        include_str!("../examples/quantified_fields.eidos"),
        include_str!("fixtures/quantified_tuple.eidos"),
        include_str!("fixtures/quantified_results.eidos"),
        include_str!("fixtures/nested_types.eidos"),
        include_str!("fixtures/nested_functions.eidos"),
        include_str!("fixtures/nested_constructors.eidos"),
        include_str!("../examples/arrays.eidos"),
        include_str!("fixtures/array_effects.eidos"),
        include_str!("fixtures/effect_union.eidos"),
        include_str!("fixtures/open_recursion.eidos"),
        include_str!("../examples/parsers.eidos"),
    ];
    let tokens = [
        "",
        "->",
        "=>",
        "(",
        ")",
        "_",
        "?",
        ",",
        "::",
        "if",
        "0",
        "forall",
        "<-",
        "|",
        "Ω",
        "λ",
        "\0",
        "\"字\"",
        "..e",
        "999999999999999999999999999",
        "@",
        "a",
        "{",
        "}",
    ];
    let mut rng = Seed::new();
    let mut valid = 0;
    let folder = tempfile::tempdir().unwrap();
    for case in 0..512 {
        let base = *rng.pick(&corpus);
        let start = base.floor_char_boundary(rng.next(base.len() + 1));
        let end = base.ceil_char_boundary((start + rng.next(6)).min(base.len()));
        let token = rng.pick(&tokens);
        let mut source = base.to_owned();
        source.replace_range(start..end, token);
        eprintln!("mutation {case} at {start}..{end} with {token:?}");
        let budget = [0, 1, 4096][case % 3];
        valid += usize::from(mutation::verify(&source, folder.path(), budget));
    }
    assert!(valid > 0 && valid < 512);
}

#[path = "generated/typed.rs"]
mod typed;
use typed::{Expr, expression};

#[derive(Clone, Copy, Debug)]
enum Engine {
    Interpreter,
    Llvm(usize),
    Rust,
}

#[derive(Debug, PartialEq)]
enum Failure {
    Analysis(&'static str),
    Evaluation(&'static str),
    Compile(&'static str),
    Link,
    Exit(Option<i32>),
    Mismatch,
    Panic,
}

type Outcome<T> = Result<T, (Failure, String)>;
fn run(program: &CheckedProgram, engine: Engine) -> Outcome<String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("generated")
        .with_extension(Emit::Exe.extension());
    let build = Build {
        emit: Emit::Exe,
        output: path.clone(),
        native_cpu: false,
        scalar: false,
        links: vec![],
    };
    let compile = |e: eidosc::Error| (Failure::Compile(e.code), e.to_string());
    match engine {
        Engine::Interpreter => {
            return program
                .interpret("main")
                .map_err(|e| (Failure::Evaluation(e.code), e.to_string()));
        }
        Engine::Llvm(specialization_budget) => {
            let options = eidosc::LlvmOptions {
                specialization_budget,
                ..Default::default()
            };
            let mut unit = program
                .compile_llvm_with(Some("main"), options)
                .map_err(compile)?;
            if cfg!(feature = "asan-tests") {
                unit.enable_address_sanitizer().unwrap();
            }
            build.write_llvm(&unit)
        }
        Engine::Rust => build.write(&program.compile(Some("main")).map_err(compile)?),
    }
    .map_err(|e| (Failure::Link, e.to_string()))?;
    let out = Command::new(path).output().unwrap();
    if !out.status.success() {
        return Err((
            Failure::Exit(out.status.code()),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ));
    }
    Ok(String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"))
}

const SUPPORT: &str = r#"
add :: i32 -> i32 -> i32 { (x,y) => x+y }
twice :: (f,x) { z := f(x); f(z) }
viaPrefix :: (x,y) { inc := add(x); twice(inc,y) }
viaCapture :: (x,y) { sub := n => n-x; twice(sub,y) }
viaNested :: (x,y) {
    inc := add(x);
    run := n => twice(inc,n);
    run(y)
}
viaFold :: (x,y) {
    step := fn(a,b) { trace(a+b+x) };
    run := xs => fold(step,0,xs);
    run([x,y])
}
viaReturn :: (x,y) {
    f := add(x);
    g := n => (f(n),f);
    (v,h) := g(y);
    v-h(x)
}
Measure :: protocol(a: Type) { valueOf: a -> i32; }
impl Measure(i32) { valueOf :: (n) => n; }
Difference :: protocol(a: Type) { diff: a -> i32 -> i32; }
impl Difference(dyn Measure) { diff :: (a,n) => valueOf(a)-n; }
viaPack :: (x,y) => diff(@pack(Difference,@pack(Measure,x)),y);
logSum :: (x,y) => trace(x+y);
branchPair :: (x,y) => match {
    (Some(true),_) => y,
    (Some(false),true) => x,
    (Some(false),false) => y,
    (None,_) => 0
}(Some(x<0),x>y);
id :: (x) => x;
pick :: match { (true,a,_) => a, (false,_,b) => b }
choose :: (forall a. a -> a) -> i32 -> i32 -> i32 {
    (f,x,y) => pick(f(x<y),f(x),f(y))
}
local :: (x,y) {
    identity := a => a;
    pick(identity(x>y),identity(x),identity(y))
}
readPair :: (Option(Array(i32)),Array(i32)) -> i32 {
    ((x,y)) => get(x orelse y,0) orelse 0
}
fields :: (x,y) {
    t := (pick(x<y,Some([x]),None),[y]);
    readPair(t) + readPair(t)
}
decodeSum :: (x,y) {
    data := Text.join(",",[show(x),show(y)]);
    parts := Text.split(",",Text.fromBytes(Text.bytes(data)) orelse "");
    fold(fn(s,n){s+(n orelse 0)},0,parts.map(parseInt))
}
prefixCount :: (x,y) {
    test := Text.startsWith(Text.trim(" - "));
    items := [show(x),show(y)];
    len(filter(test,items))
}
appendPair :: (x,y) {
    f := Array.append([x]);
    fold(add,0,f(y)) + fold(add,0,f(x))
}
Tree :: union(a) { Leaf(a), Branch(Tree(a),Tree(a)) }
total :: Tree(i32) -> i32 {
    (Leaf(x)) => x,
    (Branch(l,r)) => add(total(l),total(r))
}
unpack :: (forall a. Array(Option(a))) -> i32 -> i32 -> i32 {
    (xs,x,y) => pick((get(xs,0) orelse None) orelse true,
                     ((get(xs,0) orelse None) orelse x)-y,0)
}
applyChoice :: (forall a. Option(a -> a)) -> i32 -> i32 -> i32 {
    (f,x,y) => { k := f orelse id; pick(k(x>y),k(x),k(y)) }
}
values :: (x,y) {
    p := (None,[None]);
    (m,a) := p;
    pick(m orelse true,(m orelse x)+((get(a,0) orelse None) orelse y),0)
}
through :: (x,y) { f := applyChoice; f(Some(id),x,y) }
compose :: (i32 ->{e} i32) -> (i32 ->{e} i32) -> i32 ->{e} i32 {
    (f,g,x) => f(g(x))
}
logged :: (x,y) {
    p := compose(trace);
    q := compose(id);
    p(add(x),y) + q(trace,y)
}
reuse :: (x,y) {
    f := fn(a,b) { x+a+b };
    g := f(trace(y));
    g(x)+g(y)
}
sums :: (x,y) {
    bias := [x];
    xs := [y];
    f := fn(a,b) { a+b+len(bias) };
    fold(f,x,xs)+fold(f,0,xs)
}
when :: (x,y) {
    fs := [id,trace];
    g := get(fs,pick(x<y,1,0)) orelse id;
    g(x-y)
}
call :: (forall a. a -> a) -> i32 -> a -> a { (f,_,v) => f(v) }
rank :: (forall a. (forall b. b -> b) -> i32 -> a -> a) -> i32 -> i32 -> i32 {
    (k,x,y) => { q := k(id); p := q(x); pick(p(x<y),p(x),p(y)) }
}
early :: (v,y) {
    f := fn(a,b) { trace(a-b) };
    g := f(trace(y));
    n := v?;
    Some(g(n))
}
guarded :: (x,y) => early(pick(x<y,Some(x),None),y) orelse x;
keep :: (x,_) => x;
same :: (x,y) => pick(x==y,1,0);
Weight :: protocol(a: Type) { weight: a -> i32; }
impl Weight(i32) { weight :: (x) => x+1; }
coefficient :: macro Typed(i32) -> Typed(i32) {
    (x) => quote { weight(@pack(Weight,$x)) }
}
blend :: macro Typed(i32) -> Typed(i32) -> Typed(i32) {
    (x,y) => {
        k := Syntax.integer(@coefficient(2));
        quote { $y * $k + $x + $x }
    }
}
selectPositive :: macro Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr) {
    (x,y) => quote { saved := $x; @when(saved>0, $y, saved) }
}
"#;

fn render(cases: &[(usize, Expr)]) -> (String, String) {
    let mut source = SUPPORT.to_owned();
    let mut oracle = String::new();
    let mut results = vec![];
    let mut names = vec![];
    for (i, tree) in cases {
        let sample = tree.sample();
        writeln!(source, "case{i} :: () => {};", sample.code).unwrap();
        names.push(format!("case{i}()"));
        results.push(sample.result);
        for event in &sample.events {
            writeln!(oracle, "{event}").unwrap();
        }
    }
    writeln!(source, "main :: () => [{}];", names.join(",")).unwrap();
    writeln!(oracle, "{results:?}").unwrap();
    (source, oracle)
}

fn compare(cases: &[(usize, Expr)], engine: Engine) -> Outcome<()> {
    let (source, expected) = render(cases);
    std::panic::catch_unwind(|| {
        let program = CheckedProgram::analyze(&source)
            .map_err(|e| (Failure::Analysis(e.code), e.render("generated", &source)))?;
        let actual = run(&program, engine)?;
        if actual != expected {
            return Err((
                Failure::Mismatch,
                format!("expected:\n{expected}\nactual:\n{actual}"),
            ));
        }
        Ok(())
    })
    .unwrap_or_else(|payload| Err((Failure::Panic, reduce::panic_message(payload))))
}

#[test]
fn generated_values_and_side_effects_match_the_oracle() {
    let mut rng = Seed::new();
    let cases = (0..32)
        .map(|i| (i, expression(&mut rng, 4)))
        .collect::<Vec<_>>();
    for engine in [
        Engine::Interpreter,
        Engine::Llvm(0),
        Engine::Llvm(4096),
        Engine::Rust,
    ] {
        if let Err((stage, message)) = compare(&cases, engine) {
            let mut subset = reduce::minimize(cases.clone(), |c| {
                !c.is_empty() && compare(c, engine).is_err_and(|(s, _)| s == stage)
            });
            for k in 0..subset.len() {
                let mut tree = subset[k].1.clone();
                tree.shrink(&mut |candidate| {
                    subset[k].1 = candidate.clone();
                    compare(&subset, engine).is_err_and(|(s, _)| s == stage)
                });
                subset[k].1 = tree;
            }
            let (source, oracle) = render(&subset);
            panic!(
                "{engine:?} failed at {stage:?}\n{message}\nreduced:\n{source}\nexpected:\n{oracle}"
            );
        }
    }
}

#[test]
fn text_decoding_and_slicing_match_the_utf8_oracle() {
    let mut rng = Seed::new();
    // Exercise every leading byte, truncation, invalid continuation bytes
    // and valid multibyte scalars. Use the host's checked decoder as oracle.
    let mut samples = vec![
        vec![],
        vec![0, 13, 10],
        vec![0xed, 0xa0, 0x80],
        vec![0xf4, 0x90, 0x80, 0x80],
    ];
    for first in 0..=255u8 {
        let mut item = vec![first];
        item.extend((0..rng.next(4)).map(|_| 128 + rng.next(64) as u8));
        samples.push(item);
    }
    for _ in 0..32 {
        let scalar =
            char::from_u32(rng.next(0x110000) as u32).unwrap_or(char::REPLACEMENT_CHARACTER);
        samples.push(format!("{scalar}🌱a").into_bytes());
    }
    let mut source = String::from(
        r#"
        probe :: Array(u8) -> usize -> usize -> (Option(Text), Option(Text)) {
            (bytes, i, j) => {
                s := Text.fromBytes(bytes);
                (s, match { (Some(v)) => Text.slice(v,i,j), (None) => None }(s))
            }
        }
        main :: () => [
    "#,
    );
    let mut expected = vec![];
    for bytes in samples {
        let start = rng.next(bytes.len() + 2);
        let end = rng.next(bytes.len() + 2);
        let text = std::str::from_utf8(&bytes).ok();
        let part = text.and_then(|s| s.get(start..end));
        expected.push(format!("({text:?}, {part:?})"));
        writeln!(source, "probe({bytes:?},{start},{end}),").unwrap();
    }
    source.push_str("];");
    let program = CheckedProgram::analyze(&source).unwrap();
    let oracle = format!("[{}]\n", expected.join(", "));
    for engine in [
        Engine::Interpreter,
        Engine::Llvm(0),
        Engine::Llvm(4096),
        Engine::Rust,
    ] {
        let actual = run(&program, engine).unwrap();
        assert_eq!(actual, oracle, "{engine:?}");
    }
}
