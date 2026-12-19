"""Compare compressed bytes and structured failures, including bit offsets."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import struct
import subprocess
import tempfile
import zlib

from seed import ROOT, SUFFIX, FLAGS

TARGET = ("x86_64-pc-windows-msvc" if os.name == "nt"
          else platform.machine() + "-unknown-linux-gnu")


def frames():
    rng = random.Random(42)
    samples = [b"", b"\0", b"\xff" * 131072, bytes(range(256)) * 8,
               rng.randbytes(65535), rng.randbytes(131101), b"abcde" * 12000]
    for i in range(10000):
        data = rng.randbytes(i % 128)
        yield 3, 4096, data, None
        yield i % 3, 0, data, None
    for data in samples:
        for mode, window in enumerate((-15, 15, 31)):
            yield mode, 0, data, None
            for level in (0, 1, 9):
                encoder = zlib.compressobj(level, wbits=window)
                packed = encoder.compress(data) + encoder.flush()
                yield mode + 3, len(data), packed, data
                if data:
                    yield mode + 3, len(data) - 1, packed, None
                yield mode + 3, len(data), packed + b"X", None
                yield mode + 3, len(data), packed[:-1], None
    part = gzip.compress(b"hello" * 2048, mtime=0)
    yield 5, 20480, part * 2, b"hello" * 4096
    yield 5, 20479, part * 2, None
    for n in range(len(part)):
        yield 5, 10240, part[:n], None
        yield 5, 10240, part[:n] + bytes([part[n] ^ 1]) + part[n+1:], None
    for raw in (b"\x03", b"\x07", b"\xfd\0\0", b"\x03\x02\0",
                b"\x01\x01\0\xfe\xff*", b"\x03\0\x01"):
        yield 3, 0, raw, None
    yield 4, 0, b"\x78\x20", None


def run(args, directory):
    result = subprocess.run(args, cwd=directory, env=dict(os.environ, EIDOS_SYSROOT=str(ROOT)),
                            timeout=300, capture_output=True)
    if result.returncode or result.stderr:
        raise RuntimeError(f"{args}: {result.returncode} {result.stderr!r}")
    return result.stdout


def records(data, count):
    pos = 0
    for i in range(count):
        code, size = struct.unpack_from("<BI", data, pos)
        pos += 5
        if code > 1 or pos + size > len(data):
            raise ValueError(f"invalid output frame {i}")
        yield code, data[pos:pos+size]
        pos += size
    if pos != len(data):
        raise ValueError("trailing output frames")


def record(source, name, data, expected):
    """Opt in to retaining raw cases outside the isolated runtime build."""
    root = os.environ.get("EIDOS_TEST_CORPUS")
    if not root:
        return
    key = Path(name).stem + "-" + hashlib.sha256(source).hexdigest()[:16]
    folder = Path(root) / key
    folder.mkdir(parents=True, exist_ok=True)
    payloads = {"probe.eidos": source, name: data, "expected": expected}
    manifest = {"input": name, "sha256": {}}
    for path, raw in payloads.items():
        (folder / path).write_bytes(raw)
        manifest["sha256"][path] = hashlib.sha256(raw).hexdigest()
    (folder / "case.json").write_text(json.dumps(manifest, sort_keys=True), encoding="ascii")


def compare(directory, seed, compiler, runtime):
    source = ROOT / "tests/fixtures/runtime_codec.eidos"
    tests = list(frames())
    with (directory / "frames.dat").open("wb") as stream:
        for mode, limit, raw, _ in tests:
            stream.write(struct.pack("<BII", mode, limit, len(raw)))
            stream.write(raw)
    outputs = []
    for name, driver, extra in (("seed", seed, []), ("native", compiler, ["--runtime-object", runtime])):
        program = directory / (name + SUFFIX)
        run([driver, "build", source, *FLAGS, "--target", TARGET, *extra, "-o", program], directory)
        outputs.append(run([program], directory))
    compared = zip(tests, *(records(result, len(tests)) for result in outputs), strict=True)
    for i, ((mode, limit, raw, expected), old, new) in enumerate(compared):
        if old != new or (expected is not None and new != (0, expected)):
            raise ValueError(f"case {i}, mode {mode}, limit {limit}, input {raw[:40]!r}: "
                             f"{old[0]} {old[1][:60]!r} != {new[0]} {new[1][:60]!r}")
        if mode < 3 and (new[0] != 0 or zlib.decompress(new[1], (-15, 15, 31)[mode]) != raw):
            raise ValueError(f"case {i}: invalid compressed bytes")
    record(source.read_bytes(), "frames.dat", (directory / "frames.dat").read_bytes(), outputs[0])
    print(f"verified {len(tests)} codec cases")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("seed", "compiler", "runtime"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="codec ") as temp:
        compare(Path(temp), args.seed.resolve(), args.compiler.resolve(), args.runtime.resolve())
