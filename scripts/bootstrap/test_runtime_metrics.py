"""Check dynamic wide-value transfers and stack samples in native executables."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
ROW = """Row :: union { Row(a: i64,b: i64,c: i64,d: i64,e: i64,f: i64,g: i64,h: i64) }
make :: i64 -> Row { (n) => Row(n,2,3,4,5,6,7,8) }
bump :: Row -> Row { (m) => m with { a += 1 } }
"""
COPIES = ROW + """main :: () {
    orig := make(5);
    next := bump(orig);
    after := bump(next);
    (orig, next, after)
}"""
OUTPUT = "(" + ", ".join(f"Row({i}, 2, 3, 4, 5, 6, 7, 8)" for i in (5, 6, 7)) + ")\n"
HEAP = """Model :: union {
    Model(a: Text, b: Text, ids: Array(i32), parent: Option(Model), c: Text, d: Text, e: Text, f: Text)
}
make :: i32 -> Model {
    (n) => Model(show(n), show(n + 1), [n], None, "A", "B", "C", "D"),
}
swap :: Model -> Model {
    (m) => m with { a = m.b, b = m.a, ids = Array.append(m.ids, 12) },
}
main :: () {
    first := make(5);
    next := swap(first);
    (first, next, swap(make(9)))
}"""

# Each field contains a managed reference. A borrowed heap projection
# must remain valid while the flattened value passes through a worker.
WIDE = "Row :: union { Row(" + ", ".join(f"f{i}: Text" for i in range(32)) + ") }\n"
WIDE += "make :: i32 -> Row { (n) => Row(" + ", ".join(f"show(n+{i})" for i in range(32)) + ") }\n"
WIDE += """Model :: union { Model(row: Row, more: Row, parent: Option(Model)) }
model :: i32 -> Model { (n) => Model(make(n), make(n+1), None) }
pick :: Row -> Text { (r) => r.f3 }
view :: Model -> Text { (m) => pick(m.row) }
getRow :: Model -> Row { (m) => m.row }
"""
SITE = re.compile(
    r'runtime copy-site kind=(\w+) function=("(?:[^"\\]|\\.)*") file=("(?:[^"\\]|\\.)*") '
    r'line=(\d+) column=(\d+) copies=(\d+) bytes=(\d+)'
)
ZERO_SITE = re.compile(SITE.pattern.replace("copy-site", "zero-site").replace("copies=", "fills="))


class RuntimeMetrics(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="runtime metrics ")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.src = self.root / "main.eidos"
        self.exe = self.root / ("example.exe" if os.name == "nt" else "example")
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        XDG_CACHE_HOME=str(self.root), LOCALAPPDATA=str(self.root))

    def invoke(self, *command, expected=0):
        result = subprocess.run(command, cwd=self.root, env=self.env, capture_output=True,
                                timeout=180, encoding="utf-8", errors="replace")
        self.assertEqual(result.returncode, expected, (command, result.stderr))
        return result.stdout, result.stderr

    def build(self, source, *flags):
        self.src.write_text(source, encoding="utf-8")
        return self.invoke(self.compiler, "build", self.src, "--offline", "--standalone",
                           "--runtime-metrics", "--no-cache", *flags, "-o", self.exe)[1]

    def report(self, stderr):
        lines = stderr.splitlines()
        self.assertEqual(len(lines), 2, stderr)
        self.assertTrue(lines[0].startswith(
            "runtime metrics kind=dynamic scope=wide-ir-copy-sites threads=all "), stderr)
        self.assertTrue(lines[1].startswith(
            "runtime metrics kind=sampled scope=eidos-bb0 thread=main baseline=eidos_main "), stderr)
        values = {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", stderr)}
        self.assertGreater(values["samples"], 0)
        for suffix in ("Copies", "Bytes"):
            subtotal = sum(values[name + suffix] for name in ("record", "heap", "field", "result", "arraySpan"))
            self.assertEqual(values["total" + suffix], subtotal)
        return values

    def sites(self, stderr):
        lines = stderr.splitlines()
        totals = self.report("\n".join(lines[:2]))
        sites = {}
        zeros = {}
        for line in lines[2:]:
            match = SITE.fullmatch(line) or ZERO_SITE.fullmatch(line)
            self.assertIsNotNone(match, line)
            kind, name, path, row, col, copies, size = match.groups()
            self.assertEqual(Path(json.loads(path)).resolve(), self.src.resolve())
            key = (kind, json.loads(name), int(row), int(col))
            target = zeros if kind == "zero" else sites
            self.assertNotIn(key, target)
            self.assertGreater(int(copies), 0)
            self.assertGreater(int(size), 0)
            target[key] = (int(copies), int(size))
        self.assertEqual(totals["zeroFills"], sum(v[0] for v in zeros.values()))
        self.assertEqual(totals["zeroBytes"], sum(v[1] for v in zeros.values()))
        for kind in ("record", "heap", "field", "result", "arraySpan"):
            counts = [v for k, v in sites.items() if k[0] == kind]
            self.assertEqual(totals[kind + "Copies"], sum(v[0] for v in counts))
            self.assertEqual(totals[kind + "Bytes"], sum(v[1] for v in counts))
        return totals, sites

    def test_function_report_distinguishes_missing_tool_from_zero_relocations(self):
        fields = ", ".join(f"f{i}: Text" for i in range(120))
        args = ", ".join(["key"] * 120)
        self.src.write_text(f"""Row :: union {{ Row({fields}) }}
