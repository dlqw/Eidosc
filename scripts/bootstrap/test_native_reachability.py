"""Inspect the LLVM input of whole-program builds and execute the same binaries."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]

# Capture the exact input consumed by opt on both Windows and Unix. An
# explicit --emit llvm request uses a different compilation mode.
WATCH_TOOL = r"""record :: Array(Text) ->{IO} Result(File.Error, ()) {
    (["--version"]) => Ok(()),
    (xs) => {
        _ := File.writeAllText("TOOL.args", Text.join("\n", xs))?;
        match ("TOOL") {
            ("opt") => {
                src := xs.at(size(xs) - 3) orelse "";
                File.writeAllBytes("stage.ll", File.readAllBytes(src)?)
            },
            (_) => Ok(()),
        }
    },
}

main :: () {
    xs := args();
    tool := Result.unwrapOr(None, Env.lookup("SNAPSHOT_TOOL")) orelse "TOOL";
    match (record(xs)) {
        (Err(_)) => Process.status(98),
        (Ok(_)) => match (Process.runTool(tool, xs)) {
            (Ok(Process.Exited(code))) => Process.status(Int.wrapCast(code)),
            (_) => Process.status(99),
        },
    }
}"""

WIDE = r"""Wide :: alias (Text, i32, i32, i32, i32, i32, i32, i32);
make :: Text -> Wide { (s) => (s, 1,2,3,4,5,6,7) }
direct :: Wide -> i32 {
    ((s,a,b,c,d,e,f,g)) => a+b+c+d+e+f+g+Int.wrapCast(Text.byteLength(s)),
}
"""
DIRECT = WIDE + r"""main :: () {
    item := make(Text.concat(["left", "right"]));
    direct(item)
}"""

SIMD = WIDE + r"""@requireSimd
pub affine4 :: f32 -> f32 -> Simd(f32, 4) -> Simd(f32, 4) {
    (gain, bias, v) => splat(gain) * v + splat(bias),
}
main :: () {
    v := affine4(2.0, 1.0, splat(3.0));
    (direct(make("hello")), lanes(v))
}"""

INDIRECT = WIDE + r"""alternate :: Wide -> i32 {
    ((s,a,b,c,d,e,f,g)) => a+b+c+d+e+f+g-Int.wrapCast(Text.byteLength(s)),
}
main :: () {
    item := make(Text.concat(["left", "right"]));
    calls := [direct,alternate];
    chosen := calls.at(size(args())) orelse direct;
    chosen(item)
}"""

CLOSURES = WIDE + r"""closure :: Wide -> (Text -> Text) {
    (value) => fn(label) {
        (name,_,_,_,_,_,_,_) := value;
        Text.concat([name, "/", label, "/", show(direct(value))])
    },
}
main :: () {
    names := ["north", "south", "discarded"];
    callbacks := map(name => closure(make(Text.concat([name, "!"]))), names);
    (map(call => call("x"), Array.take(2, callbacks)), size(callbacks))
}"""

DICTIONARY = r"""id :: a -> a { (x) => x }
pair :: a -> b -> (a, b) {
    (x, y) => (id(x), id(y)),
}
main :: () {
    a := pair(Text.concat(["a","b"]), [1, 2]);
    b := pair(Some(3), true);
    (a, b)
}"""

BORROWED_WORKERS = r"""measure :: a -> Text -> usize { (_,s) => Text.byteLength(s) }
main :: () {
    a := Text.concat(["north","!"]);
    b := Text.concat(["east","?"]);
    u: u32 = 1;
    i: i32 = 2;
    x := measure(u, a);
    y := measure(i, b);
    (x, y, a, b)
}"""

LOANS = {
    "Eidos.toml": r"""[package]
