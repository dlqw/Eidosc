"""Compare resident check records with a clean compiler process after each edit."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import unittest


ROOT = Path(__file__).resolve().parents[2]


class IncrementalCertificates(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="eidos certificates ")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.cache = self.root / "resident"
        self.source = self.root / "example.eidos"
        self.args = [self.compiler, "check", self.source, "--offline", "--incremental", "--cache-dir"]
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT))

    def record(self, cache):
        files = list(cache.glob("*.inputs"))
        self.assertEqual(len(files), 1)
        return hashlib.sha256(files[0].read_bytes()).digest()

    def once(self, cache):
        result = subprocess.run([*self.args, cache], input=b"\n", capture_output=True,
                                cwd=self.root, env=self.env, timeout=120)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def sequence(self, cases):
        with subprocess.Popen([*self.args, self.cache], cwd=self.root, env=self.env,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            timer = threading.Timer(180, proc.kill)
            timer.start()
            try:
                last = None
                for i, (text, status) in enumerate(cases):
                    self.source.write_bytes(text.encode())
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    reply = json.loads(proc.stdout.readline())
                    fresh = self.root / f"check{i}"
                    cold = self.once(fresh)
                    self.assertEqual(cold["status"], status, cold)
                    self.assertEqual(reply["status"], status, reply)
                    self.assertEqual(reply["diagnostics"], cold["diagnostics"])
                    if status:
                        self.assertEqual(reply["cache"], "error")
                        self.assertEqual(self.record(self.cache), last)
                    elif cold["diagnostics"]:
                        self.assertIn("[W103]", "\n".join(reply["diagnostics"]))
                        self.assertEqual(self.record(self.cache), last)
                    else:
                        # The first edit in each sequence preserves the interface.
                        # Later declaration changes may invalidate the full snapshot.
                        if i < 2:
                            self.assertEqual(reply["cache"], "partial" if i else "miss", reply)
                        last = self.record(self.cache)
                        self.assertEqual(last, self.record(fresh), f"dependency record after edit {i}")
                proc.stdin.close()
                self.assertEqual(proc.wait(timeout=15), 0)
            finally:
                timer.cancel()
                if proc.poll() is None:
                    proc.kill()

    def test_retarget_and_restore_after_error(self):
        original = (
            "main :: () => kept() + middle();\n"
            "kept :: () -> i32 { () => 17 }\n"
            "middle :: () => left();\n"
            "pub left :: () -> i32 { () => 11 }\n"
            "pub rght :: () -> i32 { () => 23 }\n"
        )
        retarget = original.replace("left()", "rght()")
        switched = retarget.replace("left :: () -> i32 { () => 11", "left :: () -> bool { () => true")
        self.sequence([
            (original, 0),
            (original.replace("11", "12"), 0),
            (retarget, 0),
            (switched, 0),
            (switched.replace("rght()", "left()"), 1),
            (switched.replace("23", "24"), 0),
            (switched.replace("rght()", "gone()"), 1),
            (original, 0),
        ])
        # The disk check runs without the resident compiler or its IR.
        self.source.write_text(original.replace("left :: () -> i32 { () => 11",
                                                "left :: () -> bool { () => true"), encoding="utf-8")
        replay = self.once(self.cache)
        cold = self.once(self.root / "last")
        self.assertEqual(replay["status"], 1, replay)
        self.assertEqual(replay["diagnostics"], cold["diagnostics"])

    def test_warnings_follow_source_positions(self):
        first = "id :: (x) => x;\nmain :: () => id(11);\n"
        warning = first.replace("id(11)", "match { (_) => 4, (true) => 2, }(true)")
        self.sequence([
            (first, 0),
            (first.replace("11", "22"), 0),
            (warning, 0),
            ("\n" + warning, 0),
            (first.replace("11", "33"), 0),
        ])

    def test_shape_edits_and_declaration_order(self):
        shape = "Pair :: union { Pair(value: i32, other: i32) }\n"
        call = "main :: () => read(Pair(10, 12));\n"
        read = "read :: Pair -> i32 { (p) => p.value }\n"
        new = shape.replace("value", "first")
        self.sequence([
            (shape + call + read, 0),
            (shape + call + read.replace("value", "other"), 0),
            (new + call + read, 1),
            (new + call + read.replace("value", "first"), 0),
            (new + read.replace("value", "first") + call, 0),
            (new + read.replace("value", "first") + call.replace("12", "13"), 0),
        ])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    cli, remaining = parser.parse_known_args()
    IncrementalCertificates.compiler = cli.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
