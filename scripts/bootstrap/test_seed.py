"""Negative controls for the bootstrap oracle. No compiler rebuild required."""
import copy
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import seed


class SeedTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.manifest = {
            "format": 1, "flags": seed.FLAGS, "host": "test",
            "tools": {"CLANG": "toolchain"},
        }
        for name in (seed.BINARY, "source/src/main.rs", "objects/test/standalone/eidos_format.o"):
            path = self.folder / name
            path.parent.mkdir(parents=True)
            path.write_bytes(b"test")
        self.expected = {
            "integer": {"exit": 0, "stdout": "17\n", "stderr": ""},
            "type-error": {"exit": 1, "stdout": "", "line": 1, "column": 15,
                           "stderr": "type-error.eidos:1:15 [E202]", "code": "E202"},
        }
        seed.save(self.folder / "results.json", self.expected)
        self.manifest["files"] = seed.inventory(self.folder)
        seed.save(self.folder / "manifest.json", self.manifest)

    def test_wrong_result_or_diagnostic_is_detected(self):
        with patch.object(seed, "tools", return_value=self.manifest["tools"]):
            with patch.object(seed, "replay", return_value=self.expected):
                seed.verify(self.folder)
            for case, field, value in [
                ("integer", "stdout", "18\n"), ("integer", "stderr", "unexpected"),
                ("integer", "exit", 17), ("type-error", "line", 2),
                ("type-error", "column", 16), ("type-error", "code", "E001"),
                ("type-error", "stderr", "type-error.eidos:1:16 [E202]"),
            ]:
                changed = copy.deepcopy(self.expected)
                changed[case][field] = value
                with self.subTest(case=case, field=field), \
                     patch.object(seed, "replay", return_value=changed), \
                     self.assertRaisesRegex(ValueError, "compiler results"):
                    seed.verify(self.folder)

    def test_modified_seed_inputs_are_rejected_before_execution(self):
        for name in self.manifest["files"]:
            path = self.folder / name
            original = path.read_bytes()
            path.write_bytes(original + b"!")
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "seed integrity"):
                seed.verify(self.folder)
            path.write_bytes(original)

    def test_mismatched_tools_are_rejected(self):
        with patch.object(seed, "tools", return_value={"CLANG": "other"}), \
             self.assertRaisesRegex(ValueError, "toolchain"):
            seed.verify(self.folder)

    def test_capture_never_overwrites_a_seed(self):
        with self.assertRaisesRegex(ValueError, "refusing to replace"):
            seed.capture(self.folder)
        self.assertEqual(json.loads((self.folder / "manifest.json").read_bytes()), self.manifest)


if __name__ == "__main__":
    unittest.main()