wrap :: Text -> Result(Text, Row) {{ (key) => Ok(Row({args})) }}
main :: () {{ wrap("hello") }}""", encoding="utf-8")
        command = (self.compiler, "build", self.src, "--standalone", "--offline", "--no-cache",
                   "--function-report", "--opt-level", "0", "-o", self.exe)
        if shutil.which(self.env.get("LLVM_OBJDUMP", "llvm-objdump")):
            report = self.invoke(*command)[1]
            self.assertRegex(report, r"object memory relocations memcpy=\d+ memmove=\d+ memset=\d+")
            if os.name == "nt":
                self.assertRegex(report, r"memset=[1-9]\d*\b")
        self.env["LLVM_OBJDUMP"] = str(self.root / "missing-objdump")
        self.assertIn("object memory relocations unavailable", self.invoke(*command)[1])
        self.assertIn("hello", self.invoke(self.exe)[0])

    def test_source_sites_are_opt_in(self):
        self.src = self.root / "路径 with spaces.eidos"
        self.src.write_text(COPIES, encoding="utf-8")
        flags = (self.compiler, "build", self.src, "--offline", "--standalone", "--cache-stats",
                 "--cache-dir", self.root / "cache", "-o", self.exe)
        for flag, hit in (("--runtime-metrics", False), ("--runtime-copy-sites", False),
                          ("--runtime-copy-sites", True), ("--runtime-metrics", True)):
            with self.subTest(flag=flag, hit=hit):
                _, build = self.invoke(*flags, flag)
                self.assertIn("LLVM cache hit" if hit else "LLVM cache miss", build)
                output, report = self.invoke(self.exe)
                self.assertEqual(output, OUTPUT)
                if flag == "--runtime-copy-sites":
                    _, sites = self.sites(report)
                    self.assertEqual(sites, {("record", "bump", 3, 31): (2, 128)})
                else:
                    self.assertEqual(self.report(report)["totalCopies"], 2)
                    self.assertNotIn(b"runtime copy-site", self.exe.read_bytes())
        self.build(HEAP, "--runtime-copy-sites")
        totals, sites = self.sites(self.invoke(self.exe)[1])
        self.assertEqual(totals["heapUpdates"], 2)
        self.assertEqual(sites, {("heap", "swap", 8, 14): (1, totals["heapBytes"])})

    def test_nested_constructors_write_once_without_counting_zeroes_as_copies(self):
        fields = ", ".join(["key"] * 32)
        source = WIDE + f"""wrap :: Text -> Result(Text, Option(Row)) {{
    (key) => Ok(Some(Row({fields}))),
}}
readKey :: Result(Text, Option(Row)) -> Text {{
    (Ok(Some(r))) => r.f5,
    (_) => "missing",
}}
main :: () {{
    a := wrap(show(11));
    b := wrap(show(12));
    (readKey(a), readKey(b), readKey(a))
}}"""
        for opt in ("0", "3"):
            self.build(source, "--runtime-copy-sites", "--opt-level", opt)
            output, report = self.invoke(self.exe)
            self.assertEqual(output, '("11", "12", "11")\n')
            totals, sites = self.sites(report)
            self.assertFalse([key for key in sites if key[1] == "wrap"], sites)
            self.assertEqual(totals["zeroFills"], 2, report)
            self.assertGreater(totals["zeroBytes"], 512)
            self.assertIn('runtime zero-site kind=zero function="wrap"', report)

    def test_nested_tuple_saved_alias_and_shared_constructor_operand(self):
        fields = ", ".join(["key"] * 32)
        source = WIDE + f"""pair :: Text -> (Option(Row), Option(Row)) {{
    (key) => (Some(Row({fields})), Some(Row({fields}))),
}}
main :: () {{
    (a, b) := pair(show(41));
    both := (a, a);
    (a, b, both)
}}"""
        for flags in (("--opt-level", "0"), ("--opt-level", "3"), ("--debug",)):
            self.build(source, "--runtime-copy-sites", *flags)
            output, report = self.invoke(self.exe)
            expected = self.invoke(self.compiler, "interpret", self.src, "--offline")[0]
            self.assertEqual(output, expected)
            _, sites = self.sites(report)
            if "--debug" not in flags:
                self.assertFalse([key for key in sites if key[1] == "pair"], sites)

    def test_array_sites_identify_callers_of_shared_helper(self):
        loop = """@tailrec
