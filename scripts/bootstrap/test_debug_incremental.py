"""Check debug object reuse and the line tables of the linked executable."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import threading
import unittest


ROOT = Path(__file__).resolve().parents[2]


def pdb_lines(dump, name):
    # A file can have several address intervals separated by blank lines.
    found = set()
    active = False
    for line in dump.splitlines():
        if line.lstrip().startswith("Mod ") or (line and not line[0].isspace()):
            active = name in line
        elif active:
            found.update(int(n) for n in re.findall(r"\b(\d+)\s+[0-9a-fA-F]{8}\s+!", line))
    return found


def dwarf_points(dump, name):
    # File indexes are local to each extracted compilation unit.
    found = set()
    for unit in dump.split("debug_line["):
        indexes = re.findall(r'file_names\[\s*(\d+)\]:\s+name: "' + re.escape(name) + '"', unit)
        for line, col, index in re.findall(r"^0x[0-9a-fA-F]+\s+(\d+)\s+(\d+)\s+(\d+)\s", unit, re.M):
            if index in indexes and int(line):
                found.add((int(line), int(col)))
    return found


def dwarf_lines(dump, name):
    return {line for line, _ in dwarf_points(dump, name)}


class DebugIncrementalTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="incremental debug ")
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        LOCALAPPDATA=str(self.dir / "state"), XDG_CACHE_HOME=str(self.dir / "state"))
        self.output = self.dir / ("example.exe" if os.name == "nt" else "example")
        self.options = ["--offline", "--standalone", "--entry-only", "--incremental",
                        "--cache-dir", str(self.dir / "cache"), "--cache-stats"]
        (self.dir / "Eidos.toml").write_text(
            '[package]\nname = "debugparts"\nversion = "0.1.0"\nentry = "main.eidos"\n'
            '[modules]\nStable = "stable.eidos"\nChanged = "changed.eidos"\n', encoding="utf-8")
        (self.dir / "main.eidos").write_text(
            "main :: () => (Stable.twice(12), Changed.make(4));", encoding="utf-8")
        (self.dir / "stable.eidos").write_text(
            "pub twice :: i64 -> i64 { (n) => n * 2 }", encoding="utf-8")
        self.edit(1)

    def edit(self, value, moved=False):
        # Keep all byte offsets identical when changing just the line numbers.
        prefix = ("\n" if moved else " ") * 12
        body = f"pub make :: i64 -> i64 {{ (n) => n + {value} }}"
        (self.dir / "changed.eidos").write_bytes((prefix + body).encode())

    def invoke(self, *args):
        run = subprocess.run(args, cwd=self.dir, env=self.env, capture_output=True, timeout=180,
                             text=True, encoding="utf-8", errors="replace")
        self.assertEqual(run.returncode, 0, (args, run.stderr))
        return run

    def lines(self, output, windows, expected, stable_lines=None):
        if windows:
            info = self.invoke("llvm-pdbutil", "dump", "-l", output.with_suffix(".pdb"))
            read = pdb_lines
        else:
            self.invoke("llvm-dwarfdump", "--verify", output)
            info = self.invoke("llvm-dwarfdump", "--debug-line", output)
            read = dwarf_lines
        for name, lines in [("changed.eidos", {expected}), ("stable.eidos", stable_lines or {1}), ("main.eidos", {1})]:
            self.assertEqual(read(info.stdout, name), lines, (name, info.stdout))

    def exercise(self, target=None):
        output = self.output if not target else self.dir / "cross"
        windows = os.name == "nt" and not target
        args = [self.compiler, "build", self.dir, "-o", output, *self.options]
        if target:
            args.extend(["--target", target])
        for value, moved, flag, phase in [
            (1, False, "--debug", "miss"),
            (1, False, "-g", "hit"),
            (2, False, "--debug", "partial"),
            (2, True, "--debug", "partial"),
            (2, True, "-g", "hit"),
        ]:
            self.edit(value, moved)
            output.unlink(missing_ok=True)
            output.with_suffix(".pdb").unlink(missing_ok=True)
            stats = self.invoke(*args, flag).stderr
            self.assertIn("LLVM cache " + phase, stats)
            if phase == "partial":
                self.assertRegex(stats, r"reusedModules=[1-9]\d* compiledModules=1\b")
                self.assertRegex(stats, r"skippedExtractions=[1-9]\d*")
                # The moved line table belongs to the current build, even
                # when every emitted LLVM instruction came from the archive.
                count = 0 if moved else 1
                self.assertRegex(stats, rf"reusedLlvmFunctions=[1-9]\d* generatedLlvmFunctions={count}\b")
            self.lines(output, windows, 13 if moved else 1)
            if not target:
                self.assertEqual(self.invoke(output).stdout, f"(24, {4 + value})\n")
        # The same cache directory must also safely serve optimized builds.
        self.assertIn("LLVM cache miss", self.invoke(*args).stderr)
        self.assertIn("LLVM cache hit", self.invoke(*args, "--debug").stderr)
        self.lines(output, windows, 13)

    @unittest.skipUnless(os.name == "nt" and os.environ.get("LLDB"),
                         "Set LLDB to exercise Windows source breakpoints")
    def test_breakpoint_and_locals(self):
        for offset, phase in [(0, "miss"), (12, "partial"), (12, "hit")]:
            with self.subTest(offset=offset, phase=phase):
                code = "\n" * offset + " " * (12 - offset) + """pub make :: i64 -> i64 {
    (n) => {
        after := n + 2;
        after * n
    },
}
"""
                (self.dir / "changed.eidos").write_bytes(code.encode())
                stats = self.invoke(self.compiler, "build", self.dir, "-o", self.output,
                                    *self.options, "--debug").stderr
                self.assertIn("LLVM cache " + phase, stats)
                line = offset + 4
                result = self.invoke(os.environ["LLDB"], "--no-lldbinit", "--batch",
                                     "-o", f"breakpoint set -f changed.eidos -l {line}",
                                     "-o", "run", "-o", "frame variable", "-o", "continue",
                                     self.output).stdout
                self.assertIn("stop reason = breakpoint", result)
                self.assertIn(f"at changed.eidos:{line}", result)
                self.assertIn("n = 4", result)
                self.assertIn("after = 6", result)
                self.assertIn("(24, 24)", result)

    def test_native(self):
        self.exercise()

    def test_same_tokens_and_source_positions(self):
        src = self.dir / "changed.eidos"
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options,
                "--debug", "--explain-cache", "--timings"]
        body = 'pub make :: i64 -> i64 { (n) => n + 1 }'
        marker = "source tokens and positions unchanged"
        for i, (text, fast) in enumerate([
                ("// ab\n" + body, False),
                ("// cd\n" + body + " // 🎵\r\n", True),
                ("// cd\n" + body + "\n// more text", True),
                ("// c\n\n" + body, False),
                ("// c\n\n" + body.replace("+ 1", "+ 2"), False)]):
            src.write_bytes(text.encode())
            stats = self.invoke(*args).stderr
            self.assertEqual(marker in stats, fast, stats)
            if fast:
                self.assertIn("LLVM cache hit", stats)
                self.assertNotIn("build resolve ", stats)
                self.assertNotIn("build functions ", stats)
            self.assertEqual(self.invoke(self.output).stdout, f"(24, {6 if i == 4 else 5})\n")
            self.lines(self.output, os.name == "nt", 2 if i < 3 else 3)
        # A lexical error must neither match nor evict a verified receipt.
        src.write_text(body + ' "unterminated', encoding="utf-8")
        invalid = subprocess.run(args, cwd=self.dir, env=self.env, capture_output=True, timeout=180)
        self.assertNotEqual(invalid.returncode, 0)
        self.assertNotIn(marker.encode(), invalid.stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 6)\n")

    def test_comment_reuse_respects_resources_and_literal_contents(self):
        with (self.dir / "Eidos.toml").open("a", encoding="utf-8") as config:
            config.write('[resources]\nlabel="label.txt"\n')
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g", "--explain-cache"]
        source = ('read :: macro Syntax(Expr) -> Syntax(Expr) { '
                  '(_) => Syntax.text(Syntax.resource("label")) }\n'
                  'main :: () => (@read(0), f"// {1}");')
        for label, number in [("first", 1), ("second", 1), ("second", 2)]:
            (self.dir / "label.txt").write_text(label, encoding="utf-8")
            (self.dir / "main.eidos").write_text(source.replace("{1}", "{%d}" % number), encoding="utf-8")
            stats = self.invoke(*args).stderr
            self.assertNotIn("source tokens and positions unchanged", stats)
            self.assertEqual(self.invoke(self.output).stdout, f'("{label}", "// {number}")\n')

    def test_changed_location_count_does_not_renumber_other_modules(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        for expr, result in [("n + 1", 5), ("n + 1 + 2 + 3", 10), ("n - 1", 3)]:
            (self.dir / "changed.eidos").write_text(
                f"pub make :: i64 -> i64 {{ (n) => {expr} }}", encoding="utf-8")
            stats = self.invoke(*args).stderr
            if result != 5:
                self.assertRegex(stats, r"reusedModules=[1-9]\d* compiledModules=1\b")
                self.assertRegex(stats, r"skippedExtractions=[1-9]\d*")
            self.assertEqual(self.invoke(self.output).stdout, f"(24, {result})\n")
            self.lines(self.output, os.name == "nt", 1)

    def reachable_chain(self):
        chain = ["step0 :: i64 -> i64 { (n) => n + 1 }"]
        for i in range(1, 256):
            chain.append(f"step{i} :: i64 -> i64 {{ (n) => step{i-1}(n) + 1 }}")
        chain.append("pub twice :: i64 -> i64 { (n) => step255(n) }")
        return chain

    def test_sparse_debug_scope_proof(self):
        # Keep a large reachable group in a separate object. Its scopes
        # must survive position-only edits, a rename and a damaged plan.
        chain = self.reachable_chain()
        (self.dir / "stable.eidos").write_text("\n".join(chain), encoding="utf-8")
        module = self.dir / "changed.eidos"
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g", "--timings"]
        for index, (literal, prefix, arg) in enumerate([
                (1, "  ", "firstVar"), (2, "  ", "firstVar"), (2, "\n\n", "firstVar"),
                (2, "\n\n", "otherVar"), (3, "\n\n", "otherVar"), (4, "\n\n", "otherVar")]):
            module.write_bytes((prefix + f"pub make :: i64 -> i64 {{ ({arg}) => {arg} + {literal} }}").encode())
            if index == 4:
                plans = list((self.dir / "state").rglob("*.llvm.plan"))
                self.assertTrue(plans)
                for path in plans:
                    path.write_bytes(b"truncated")
            stats = self.invoke(*args).stderr
            planned = re.search(r"plannedInstances=(\d+) reusedInstances=(\d+)", stats)
            self.assertIsNotNone(planned, stats)
            total, reused = map(int, planned.groups())
            self.assertGreaterEqual(total, 258)
            if index in (0, 4):
                self.assertEqual(reused, 0, stats)
            else:
                self.assertEqual(reused, total - (0 if index == 2 else 1), stats)
                self.assertNotIn("build ownership ", stats)
                self.assertIn("generatedLlvmFunctions=" + ("0" if index == 2 else "1"), stats)
            self.assertEqual(self.invoke(self.output).stdout, f"(268, {4+literal})\n")
            if os.name == "nt":
                path = self.output.with_suffix(".pdb")
                lines = pdb_lines(self.invoke("llvm-pdbutil", "dump", "-l", path).stdout, "changed.eidos")
                symbols = self.invoke("llvm-pdbutil", "dump", "-symbols", path).stdout
            else:
                self.invoke("llvm-dwarfdump", "--verify", self.output)
                lines = dwarf_lines(self.invoke("llvm-dwarfdump", "--debug-line", self.output).stdout, "changed.eidos")
                symbols = self.invoke("llvm-dwarfdump", "--debug-info", self.output).stdout
            self.assertEqual(lines, {1 + prefix.count("\n")})
            self.assertIn(arg, symbols)
            self.assertNotIn("otherVar" if arg == "firstVar" else "firstVar", symbols)

        # Changing one captured body also invalidates its owner. The two
        # sibling closures and the unrelated call chain can still be reused.
        for increment in (1, 2):
            module.write_text("""pub make :: i64 -> i64 {
    (n) => {
        choices: Array(i64 -> i64) = [x => x + n + %d, x => x * n];
        chosen := choices.at(0) orelse (x => x + n);
        chosen(n)
    },
}
""" % increment, encoding="utf-8")
            stats = self.invoke(*args).stderr
            self.assertEqual(self.invoke(self.output).stdout, f"(268, {8+increment})\n")
            if increment == 2:
                planned = re.search(r"plannedInstances=(\d+) reusedInstances=(\d+)", stats)
                self.assertIsNotNone(planned, stats)
                total, reused = map(int, planned.groups())
                self.assertEqual(reused, total - 2, stats)

        # Removing the closures renumbers the scopes again. Subsequent
        # body edits should use the freshly published debug plan.
        for increment in (6, 7):
            self.edit(increment)
            stats = self.invoke(*args).stderr
            self.assertEqual(self.invoke(self.output).stdout, f"(268, {4+increment})\n")
            self.lines(self.output, os.name == "nt", 1, set(range(1, len(chain) + 1)))
            if increment == 7:
                planned = re.search(r"plannedInstances=(\d+) reusedInstances=(\d+)", stats)
                self.assertIsNotNone(planned, stats)
                total, reused = map(int, planned.groups())
                self.assertEqual(reused, total - 1, stats)

    def test_local_name_only(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g"]
        for name, previous in [("alphaArg", "omegaArg"), ("omegaArg", "alphaArg")]:
            (self.dir / "changed.eidos").write_text(
                f"pub make :: i64 -> i64 {{ ({name}) => {name} + 1 }}", encoding="utf-8")
            stats = self.invoke(*args).stderr
            if name == "omegaArg":
                self.assertRegex(stats, r"reusedModules=[1-9]\d* compiledModules=1\b")
                self.assertRegex(stats, r"skippedExtractions=[1-9]\d*")
                self.assertRegex(stats, r"reusedLlvmFunctions=[1-9]\d* generatedLlvmFunctions=1\b")
            if os.name == "nt":
                symbols = self.invoke("llvm-pdbutil", "dump", "-symbols", self.output.with_suffix(".pdb"))
            else:
                symbols = self.invoke("llvm-dwarfdump", "--debug-info", self.output)
            self.assertIn(name, symbols.stdout)
            self.assertNotIn(previous, symbols.stdout)

    def test_analysis_prefetch_receipts_and_diagnostics(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g", "--timings"]
        state = self.dir / "state"
        # An interned type table can put the standard library alone below
        # the prefetch threshold. Keep the extra definitions in an unedited file.
        with (self.dir / "main.eidos").open("a", encoding="utf-8") as source:
            for i in range(3584):
                source.write(f"\nprefetch{i} :: i64 -> i64 {{ (x) => x * 2 + {i} }}")
        self.invoke(*args)
        types, = state.rglob("*.types")
        self.assertGreaterEqual(types.stat().st_size, 2 << 20)
        original, = state.rglob("*.ir")
        before = original.read_bytes()

        self.edit(2)
        stats = self.invoke(*args).stderr
        self.assertIn("build analysisRead ", stats)
        self.assertRegex(stats, r"loweredIrModules=1 reusedIrChecks=[1-9]\d*")

        # Simulate interrupted publication. The old IR still has a valid
        # checksum but cannot inherit the latest type record's checks.
        for path in state.rglob("*.ir"):
            path.write_bytes(before)
        (self.dir / "stable.eidos").write_text(
            "pub twice :: i64 -> i64 { (n) => n * 3 }", encoding="utf-8")
        stats = self.invoke(*args).stderr
        self.assertIn("build analysisRead ", stats)
        self.assertRegex(stats, r"reusedIrModules=[1-9]\d* loweredIrModules=2 reusedIrChecks=0\b")
        self.assertEqual(self.invoke(self.output).stdout, "(36, 6)\n")

        # Keep the size above the prefetch threshold. A failed read must
        # leave resolution errors visible and the last executable intact.
        for path in state.rglob("*.types"):
            with path.open("r+b") as record:
                record.write(b"!")
        self.edit("missingArgument")
        invalid = subprocess.run(args, cwd=self.dir, env=self.env, capture_output=True, timeout=180)
        self.assertNotEqual(invalid.returncode, 0)
        self.assertIn(b"build analysisRead ", invalid.stderr)
        self.assertIn(b"[E200] unknown name missingArgument", invalid.stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(36, 6)\n")
        self.edit(4)
        stats = self.invoke(*args).stderr
        self.assertIn("reusedTypeFunctions=0 ", stats)
        self.assertIn("reusedIrChecks=0 ", stats)
        self.assertEqual(self.invoke(self.output).stdout, "(36, 8)\n")

        if os.name == "nt":
            # Large Windows images are loaded on demand. A malformed
            # record must still fail verification before any reuse.
            for path in state.rglob("*.types"):
                with path.open("r+b") as record:
                    record.truncate(16 << 20)
            self.edit(5)
            stats = self.invoke(*args).stderr
            self.assertNotIn("build analysisRead ", stats)
            self.assertIn("reusedTypeFunctions=0 ", stats)
            self.assertIn("reusedIrChecks=0 ", stats)
            self.assertEqual(self.invoke(self.output).stdout, "(36, 9)\n")

    @unittest.skipUnless(os.name == "nt", "Windows accepts both SDK directory separators")
    def test_windows_sysroot_separators(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g", "--timings"]
        state = self.dir / "state"
        self.env["EIDOS_SYSROOT"] = str(ROOT.parent) + "/" + ROOT.name
        self.invoke(*args)
        receipt, = state.rglob("*.build")

        self.env["EIDOS_SYSROOT"] = str(ROOT)
        stats = self.invoke(*args).stderr
        self.assertIn("LLVM cache hit", stats)
        self.assertNotIn("build resolve ", stats)
        self.lines(self.output, True, 1)

        # Reuse the previous analysis for a real edit, including its unchanged
        # module, while emitting the new source location for the changed one.
        self.env["EIDOS_SYSROOT"] = ROOT.as_posix()
        self.edit(2, moved=True)
        stats = self.invoke(*args).stderr
        self.assertRegex(stats, r"reusedModules=[1-9]\d* compiledModules=1\b")
        self.assertRegex(stats, r"reusedTypeFunctions=[1-9]\d* inferredTypeFunctions=1\b")
        self.assertEqual(list(state.rglob("*.build")), [receipt])
        self.assertEqual(self.invoke(self.output).stdout, "(24, 6)\n")
        self.lines(self.output, True, 13)

        # Identical SDK contents at a different location are distinct inputs.
        other = self.dir / "other sdk"
        for folder in ("src", "stdlib"):
            shutil.copytree(ROOT / folder, other / folder)
        self.env["EIDOS_SYSROOT"] = other.as_posix()
        stats = self.invoke(*args).stderr
        self.assertIn("build resolve ", stats)
        self.assertIn("reusedTypeFunctions=0 ", stats)
        self.assertEqual(len(list(state.rglob("*.build"))), 2)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 6)\n")
        self.lines(self.output, True, 13)

    def test_syntax_reuse_across_processes(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        stats = self.invoke(*args).stderr
        self.assertIn("sourceFiles=3 reusedFiles=0 reusedResolutions=0", stats)
        record, = (self.dir / "state").rglob("*.syntax")
        self.assertFalse(list((self.dir / "cache").rglob("*.syntax")))
        base = record.read_bytes()
        # A same-length edit must be detected even on a coarse filesystem.
        changed = self.dir / "changed.eidos"
        previous = changed.stat()
        self.edit(2)
        os.utime(changed, ns=(previous.st_atime_ns, previous.st_mtime_ns))
        self.assertEqual(changed.stat().st_size, previous.st_size)
        self.assertIn("sourceFiles=3 reusedFiles=2 reusedResolutions=2", self.invoke(*args).stderr)
        self.assertEqual(record.read_bytes(), base)
        delta = record.with_suffix(".syntax.edits")
        self.assertTrue(delta.is_file())
        self.assertEqual(self.invoke(self.output).stdout, "(24, 6)\n")
        self.edit(2, True)
        self.assertIn("reusedFiles=2", self.invoke(*args).stderr)
        self.lines(self.output, os.name == "nt", 13)

        # A damaged image cannot supply a tree or a name. Rebuild and
        # republish it, then check that a subsequent process can use it.
        content = record.read_bytes()
        record.write_bytes(content[:len(content) // 2])
        self.edit(3)
        self.assertIn("reusedFiles=0 reusedResolutions=0", self.invoke(*args).stderr)
        self.edit(4)
        self.assertIn("reusedFiles=2 reusedResolutions=2", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 8)\n")
        before = record.read_bytes()
        previous_edits = delta.read_bytes()
        self.edit(5)
        self.assertNotIn("syntax cache", self.invoke(*args, "--no-cache").stderr)
        self.assertEqual(record.read_bytes(), before)
        self.assertEqual(delta.read_bytes(), previous_edits)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 9)\n")

    def test_syntax_edits_follow_their_base(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g"]
        stable = self.dir / "stable.eidos"
        original = stable.read_text(encoding="utf-8")
        self.invoke(*args)
        record, = (self.dir / "state").rglob("*.syntax")
        base = record.read_bytes()
        self.edit(2)
        self.invoke(*args)
        delta = record.with_suffix(".syntax.edits")
        # A second file changes. Its predecessor must remain in the overlay.
        stable.write_text(original.replace("* 2", "* 3"), encoding="utf-8")
        self.assertIn("reusedFiles=2 reusedResolutions=2", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(36, 6)\n")
        self.assertEqual(record.read_bytes(), base)
        both = delta.read_bytes()
        self.edit(3)
        self.assertIn("reusedFiles=2 reusedResolutions=2", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(36, 7)\n")
        delta.write_bytes(both[:-1])
        self.edit(4)
        self.assertIn("reusedFiles=1 reusedResolutions=1", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(36, 8)\n")

        # A new declaration changes the lookup environment. Even an intact
        # overlay from the earlier generation must not populate the new one.
        stable.write_text(original + "\npub extra :: () -> i64 { () => 8 }", encoding="utf-8")
        self.assertIn("reusedFiles=2 reusedResolutions=0", self.invoke(*args).stderr)
        self.assertNotEqual(record.read_bytes(), base)
        delta.write_bytes(both)
        self.edit(5)
        self.assertIn("reusedFiles=2 reusedResolutions=3", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 9)\n")

    def test_syntax_reuse_checks_scope_and_diagnostic_order(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        self.invoke(*args)
        record, = (self.dir / "state").rglob("*.syntax")
        before = record.read_bytes()
        stable = self.dir / "stable.eidos"
        visible = stable.read_text(encoding="utf-8")

        def compare_error():
            def reject(options):
                run = subprocess.run(options, cwd=self.dir, env=self.env, capture_output=True, timeout=180)
                self.assertNotEqual(run.returncode, 0)
                return run.stderr
            self.assertEqual(reject(args), reject([*args, "--no-cache"]))
            self.assertEqual(record.read_bytes(), before)
            self.assertEqual(self.invoke(self.output).stdout, "(24, 5)\n")

        # The caller's bytes stay the same. Recheck visibility and lookup
        # before permitting any function from that file to bypass resolution.
        stable.write_text(visible.removeprefix("pub "), encoding="utf-8")
        compare_error()
        stable.write_text(visible.replace("twice", "other"), encoding="utf-8")
        compare_error()
        stable.write_text("bad :: () => ;", encoding="utf-8")
        (self.dir / "changed.eidos").write_text('unclosed :: () => "', encoding="utf-8")
        compare_error()
        stable.write_text(visible, encoding="utf-8")
        self.edit(6)
        self.assertIn("reusedFiles=2 reusedResolutions=2", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 10)\n")

    def test_syntax_replays_record_rewrites_and_tracked_helpers(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g"]
        (self.dir / "stable.eidos").write_text("""
