"""File timestamps and exact binary encoding on each supported execution path."""
import argparse
import json
import os
from pathlib import Path
import struct
import unittest

import test_maintenance
from test_maintenance import ROOT


class Interfaces(unittest.TestCase):
    setUp = test_maintenance.Maintenance.setUp
    invoke = test_maintenance.Maintenance.invoke
    source_text = test_maintenance.Maintenance.source_text

    def compare(self, fixture, expected):
        source = ROOT / "tests/fixtures" / (fixture + ".eidos")
        self.assertEqual(self.invoke("interpret", source, "--offline"), (expected + "\n", ""))
        for backend in ("llvm", "rust"):
            with self.subTest(backend=backend):
                flags = ["--standalone"] if backend == "llvm" else []
                self.assertEqual(self.invoke("run", source, "--backend", backend, "--offline",
                                             "--no-cache", *flags), (expected + "\n", ""))

    def test_metadata(self):
        path = self.root / "input file.c"
        path.write_bytes(b"abc")
        os.utime(path, ns=(-876543300, -876543300))
        seconds, nanos = divmod(path.stat().st_mtime_ns, 10**9)
        self.assertEqual((seconds, nanos), (-1, 123456700))
        link = self.root / "link.c"
        try:
            link.symlink_to(path.name)
        except OSError as exc:
            if getattr(exc, "winerror", None) != 1314:
                raise
            link.hardlink_to(path)
        kind = str(link.is_symlink()).lower()
        stamp = "Ok(Timestamp(-1, 123456700))"
        self.compare("file_metadata", f"(Ok((3, -1, 123456700, true, false, false)), {stamp}, "
                     f"Ok(true), Ok({kind}), {stamp}, Err(NotFound), Err(InvalidPath), Err(InvalidPath))")
        path.unlink()
        if link.is_symlink():
            self.assertEqual(self.invoke("interpret", ROOT / "tests/fixtures/file_metadata.eidos"),
                             ("(Err(NotFound), Err(NotFound), Ok(true), Ok(true), Err(NotFound), "
                              "Err(NotFound), Err(InvalidPath), Err(InvalidPath))\n", ""))

    def test_time_switch(self):
        for name, seconds in [("header.h", 0), ("actual file.c", 946684800)]:
            path = self.root / name
            path.write_bytes(b"")
            os.utime(path, (seconds, seconds))
        source = self.source_text("""main :: () {
    (File.modifiedTime("header.h"), File.modifiedTime("actual file.c"), File.modifiedTime("header.h"))
}
""")
        self.assertEqual(self.invoke("interpret", source),
                         ("(Ok(Timestamp(0, 0)), Ok(Timestamp(946684800, 0)), Ok(Timestamp(0, 0)))\n", ""))

    def test_formats(self):
        self.compare("float_format", json.dumps([
            "0080", "0200803F", "000000000000F03F", "0100000000000080FF3F", "0000000000000080FF3F",
            "01000000", "0100000000000000", "01000000000000000000", "01" + "00" * 15,
            "0004", "0040", "0080", "0180", "0100", "0180", "FF7B", "007C",
            "0000000000000080FFFF", "FFFFFFFFFFFFFFFFFEFF", "0100803F", "BC", "ABAAAABE",
            "DivisionByZero", "InvalidFormat", "InvalidLiteral", "InvalidLiteral", "InvalidLiteral",
            "InvalidLiteral"]))

    def test_reference(self):
        for bits, code in [(16, "e"), (32, "f"), (64, "d")]:
            values = ["0", "-0", ".5", "+17.", "-34.75", "1.00390625", "31.75", "6.103515625E-5",
                      "5.9604644775390625e-8", "65504", "0.1", "-3.141592653589793"]
            if bits >= 32:
                values += ["1.17549435e-38", "1e-45", "3.4028234663852886e38"]
            if bits == 64:
                values += ["1.7976931348623157e308", "5e-324", "2.2250738585072014e-308"]
            sample = self.source_text(f"""main :: () => map(
    s => Result.map(Encoding.encode(Encoding.Base16),
        FloatFormat.encode(FloatFormat.binary{bits}(), FloatFormat.NearestEven, s)), {json.dumps(values)}
);
""")
            expected = [struct.pack("<" + code, float(s)).hex().upper() for s in values]
            result = "[" + ", ".join(f'Ok("{v}")' for v in expected) + "]\n"
            self.assertEqual(self.invoke("interpret", sample, timeout=240), (result, ""))


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("compiler", type=Path)
    args, remaining = cli.parse_known_args()
    Interfaces.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *(remaining or ["Interfaces"])])