name = "loans"
version = "0.1.0"
entry = "main.eidos"
[modules]
Score = "score.eidos"
Left = "left.eidos"
Right = "right.eidos"
""",
    "main.eidos": r"""main :: () {
    l := Left.keep(Text.concat(["blue", "!"]), Text.concat(["ice", "!"]));
    r := Right.keep(Text.concat(["sun", "?", "x"]), Text.concat(["red", "."]));
    a := Text.concat(["north", "!"]);
    b := Text.concat(["south", "?", "x"]);
    both := Score.width(a,b);
    (l,r,both,a,b)
}""",
    "score.eidos": r"""pub width :: Text -> Text -> usize {
    (a, b) => Text.byteLength(a) * 10 + Text.byteLength(b),
}""",
    "left.eidos": r"""pub keep :: Text -> Text -> (usize, Text) {
    (a,b) => (Score.width(a,b), a),
}""",
    "right.eidos": r"""pub keep :: Text -> Text -> (usize, Text) {
    (a,b) => (Score.width(a,b), b),
}""",
}


def definitions(ir):
    return dict(re.findall(r"^define [^@\n]+@([\w.$-]+)(\([^\n]*\n.*?^\})", ir, re.M | re.S))


class NativeReachabilityTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory(prefix="native reachability ")
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        cls.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(cls.runtime),
                       XDG_CACHE_HOME=str(cls.root), LOCALAPPDATA=str(cls.root))
        tools = {}
        for tool in ("opt", "llc"):
            watcher = cls.root / ("watch " + tool + (".exe" if os.name == "nt" else ""))
            src = cls.root / "watch.eidos"
            src.write_text(WATCH_TOOL.replace("TOOL", tool), encoding="utf8")
            result = subprocess.run([cls.compiler, "build", src, "--offline", "--no-cache",
                                     "--standalone", "-o", watcher], cwd=cls.root,
                                    env=cls.env, capture_output=True, timeout=180)
            if result.returncode:
                raise RuntimeError(result.stderr.decode("utf8", "replace"))
            tools[tool.upper()] = str(watcher)
            tools["SNAPSHOT_" + tool] = cls.env.get(tool.upper(), tool)
        cls.env.update(tools)

    def setUp(self):
        self.work = self.root / self._testMethodName
        self.work.mkdir()
        self.output = self.work / ("program.exe" if os.name == "nt" else "program")
        self.stage = self.work / "stage.ll"

    def execute(self, *args, expected=0):
        run = subprocess.run(args, env=self.env, cwd=self.work, capture_output=True, timeout=180)
        self.assertEqual(run.returncode, expected, (args, run.stderr.decode("utf8", "replace")))
        return run

    def invoke(self, *args):
        return self.execute(*args).stdout

    def compile(self, source, *extra, entry_only=True):
        inputs = source if isinstance(source, dict) else {"main.eidos": source}
        for name, text in inputs.items():
            (self.work / name).write_text(text, encoding="utf8")
        project = self.work if "Eidos.toml" in inputs else self.work / "main.eidos"
        self.stage.unlink(missing_ok=True)
        entry = ["--entry-only"] if entry_only else []
        result = self.execute(self.compiler, "build", project, "--standalone", "--offline",
                              "--no-cache", "--timings", *entry, *extra, "-o", self.output)
        self.stats = result.stderr
        ir = self.stage.read_text(encoding="utf8")
        self.assertIn("define i32 @eidos_main(", ir)
        return ir

    def early_skips(self):
        found = re.search(rb"LLVM early skippedBodies=(\d+) skippedWrappers=(\d+)", self.stats)
        self.assertIsNotNone(found, self.stats)
        self.assertIn(b"build nativeDemand ", self.stats)
        return tuple(int(n) for n in found.groups())

    def test_optimization_levels_and_object_cache(self):
        (self.work / "main.eidos").write_text(DIRECT, encoding="utf8")
        (self.work / "Eidos.toml").write_text(
            '[package]\nname = "levels"\nversion = "0.1.0"\nentry = "main.eidos"\n', encoding="utf8")
        cache = self.work / "cache"
        opt = self.work / "opt.args"
        llc = self.work / "llc.args"
        base = [self.compiler, "build", self.work, "--offline", "--standalone", "--entry-only",
                "--timings", "--cache-stats", "--cache-dir", cache, "-o", self.output]
        seen = set()
        for requested in (None, 3, 0, 1, 2, 0, 1, 2, 3, None):
            level = 3 if requested is None else requested
            with self.subTest(requested=requested, cached=level in seen):
                flags = [] if requested is None else ["--opt-level", str(requested)]
                for path in (opt, llc, self.output):
                    path.unlink(missing_ok=True)
                err = self.execute(*base, *flags).stderr
                self.assertEqual(self.invoke(self.output), b"37\n")
                if level in seen:
                    self.assertIn(b"LLVM cache hit", err)
                    self.assertNotIn(b"build resolve ", err)
                    self.assertFalse(opt.exists() or llc.exists())
                else:
                    self.assertIn(b"LLVM cache miss", err)
                    passes = [x for x in opt.read_text(encoding="utf8").splitlines()
                              if x.startswith("-passes=")]
                    levels = [x for x in llc.read_text(encoding="utf8").splitlines()
                              if x.startswith("-O")]
                    self.assertEqual(passes, [f"-passes=default<O{level}>"])
                    self.assertEqual(levels, [f"-O{level}"])
                    seen.add(level)
                self.assertEqual(len(list(cache.glob("*.artifact"))), len(seen))

    def test_invalid_optimization_combinations(self):
        src = self.work / "main.eidos"
        src.write_text(DIRECT, encoding="utf8")
        cases = [
            ("0", "--codegen-units", "2"),
            ("0", "--codegen-units", "auto"),
            ("1", "--vector-report"),
            ("0", "--debug"),
            ("2", "-g"),
            ("3", "--backend", "rust"),
        ]
        for flags in cases + [(n,) for n in ("-1", "4", "02", "fast")]:
            with self.subTest(flags=flags):
                err = self.execute(self.compiler, "build", src, "--offline", "--no-cache",
                                   "--opt-level", *flags, "-o", self.output, expected=2).stderr
                self.assertRegex(err, rb"--(?:opt-level|debug|codegen-units|vector-report)")
                self.assertFalse(self.output.exists())

    def test_direct_call_omits_only_the_unused_entry(self):
        for flags, entry_only in (((), True), (("--debug",), True), ((), False)):
            with self.subTest(flags=flags, entry_only=entry_only):
                ir = self.compile(DIRECT, *flags, entry_only=entry_only)
                self.assertEqual(self.invoke(self.output), b"37\n")
                funcs = definitions(ir)
                workers = {n for n in funcs if n.startswith("value.native.")}
                self.assertEqual(len(workers), 2)
                called = set(re.findall(r"call fastcc [^@\n]+@(value\.native\.\d+)\(", ir))
                self.assertEqual(called, workers)
                self.assertFalse({name.removeprefix("value.") for name in workers} & funcs.keys())
                if "--debug" in flags:
                    self.assertNotIn(b"LLVM early ", self.stats)
                else:
                    self.assertEqual(self.early_skips()[1], 2)

    def test_public_entries_are_roots_without_entry_only(self):
        # The executable also exposes monomorphic fastcc functions. The
        # external value wrapper must survive, even with no callers.
        src = "pub " + WIDE + r"""pub unused :: Text -> Wide { (s) => make(s) }