FUNCTION :: i32 -> Row -> Array(Row) -> Array(Row) {
    (0, r, out) => out,
    (n, r, out) => FUNCTION(n-1, r with { c += 1 }, Array.append(out,r)),
}
"""
        self.build(ROW + loop.replace("FUNCTION", "firstLoop") + loop.replace("FUNCTION", "secondLoop") +
                   "main :: () => (firstLoop(3,make(1),[]), secondLoop(2,make(4),[]));",
                   "--runtime-copy-sites")
        _, sites = self.sites(self.invoke(self.exe)[1])
        self.assertEqual(sites, {("arraySpan", "firstLoop", 7, 54): (6, 168),
                                 ("arraySpan", "secondLoop", 12, 55): (4, 112)})

    def test_deferred_patch_uses_its_defining_expression(self):
        self.build(ROW + """@tailrec
loop :: i32 -> Row -> Row {
    (0,r) => r,
    (n,r) => loop(n-1,
                    r with { a += 2 }),
}
main :: () => loop(100, make(12));""", "--runtime-copy-sites", "--opt-level", "0")
        output, report = self.invoke(self.exe)
        self.assertEqual(output, "Row(212, 2, 3, 4, 5, 6, 7, 8)\n")
        totals, sites = self.sites(report)
        self.assertEqual(totals["recordUpdates"], 100)
        self.assertEqual(sites, {("record", "loop", 8, 23): (1, 64),
                                 ("result", "loop", 4, 1): (1, 64)})

    def test_borrowed_and_owned_heap_fields(self):
        source = WIDE + """main :: () {
    m := model(7);
    a := view(m);
    b := view(model(11));
    c := pick(getRow(m));
    (a,b,c,m.row.f0)
}"""
        for flags in (("--opt-level", "0"), (), ("--debug",)):
            with self.subTest(flags=flags):
                static = self.build(source, "--memory-report", "--runtime-copy-sites", *flags)
                output, report = self.invoke(self.exe)
                self.assertEqual(output, '("10", "14", "10", "7")\n')
                totals, sites = self.sites(report)
                # view(m) can read its loan directly. view(model(11)) takes
                # ownership and must protect its field before dropping it.
                debug = "--debug" in flags
                count = 2 if debug else 1
                self.assertEqual(sites["field", "view", 6, 37], (count, count * 256))
                self.assertEqual(sites["field", "getRow", 7, 33], (1, 256))
                self.assertEqual(totals["resultCopies"], 5 if debug else 0)
                if not debug:
                    self.assertIn("written directly into the caller's result slot", static)
                    self.assertIn("nested value uses its original address", static)

    def test_return_slot_alias_preserves_both_elements(self):
        self.build(WIDE + """swap :: (Row, Row) -> (Row, Row) { ((a,b)) => (b,a) }
