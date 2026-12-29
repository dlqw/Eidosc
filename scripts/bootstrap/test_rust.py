"""Check the opt-in Rust backend independently of the bootstrap toolchain."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
EXAMPLES = ROOT / "examples"


class RustTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="eidos rust ")
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        self.source = self.dir / "输入.eidos"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT),
                        EIDOS_RUNTIME_ROOT=str(self.dir / "no-runtime"),
                        CARGO=str(self.dir / "no-cargo"))

    def invoke(self, *cmd, expected=0, env=None):
        p = subprocess.run(cmd, cwd=self.dir, env=env or self.env,
                           capture_output=True, timeout=180)
        if expected is not None:
            self.assertEqual(p.returncode, expected, (cmd, p.stderr.decode("utf-8", "replace")))
        self.assertEqual(list(self.dir.glob(".eidos-*")), [])
        return p

    def run_rust(self, src, *args, expected=0):
        return self.invoke(self.compiler, "run", src, "--offline", "--backend", "rust",
                           *args, expected=expected).stdout

    def test_staged_library(self):
        from accept import stage_rust_support
        sdk = self.dir / "sdk"
        shutil.copytree(ROOT / "stdlib", sdk / "stdlib")
        (sdk / "src").mkdir()
        for name in ("prelude.eidos", "builtins.txt"):
            shutil.copyfile(ROOT / "src" / name, sdk / "src" / name)
        stage_rust_support(ROOT / "compiler/src/rust_unit.eidos", sdk)
        self.assertFalse((sdk / "src/main.rs").exists())
        env = dict(self.env, EIDOS_SYSROOT=str(sdk))
        result = self.invoke(self.compiler, "run", ROOT / "tests/fixtures/effects_14.eidos",
                             "--offline", "--backend", "rust", env=env)
        self.assertEqual(result.stdout, b'"ready"\n"event"\n2\n3\n[2, 3]\n')

    def test_source_is_self_contained(self):
        text = 'main :: () => ("你好\\0", [1, 2].map(n => n + 1));'
        self.source.write_text(text, encoding="utf-8")
        path = self.dir / "unit.rs"
        self.invoke(self.compiler, "emit", self.source, "--emit", "rust", "-o", path,
                    env=dict(self.env, RUSTC=str(self.dir / "no-rustc")))
        self.source.unlink()
        out = self.dir / ("result.exe" if os.name == "nt" else "result")
        self.invoke(self.env.get("RUSTC", "rustc"), path, "--edition=2024", "-o", out)
        self.assertEqual(self.invoke(out).stdout, '("你好\\0", [2, 3])\n'.encode())

    def test_standard_library(self):
        for name in ["effects", "quantified_fields", "dynamic", "graph", "integer_bytes",
                     "integer_widths", "collections", "compression", "serialization",
                     "derived_functions", "parallel", "unicode", "time_zones", "locale", "simd"]:
            with self.subTest(program=name):
                path = EXAMPLES / (name + ".eidos")
                oracle = self.invoke(self.oracle, "interpret", path).stdout
                self.assertEqual(self.run_rust(path), oracle)

    def test_scoped_slot_transfers(self):
        # The first case keeps a Result and its closure live across
        # short-circuit joins. Exercise the optimized executable too.
        for name in ("async_slots", "async_slot_race"):
            with self.subTest(program=name):
                src = ROOT / "tests/fixtures" / (name + ".eidos")
                self.assertEqual(self.run_rust(src), b"true\n")

    def test_short_circuit_transfers(self):
        # Both empty forwarding arms and arms with real calls must preserve
        # the live capture. Exactly one of the two trace calls runs per input.
        self.source.write_text("""check :: bool -> bool -> Text ->{IO.ConsoleWrite} (bool, bool, bool, bool, Text) {
    (a, b, text) => {
        saved := fn() { text };
        both := a && b;
        either := a || b;
        lhs := a && trace(saved()) == text;
        rhs := a || trace(saved()) == text;
        (both, either, lhs, rhs, saved())
    },
}
main :: () => (check(true, false, "left"), check(false, true, "right"));
""", encoding="utf-8")
        expected = (b'"left"\n"right"\n((false, true, true, true, "left"), '
                    b'(false, true, false, true, "right"))\n')
        self.assertEqual(self.run_rust(self.source), expected)

    def test_control_flow(self):
        self.assertEqual(self.run_rust(EXAMPLES / "lists.eidos"), b"(1, 2, 3, 1000000)\n")
        self.source.write_text("""
@tailrec
even :: i32 -> bool { (0) => true, (n) => odd(n-1) }
@tailrec
odd :: i32 -> bool { (0) => false, (n) => even(n-1) }
main :: () => (even(1000000),odd(1000001));
""", encoding="utf-8")
        self.assertEqual(self.run_rust(self.source), b"(true, true)\n")

    def test_entry_args_status_and_files(self):
        self.source.write_text("""
main :: () => 1;
start :: () {
    name := Array.get(args(),0) orelse "";
    _ := File.writeAllText(name, show(Array.get(args(),1)));
    Process.status(42)
}
""", encoding="utf-8")
        output = self.dir / "file with spaces"
        self.assertEqual(self.run_rust(self.source, "--entry", "start", "--",
                                       output, "", expected=42), b"")
        self.assertEqual(output.read_bytes(), b'Some("")')

    def test_formats(self):
        self.source.write_text("pub inc :: i32 -> i32 { (x) => x+1 }", encoding="utf-8")
        for kind in ("rust", "asm", "llvm", "obj", "lib"):
            with self.subTest(kind=kind):
                output = self.dir / ("artifact." + kind)
                self.invoke(self.compiler, "emit", self.source, "--backend", "rust",
                            "--emit", kind, "-o", output)
                self.assertIn(b"ed_inc", output.read_bytes())

    def test_invalid_flags_and_failed_tool_preserve_inputs(self):
        text = b"main :: () => 42;"
        self.source.write_bytes(text)
        base = [self.compiler, "build", self.source, "--backend", "rust"]
        for flag in ("--standalone", "--freestanding", "--debug", "--no-node-reuse",
                     "--vector-report", "--memory-report"):
            with self.subTest(flag=flag):
                self.assertIn(b"requires", self.invoke(*base, flag, expected=2).stderr)
        self.invoke(*base, "--emit", "rust", "-o", self.source, expected=1)
        self.assertEqual(self.source.read_bytes(), text)
        output = self.dir / "keep"
        output.write_bytes(b"old")
        self.invoke(*base, "-o", output, expected=1,
                    env=dict(self.env, RUSTC=str(self.dir / "missing rustc")))
        self.assertEqual(output.read_bytes(), b"old")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--oracle", type=Path, required=True)
    cli, remaining = parser.parse_known_args()
    RustTest.compiler = cli.compiler.resolve(strict=True)
    RustTest.oracle = cli.oracle.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