@tailrec pub left :: i32 -> Wide -> Wide {
    (0, v) => v,
    (n, v) => right(n - 1, v),
}
@tailrec pub right :: i32 -> Wide -> Wide {
    (0, v) => v,
    (n, v) => left(n - 1, v),
}
pub main :: () -> Wide { () => left(10000, ("last", 1, 2, 3, 4, 5, 6, 7)) }"""
        ir = self.compile(src, entry_only=False)
        self.assertEqual(self.invoke(self.output), b'("last", 1, 2, 3, 4, 5, 6, 7)\n')
        self.early_skips()
        funcs = definitions(ir)
        for name in ("left", "right", "unused", "main"):
            self.assertRegex(ir, rf"(?m)^define fastcc [^@\n]+@ed_{name}\(")
        self.assertIn("@value.ed_unused(", funcs["ed_unused"])
        self.assertNotRegex(ir, r"call [^@\n]+@ed_unused\(")
        for name in ("left", "right"):
            self.assertIn("@dict.ed_" + name, funcs["ed_" + name])
            self.assertIn("musttail call void", funcs["worker.ed_" + name])

    def test_exported_entry_retains_its_private_callees(self):
        src = WIDE + r"""@export pub probe :: i32 -> i32 { (n) => direct(make(show(n))) }