pub Pair :: union { Pair(at: i64, total: i64) }
pub make :: i64 -> Pair { (n) => Pair { total = n + 2, at = n } }
pub pick :: Pair -> i64 { (m) => m.at }
pub view :: Pair -> i64 { (m) => pick(m) }
""", encoding="utf-8")
        source = self.dir / "main.eidos"
        body = """main :: () {
    m := Stable.make(4);
    (a, valid) := @tracked(Stable.view)(m);
    (a, valid(m with { total = 9 }), valid(m with { at = 9 }), Changed.make(4))
}
"""
        source.write_text(body, encoding="utf-8")
        self.invoke(*args)
        self.assertEqual(self.invoke(self.output).stdout, "(4, true, false, 5)\n")

        # Re-expand the tracked call against functions found in the saved file.
        source.write_text(body.replace("Stable.make(4)", "Stable.make(6)"), encoding="utf-8")
        self.assertIn("reusedFiles=2 reusedResolutions=4", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(6, true, false, 5)\n")
        self.edit(2)
        self.assertIn("reusedFiles=2 reusedResolutions=4", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(6, true, false, 6)\n")

    def test_type_rows_after_name_replacement(self):
        source = self.dir / "main.eidos"
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug", "--explain-cache"]

        def build(name, value):
            code = "kept :: () -> i64 { () => 5 }\n"
            if name:
                code += f"{name} :: () -> i64 {{ () => {value} }}\nmain :: () => kept() + {name}();\n"
            else:
                code += "main :: () => kept();\n"
            source.write_text(code, encoding="utf-8")
            stats = self.invoke(*args).stderr
            self.assertEqual(self.invoke(self.output).stdout, f"{5 + value}\n")
            counts = {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", stats)}
            return stats, counts["typeFunctions"]

        _, count = build("goneTag", 7)
        # A rename changes membership even when the table size is stable.
        stats, same = build("nextTag", 8)
        self.assertEqual(same, count)
        self.assertIn("goneTag removed declaration", stats)
        self.assertIn("nextTag new declaration", stats)
        self.assertIn("inferredTypeFunctions=2 ", stats)
        stats, smaller = build("", 0)
        self.assertEqual(smaller, count - 1)
        self.assertIn("nextTag removed declaration", stats)
        self.assertNotIn("goneTag removed declaration", stats)
        stats, restored = build("goneTag", 9)
        self.assertEqual(restored, count)
        self.assertIn("goneTag new declaration", stats)
        self.assertIn("inferredTypeFunctions=2 ", stats)

    def test_fusion_exclusions_after_body_removal(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        source = self.dir / "main.eidos"

        def build(prefix, expr, value):
            source.write_text(prefix + f"main :: () => ({expr}, Changed.make(4));\n", encoding="utf-8")
            stats = self.invoke(*args).stderr
            self.assertEqual(self.invoke(self.output).stdout, f'("{value}", 5)\n')
            return int(re.search(r"\bskippedFusionBodies=(\d+)", stats)[1])

        initial = build("", '"x"', "x")
        # Removing an idle helper must also remove its saved exclusion.
        self.assertEqual(build('label :: () => "a";\n', "label()", "a"), initial + 1)
        self.assertEqual(build("", '"y"', "y"), initial)
        # A later declaration under the same name contains a text fold.
        helper = 'label :: () => fold(fn(s, x) { Text.concat([s, x]) }, "", ["a", "b"]);\n'
        build(helper, "label()", "ab")
        build(helper, 'Text.concat([label(), "!"])', "ab!")
        self.assertEqual(build("", '"z"', "z"), initial)

    def test_fusion_exclusions_after_callee_edit(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        (self.dir / "main.eidos").write_text(
            "main :: () => Changed.apply(fn(a,b) { a + b }, 4);", encoding="utf-8")

        def build(expr, value):
            (self.dir / "changed.eidos").write_text(
                f"pub apply :: (i64 -> i64 -> i64) -> i64 -> i64 {{ (f,n) => {expr} }}", encoding="utf-8")
            stats = self.invoke(*args).stderr
            self.assertEqual(self.invoke(self.output).stdout, f"{value}\n")
            return {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", stats)}

        idle = build("f(n, n)", 8)["skippedFusionBodies"]
        # Only apply changes. Inlining its fold makes both apply and main
        # eligible for fusion, then both exclusions must return.
        for expr, value, skipped in [("fold(f, n, [n, n])", 12, idle - 2), ("f(n, n + 1)", 9, idle)]:
            counts = build(expr, value)
            self.assertEqual(counts["loweredIrModules"], 1)
            self.assertEqual(counts["saturationCandidates"] - counts["reusedSaturations"], 1)
            self.assertEqual(counts["skippedFusionBodies"], skipped)

    def test_fusion_selection_after_edits(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        changed = self.dir / "changed.eidos"
        stable = self.dir / "stable.eidos"

        def check(expected):
            stats = self.invoke(*args).stderr
            self.assertRegex(stats, r"skippedFusionBodies=[1-9]\d*\b")
            self.assertEqual(self.invoke(self.output).stdout, expected)
            plain = self.dir / ("fresh.exe" if os.name == "nt" else "fresh")
            self.invoke(self.compiler, "build", self.dir, "-o", plain, *self.options, "--debug", "--no-cache")
            self.assertEqual(self.invoke(plain).stdout, expected)
            return stats

        check("(24, 5)\n")
        # A function previously skipped by both passes now contains a pipeline.
        changed.write_text(
            "pub make :: i64 -> i64 { (n) => fold(fn(s,x){s+x},n,map(x => x+1,[1,2,3])) }",
            encoding="utf-8")
        check("(24, 13)\n")
        stable.write_text("pub twice :: i64 -> i64 { (n) => n * 3 }", encoding="utf-8")
        self.assertRegex(check("(36, 13)\n"), r"reusedSaturations=[1-9]\d*\b")
        # Neither a damaged saturation record nor its saved exclusions
        # should survive into a fresh proof.
        records = list((self.dir / "state").rglob("*.sat"))
        self.assertTrue(records)
        for record in records:
            record.write_bytes(record.read_bytes()[:-1])
        stable.write_text("pub twice :: i64 -> i64 { (n) => n * 4 }", encoding="utf-8")
        self.assertIn("reusedSaturations=0 ", check("(48, 13)\n"))
        self.edit(3)
        check("(48, 7)\n")

    def test_recursive_group_and_interface_reuse(self):
        source = self.dir / "main.eidos"
        original = """Cell :: union { Cell(value: i64) }