pair :: i32 -> (Row, Row) { (n) => (make(n), make(n+10)) }
main :: () {
    (a,b) := swap(pair(7));
    (pick(a),pick(b))
}""", "--runtime-copy-sites")
        output, report = self.invoke(self.exe)
        self.assertEqual(output, '("20", "10")\n')
        totals, sites = self.sites(report)
        self.assertEqual(totals["resultCopies"], 1)
        self.assertEqual(sites["result", "swap", 8, 47], (1, 512))

    def test_terminal_constructors_after_reading_wide_inputs(self):
        fields = ", ".join(["key"] * 32)
        source = WIDE + f"""wrap :: Row -> bool -> Result(Text, Option(Row)) {{
    (item, true) => {{
        key := item.f31;
        Ok(Some(Row({fields})))
    }},
    (item, false) => Err(item.f0),
}}
readKey :: Result(Text, Option(Row)) -> Text {{
    (Ok(Some(r))) => r.f5,
    (Err(key)) => key,
    (_) => "missing",
}}
main :: () {{
    original := make(11);
    a := wrap(original, true);
    b := wrap(original, false);
    c := wrap(make(20), true);
    (readKey(a), readKey(b), readKey(c), original.f0, readKey(a))
}}"""
        for flags in (("--opt-level", "0"), ("--opt-level", "3"), ("--debug",)):
            with self.subTest(flags=flags):
                self.build(source, "--runtime-copy-sites", *flags)
                output, report = self.invoke(self.exe)
                self.assertEqual(output, '("42", "11", "51", "11", "42")\n')
                totals, sites = self.sites(report)
                if "--debug" not in flags:
                    self.assertFalse([key for key in sites if key[1] == "wrap"], sites)
                    self.assertEqual(totals["zeroFills"], 3)

    def test_forwarded_output_may_alias_nested_input_view(self):
        # relay forwards its result to repack. A taken Envelope can supply
        # that slot even though repack sees only the inner pair as an input.
        source = WIDE + """Envelope :: union { Envelope(pair: (Row, Row), key: Text) }