main :: () => 42;"""
        funcs = definitions(self.compile(src))
        self.assertEqual(self.invoke(self.output), b"42\n")
        # Only the C entry can reach the Eidos implementation.
        targets = re.findall(r"call fastcc i32 @(native\.\d+)\(", funcs["ed_probe"])
        self.assertEqual(len(targets), 1)
        self.assertNotIn("@" + targets[0] + "(", funcs["eidos_main"])
        self.assertEqual(funcs[targets[0]].count("@value.native."), 2)

    def test_callback_address_uses_the_external_pointer_abi(self):
        src = r"""@repr(C) pub Row :: union { Row(i64,i64,i64,i64,i64,i64,i64,i64) }
@export pub reverse :: Row -> Row {
    (Row(a,b,c,d,e,f,g,h)) => Row(h,g,f,e,d,c,b,a),
}
@callbackAddress(reverse)
address :: () ->{IO} Memory.FunctionAddress(Row -> Row);
@indirect extern "C" call: usize -> Row ->{FFI} Row;
main :: () => unsafe {
    p := Memory.functionValue(address());
    match (call(p, Row(1,2,3,4,5,6,7,8))) {
        (Row(a,b,c,d,e,f,g,h)) => (a,b,c,d,e,f,g,h),
    }
};"""
        ir = self.compile(src)
        self.assertEqual(self.invoke(self.output), b'(8, 7, 6, 5, 4, 3, 2, 1)\n')
        self.assertIn("ptrtoint (ptr @ed_reverse to i64)", ir)
        funcs = definitions(ir)
        worker = re.findall(r"call fastcc void @(value\.native\.\d+)\(", funcs["ed_reverse"])
        self.assertEqual(len(worker), 1)
        self.assertIn(worker[0], funcs)
        self.assertNotIn(worker[0].removeprefix("value."), funcs)
        self.assertGreaterEqual(self.early_skips()[1], 1)

    def assert_original_entries(self, ir):
        funcs = definitions(ir)
        workers = {n for n in funcs if n.startswith("value.native.")}
        self.assertEqual(len(workers), 2)
        for name in workers:
            self.assertIn("@" + name + "(", funcs[name.removeprefix("value.")])

    def test_simd_verification_preserves_the_original_entries(self):
        self.assert_original_entries(self.compile(SIMD))
        self.assertNotIn(b"LLVM early ", self.stats)
        self.assertEqual(self.invoke(self.output), b"(33, [7.0, 7.0, 7.0, 7.0])\n")

    def test_explicit_ir_keeps_the_entry(self):
        src = self.work / "main.eidos"
        src.write_text(DIRECT, encoding="utf8")
        self.invoke(self.compiler, "build", src, "--emit", "llvm", "--offline",
                    "--no-cache", "-o", self.stage)
        self.assert_original_entries(self.stage.read_text(encoding="utf8"))

    def test_late_adapter_requests_existing_worker(self):
        # The initial direct call needs only the pointer ABI. A later
        # adapter calls exactly the same function through its value ABI.
        src = INDIRECT.replace("chosen(item)", '(direct(make("abc")), chosen(item))')
        ir = self.compile(src)
        self.assertEqual(self.invoke(self.output), b"(31, 37)\n")
        self.assertEqual(self.invoke(self.output, "other"), b"(31, 19)\n")
        funcs = definitions(ir)
        direct = re.findall(r"call fastcc i32 @value\.(native\.\d+)\(", ir)
        common = {n for n in direct if direct.count(n) == 2}
        self.assertEqual(len(common), 1)
        for name in common:
            self.assertIn("@value." + name + "(", funcs[name])
            self.assertEqual(ir.count("define internal fastcc i32 @value." + name + "("), 1)
        self.assertGreaterEqual(self.early_skips()[1], 1)

    def test_diagnostics_keep_the_full_emission_pass(self):
        for flag, marker in (("--function-report", b"function direct @"),
                             ("--memory-report", b"memory report")):
            with self.subTest(flag=flag):
                self.compile(DIRECT, flag)
                self.assertEqual(self.invoke(self.output), b"37\n")
                self.assertNotIn(b"LLVM early ", self.stats)
                self.assertIn(marker, self.stats)

    def test_indirect_calls_need_both_adapters_and_wrappers(self):
        ir = self.compile(INDIRECT)
        self.assertEqual(self.invoke(self.output), b"37\n")
        self.assertEqual(self.invoke(self.output, "other"), b"19\n")
        funcs = definitions(ir)
        adapters = set(re.findall(r"insertvalue \{ptr, ptr\} .*?ptr @(gen\.\d+), 0", ir))
        self.assertEqual(len(adapters), 2)
        targets = set()
        for name in adapters:
            targets.update(re.findall(r"call fastcc i32 @(native\.\d+)\(", funcs[name]))
        self.assertEqual(len(targets), 2)
        for target in targets:
            self.assertIn("@value." + target + "(", funcs[target])
            self.assertIn("value." + target, funcs)

    def test_captured_environment_and_array_destructors(self):
        ir = self.compile(CLOSURES)
        # The first two callbacks run. The last is destroyed without a call.
        self.assertEqual(self.invoke(self.output), b'(["north!/x/34", "south!/x/34"], 3)\n')
        funcs = definitions(ir)
        drops = re.findall(r"\.env = call ptr @rc\.allocate\(.*ptr @(gen\.\d+)\)", ir)
        self.assertTrue(drops)
        for name in drops:
            self.assertIn("call ptr %visit(", funcs[name])
        arrays = re.findall(r"@rc\.allocate\(.*ptr @(gen\.\d+\.destroy)\)", ir)
        self.assertTrue(arrays)
        for name in arrays:
            self.assertIn(name, funcs)

    def test_dynamic_tables_in_the_module_preamble(self):
        # The generated method and print callbacks are referenced by
        # private global constants, independently of shared worker tables.
        src = (ROOT / "examples/dynamic.eidos").read_text(encoding="utf8")
        ir = self.compile(src)
        self.assertEqual(self.invoke(self.output), b'["42", "true"]\n')
        funcs = definitions(ir)
        tables = re.findall(r"^@gen\.\d+ = private constant .*$", ir, re.M)
        self.assertEqual(len(tables), 2)
        for table in tables:
            targets = re.findall(r"ptr @(gen\.\d+\.(?:method0|print))", table)
            self.assertEqual(len(targets), 2)
            self.assertTrue(set(targets) <= funcs.keys())

    def test_dictionary_only_call_targets(self):
        ir = self.compile(DICTIONARY, "--specialization-budget", "0")
        self.assertEqual(self.invoke(self.output), b'(("ab", [1, 2]), (Some(3), true))\n')
        funcs = definitions(ir)
        tables = re.findall(r"^@dict\.\S+ = private constant .*$", ir, re.M)
        targets = set(re.findall(r"ptr @(native\.\d+)", "\n".join(tables)))
        self.assertTrue(targets)
        for name in targets:
            self.assertIn(name, funcs)
            # It has a slot in the table but no direct caller.
            self.assertNotRegex(ir, r"\bcall [^@\n]*@" + re.escape(name) + r"\(")

    def test_tail_call_keeps_the_dictionary_without_an_ordinary_entry(self):
        src = WIDE + r"""@tailrec left :: i32 -> Wide -> Wide {
    (0, v) => v,
    (n, v) => right(n - 1, v),
}
@tailrec right :: i32 -> Wide -> Wide {
    (0, v) => v,
    (n, v) => left(n - 1, v),
}
main :: () => left(10000, ("last", 1, 2, 3, 4, 5, 6, 7));"""
        ir = self.compile(src)
        self.assertEqual(self.invoke(self.output), b'("last", 1, 2, 3, 4, 5, 6, 7)\n')
        # Only left has a normal caller. Both workers must remain callable
        # through the other one's dictionary, including on the back edge.
        names = set(re.findall(r"ptr @dict\.(native\.\d+)\]", ir))
        self.assertEqual(len(names), 2)
        funcs = definitions(ir)
        self.assertEqual(len(names & funcs.keys()), 1)
        for name in names:
            self.assertIn("musttail call void", funcs["worker." + name])
        self.assertEqual(self.early_skips()[1], 1)

    def test_borrowed_shared_workers(self):
        ir = self.compile(BORROWED_WORKERS, "--specialization-budget", "0")
        self.assertEqual(self.invoke(self.output), b'(6, 5, "north!", "east?")\n')
        funcs = definitions(ir)
        used = re.findall(r"call fastcc i64 @(gen\.\d+)\(", ir)
        self.assertEqual(len(set(used)), 2)
        # Signed and unsigned i32 have identical LLVM layouts, so there
        # are two live dictionaries but only one worker definition.
        workers = set()
        for name in used:
            self.assertIn("@dict." + name + ",", funcs[name])
            worker = re.search(r"call void @(worker\.gen\.\d+)\(", funcs[name])
            self.assertIsNotNone(worker, name)
            workers.add(worker.group(1))
        self.assertEqual(len(workers), 1)
        self.assertTrue(workers <= funcs.keys())
        owned = re.findall(r"^define internal fastcc i64 @(native\.\d+)\(", ir, re.M)
        self.assertEqual(owned, [], "unused owned entries")

    def release_masks(self, ir):
        funcs = definitions(ir)
        signatures = re.findall(r"^define internal fastcc i64 @((?:native|gen)\.\d+)"
                                r"\(ptr %r0, ptr %r1\)", ir, re.M)
        releases = [tuple(re.findall(r"call void @gen\.\d+\(ptr %r([01])\)", funcs[name]))
                    for name in signatures if "mul i64" in funcs[name]]
        return releases

    def test_cross_module_loan_masks(self):
        ir = self.compile(LOANS)
        self.assertEqual(self.invoke(self.output),
                         b'((54, "blue!"), (54, "red."), 67, "north!", "south?x")\n')
        # Width takes two Text values. The left and right callers each
        # retain one argument. The caller in main retains both.
        borrowed = [("0",), ("1",), ()]
        self.assertCountEqual(self.release_masks(ir), borrowed)
        skipped = self.early_skips()[0]
        self.assertGreaterEqual(skipped, 1)

        # A fourth call consumes its arguments and must keep the base
        # version alongside all three borrowed variants.
        program = dict(LOANS)
        program["main.eidos"] = program["main.eidos"].replace(
            "(l,r,both,a,b)", '(l,r,both,a,b,Score.width(Text.concat(["a","b"]), "xyz"))')
        ir = self.compile(program)
        self.assertEqual(self.invoke(self.output),
                         b'((54, "blue!"), (54, "red."), 67, "north!", "south?x", 23)\n')
        self.assertCountEqual(self.release_masks(ir), borrowed + [("0", "1")])
        self.assertEqual(self.early_skips()[0], skipped - 1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    NativeReachabilityTest.compiler = cli.compiler.resolve(strict=True)
    NativeReachabilityTest.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
