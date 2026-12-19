"""Negative controls for guest transfer and the cross-platform release checks."""
import base64
import gzip
import hashlib
import io
from pathlib import Path
import tempfile
import unittest

import accept
import linux
import linux_cases
import selfhost
from seed import BINARY, CASES, inventory, require_equal, save


class AcceptanceTests(unittest.TestCase):
    def test_sdk_seed_requires_matching_host_and_intact_files(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            compiler = root / BINARY
            compiler.parent.mkdir()
            compiler.write_bytes(b"compiler")
            files = inventory(root)

            def manifest(host):
                save(root / "manifest.json", dict(format=1, host=host, files=files))

            manifest("aarch64-unknown-linux-gnu")
            with self.assertRaisesRegex(ValueError, "SDK host"):
                selfhost.sdk_compiler(root)
            manifest(selfhost.WINDOWS)
            self.assertEqual(selfhost.sdk_compiler(root), (compiler, files[BINARY]))
            compiler.write_bytes(b"modified")
            with self.assertRaisesRegex(ValueError, "SDK integrity"):
                selfhost.sdk_compiler(root)
            compiler.unlink()
            files.clear()
            manifest(selfhost.WINDOWS)
            with self.assertRaisesRegex(ValueError, "SDK is missing"):
                selfhost.sdk_compiler(root)

    def test_reject_untrusted_initrd_paths(self):
        fs = linux.Initramfs(io.BytesIO())
        fs.add("seed/eidosc", b"one", 0o100755)
        for path in ("seed/eidosc", "../file", "/outside", "source/../../other", "."):
            with self.subTest(path=path), self.assertRaises(ValueError):
                fs.add(path, b"two")

    def test_validate_serial_payload_before_writing(self):
        image = b"\0binary\n\xff"
        checksum = hashlib.sha256(image).hexdigest().encode()
        raw = base64.b64encode(gzip.compress(image))
        log = checksum + b"  /cell/work/eidosc\nBEGIN eidosc\n" + raw + b"\nEND eidosc\n"
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            for bad in (log[:-1], log + log, log.replace(raw, base64.b64encode(gzip.compress(b"bad"))),
                        log.replace(checksum, b"0" * 64)):
                with self.assertRaises(ValueError):
                    linux.extract(bad, folder, "eidosc")
                self.assertFalse((folder / "eidosc").exists())
            linux.extract(log, folder, "eidosc")
            self.assertEqual((folder / "eidosc").read_bytes(), image)
            with self.assertRaises(FileExistsError):
                linux.extract(log, folder, "eidosc")

    def test_missing_or_duplicate_observations_fail(self):
        names = ["runtime", "type-error", "effect-error", "invalid-args", "changed", "broken", "services"]
        names.extend(k + "." + field for k in CASES for field in ("types", "ir", "binary", "stdout"))
        rows = [f"RESULT {name} {'a' * 64}\n".encode() for name in names]
        self.assertEqual(set(linux.results(b"".join(rows))), set(names))
        for log in (rows[1:], rows + [rows[0]], rows + [b"RESULT extra " + b"b" * 64 + b"\n"]):
            with self.assertRaisesRegex(ValueError, "observations"):
                linux.results(b"".join(log))

    def test_different_ir_or_type_cannot_pass_by_matching_stdout(self):
        local = {k: dict(types="i32", ir="body", run=dict(stdout="42")) for k in CASES}
        guest = {k + "." + field: accept.sha(value) for k in CASES
                 for field, value in [("types", "i32"), ("ir", "body"), ("stdout", "42")]}
        accept.cross_check(local, guest)
        for k in guest:
            with self.subTest(field=k), self.assertRaisesRegex(ValueError, "cross-platform"):
                accept.cross_check(local, {**guest, k: accept.sha("other")})

    def test_shards_preserve_inputs_and_io_order(self):
        reference = linux_cases.cases()
        for jobs in range(1, 9):
            groups = linux_cases.groups(jobs)
            combined = [case for group in groups for case in group]
            self.assertCountEqual(combined, reference.keys())
            readers = next(group for group in groups if "tests/fixtures/stream" in group)
            self.assertLess(list(readers).index("tests/fixtures/bytes"),
                            list(readers).index("tests/fixtures/stream"))

    def test_diagnostics_on_scalar_and_missing_values(self):
        for expected, received in [("a", "b"), (None, ""), ({"input": None}, {}), (1, [1])]:
            with self.assertRaisesRegex(ValueError, "input"):
                require_equal("input", expected, received)


if __name__ == "__main__":
    unittest.main()
