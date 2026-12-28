"""Exercise parallel LLVM optimization and code generation against a selected compiler."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
PROGRAM = r"""render :: Array(Text) -> Text {
    (items) => Text.join(", ", map(item => Text.concat(["hello ", item]), items)),
}
main :: () {
    ids := [Some("world"), None, Some("compiler")];
    render(Array.filterMap(item => item, ids))
}"""
EXPECTED = b'"hello world, hello compiler"\n'

# Both processes must see the other's marker. The first fails immediately
# afterwards, while the second writes a late object and records completion.
# A serialized backend times out. Early cleanup leaves a file or no marker.
FAILING_LLC = r"""@tailrec
waitFor :: Text -> i32 ->{IO} bool {
    (_, 0) => false,
    (path, count) => match (File.readAllText(path)) {
        (Ok(_)) => true,
        (_) => {
            _ := Thread.sleepMillis(5);
            waitFor(path, count - 1)
        },
    },
}

main :: () {
    xs := args();
    match (xs) {
        (["--version"]) => Process.status(0),
        (_) => {
            first := Array.any(x => Text.endsWith("part.0", x), xs);
            own := match (first) { (true) => "started0", (false) => "started1" };
            peer := match (first) { (true) => "started1", (false) => "started0" };
            _ := File.writeAllText(own, "started");
            match (waitFor(peer, 800), first) {
                (false, _) => Process.status(71),
                (true, true) => Process.status(73),
                (true, false) => {
                    _ := Thread.sleepMillis(100);
                    output := xs.at(size(xs) - 1) orelse "";
                    _ := File.writeAllText(output, "poison");
                    _ := File.writeAllText("finished1", "finished");
                    Process.status(0)
                },
            }
        },
    }
}"""


class ParallelCodegenTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="eidos parallel ")
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.source = self.work / "sample.eidos"
        self.output = self.work / ("app.exe" if os.name == "nt" else "app")
        self.cache = self.work / "object cache"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        XDG_CACHE_HOME=str(self.work), LOCALAPPDATA=str(self.work))
        self.source.write_text(PROGRAM, encoding="utf8")
        (self.work / "Eidos.toml").write_text(
            '[package]\nname = "parallel"\nversion = "0.1.0"\nentry = "sample.eidos"\n', encoding="utf8")

    def invoke(self, *args, expected=0, env=None):
        run = subprocess.run(args, env={**self.env, **(env or {})}, cwd=self.work,
                             capture_output=True, timeout=180)
        err = run.stderr.decode("utf8", "replace")
        self.assertEqual(run.returncode, expected, (args, err, run.stdout))
        self.assertEqual(list(self.work.rglob(".eidos-*")), [], err)
        return run.stdout, err

    def build(self, units, *args, **kwargs):
        _, err = self.invoke(self.compiler, "build", self.work, "--offline", "--standalone",
                             "--cache-dir", self.cache, "--cache-stats", "--timings",
                             "--codegen-units", str(units), "-o", self.output, *args, **kwargs)
        return err

    def assert_program(self, expected=EXPECTED):
        self.assertEqual(self.invoke(self.output), (expected, ""))

    def artifacts(self):
        return set(self.cache.glob("*.artifact"))

    def test_serial_and_parallel_timings(self):
        for count in (1, 2, 4, 16):
            with self.subTest(count=count):
                err = self.build(count, "--no-cache")
                self.assert_program()
                self.assertIn(f"codegen units={count}\n", err)
                phases = re.findall(r"^build (\w+) [0-9]+ ns$", err, re.M)
                for phase in ("llvmWrite", "llvmOpt", "llc", "objects", "finish"):
                    self.assertEqual(phases.count(phase), 1, err)
                self.assertEqual(phases.count("llvmSplit"), int(count > 1), err)
                if count > 1:
                    self.assertLess(phases.index("llvmOpt"), phases.index("llvmSplit"))
                    self.assertLess(phases.index("llvmSplit"), phases.index("llc"))
        self.assertFalse(self.artifacts())

    def test_large_executable_optimizes_the_partitions(self):
        # The emitter writes each byte as a three-byte LLVM escape. A
        # retained literal crosses the large-module threshold without
        # generating thousands of otherwise irrelevant declarations.
        count = 3 * 1024 * 1024
        self.source.write_text('main :: () => Text.byteLength("' + "x" * count + '");',
                               encoding="utf8")
        cold = self.build(2, "--entry-only")
        self.assertIn("LLVM cache miss", cold)
        phases = re.findall(r"^build (\w+) [0-9]+ ns$", cold, re.M)
        for phase in ("llvmPreOpt", "llvmSplit", "llvmOpt", "llc"):
            self.assertEqual(phases.count(phase), 1, cold)
        self.assertLess(phases.index("llvmPreOpt"), phases.index("llvmSplit"))
        self.assertLess(phases.index("llvmSplit"), phases.index("llvmOpt"))
        self.assertLess(phases.index("llvmOpt"), phases.index("llc"))
        self.assert_program(str(count).encode() + b"\n")
        self.assertEqual(len(self.artifacts()), 2)
        hit = self.build(2, "--entry-only")
        self.assertIn("LLVM cache hit", hit)
        self.assertNotIn("build llvmPreOpt ", hit)
        self.assertNotIn("build llvmOpt ", hit)
        self.assert_program(str(count).encode() + b"\n")

    def test_whole_receipt_requires_every_partition(self):
        first = self.build(3)
        self.assertIn("LLVM cache miss", first)
        self.assert_program()
        files = self.artifacts()
        self.assertEqual(len(files), 3)
        warm = self.build(3)
        self.assertIn("LLVM cache hit", warm)
        for phase in ("resolve", "llvmOpt", "llvmSplit", "llc"):
            self.assertNotIn(f"build {phase} ", warm)
        self.assert_program()
        # A different count, including one, must never restore this set.
        for count in (1, 2):
            self.assertIn("LLVM cache miss", self.build(count))
            self.assertIn("LLVM cache hit", self.build(count))
            self.assert_program()
        self.assertEqual(len(self.artifacts()), 6)
        a, b, c = sorted(files)
        for damage in (lambda: a.unlink(), lambda: b.write_bytes(b"bad"),
                       lambda: c.write_bytes(a.read_bytes())):
            damage()
            err = self.build(3)
            self.assertIn("LLVM cache miss", err)
            self.assertIn("build llvmSplit ", err)
            self.assert_program()
            self.assertIn("LLVM cache hit", self.build(3))
        self.source.write_text(PROGRAM.replace("world", "reader"), encoding="utf8")
        self.assertIn("LLVM cache miss", self.build(3))
        self.assert_program(EXPECTED.replace(b"world", b"reader"))

    def test_explicit_missing_splitter_and_auto(self):
        missing = str(self.work / "absent llvm-split")
        env = {"LLVM_SPLIT": missing}
        err = self.build(2, expected=1, env=env)
        self.assertIn("absent llvm-split", err)
        self.assertFalse(self.output.exists())
        self.assertFalse(self.artifacts())
        for units in (1, "auto"):
            err = self.build(units, env=env)
            self.assertIn("codegen units=1\n", err)
            self.assertNotIn("build llvmSplit ", err)
            self.assert_program()
        err = self.build("auto", "--no-cache")
        self.assertRegex(err, r"codegen units=[124]\n")
        self.assert_program()
        if os.name == "nt":
            expected = max(n for n in (1, 2, 4) if n <= int(os.environ["NUMBER_OF_PROCESSORS"]))
            self.assertIn(f"codegen units={expected}", err)

    def test_splitter_identity_and_run(self):
        self.assertIn("LLVM cache miss", self.build(2))
        # A mismatching splitter must never be hidden by a receipt.
        err = self.build(2, expected=1, env={"LLVM_SPLIT": self.env.get("OPT", "opt")})
        self.assertNotIn("LLVM cache hit", err)
        self.assertIn("LLVM cache hit", self.build(2))
        out, err = self.invoke(self.compiler, "run", self.work, "--offline", "--standalone",
                               "--no-cache", "--timings", "--codegen-units", "2")
        self.assertIn("build llvmSplit ", err)
        self.assertEqual(out, EXPECTED)

    def test_linux_targets(self):
        manifest = json.loads((self.runtime / "manifest.json").read_text(encoding="utf8"))
        for triple, arch in (("x86_64-unknown-linux-gnu", 62), ("aarch64-unknown-linux-gnu", 183)):
            if f"objects/{triple}/standalone/eidos_format.o" not in manifest["files"]:
                continue
            with self.subTest(target=triple):
                self.build(3, "--target", triple)
                elf = self.output.read_bytes()
                self.assertTrue(elf.startswith(b"\x7fELF"))
                self.assertEqual(elf[18:20], arch.to_bytes(2, "little"))

    def test_failure_joins_all_workers_and_skips_publication(self):
        src = self.work / "fake.eidos"
        shim = self.work / ("mock llc.exe" if os.name == "nt" else "mock llc")
        src.write_text(FAILING_LLC, encoding="utf8")
        self.invoke(self.compiler, "build", src, "--standalone", "--offline", "--no-cache", "-o", shim)
        err = self.build(2, expected=1, env={"LLC": str(shim)})
        self.assertIn("exited with status 73", err)
        self.assertTrue((self.work / "finished1").exists())
        self.assertFalse(self.output.exists())
        self.assertFalse(self.artifacts())
        self.assertIn("LLVM cache miss", self.build(2))
        self.assert_program()

    def test_split_and_link_failure_do_not_publish(self):
        # opt handles --version but cannot execute llvm-split's command line.
        err = self.build(2, expected=1, env={"LLVM_SPLIT": self.env.get("OPT", "opt")})
        self.assertNotIn("build llc ", err)
        self.assertFalse(self.artifacts())
        linker = "LLD_LINK" if os.name == "nt" else "LD_LLD"
        err = self.build(2, expected=1, env={linker: str(self.work / "missing linker")})
        self.assertIn("build llc ", err)
        self.assertIn("missing linker", err)
        self.assertFalse(self.output.exists())
        self.assertFalse(self.artifacts())

    def test_simd_checks_scan_all_objects(self):
        self.source.write_bytes((ROOT / "examples/simd.eidos").read_bytes())
        self.build(1)
        baseline = self.invoke(self.output)
        self.build(4)
        self.assertEqual(self.invoke(self.output), baseline)
        self.assertIn("E602", self.build(4, "--scalar", expected=1))

    def test_invalid_flags(self):
        for units in ("0", "-1", "17", "2.5", "unknown"):
            with self.subTest(units=units):
                self.assertIn("--codegen-units", self.build(units, expected=2))
        for extra in (("--emit", "obj"), ("--debug",), ("--incremental",), ("--adaptive",),
                      ("--function-report",), ("--vector-report",), ("--sanitize", "address")):
            with self.subTest(extra=extra):
                self.assertIn("--codegen-units", self.build(2, *extra, expected=2))
        self.assertFalse(self.artifacts())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    ParallelCodegenTest.compiler = cli.compiler.resolve(strict=True)
    ParallelCodegenTest.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