keep :: () -> i64 { () => 9 }
cell :: () -> i64 { () => Cell(6).value }
first :: i64 -> i64 { (0) => 1, (n) => second(n - 1) }
second :: i64 -> i64 { (0) => 2, (n) => first(n - 1) }
main :: () => (first(3), cell(), keep());
"""
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        source.write_text(original, encoding="utf-8")
        self.invoke(*args)
        self.assertEqual(self.invoke(self.output).stdout, "(2, 6, 9)\n")

        # Only second changes its body. Both members need fresh evidence
        # when the edge back to first disappears or returns.
        edited = original.replace("=> 2,", "=> 4,")
        split = edited.replace("first(n - 1)", "n + 1")
        joined = original.replace("=> 2,", "=> 5,")
        for text, value in [(edited, 4), (split, 3), (joined, 5)]:
            source.write_text(text, encoding="utf-8")
            stats = self.invoke(*args).stderr
            self.assertRegex(stats, r"reusedTypeFunctions=[1-9]\d* inferredTypeFunctions=2\b")
            self.assertEqual(self.invoke(self.output).stdout, f"({value}, 6, 9)\n")

        # A layout change must invalidate the unchanged field read. Check
        # the location and leave the last successful executable intact.
        source.write_text(joined.replace("value: i64", "value: bool"), encoding="utf-8")
        errors = []
        diagnostic_args = [arg for arg in args if arg != "--cache-stats"]
        for options in [diagnostic_args, [*diagnostic_args, "--no-cache"]]:
            run = subprocess.run(options, cwd=self.dir, env=self.env, capture_output=True, timeout=180)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn(b"[E202]", run.stderr)
            errors.append(run.stderr)
        self.assertEqual(*errors)
        self.assertEqual(self.invoke(self.output).stdout, "(5, 6, 9)\n")

        # A new private signature must also reach its unchanged caller.
        changed = joined.replace("keep :: () -> i64 { () => 9 }", "keep :: () -> bool { () => true }")
        source.write_text(changed, encoding="utf-8")
        self.assertIn("inferredTypeFunctions=2 ", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(5, 6, true)\n")

    def test_cached_types_bind_current_origin(self):
        # delta can move with its facts. The rewritten update in make needs
        # fresh type evidence at a new origin even if its tokens are equal.
        source = """Pair :: union { Pair(at: i64, total: i64) }