pack :: i32 -> Envelope { (n) => Envelope((make(n), make(n+10)), show(n)) }
repack :: (Row, Row) -> Text -> Envelope { ((a,b), key) => Envelope((b,a), key) }
relay :: Envelope -> Envelope { (Envelope(pair, key)) => repack(pair, key) }
read :: Envelope -> (Text, Text, Text) { (Envelope((a,b), key)) => (pick(a), pick(b), key) }
main :: () {
    original := pack(7);
    saved := relay(original);
    moved := relay(pack(5));
    (read(original), read(saved), read(moved), read(original))
}"""
        for opt in ("0", "3"):
            with self.subTest(opt=opt):
                self.build(source, "--runtime-copy-sites", "--opt-level", opt)
                output, report = self.invoke(self.exe)
                self.assertEqual(output, '(("10", "20", "7"), ("20", "10", "7"), '
                                 '("18", "8", "5"), ("10", "20", "7"))\n')
                _, sites = self.sites(report)
                self.assertEqual(sum(count for (kind, name, _, _), (count, _) in sites.items()
                                     if kind == "result" and name == "repack"), 2)

    def test_static_and_dynamic_reports(self):
        for flags in ((), ("--debug",), ("--opt-level", "0")):
            with self.subTest(flags=flags):
                static = self.build(COPIES, "--memory-report", *flags)
                self.assertIn("static SSA sites before LLVM optimization", static)
                self.assertIn("inPlaceCopies=0 distinctCopies=1 payloadBytes=64", static)
                self.assertNotIn("runtime metrics kind=", static)
                stdout, stderr = self.invoke(self.exe)
                self.assertEqual(stdout, OUTPUT)
                values = self.report(stderr)
                self.assertEqual(values["recordUpdates"], 2)
                self.assertEqual(values["recordCopies"], 2)
                self.assertEqual(values["recordBytes"], 128)
                self.assertGreater(values["sampledPeakBytes"], 0)

    def test_shared_heap_snapshot_only(self):
        static = self.build(HEAP, "--memory-report")
        self.assertIn("uniqueCopies=0 sharedCopies=1", static)
        size = int(re.search(r"sharedCopies=1 payloadBytes=(\d+)", static).group(1))
        stdout, stderr = self.invoke(self.exe)
        self.assertEqual(stdout, self.invoke(self.compiler, "interpret", self.src, "--offline")[0])
        values = self.report(stderr)
        self.assertEqual(values["heapUpdates"], 2)
        self.assertEqual(values["heapCopies"], 1)
        self.assertEqual(values["heapBytes"], size)

    def test_in_place_loop_and_return_slot(self):
        self.build(ROW + """@tailrec
loop :: i32 -> Row -> Row {
    (0,r) => r,
    (n,r) => loop(n-1,r with { a += 2 }),
}
main :: () => loop(100, make(12));""")
        stdout, stderr = self.invoke(self.exe)
        self.assertEqual(stdout, "Row(212, 2, 3, 4, 5, 6, 7, 8)\n")
        values = self.report(stderr)
        self.assertEqual(values["recordUpdates"], 100)
        self.assertEqual(values["recordCopies"], 1)
        self.assertEqual(values["resultCopies"], 1)
        self.assertEqual(values["totalBytes"], 128)

    def test_field_and_array_transfers(self):
        self.build(ROW + """
Model :: union { Model(row: Row, more: Row, parent: Option(Model)) }
makeModel :: i64 -> Model { (n) => Model(make(n), make(n+1), None) }
getRow :: Model -> Row { (m) => m.row }
main :: () { m := makeModel(4); (getRow(m),m) }""")
        values = self.report(self.invoke(self.exe)[1])
        self.assertEqual(values["fieldCopies"], 2)
        self.assertEqual(values["fieldBytes"], 128)
        self.build(ROW + """@tailrec
