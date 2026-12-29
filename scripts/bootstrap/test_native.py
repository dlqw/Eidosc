"""Run native code tests against an explicitly selected Eidos compiler."""
import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
STATUS = r"""make :: u8 -> Text -> (u8 -> u8) {
    (x, name) => fn(y) { match { ("abc") => x + y, (_) => 0, }(name) },
}
visit :: List(Text) -> u8 -> u8 {
    (Nil, total) => total,
    (Cons(x, rest), total) => visit(rest, make(total,x)(14)),
}
main :: () {
    f := make(3, "abc");
    Process.status(visit(Cons("abc", Cons("abc", Nil)), f(7) + f(1)))
}"""
DISPLAY = r"""main :: () {
    xs := [Some("a\0"), None, Some("你好")];
    (xs, 1.25, -75, 23 % 6, 0.5 % 0.3, (true, false), Cons("abc",Nil))
}"""
DEEP = r"""@tailrec
chain :: i32 -> List(Text) -> List(Text) {
    (0, xs) => xs,
    (n, xs) => chain(n-1,Cons("abc",xs)),
}
main :: () { chain(100000,Nil) }"""

ARRAY = r"""main :: () {
    a := show(22);
    xs := [a,show(33),show(44)];
    ys := xs.map(v => (a,v));
    zs := filter(x => x != "33",xs);
    sum := fold(fn(s,x){s+Text.byteLength(x)},0,xs);
    more := Array.append(xs,a);
    replaced := Array.replace(xs,1,"v");
    (xs,ys,zs,sum,more,replaced,xs==zs,Cons(xs,Nil)==Cons(xs,Nil))
}"""


class NativeTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="eidos native ")
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        self.source = self.dir / "输入.eidos"
        self.output = self.dir / ("output.exe" if os.name == "nt" else "output")
        self.env = dict(os.environ, EIDOS_RUNTIME_ROOT=str(self.runtime), EIDOS_SYSROOT=str(ROOT))

    def invoke(self, *args, expected=0):
        p = subprocess.run(args, env=self.env, cwd=self.dir, capture_output=True, timeout=180)
        self.assertEqual(p.returncode, expected, (args, p.stderr.decode("utf-8", "replace")))
        self.assertEqual(list(self.dir.glob(".eidos-*")), [])
        return p.stdout, p.stderr

    def compare(self, src, stdout, status=0):
        self.source.write_text(src, encoding="utf-8")
        for compiler in [self.oracle, self.compiler]:
            if compiler is not None:
                self.assertEqual(self.invoke(compiler, "interpret", self.source, expected=status),
                                 (stdout, b""))
        self.assertEqual(self.invoke(self.compiler, "run", self.source, "--offline",
                                     "--standalone", "--no-cache", expected=status), (stdout, b""))
        self.invoke(self.compiler, "build", self.source, "--standalone", "-o", self.output)
        self.assertEqual(self.invoke(self.output, expected=status), (stdout, b""))

    def test_inventory_report(self):
        project = ROOT / "examples/inventory"
        source = project / "movements.txt"
        target = json.loads((self.runtime / "manifest.json").read_bytes())["host"]
        expected = {"Report.Summary": {
            "accepted": 5,
            "stock": [{"Report.Balance": {"item": "apple", "quantity": 1}},
                      {"Report.Balance": {"item": "梨", "quantity": 13}}],
            "rejected": [{"Report.Issue": {"line": 3, "reason": "duplicate id"}},
                         {"Report.Issue": {"line": 4, "reason": "insufficient stock"}},
                         {"Report.Issue": {"line": 8, "reason": "invalid quantity"}}],
        }}
        # The example can print an input error and still exit successfully.
        for command, flags in [("interpret", []), ("run", ["--standalone", "--no-cache", "--target", target])]:
            with self.subTest(command=command):
                report = self.dir / (command + ".json")
                self.invoke(self.compiler, command, project, "--locked", "--offline",
                            *flags, "--", source, report)
                self.assertEqual(json.loads(report.read_bytes()), expected)

    def test_closure_and_recursive_ownership(self):
        self.compare(STATUS, b"", 42)

    def test_quantified_results_and_effect_widening(self):
        for name, expected in [
            ("open_fields", b"((42, true), (false, [40, 2]), (42, true))\n"),
            ("ranked_effects", b"true\n42\n(11, 42, 42, 11, 42, ([42], Some(true)))\n"),
            ("quantified_results", b"((42, [40, 2]), (true, [40, 2]), (42, false), "
                                   b"42, true, 2, false, (true, 42))\n"),
        ]:
            with self.subTest(name=name):
                source = ROOT / "tests/fixtures" / (name + ".eidos")
                self.compare(source.read_text(encoding="utf-8"), expected)

    def test_equivalent_quantified_programs(self):
        from linux_cases import VARIANTS, cases, contract, module_bytes
        corpus = cases()
        for original in VARIANTS:
            for name in (original, original + "_variant"):
                with self.subTest(program=name):
                    path = "tests/fixtures/" + name
                    self.compare(module_bytes(path).decode(), (corpus[path] + "\n").encode())
                    signature, types = contract(name)
                    inferred, err = self.invoke(self.compiler, "infer", self.source, "--offline")
                    self.assertEqual(err, b"")
                    self.assertEqual([s for s in inferred.decode().splitlines()
                                      if s.startswith("main ::")], [signature])
                    ir, err = self.invoke(self.compiler, "ir", self.source, "--offline")
                    self.assertEqual(err, b"")
                    instances = re.findall(r"^    %\d+: (.*) = Instantiate\(", ir.decode(), re.M)
                    self.assertEqual([t for t in instances if "?" not in t], types)
        self.source.write_text("both :: (forall a. a -> a) -> (i32,bool) { (f) => (f(1),f(true)) }\n"
                               "bad :: (x) => both(y => x);\nmain :: () => bad(1);", encoding="utf8")
        _, err = self.invoke(self.compiler, "check", self.source, "--offline", expected=1)
        self.assertIn(b"E303", err)

    @unittest.skipUnless(os.name == "nt", "Windows x64 stack probe ABI")
    def test_dynamic_stack_pages(self):
        # Let LLVM select the dynamic probe, and force two live volatile
        # addresses through its special calling convention. No CRT is linked.
        src = self.dir / "stack.ll"
        stub = (ROOT / "src/llvm/entry_windows.ll").read_text(encoding="ascii")
        body = r"""
@length = global i64 0
@a = global i8 0
@b = global i8 0
define i32 @probe() noinline {
  %n = load volatile i64, ptr @length
  %a = call ptr asm sideeffect "", "={r10},0"(ptr @a)
  %b = call ptr asm sideeffect "", "={r11},0"(ptr @b)
  %p = alloca i8, i64 %n, align 16
  %j = sub i64 %n, 1
  %q = getelementptr i8, ptr %p, i64 %j
  %k = udiv i64 %n, 2
  %r = getelementptr i8, ptr %p, i64 %k
  store volatile i8 41, ptr %p
  store volatile i8 42, ptr %q
  store volatile i8 43, ptr %r
  call void asm sideeffect "", "{r10},{r11}"(ptr %a, ptr %b)
  %x = load volatile i8, ptr %p
  %y = load volatile i8, ptr %q
  %z = load volatile i8, ptr %r
  store volatile i8 %x, ptr %a
  store volatile i8 %y, ptr %b
  %l = load volatile i8, ptr @a
  %h = load volatile i8, ptr @b
  %u = xor i8 %l, 41
  %v = xor i8 %h, 42
  %w = xor i8 %z, 43
  %s = or i8 %u, %v
  %t = or i8 %s, %w
  %code = zext i8 %t to i32
  ret i32 %code
}
define i32 @start() {
"""
        previous = "0"
        for n in (4095, 4096, 4097, 8191, 8192, 8193):
            body += (f"  store volatile i64 {n}, ptr @length\n  %p{n} = call i32 @probe()\n"
                     f"  %s{n} = or i32 {previous}, %p{n}\n")
            previous = f"%s{n}"
        src.write_text(stub + "\n" + body + f"  ret i32 {previous}\n}}\n", encoding="ascii")
        asm = src.with_suffix(".s")
        obj = src.with_suffix(".obj")
        llc = os.getenv("LLC", "llc")
        for kind, path in (("asm", asm), ("obj", obj)):
            self.invoke(llc, "-O=2", "-mtriple=x86_64-pc-windows-msvc", "-filetype=" + kind,
                        src, "-o", path)
        instructions = asm.read_text().lower()
        self.assertRegex(instructions, r"(?s)probe:.*?callq?\s+__chkstk.*?subq\s+%rax, %rsp")
        self.assertRegex(instructions, r"(?s)__chkstk:.*?pushq?\s+%r10.*?pushq?\s+%r11"
                                      r".*?popq?\s+%r11.*?popq?\s+%r10")
        self.invoke("lld-link", "/entry:start", "/subsystem:console", "/nodefaultlib",
                    "/out:" + str(self.output), obj)
        self.assertEqual(self.invoke(self.output), (b"", b""))

    def test_file_path_order_and_content(self):
        self.compare((ROOT / "tests/fixtures/file_pair.eidos").read_text(encoding="utf8"), b"true\n")

    def test_lazy_indexed_errors(self):
        src = (ROOT / "tests/fixtures/indexed_errors.eidos").read_text(encoding="utf8")
        self.compare(src, b'0\n1\n0\n1\n0\n1\n0\n1\n0\n1\n3\n4\n"file"\n17\ntrue\n')

    def test_resource_task_ownership(self):
        src = (ROOT / "tests/fixtures/async_resource_task.eidos").read_text(encoding="utf8")
        expected = (b'(Ok((Ok(1), Err(Closed))), Ok(Err("early")), '
                    b'Ok(Ok((Err(WouldBlock), true, false, Err(Cancelled)))), 6)\n')
        self.compare(src, expected)
        for iteration in range(12):
            with self.subTest(iteration=iteration):
                self.assertEqual(self.invoke(self.output), (expected, b""))

    def test_single_consumer_resource_race(self):
        src = """main :: () {
    count := Async.atomic(0);
    _ := Async.withResourceTask(
        _ => 1,
        fn(n) { _ := Async.fetchAdd(count, 100); () },
        fn(job) {
            take := fn() {
                match (Async.takeResource(job, Async.Forever)) {
                    (Ok(n)) => Async.fetchAdd(count, n),
                    (_) => 0
                }
            };
            Async.withTask(_ => take(), fn(other) {
                _ := take();
                Async.await(other, Async.Forever)
            })
        }
    );
    Async.load(count)
}
"""
        self.compare(src, b"1\n")
        for _ in range(12):
            self.assertEqual(self.invoke(self.output), (b"1\n", b""))

    def test_share_only_identical_direct_generic_instances(self):
        src = """choose :: a -> a -> bool -> a {
    (a, b, true) => a,
    (a, b, false) => b,
}
less :: a -> a -> bool where Ordered(a) { (x, y) => x < y }
main :: () {
    x: i32 = 4;
    y: u32 = 7;
    z: i64 = 9;
    (choose(x, 6, true), choose(y, 8, false), choose(z, 42, false), less(x, -1), less(y, 8))
}
"""
        self.compare(src, b"(4, 8, 42, false, true)\n")
        ir = self.dir / "generic.ll"
        self.invoke(self.compiler, "build", self.source, "--emit", "llvm", "--no-cache",
                    "--offline", "-o", ir)
        text = ir.read_text(encoding="utf8")
        aliases = re.findall(r"^@native\.\w+ = internal alias (.*), ptr @(native\.\w+)$", text, re.M)
        self.assertEqual([t for t, _ in aliases], ["i32 (i32, i32, i1)"])
        self.assertIn("define internal fastcc i32 @" + aliases[0][1] + "(", text)
        self.assertIn("icmp slt i32", text)
        self.assertIn("icmp ult i32", text)
        self.assertIn("define internal fastcc i64 @native.", text)

    def test_scoped_slots(self):
        for name in ("async_slots", "async_slot_race"):
            with self.subTest(program=name):
                src = (ROOT / "tests/fixtures" / (name + ".eidos")).read_text(encoding="utf8")
                self.compare(src, b"true\n")
                for _ in range(8):
                    self.assertEqual(self.invoke(self.output), (b"true\n", b""))

    def test_waiter_generations(self):
        self.compare((ROOT / "tests/fixtures/async_generations.eidos").read_text(encoding="utf8"),
                     b"true\n")
        for iteration in range(8):
            with self.subTest(iteration=iteration):
                self.assertEqual(self.invoke(self.output), (b"true\n", b""))

    def test_max_integer_stack_probe(self):
        source = ROOT / "tests/fixtures/max_integer.eidos"
        result = b"(65535, 8192, Some(-1), Some(-1))"
        self.compare(source.read_text(encoding="utf-8"), b"(" + result + b", " + result + b")\n")

    def test_inspection_and_entry_selection(self):
        self.source.write_text('main :: () => 0;\nother :: () => args();\n', encoding="utf-8")
        args = ["interpret", self.source, "--entry", "other", "--", "--offline", "", "图 🎵"]
        expected = '["--offline", "", "图 🎵"]\n'.encode()
        self.assertEqual(self.invoke(self.compiler, *args), (expected, b""))
        for example, line in [
            ("constants", b"(()) => 144,"),
            ("staged", b"(()) => ((41 + trace(1)), scale(3)),"),
            ("graph", b"#graph.allocate ::"),
        ]:
            path = ROOT / "examples" / (example + ".eidos")
            expansion = self.invoke(self.compiler, "expand", path)
            self.assertIn(line, expansion[0])
            if self.oracle:
                self.assertEqual(expansion, self.invoke(self.oracle, "expand", path))
        for entry in ["main", "other", "map"]:
            query = ["type", self.source, "--entry", entry]
            signature = self.invoke(self.compiler, *query)
            self.assertTrue(signature[0].endswith(b"\n"))
            if self.oracle:
                self.assertEqual(signature, self.invoke(self.oracle, *query))

    def test_unreachable_branches_and_ordered_key_warnings(self):
        src = """choose :: bool ->{IO} i32 { (_) => 1, (true) => trace(2) }
main :: () => choose(true);"""
        # The dead arm remains subject to type checking, so keep its
        # declared effects compatible even though execution must skip it.
        self.source.write_text(src, encoding="utf-8")
        for args in [["check"], ["interpret"], ["run"]]:
            extra = ["--standalone", "--no-cache"] if args == ["run"] else []
            out, err = self.invoke(self.compiler, *args, self.source, *extra)
            self.assertEqual(out, b"" if args == ["check"] else b"1\n")
            self.assertEqual(err.count(b"[W103]"), 1, err)
        self.source.write_text("""main :: () {
    m := Dict.insert(Dict.empty(),0.0,"ok");
    s := fold(Set.insert,Set.empty(),[1.0,2.0]);
    t := Dict.insert(Dict.empty(),3,true);
    (Dict.size(m),Set.size(s),Dict.size(t))
}
""", encoding="utf-8")
        actual = self.invoke(self.compiler, "check", self.source)
        self.assertEqual(actual[1].count(b"[W104]"), 2)
        if self.oracle:
            self.assertEqual(actual, self.invoke(self.oracle, "check", self.source))

    def test_sanitizer_instrumentation(self):
        for mode, hook in [("thread", b"__tsan_atomic64_fetch_add"), ("address", b"__asan_init")]:
            args = ["emit", ROOT / "examples/parallel.eidos", "--entry", "main",
                    "--target", "x86_64-unknown-linux-gnu", "--sanitize", mode, "-g", "-o", self.output]
            self.invoke(self.compiler, *args)
            self.assertIn(f"sanitize_{mode} !dbg".encode(), self.output.read_bytes())
            self.invoke(self.compiler, *args, "--emit", "obj")
            previous = self.output.read_bytes()
            self.assertIn(hook, previous)
            other = "thread" if mode == "address" else "address"
            _, error = self.invoke(self.compiler, *args, "--sanitize", other, expected=2)
            self.assertIn(b"cannot be combined", error)
            self.assertEqual(self.output.read_bytes(), previous)

    def test_simd_paths_and_cache(self):
        source = """@requireSimd pub choose :: bool -> Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) {
            (true,x,y) => x*y, (false,x,y) => x+y }
        @requireSimd pub twice :: Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) {
            (x,y) => (x*y)+(x*y) }
        @requireSimd @noalloc pub clamp :: Simd(i16,8) -> Simd(i16,8) -> Simd(i16,8) {
            (x,y) => saturatingAdd(x,y) }
        @requireSimd @noalloc pub floorSub :: Simd(u8,16) -> Simd(u8,16) -> Simd(u8,16) {
            (x,y) => saturatingSub(x,y) }"""
        fused = """@requireSimd pub fused :: Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) {
            (x,y,z) => fma(x,y,z) }"""
        for arch in ["x86_64", "aarch64"]:
            for fmt in ["asm", "obj"]:
                with self.subTest(architecture=arch, emit=fmt):
                    self.source.write_text(source + (fused if arch == "aarch64" else ""), encoding="utf-8")
                    args = [self.compiler, "emit", self.source, "--target", arch + "-unknown-linux-gnu",
                            "--cache-dir", self.dir / "cache", "--cache-stats", "--emit", fmt, "-o", self.output]
                    self.assertIn(b"cache miss", self.invoke(*args)[1])
                    self.assertIn(b"cache hit", self.invoke(*args)[1])
                    previous = self.output.read_bytes()
                    self.assertIn(b"E602", self.invoke(*args, "--scalar", expected=1)[1])
                    self.source.write_text(source.replace("x+y", "x"), encoding="utf-8")
                    self.assertIn(b"source return path", self.invoke(*args, expected=1)[1])
                    self.source.write_text("@requireSimd pub gone :: Simd(i32,4) -> Simd(i32,4) { (x)=>x-x }",
                                           encoding="utf-8")
                    self.assertIn(b"Sub(I32) 0/1", self.invoke(*args, expected=1)[1])
                    self.assertEqual(self.output.read_bytes(), previous)
        self.source.write_text("@requireSimd pub id :: a -> a { (x) => x }", encoding="utf-8")
        self.assertIn(b"E602", self.invoke(self.compiler, "check", self.source, expected=1)[1])

    def test_wide_record_updates(self):
        for width in (8, 64):
            fields = ", ".join(f"v{i}: Text" for i in range(width - 4))
            values = ", ".join(f"show(n + {i})" for i in range(width - 4))
            self.source.write_text(f"""
Model :: union {{ Model(a: Text, b: Text, ids: Array(i32), parent: Option(Model), {fields}) }}
make :: i32 -> Model {{
    (n) => Model(show(n), show(n + 1), [n], None, {values})
}}
swap :: Model -> Model {{
    (m) => m with {{ a = m.b, b = m.a, ids = Array.append(m.ids, 12) }}
}}
main :: () {{
    first := make(5) with {{ parent = Some(make(19)) }};
    next := swap(first);
    (first, next, swap(make(9)), swap(next))
}}
""", encoding="utf-8")
            expected = self.invoke(self.compiler, "interpret", self.source)
            for flags in (["--debug"], [], ["--no-node-reuse"]):
                with self.subTest(width=width, flags=flags):
                    _, report = self.invoke(self.compiler, "build", self.source, "--standalone",
                                            "--no-cache", "--offline", "--memory-report",
                                            *flags, "-o", self.output)
                    self.assertEqual(self.invoke(self.output), expected)
                    if not flags:
                        self.assertIn(f"changedFields=3/{width} uniqueCopies=0 sharedCopies=1 "
                                      "payloadBytes=".encode(), report)

    def test_heap_field_projection_and_transfer(self):
        fields = ", ".join(f"f{i}: Text" for i in range(32))
        values = ", ".join(f"show(n + {i})" for i in range(32))
        self.source.write_text(f"""
Row :: union {{ Row({fields}) }}
Choice :: union {{ Empty, Pair(Row, Row) }}
Model :: union {{
    Model(row: Row, other: Row, choice: Choice, prev: Option(Model),
          id: i32, a: Text, b: Text, c: Text, d: Text, e: Text)
}}
row :: i32 -> Row {{ (n) => Row({values}) }}
make :: i32 -> Model {{
    (n) => Model(row(n), row(n + 11), Pair(row(n + 4), row(n + 3)), None,
                 n, show(n), show(n+1), show(n+2), show(n+3), show(n+4))
}}
flip :: Model -> Model {{ (m) => m with {{ row = m.other, other = m.row }} }}
takeRow :: Model -> Row {{ (m) => m.row }}
extract :: Model -> Choice {{ (m) => m.choice }}
read :: Model -> Text {{ (m) => m.other.f31 }}
main :: () {{
    m := make(20) with {{ prev = Some(make(5)) }};
    changed := flip(m);
    (read(m), takeRow(m), extract(changed), takeRow(flip(make(7))), changed, m,
     extract(make(1)), read(flip(changed)), takeRow(flip(m)))
}}
""", encoding="utf-8")
        expected = self.invoke(self.compiler, "interpret", self.source)
        for flags in (["--debug"], [], ["--no-node-reuse"], ["--debug", "--no-node-reuse"]):
            with self.subTest(flags=flags):
                self.invoke(self.compiler, "build", self.source, "--standalone",
                            "--offline", "--no-cache", *flags, "-o", self.output)
                self.assertEqual(self.invoke(self.output), expected)

    def test_wide_tuple_return_alias(self):
        fields = ", ".join(f"f{i}: Text" for i in range(32))
        values = ", ".join(f"show(n + {i})" for i in range(32))
        self.source.write_text(f"""
Row :: union {{ Row({fields}) }}
generate :: i32 -> Row {{ (n) => Row({values}) }}
flip :: (Row, Row) -> bool -> (Row, Row) {{
    ((a, b), true) => (b, a),
    ((a, b), false) => (a with {{ f0 = b.f31 }}, b with {{ f31 = a.f0 }}),
}}
main :: () {{
    pair := (generate(5), generate(99));
    first := flip(pair, true);
    (flip(first, false), flip(flip(pair, true), true), pair, first)
}}
""", encoding="utf-8")
        expected = self.invoke(self.compiler, "interpret", self.source)
        for flags in (["--debug"], [], ["--no-node-reuse"]):
            with self.subTest(flags=flags):
                self.invoke(self.compiler, "build", self.source, "--standalone",
                            "--offline", "--no-cache", *flags, "-o", self.output)
                self.assertEqual(self.invoke(self.output), expected)

    def test_wide_inline_capture(self):
        fields = ", ".join(f"f{i}: Text" for i in range(24))
        values = ", ".join(f"show(n + {i})" for i in range(24))
        self.source.write_text(f"""
Row :: union {{ Row({fields}) }}
Choice :: union {{ Blank, Filled(Row, Row) }}
generate :: i32 -> Row {{ (n) => Row({values}) }}
flip :: Row -> Row {{ (r) => r with {{ f0 = r.f23, f23 = r.f0 }} }}
capture :: Row -> (bool -> Choice) {{
    (r) => fn(active) {{ match (active) {{ (true) => Filled(r, flip(r)), (false) => Blank }} }}
}}
main :: () {{
    r := generate(30);
    f := capture(r);
    (f(true), f(false), flip(flip(r)), r)
}}
""", encoding="utf-8")
        expected = self.invoke(self.compiler, "interpret", self.source)
        for flags in (["--debug"], []):
            _, report = self.invoke(self.compiler, "build", self.source, "--standalone",
                                    "--offline", "--memory-report", *flags, "-o", self.output)
            self.assertIn(b"closure payload payloadBytes=", report)
            self.assertIn(b"inPlaceCopies=0 distinctCopies=1 payloadBytes=", report)
            self.assertEqual(self.invoke(self.output), expected)

    def test_incremental_wide_module(self):
        (self.dir / "Eidos.toml").write_text(
            '[package]\nname = "partial"\nversion = "0.1.0"\nentry = "main.eidos"\n'
            '[modules]\nStable = "stable.eidos"\nChanged = "changed.eidos"\n', encoding="utf-8")
        (self.dir / "main.eidos").write_text(
            "main :: () => (Stable.mainValue(12), Changed.make(4));", encoding="utf-8")
        fields = ", ".join(f"f{i}: Text" for i in range(40))
        values = ", ".join(f"show(x + {i})" for i in range(40))
        (self.dir / "stable.eidos").write_text(f"""
Model :: union {{ Model(a: i64, b: i64, parent: Option(Model), {fields}) }}
press :: Model -> Model {{ (m) => m with {{ a = m.b, b = m.a }} }}
pub mainValue :: i64 -> i64 {{
    (x) => press(Model(x, 10, None, {values})).b
}}
""", encoding="utf-8")
        for n, phase in [(2, b"miss"), (3, b"partial"), (3, b"hit")]:
            (self.dir / "changed.eidos").write_text(
                f"pub make :: i64 -> i64 {{ (n) => n + {n} }}", encoding="utf-8")
            _, stats = self.invoke(self.compiler, "build", self.dir, "--standalone", "--entry-only",
                                   "--offline", "--incremental", "--cache-dir", self.dir / "cache",
                                   "--cache-stats", "-o", self.output)
            self.assertIn(b"LLVM cache " + phase, stats)
            if phase == b"partial":
                self.assertRegex(stats, rb"reusedModules=[1-9]\d* compiledModules=1\b")
                self.assertRegex(stats, rb"reusedLlvmFunctions=[1-9]\d*")
            self.assertEqual(self.invoke(self.output), (f"(12, {4 + n})\n".encode(), b""))

    def test_native_overlay_recovery(self):
        state = self.dir / "state"
        self.env.update(LOCALAPPDATA=str(state), XDG_CACHE_HOME=str(state))
        (self.dir / "Eidos.toml").write_text(
            '[package]\nname = "delta"\nversion = "0.1.0"\nentry = "main.eidos"\n'
            '[modules]\nStable = "stable.eidos"\nChanged = "changed.eidos"\n', encoding="utf-8")
        (self.dir / "main.eidos").write_text(
            "main :: () => (Stable.step191(12), Changed.make(4));", encoding="utf-8")
        # Keep the plan large enough for prefetch, with one small edited module.
        chain = ["step0 :: i64 -> i64 { (n) => n + 1 }"]
        for i in range(1, 192):
            prefix = "pub " if i == 191 else ""
            chain.append(f"{prefix}step{i} :: i64 -> i64 {{ (n) => step{i-1}(n) + 1 }}")
        (self.dir / "stable.eidos").write_text("\n".join(chain), encoding="utf-8")
        args = [self.compiler, "build", self.dir, "--standalone", "--entry-only", "--debug",
                "--offline", "--incremental", "--cache-dir", self.dir / "cache",
                "--cache-stats", "-o", self.output]

        def build(a, b, c, generated=None):
            (self.dir / "changed.eidos").write_text(
                f"left :: i64 -> i64 {{ (n) => n + {a} }}\n"
                f"right :: i64 -> i64 {{ (n) => n + {b} }}\n"
                f"pub make :: i64 -> i64 {{ (n) => left(n) + right(n) + {c} }}", encoding="utf-8")
            _, stats = self.invoke(*args)
            if generated is not None:
                self.assertRegex(stats, rb"generatedLlvmFunctions=" + str(generated).encode() + rb"\b")
            self.assertEqual(self.invoke(self.output), (f"(204, {8+a+b+c})\n".encode(), b""))

        build(1, 1, 1)
        build(2, 1, 1, 1)
        build(2, 3, 1, 1)
        # Losing the edits must recover both modified functions from source,
        # then the next edit must again reuse them against the original image.
        deltas = list(state.rglob("*.llvm.delta"))
        self.assertTrue(deltas)
        for path in deltas:
            path.write_bytes(path.read_bytes()[:-1])
        build(2, 3, 4, 3)
        build(2, 5, 4, 1)

    def test_debug_receipt_and_function_report(self):
        args = [self.compiler, "build", self.source, "--standalone", "--offline",
                "--cache-dir", self.dir / "cache", "--cache-stats", "-o", self.output]
        self.source.write_text("main :: () => 23;", encoding="utf-8")
        self.assertIn(b"cache miss", self.invoke(*args, "--debug")[1])
        self.assertIn(b"cache hit", self.invoke(*args, "--debug")[1])
        self.assertEqual(self.invoke(self.output), (b"23\n", b""))
        self.assertIn(b"cache miss", self.invoke(*args)[1])
        self.source.write_text("main :: () => 42;", encoding="utf-8")
        self.assertIn(b"cache miss", self.invoke(*args, "--debug")[1])
        self.assertEqual(self.invoke(self.output), (b"42\n", b""))
        for _ in range(2):
            _, report = self.invoke(*args, "--debug", "--function-report")
            self.assertRegex(report, rb"function main @native\.\d+ irBytes=\d+ emitNs=\d+")
            self.assertIn(b"stack bytes in function", report)
        for flag in ("--incremental", "--adaptive", "--performance-json"):
            self.assertIn(b"--function-report", self.invoke(*args, "--function-report",
                                                            flag, expected=2)[1])

    def test_shared_arrays(self):
        self.compare(ARRAY, b'(["22", "33", "44"], [("22", "22"), ("22", "33"), ("22", "44")], '
                     b'["22", "44"], 6, ["22", "33", "44", "22"], Some(["22", "v", "44"]), false, true)\n')

    def test_file_chunks_and_arguments(self):
        src = self.dir / "源 行.txt"
        dst = self.dir / "新 行.txt"
        data = bytes(range(256)) * 1025
        src.write_bytes(data)
        self.invoke(self.compiler, "build", ROOT / "examples/file_results.eidos", "-o", self.output)
        self.assertEqual(self.invoke(self.output, src, dst), (f"Ok({len(data)})\n".encode(), b""))
        self.assertEqual(dst.read_bytes(), data)
        self.assertEqual(self.invoke(self.output, dst, src), (b"Err(AlreadyExists)\n", b""))
        self.assertEqual(src.read_bytes(), data)
        self.assertEqual(self.invoke(self.output, self.dir / "missing", src), (b"Err(NotFound)\n", b""))

    def test_display(self):
        self.compare(DISPLAY, r'([Some("a\0"), None, Some("你好")], 1.25, -75, 5, '
                     '0.19999999, (true, false), Cons("abc", Nil))'.encode() + b"\n")

    def test_deep_display_and_release(self):
        self.source.write_text(DEEP, encoding="utf-8")
        data = b'Cons("abc", ' * 100000 + b"Nil" + b")" * 100000 + b"\n"
        self.assertEqual(self.invoke(self.compiler, "run", self.source), (data, b""))

    def test_link_error_and_cleanup(self):
        self.source.write_text(STATUS, encoding="utf-8")
        _, error = self.invoke(self.compiler, "build", self.source, "--link", "missing-file.o",
                               "-o", self.output, expected=1)
        self.assertIn(b"missing-file.o", error)
        self.assertFalse(self.output.exists())

    def test_external_calling_convention(self):
        # The C translation unit is an independent ABI oracle. Only this
        # test uses clang to build it. The compiler consumes an object file.
        fixture = ROOT / "tests/fixtures/abi_records"
        obj = self.dir / "external.o"
        self.invoke(os.environ.get("CLANG", "clang"), "-std=c11", "-ffreestanding",
                    "-fno-stack-protector", "-c", fixture.with_suffix(".c"), "-o", obj)
        self.assertEqual(self.invoke(self.compiler, "run", fixture.with_suffix(".eidos"),
                                     "--link", obj), (b"1\n", b""))

        # Only the hosted link permits platform startup. The same ABI must
        # work with neither a C driver nor a previous runtime adapter.
        self.env.update(CLANG=str(self.dir / "absent-clang"),
                        LLVM_OBJCOPY=str(self.dir / "absent-objcopy"))
        self.assertEqual(self.invoke(self.compiler, "run", fixture.with_suffix(".eidos"),
                                     "--standalone", "--link", obj), (b"1\n", b""))

    def test_manifest_identity_keeps_cycle_paths(self):
        manifest = self.dir / "Eidos.toml"
        manifest.write_text('[package]\nname="loop"\nversion="1.0.0"\nentry="main.eidos"\n'
                            '[dependencies]\nAgain={path="alias",package="loop",version="^1.0"}\n',
                            encoding="utf-8")
        (self.dir / "main.eidos").write_text("main :: () => 17;", encoding="utf-8")
        alias = self.dir / "alias"
        alias.mkdir()
        os.link(manifest, alias / "Eidos.toml")
        _, error = self.invoke(self.compiler, "check", self.dir, "--offline", expected=1)
        self.assertIn(b"dependency cycle", error)
        self.assertEqual(error.count(b"Eidos.toml"), 2)
        self.assertIn(b"alias", error)

    def test_ir_node_reuse(self):
        path = ROOT / "examples/lists.eidos"
        scheduled, _ = self.invoke(self.compiler, "ir", path)
        ordinary, _ = self.invoke(self.compiler, "ir", path, "--no-node-reuse")
        self.assertIn(b"construct Cons reuse ", scheduled)
        self.assertNotIn(b"construct Cons reuse ", ordinary)
        self.assertIn(b"construct Cons(", ordinary)

    def test_text_field_consumers(self):
        # The last index is computed after its split. The other producers
        # can share reads, including two projections of the same trim slot.
        self.source.write_text(r"""fields :: Text -> usize -> (
    usize, Option(Text), Option(Text), Option(Text), Option(Text),
    Option(Text), Option(Text), Option(Text), Array(Text)
) {
    (s, n) => {
        words := Text.split("|", s);
        clean := Text.split("|", s).map(Text.trim);
        lines := Text.lines(s);
        symbols := Unicode.graphemes(s);
        later := Text.split("|", s);
        custom := Text.split("|", s).map(x => Text.concat([x, "!"]));
        index := n + 1;
        (size(words), words.at(0), Array.get(words, n), clean.at(1), clean.at(1),
         lines.at(1), symbols.at(n), later.at(index), custom)
    },
}
main :: () => fields("a| b |c", 1);
""", encoding="utf-8")
        ir, _ = self.invoke(self.compiler, "ir", self.source, "--offline", "--optimized")
        for op in (b"#Text.splitFields", b"#Text.splitTrimPrefixFields",
                   b"#Text.linesPrefixFields", b"#Unicode.graphemesPrefixFields"):
            self.assertEqual(ir.count(b"direct " + op + b" "), 1, ir)
        self.assertEqual(ir.count(b"direct Text.split "), 2, ir)
        expected = (b'(3, Some("a"), Some(" b "), Some("b"), Some("b"), None, '
                    b'Some("|"), Some("c"), ["a!", " b !", "c!"])\n')
        self.assertEqual(self.invoke(self.compiler, "run", self.source, "--offline",
                                     "--standalone", "--no-cache"), (expected, b""))

    def test_text_field_limit(self):
        parts = []
        for width in (32, 33):
            reads = ", ".join(f"Array.get(xs, {i})" for i in range(width))
            parts.append(f"pick{width} :: Text -> Array(Option(Text)) {{ "
                         f'(s) => {{ xs := Text.split("|", s); [{reads}] }} }}')
        fields = "|".join(map(str, range(33)))
        parts.append(f'main :: () {{ s := "{fields}"; (pick32(s).at(31), pick33(s).at(32)) }}')
        self.source.write_text("\n".join(parts), encoding="utf-8")
        ir, _ = self.invoke(self.compiler, "ir", self.source, "--offline", "--optimized")
        self.assertEqual(ir.count(b"direct #Text.splitPrefixFields "), 1, ir)
        self.assertEqual(ir.count(b"direct Text.split "), 1, ir)
        self.assertEqual(self.invoke(self.compiler, "run", self.source, "--offline",
                                     "--standalone", "--no-cache"),
                         (b'(Some(Some("31")), Some(Some("32")))\n', b""))

    def test_list_pipeline_reuse(self):
        self.source.write_text(r"""wrap :: Text -> List(Text) -> List(Text) {
    (x, xs) => Cons(Text.concat([x, "?"]), xs),
}
replaceHead :: List(Text) -> List(Text) {
    (Nil) => Nil,
    (Cons(x, rest)) => wrap(x, rest),
}
main :: () {
    xs := List.fromArray(["a", "bbb"]);
    changed := replaceHead(xs);
    lengths := mapEffect(x => trace(Text.byteLength(x)), changed);
    mapped := map(n => n + 1, lengths);
    total := List.foldLeft(fn(acc, x) { acc + x }, 0, mapped);
    (List.toArray(changed), List.toArray(xs), List.toArray(mapped), total)
}
""", encoding="utf-8")
        for flags in ([], ["--no-node-reuse"]):
            with self.subTest(flags=flags):
                ir, _ = self.invoke(self.compiler, "ir", self.source, "--offline", *flags)
                self.assertEqual(b"wrap$lambdaReuse" in ir, not flags, ir)
                self.assertEqual(self.invoke(self.compiler, "run", self.source, "--offline",
                                             "--standalone", "--no-cache", *flags),
                                 (b'2\n3\n(["a?", "bbb"], ["a", "bbb"], [3, 4], 7)\n', b""))

    def dependencies(self, triple):
        args = ["--needed-libs"]
        if "linux" in triple:
            args.append("--program-headers")
        content, _ = self.invoke(os.environ.get("LLVM_READOBJ", "llvm-readobj"),
                                 *args, self.output)
        libs = content.decode("utf-8", "replace").split("NeededLibraries [", 1)[1]
        names = set(libs.split("]", 1)[0].lower().split())
        if "linux" in triple:
            self.assertEqual(names, set())
            self.assertNotIn(b"PT_INTERP", content)
            self.assertNotIn(b"PT_DYNAMIC", content)
        else:
            self.assertIn("kernel32.dll", names)
            self.assertLessEqual(names, {"kernel32.dll", "shell32.dll", "ws2_32.dll",
                                         "bcrypt.dll", "api-ms-win-core-synch-l1-2-0.dll"})

    def test_run_host_target(self):
        self.source.write_text("main :: () => 42;", encoding="utf-8")
        host = json.loads((self.runtime / "manifest.json").read_bytes())["host"]
        targets = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]
        self.assertIn(host, targets)
        obj = self.runtime / "objects" / host / "standalone/eidos_format.o"
        root = self.dir / "runtime"
        self.env["EIDOS_RUNTIME_ROOT"] = str(root)
        args = [self.compiler, "run", self.source, "--offline", "--no-cache", "--standalone"]
        explicit = ["--target", host, "--runtime-object", obj]
        # An explicit runtime must work without an SDK manifest.
        self.assertEqual(self.invoke(*args, *explicit), (b"42\n", b""))
        root.mkdir()
        for target in targets:
            if target == host:
                continue
            with self.subTest(target=target):
                # A valid host runtime must not override an explicit foreign target.
                (root / "manifest.json").write_bytes((self.runtime / "manifest.json").read_bytes())
                for flags in ([], ["--runtime-object", obj]):
                    with self.subTest(runtime=flags):
                        _, error = self.invoke(*args, "--target", target, *flags, expected=2)
                        self.assertIn(b"cannot run a cross-compiled executable", error)
                # Even an SDK advertising the requested target cannot change
                # the platform of the running compiler. Reject before object I/O.
                (root / "manifest.json").write_text(
                    json.dumps({"format": 1, "host": target, "files": {}}), encoding="utf-8")
                foreign = self.runtime / "objects" / target / "standalone/eidos_format.o"
                for flags in ([], ["--target", target], ["--target", target, "--runtime-object", foreign]):
                    with self.subTest(flags=flags):
                        _, error = self.invoke(*args, *flags, expected=2)
                        self.assertIn(b"cannot run a cross-compiled executable", error)
                # Host-only SDKs can still cross compile objects.
                options = ["--runtime-object", foreign] if foreign.is_file() else ["--emit", "obj"]
                self.invoke(self.compiler, "build", self.source, "--offline", "--no-cache", "--target",
                            target, *options, "-o", self.output)
        self.assertEqual(self.invoke(*args, *explicit), (b"42\n", b""))

    def test_targets(self):
        self.source.write_text(STATUS, encoding="utf-8")
        manifest = json.loads((self.runtime / "manifest.json").read_text(encoding="utf-8"))
        for triple, magic in [("x86_64-pc-windows-msvc", b"\x64\x86"),
                              ("x86_64-unknown-linux-gnu", b"\x7fELF"),
                              ("aarch64-unknown-linux-gnu", b"\x7fELF")]:
            with self.subTest(target=triple):
                self.invoke(self.compiler, "build", self.source, "--emit", "obj", "--target",
                            triple, "-o", self.output)
                obj = self.output.read_bytes()
                self.assertTrue(obj.startswith(magic))
                if magic == b"\x7fELF":
                    self.assertEqual(obj[18], 183 if triple.startswith("aarch64") else 62)
                if f"objects/{triple}/standalone/eidos_format.o" in manifest["files"]:
                    self.invoke(self.compiler, "build", self.source, "--target", triple,
                                "--standalone", "-o", self.output)
                    image = self.output.read_bytes()
                    self.assertTrue(image.startswith(b"MZ" if "windows" in triple else magic))
                    self.dependencies(triple)
                    if magic == b"\x7fELF":
                        self.assertNotIn(b"libc.so", image)
                    else:
                        for dll in (b"msvcrt", b"ucrtbase", b"vcruntime"):
                            self.assertNotIn(dll, image.lower())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("--oracle", type=Path)
    cli, remaining = parser.parse_known_args()
    NativeTest.compiler = cli.compiler.resolve(strict=True)
    NativeTest.runtime = cli.runtime.resolve(strict=True)
    NativeTest.oracle = cli.oracle.resolve(strict=True) if cli.oracle else None
    unittest.main(argv=[__file__, *remaining])