delta :: i64 -> i64 { (n) => n + 2 }
pub make :: i64 -> i64 {
    (n) => {
        next := Pair(n, 7) with { at += delta(n) };
        next.at
    },
}
"""
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        original = None
        for blanks, amount in [(0, 2), (2, 2), (1, 2), (1, 3), (3, 3)]:
            text = "\n" * blanks + source.replace("n + 2", f"n + {amount}")
            (self.dir / "changed.eidos").write_bytes(text.encode())
            stats = self.invoke(*args).stderr
            self.assertEqual(self.invoke(self.output).stdout, f"(24, {8 + amount})\n")
            if os.name == "nt":
                dump = self.invoke("llvm-pdbutil", "dump", "-l", self.output.with_suffix(".pdb"))
                lines = pdb_lines(dump.stdout, "changed.eidos")
            else:
                dump = self.invoke("llvm-dwarfdump", "--debug-line", self.output)
                lines = dwarf_lines(dump.stdout, "changed.eidos")
            if original is None:
                self.assertIn(5, lines)
                original = lines
            else:
                self.assertEqual(lines, {line + blanks for line in original})
                self.assertIn("inferredTypeFunctions=1 ", stats)
                self.assertIn("compiledModules=1 ", stats)

    def test_large_analysis_and_debug_images_advance_together(self):
        # Exercise both cache writers. Keep most exports unreachable
        # so that the native test stays small while inference sees all 2048.
        manifest = (self.dir / "Eidos.toml").read_text(encoding="utf-8")
        for i in range(64):
            manifest += f'M{i} = "m{i}.eidos"\n'
            source = ["step0 :: i64 -> i64 { (n) => n + 1 }"]
            for j in range(1, 32):
                prefix = "pub " if j == 31 else ""
                source.append(f"{prefix}step{j} :: i64 -> i64 {{ (n) => step{j-1}(n) + 1 }}")
            (self.dir / f"m{i}.eidos").write_text("\n".join(source), encoding="utf-8")
        (self.dir / "Eidos.toml").write_text(manifest, encoding="utf-8")
        call = " + ".join(f"M{i}.step31(0)" for i in [*range(7), 63])
        (self.dir / "main.eidos").write_text(
            f"main :: () => Stable.twice(Changed.make({call}));", encoding="utf-8")
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        for value in (1, 2, 3):
            self.edit(value)
            stats = self.invoke(*args).stderr
            counts = {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", stats)}
            self.assertGreaterEqual(counts["typeFunctions"], 2048)
            self.assertGreaterEqual(counts["irModules"], 64)
            self.assertEqual(self.invoke(self.output).stdout, f"{2 * (256 + value)}\n")
            if value > 1:
                self.assertEqual(counts["inferredTypeFunctions"], 1, stats)
                self.assertEqual(counts["reusedIrChecks"], counts["irModules"] - 1, stats)
                self.assertEqual(counts["reusedInstances"], counts["plannedInstances"] - 1, stats)
                self.assertEqual(counts["generatedLlvmFunctions"], 1, stats)
                self.assertEqual(counts["compiledModules"], 1, stats)
        self.assertIn("LLVM cache hit", self.invoke(*args).stderr)

        # A large build may encode analysis records during linking. A failed
        # link must leave both generations available, including their proofs.
        def records():
            return {p: p.read_bytes() for p in (self.dir / "state").rglob("*.build*") if p.is_file()}

        before = records()
        self.assertEqual(sum(p.suffix == ".types" for p in before), 2)
        self.edit(4)
        linker = "LLD_LINK" if os.name == "nt" else "LD_LLD"
        env = {**self.env, linker: str(self.dir / "missing linker")}
        failed = subprocess.run([*args, "--timings"], cwd=self.dir, env=env, capture_output=True, timeout=180)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn(b"build objects ", failed.stderr)
        self.assertIn(b"missing linker", failed.stderr)
        self.assertEqual(records(), before)
        self.assertEqual(self.invoke(self.output).stdout, "518\n")
        stats = self.invoke(*args).stderr
        self.assertIn("inferredTypeFunctions=1 ", stats)
        self.assertIn("compiledModules=1 ", stats)
        self.assertEqual(self.invoke(self.output).stdout, "520\n")

        # Change a reachable body near the opposite end of the ordered
        # inputs. A split scan must compare it with the matching old row.
        last = self.dir / "m63.eidos"
        last.write_text(last.read_text(encoding="utf-8").replace("step30(n) + 1", "step30(n) + 3"),
                        encoding="utf-8")
        stats = self.invoke(*args).stderr
        self.assertIn("generatedLlvmFunctions=1 ", stats)
        self.assertIn("compiledModules=1 ", stats)
        self.assertEqual(self.invoke(self.output).stdout, "524\n")

    def test_failed_ir_write_keeps_independent_types(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        self.invoke(*args)
        first, = (self.dir / "state").rglob("*.ir")
        self.edit(2)
        self.invoke(*args)

        # Block replacement of the first generation, then restore its stale
        # but valid IR. The new type record must not certify those bytes.
        saved = first.with_suffix(".saved")
        first.rename(saved)
        first.mkdir()
        self.edit(3)
        self.invoke(*args)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 7)\n")
        first.rmdir()
        saved.rename(first)
        for value, certified in ((4, False), (5, True)):
            self.edit(value)
            stats = self.invoke(*args).stderr
            self.assertIn("inferredTypeFunctions=1 ", stats)
            checks = int(re.search(r"reusedIrChecks=(\d+)", stats)[1])
            self.assertEqual(checks > 0, certified, stats)
            self.assertEqual(self.invoke(self.output).stdout, f"(24, {value + 4})\n")

    def test_corrupt_object(self):
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        self.assertIn("LLVM cache miss", self.invoke(*args).stderr)
        objects = list((self.dir / "cache").glob("*.artifact"))
        self.assertGreater(len(objects), 1)
        broken = min(objects, key=lambda obj: obj.stat().st_size)
        broken.write_bytes(b"truncated")
        rebuilt = self.invoke(*args)
        self.assertRegex(rebuilt.stderr, r"reusedModules=[1-9]\d* compiledModules=1\b")
        self.assertGreater(broken.stat().st_size, 32)
        self.lines(self.output, os.name == "nt", 1)
        self.assertIn("LLVM cache hit", self.invoke(*args).stderr)
        self.assertEqual(self.invoke(self.output).stdout, "(24, 5)\n")

    def test_debug_archive_replay_and_corrupt_unit(self):
        # Cross the separate-archive threshold and require fresh locations
        # in only one group. A damaged unit must not supply stub bodies.
        manifest = '[package]\nname = "parts"\nversion = "0.1.0"\nentry = "main.eidos"\n[modules]\n'
        manifest += "".join(f'M{i} = "m{i}.eidos"\n' for i in range(8))
        (self.dir / "Eidos.toml").write_text(manifest, encoding="utf-8")
        main = " + ".join(f"M{i}.step31(1)" for i in range(8))
        (self.dir / "main.eidos").write_text(f"main :: () => {main};", encoding="utf-8")

        def module(i, value, offset=0):
            # The rebuilt group still needs M2's declaration. Its definition
            # and line table belong to a verified object restored separately.
            arg = "M2.step31(n)" if i == 3 else "n"
            source = "\n" * offset + f"step0 :: i64 -> i64 {{ (n) => {arg} + {value} }}\n"
            for k in range(1, 32):
                visibility = "pub " if k == 31 else ""
                source += f"{visibility}step{k} :: i64 -> i64 {{ (n) => step{k-1}(n) + {i+1} }}\n"
            (self.dir / f"m{i}.eidos").write_text(source, encoding="utf-8")

        for i in range(8):
            module(i, 1)
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        for value, offset, reused in [(1, 0, 0), (2, 0, 256), (2, 12, 257), (3, 14, 0),
                                      (4, 20, 256), (5, 24, 256)]:
            module(3, value, offset)
            if value == 3:
                parts = list((self.dir / "state").rglob("*.llvm.unit.*"))
                self.assertTrue(parts)
                for part in parts:
                    part.write_bytes(b"truncated")
            if value == 5:
                # The advisory index still predicts only one missing unit.
                # A failed checksum must discard that reduced LLVM input.
                objects = list((self.dir / "cache").rglob("*.artifact"))
                self.assertTrue(objects)
                for obj in objects:
                    obj.write_bytes(b"truncated")
            stats = self.invoke(*args).stderr
            if value == 5:
                self.assertIn("reusedModules=0", stats)
            self.assertIn(f"llvmFunctions=257 reusedLlvmFunctions={reused} generatedLlvmFunctions={257-reused}", stats)
            self.assertEqual(self.invoke(self.output).stdout, f"{1225 + value}\n")
            if offset:
                if os.name == "nt":
                    dump = self.invoke("llvm-pdbutil", "dump", "-l", self.output.with_suffix(".pdb"))
                    read = pdb_lines
                else:
                    self.invoke("llvm-dwarfdump", "--verify", self.output)
                    dump = self.invoke("llvm-dwarfdump", "--debug-line", self.output)
                    read = dwarf_lines
                lines = read(dump.stdout, "m3.eidos")
                self.assertTrue(lines)
                self.assertGreater(min(lines), offset)
                self.assertIn(32, read(dump.stdout, "m2.eidos"))

    def test_scope_page_overflow(self):
        # Changed precedes Stable in emission order. Growing past one page
        # shifts later metadata operands, so the old attachments cannot be used.
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        for count, hits in [(1, 0), (90, 0), (2, 0), (3, 2)]:
            expression = "n" + " + n" * count
            (self.dir / "changed.eidos").write_text(
                f"pub make :: i64 -> i64 {{ (n) => {expression} }}", encoding="utf-8")
            stats = self.invoke(*args).stderr
            self.assertIn(f"llvmFunctions=3 reusedLlvmFunctions={hits} generatedLlvmFunctions={3-hits}", stats)
            self.lines(self.output, os.name == "nt", 1)
            self.assertEqual(self.invoke(self.output).stdout, f"(24, {4 * (count + 1)})\n")

    def test_instruction_locations_across_pages(self):
        # Only the last operator moves. The enclosing function, bindings
        # and every instruction keep their original byte offsets.
        target = "x86_64-unknown-linux-gnu"
        if not (self.runtime / "objects" / target / "standalone").is_dir():
            self.skipTest("no Linux runtime in this SDK")
        output = self.dir / "cross"
        args = [self.compiler, "build", self.dir, "-o", output, *self.options, "-g", "--target", target]
        for gap, column in [("    ", None), ("\n   ", 4), (" \n  ", 3)]:
            expression = "n" + " + n" * 75 + gap + "+ n"
            (self.dir / "changed.eidos").write_bytes(
                f"pub make :: i64 -> i64 {{ (n) => {expression} }}".encode())
            stats = self.invoke(*args).stderr
            if column is not None:
                self.assertRegex(stats, r"reusedModules=[1-9]\d* compiledModules=1\b")
                self.assertIn("reusedLlvmFunctions=3 generatedLlvmFunctions=0", stats)
            self.invoke("llvm-dwarfdump", "--verify", output)
            dump = self.invoke("llvm-dwarfdump", "--debug-line", output).stdout
            points = dwarf_points(dump, "changed.eidos")
            self.assertIn(1, {line for line, _ in points})
            self.assertEqual({p for p in points if p[0] != 1}, {(2, column)} if column else set())

    def test_indirect_calls_with_simd(self):
        src = """vector :: i32 -> Array(i32) {
    (n) => {
        v: Simd(i32, 4) = splat(n);
        lanes(v + splat(3))
    },
}
main :: () {
    calls := [Stable.twice, Changed.make];
    chosen := calls.at(size(args())) orelse Stable.twice;
    (chosen(4), vector(4))
}"""
        (self.dir / "main.eidos").write_text(src, encoding="utf-8")
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        for value, moved, hits in [(1, False, 0), (2, False, 3), (2, True, 4)]:
            self.edit(value, moved)
            stats = self.invoke(*args).stderr
            self.assertIn(f"llvmFunctions=4 reusedLlvmFunctions={hits} generatedLlvmFunctions={4-hits}", stats)
            self.assertEqual(self.invoke(self.output).stdout, "(8, [7, 7, 7, 7])\n")
            self.assertEqual(self.invoke(self.output, "next").stdout, f"({4 + value}, [7, 7, 7, 7])\n")

    def test_cached_callback_worker(self):
        # The recursive consumer is in another module. Its lifted worker
        # depends on both the consumer and the caller's captured values.
        args = [self.compiler, "build", self.dir, "-o", self.output, *self.options, "--debug"]
        before = set()
        for factor, offset, scale, base, hit in [
                (2, 0, 2, 0, False), (3, 0, 2, 0, True), (3, 6, 2, 0, False),
                (3, 6, 3, 0, False), (3, 6, 3, 2, False), (4, 6, 3, 2, True)]:
            consumer = """pub applySteps :: (i64 -> i64) -> i64 -> i64 {
    (f,0) => f(%d),
    (f,n) => f(n) + applySteps(f,n-1),
}
pub twice :: i64 -> i64 { (n) => n * %d }""" % (base, factor)
            caller = "\n" * offset + """pub make :: i64 -> i64 {
    (start) => {
        inside := start * %d;
        Stable.applySteps(x => x + inside, start)
    },
}""" % scale
            (self.dir / "stable.eidos").write_text(consumer, encoding="utf-8")
            (self.dir / "changed.eidos").write_text(caller, encoding="utf-8")
            stats = self.invoke(*args).stderr
            counts = re.search(r"closureCandidates=(\d+) reusedClosures=(\d+)", stats)
            self.assertIsNotNone(counts, stats)
            total, reused = map(int, counts.groups())
            self.assertGreater(total, 0)
            self.assertEqual(total == reused, hit, stats)
            if os.name == "nt":
                dump = self.invoke("llvm-pdbutil", "dump", "-l", self.output.with_suffix(".pdb"))
                lines = pdb_lines(dump.stdout, "changed.eidos")
            else:
                dump = self.invoke("llvm-dwarfdump", "--debug-line", self.output)
                lines = dwarf_lines(dump.stdout, "changed.eidos")
            if not before:
                self.assertTrue(lines)
                before = lines
            self.assertEqual(lines, {n + offset for n in before})
            self.assertEqual(self.invoke(self.output).stdout, f"({12 * factor}, {10 + 20 * scale + base})\n")

    def test_shared_debug_type(self):
        # Both modules use this type. Only Stable changes, and the field
        # rename keeps its layout and every source byte offset the same.
        (self.dir / "changed.eidos").write_text(
            "Alias :: alias Stable.Pair;\n"
            "pub make :: i64 -> i64 { (n) => {\n"
            "    x: Alias = Stable.Pair(n, 3);\n"
            "    x.other + n\n} }\n", encoding="utf-8")
        for field, old in [("first", "start"), ("start", "first")]:
            (self.dir / "stable.eidos").write_text(
                f"pub Pair :: union {{ Pair({field}: i64, other: i64) }}\n"
                "pub twice :: i64 -> i64 { (n) => {\n"
                "    x := Pair(n, n);\n"
                f"    x.{field} + x.other\n}} }}\n", encoding="utf-8")
            result = self.invoke(self.compiler, "build", self.dir, "-o", self.output, *self.options, "-g")
            if field == "start":
                self.assertRegex(result.stderr, r"reusedModules=[1-9]\d* compiledModules=2\b")
            if os.name == "nt":
                types = self.invoke("llvm-pdbutil", "dump", "-types", self.output.with_suffix(".pdb"))
                members = re.findall(r"LF_MEMBER \[name = .(\w+).,", types.stdout)
            else:
                types = self.invoke("llvm-dwarfdump", "--debug-info", self.output)
                members = re.findall(r'DW_AT_name\s+\("(\w+)"\)', types.stdout)
            self.assertIn(field, members)
            self.assertNotIn(old, members)
            self.assertEqual(self.invoke(self.output).stdout, "(24, 7)\n")

    @unittest.skipUnless(os.name == "nt", "native test already covers DWARF")
    def test_linux_dwarf(self):
        target = "x86_64-unknown-linux-gnu"
        if not (self.runtime / "objects" / target / "standalone").is_dir():
            self.skipTest("no Linux runtime in this SDK")
        self.exercise(target)

    def test_derived_positions_use_caller(self):
        source = self.dir / "main.eidos"
        body = b"""@derive(Serialize)