loop :: i32 -> Row -> Array(Row) -> Array(Row) {
    (0, r, out) => out,
    (n, r, out) => loop(n-1, r with { c += 1 }, Array.append(out,r)),
}
main :: () => loop(3, make(1), []);""")
        values = self.report(self.invoke(self.exe)[1])
        # Two byte ranges surround the one updated 8-byte field.
        self.assertEqual(values["arraySpanCopies"], 6)
        self.assertEqual(values["arraySpanBytes"], 3 * (64 - 8))
        self.assertEqual(values["recordCopies"], 0)

    def test_stack_samples_grow_with_non_tail_recursion(self):
        self.build("""depth :: i32 -> i32 {
    (0) => 1,
    (n) => n + depth(n - 1),
}
main :: () => depth(1 + Int.wrapCast(size(args())));""", "--debug")
        small = self.report(self.invoke(self.exe)[1])
        output, report = self.invoke(self.exe, *(["x"] * 40))
        self.assertEqual(output, "862\n")
        large = self.report(report)
        self.assertGreater(large["samples"], small["samples"])
        self.assertGreater(large["sampledPeakBytes"], small["sampledPeakBytes"])
        self.assertEqual(large["totalCopies"], 0)

    def test_parallel_copies_and_stack_isolation(self):
        self.build(ROW + """job :: i64 -> (Row, Row) {
    (n) => { r := make(n); (r, bump(r)) },
}
main :: () => Parallel.join(fn(){ job(3) }, fn(){ job(9) });""", "--runtime-copy-sites")
        for _ in range(5):
            values, sites = self.sites(self.invoke(self.exe)[1])
            self.assertEqual(sites["record", "bump", 3, 31], (2, 128))
            self.assertEqual(values["recordCopies"], 2)
            self.assertEqual(values["recordBytes"], 128)
            self.assertLess(values["sampledPeakBytes"], 1 << 20)

    def test_disabled_cache_isolation_and_status(self):
        self.src.write_text(COPIES, encoding="utf8")
        flags = (self.compiler, "build", self.src, "--offline", "--standalone", "--cache-stats",
                 "--cache-dir", self.root / "cache", "-o", self.exe)
        for dynamic, hit in ((False, False), (True, False), (True, True), (False, True)):
            with self.subTest(dynamic=dynamic, hit=hit):
                options = ["--runtime-metrics"] if dynamic else []
                _, build = self.invoke(*flags, *options)
                self.assertIn("LLVM cache hit" if hit else "LLVM cache miss", build)
                out, err = self.invoke(self.exe)
                self.assertEqual(out, OUTPUT)
                if dynamic:
                    self.assertEqual(self.report(err)["totalCopies"], 2)
                else:
                    self.assertEqual(err, "")
                    self.assertNotIn(b"runtime metrics kind=", self.exe.read_bytes())
        self.build("main :: () => Process.status(7);")
        out, err = self.invoke(self.exe, expected=7)
        self.assertEqual(out, "")
        self.assertEqual(self.report(err)["totalCopies"], 0)

    def test_run_and_rejected_modes(self):
        self.src.write_text(COPIES, encoding="utf8")
        flags = (self.src, "--offline", "--no-cache", "--runtime-metrics")
        out, err = self.invoke(self.compiler, "run", *flags, "--standalone")
        self.assertEqual(out, OUTPUT)
        self.assertEqual(self.report(err)["totalCopies"], 2)
        for command, options in (("build", ("--emit", "llvm")), ("build", ("--incremental",)),
                                 ("build", ("--adaptive",)), ("build", ("--backend", "rust")),
                                 ("run", ("--performance-json",)), ("interpret", ())):
            for flag in ("--runtime-metrics", "--runtime-copy-sites"):
                with self.subTest(command=command, options=options, flag=flag):
                    args = (self.src, "--offline", flag)
                    _, err = self.invoke(self.compiler, command, *args, *options, expected=2)
                    self.assertIn(flag, err)

    @unittest.skipUnless(shutil.which(os.getenv("LLVM_SPLIT", "llvm-split")), "llvm-split required")
    def test_parallel_codegen(self):
        self.build(COPIES, "--codegen-units", "2", "--runtime-copy-sites")
        totals, sites = self.sites(self.invoke(self.exe)[1])
        self.assertEqual(totals["totalBytes"], 128)
        self.assertEqual(sites, {("record", "bump", 3, 31): (2, 128)})

    def test_linux_target_links(self):
        targets = [arch + "-unknown-linux-gnu" for arch in ("x86_64", "aarch64")]
        available = [t for t in targets
                     if (self.runtime / "objects" / t / "standalone" / "eidos_format.o").is_file()]
        if not available or not shutil.which(os.getenv("LD_LLD", "ld.lld")):
            self.skipTest("Linux runtime objects and ld.lld required")
        for target in available:
            with self.subTest(target=target):
                self.build(COPIES, "--target", target, "--runtime-copy-sites")
                self.assertTrue(self.exe.read_bytes().startswith(b"\x7fELF"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    RuntimeMetrics.compiler = cli.compiler.resolve(strict=True)
    RuntimeMetrics.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