Packet :: union {
    Packet(
        x: i32,
        y: i32
    )
}
main :: () => (Stable.twice(12), serialize(Packet(1, 2)));
"""
        source.write_bytes(b"  " + body)
        llvm = self.dir / "derived.ll"
        self.invoke(self.compiler, "build", self.dir, "--offline", "--no-cache",
                    "--debug", "--emit", "llvm", "-o", llvm)
        ir = llvm.read_text(encoding="utf-8")
        # Quoted names use the derive site. Syntax.atField keeps each field's own span.
        impl = re.search(r'^(!\d+) = distinct !DISubprogram\(name: "#impl\.Serialize\(Packet\)\.serialize",'
                         r'.*?file: (!\d+), line: 1,', ir, re.M)
        self.assertIsNotNone(impl)
        scope, file_id = impl.groups()
        self.assertIn(f'{file_id} = !DIFile(filename: "main.eidos",', ir)
        points = re.findall(rf"!DILocation\(line: (\d+), column: (\d+), scope: {scope}\)", ir)
        self.assertEqual({(int(line), int(col)) for line, col in points}, {(1, 3), (4, 9), (5, 9)})

        # Move all lines without changing token offsets, then relink from the cache.
        for offset, phase in [(0, "miss"), (2, "partial"), (2, "hit")]:
            with self.subTest(phase=phase):
                if phase == "partial":
                    source.write_bytes(b"\n\n" + body)
                self.output.unlink(missing_ok=True)
                self.output.with_suffix(".pdb").unlink(missing_ok=True)
                stats = self.invoke(self.compiler, "build", self.dir, "-o", self.output,
                                    *self.options, "--debug").stderr
                self.assertIn("LLVM cache " + phase, stats)
                if os.name == "nt":
                    info = self.invoke("llvm-pdbutil", "dump", "-l", self.output.with_suffix(".pdb"))
                    lines = pdb_lines(info.stdout, source.name)
                else:
                    info = self.invoke("llvm-dwarfdump", "--debug-line", self.output)
                    lines = dwarf_lines(info.stdout, source.name)
                self.assertEqual(lines, {offset + line for line in (1, 4, 5, 8)})

    def test_resident_sparse_replay_after_checks_and_errors(self):
        chain = self.reachable_chain()
        stable = self.dir / "stable.eidos"
        module = self.dir / "changed.eidos"
        stable.write_bytes((" " + "\n".join(chain)).encode())
        log = self.dir / "service.log"

        def edit(value, name="original", prefix="  ", closures=False):
            expression = f"{name} + {value}"
            if closures:
                expression = ("{ choices: Array(i64 -> i64) = [x => x + " + name + f" + {value}, "
                              "x => x * " + name + "]; chosen := choices.at(0) orelse (x => x); "
                              "chosen(" + name + ") }")
            module.write_bytes((prefix + "pub make :: i64 -> i64 { (" + name + ") => " + expression + " }").encode())

        def remove_output():
            self.output.unlink(missing_ok=True)
            self.output.with_suffix(".pdb").unlink(missing_ok=True)

        def info():
            if os.name == "nt":
                pdb = self.output.with_suffix(".pdb")
                lines = self.invoke("llvm-pdbutil", "dump", "-l", pdb).stdout
                symbols = self.invoke("llvm-pdbutil", "dump", "-symbols", pdb).stdout
                read = pdb_lines
            else:
                self.invoke("llvm-dwarfdump", "--verify", self.output)
                lines = self.invoke("llvm-dwarfdump", "--debug-line", self.output).stdout
                symbols = self.invoke("llvm-dwarfdump", "--debug-info", self.output).stdout
                read = dwarf_points
            return ([read(lines, name + ".eidos") for name in ("stable", "changed", "main")],
                    {name for name in ("original", "replaced") if name in symbols})

        with log.open("wb") as errors, subprocess.Popen(
                [self.compiler, "serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=errors, cwd=self.dir, env=self.env) as server:
            timer = threading.Timer(240, server.kill)
            timer.start()
            number = 0

            def ask(method="eidos/build", flags=("-g",), status=0, keep=False):
                nonlocal number
                number += 1
                params = {"path": str(self.dir), "args": ["--offline"]}
                if method == "eidos/build":
                    if not keep:
                        remove_output()
                    params.update(output=str(self.output), args=[*self.options, "--timings", *flags])
                request = {"jsonrpc": "2.0", "id": number, "method": method, "params": params}
                offset = log.stat().st_size
                server.stdin.write((json.dumps(request) + "\n").encode())
                server.stdin.flush()
                response = json.loads(server.stdout.readline())
                self.assertEqual(response.get("id"), number)
                self.assertEqual(response.get("result", {}).get("status"), status, response)
                if status:
                    self.assertIn("E202", str(response))
                    self.assertNotIn("output", response["result"])
                    if not keep:
                        self.assertFalse(self.output.exists())
                        self.assertFalse(self.output.with_suffix(".pdb").exists())
                return log.read_bytes()[offset:].decode(errors="replace")

            def build(value, name, line, changed=None, flag="-g", cold=False):
                stats = ask(flags=(flag,))
                self.assertNotIn("closure cache candidates=", stats)
                match = re.search(r"plannedInstances=(\d+) reusedInstances=(\d+)", stats)
                self.assertIsNotNone(match, stats)
                total, reused = map(int, match.groups())
                self.assertGreaterEqual(total, 259)
                if changed is None:
                    self.assertEqual(reused, 0, stats)
                else:
                    self.assertIn("build nativeReplay ", stats)
                    self.assertEqual(reused, total - changed, stats)
                expected = f"(268, {value})\n"
                self.assertEqual(self.invoke(self.output).stdout, expected)
                rows, names = info()
                self.assertEqual(names, {name})
                self.assertEqual({p if os.name == "nt" else p[0] for p in rows[1]}, {line})
                self.assertTrue(rows[0] and rows[2])
                if cold:
                    # Avoid reading either the resident state or the persisted plan.
                    remove_output()
                    self.invoke(self.compiler, "build", self.dir, "-o", self.output, "--offline",
                                "--standalone", "--entry-only", "--no-cache", "-g")
                    self.assertEqual(self.invoke(self.output).stdout, expected)
                    self.assertEqual(info(), (rows, names))

            try:
                edit(1)
                build(5, "original", 1)
                edit(2)
                build(6, "original", 1, 1, "--debug")
                edit(2, prefix="\n\n")
                build(6, "original", 3, 0)
                # Both edits preserve byte offsets. The failed build must not
                # discard the pending changes to the successful revision.
                stable.write_bytes(("\n" + "\n".join(chain)).encode())
                ask("eidos/check")
                edit(2, "replaced", "\n\n")
                ask("eidos/check")
                edit('"bad"', "replaced", "\n\n")
                previous = {f: f.read_bytes() for f in (self.output, self.output.with_suffix(".pdb"))
                            if f.exists()}
                ask(status=1, keep=True)
                for path, content in previous.items():
                    self.assertEqual(path.read_bytes(), content)
                ask(status=1)
                edit(3, "replaced", "\n\n")
                build(7, "replaced", 3, 1, cold=True)
                edit(4, "replaced", "\n\n")
                ask(flags=())
                self.assertEqual(self.invoke(self.output).stdout, "(268, 8)\n")
                edit(5, "replaced", "\n\n")
                build(9, "replaced", 3, 1)
                edit(1, "replaced", closures=True)
                build(9, "replaced", 1)
                edit(2, "replaced", closures=True)
                build(10, "replaced", 1, 2, cold=True)
                plans = list((self.dir / "state").rglob("*.llvm.plan"))
                self.assertTrue(plans)
                for path in plans:
                    path.write_bytes(b"truncated")
                edit(3, "replaced", closures=True)
                build(11, "replaced", 1)
                edit(7)
                build(11, "original", 1, cold=True)
                server.stdin.close()
                self.assertEqual(server.wait(timeout=30), 0)
            finally:
                timer.cancel()
                if server.poll() is None:
                    server.kill()

    def test_resident_locations(self):
        request = {"jsonrpc": "2.0", "method": "eidos/build", "params": {
            "path": str(self.dir), "output": str(self.output), "args": [*self.options, "-g"],
        }}
        with tempfile.TemporaryFile() as errors, subprocess.Popen(
                [self.compiler, "serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=errors, cwd=self.dir, env=self.env) as server:
            timeout = threading.Timer(180, server.kill)
            timeout.start()
            try:
                for i, line in enumerate([1, 13, 1]):
                    self.edit(1, line == 13)
                    request["id"] = i
                    server.stdin.write((json.dumps(request) + "\n").encode())
                    server.stdin.flush()
                    response = json.loads(server.stdout.readline())
                    self.assertEqual(response.get("result", {}).get("status"), 0, response)
                    self.lines(self.output, os.name == "nt", line)
                server.stdin.close()
                self.assertEqual(server.wait(timeout=30), 0)
                errors.seek(0)
                stats = errors.read()
                self.assertIn(b"LLVM cache partial", stats)
                self.assertIn(b"LLVM cache hit", stats)
                self.assertNotIn(b"closure cache candidates=", stats)
            finally:
                timeout.cancel()
                if server.poll() is None:
                    server.kill()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    DebugIncrementalTest.compiler = cli.compiler.resolve(strict=True)
    DebugIncrementalTest.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
