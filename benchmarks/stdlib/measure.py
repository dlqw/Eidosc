"""Run the same validated workloads in rotating order. Python 3.10+."""
import argparse
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import struct
import subprocess


def expected(n):
    # The checksums are over 0..n-1 mapped to 1..n for the array,
    # 1..n mapped to 2..n+1 for the list. Shared reads the original too.
    original = mapped = 0
    for i in range(n):
        original = (31 * original + i + 1) & 0xFFFFFFFF
        mapped = (31 * mapped + i + 2) & 0xFFFFFFFF
    return tuple((x + 2**31) % 2**32 - 2**31
                 for x in (original, mapped, original + mapped))


def describe(path):
    data = path.read_bytes()
    info = {"sha256": hashlib.sha256(data).hexdigest()}
    if data.startswith(b"MZ"):
        header = struct.unpack_from("<I", data, 60)[0] + 24
        magic = struct.unpack_from("<H", data, header)[0]
        info["stack_reserve"] = struct.unpack_from(
            "<Q" if magic == 0x20B else "<I", data, header + 72)[0]
    return info


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for name in ("before", "current", "koka", "out"):
        cli.add_argument("--" + name, type=Path, required=True)
    cli.add_argument("--prior", type=Path, help="optional extra Eidos revision for paired comparisons")
    cli.add_argument("--warmup", type=int, default=3)
    cli.add_argument("--runs", type=int, default=15)
    args = cli.parse_args()
    if args.warmup < 0 or args.runs < 1:
        cli.error("warmup must be nonnegative and runs must be positive")
    programs = [(name, getattr(args, name).resolve(strict=True))
                for name in ("before", "current", "koka")]
    if args.prior:
        programs.insert(1, ("prior", args.prior.resolve(strict=True)))
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    metadata = {"platform": platform.platform(), "cpu": platform.processor(),
                "logical_cpus": os.cpu_count(), "warmup": args.warmup, "runs": args.runs,
                "programs": {name: describe(path) for name, path in programs}}
    (out / "host.json").write_text(json.dumps(metadata, indent=2), encoding="utf-8")
    data = b"abcdefgh,123456\n" * 1048576
    (out / "input.txt").write_bytes(data)
    array, _, _ = expected(8388608)
    _, unique, shared = expected(1048576)
    cases = [("array", "8388608", array), ("unique", "1048576", unique),
             ("shared", "1048576", shared), ("text", "input.txt", len(data.replace(b",", b"::")))]
    with (out / "times.csv").open("w", newline="", encoding="utf-8") as file:
        writer = csv.writer(file)
        writer.writerow(["case", "input", "round", "position", "program", "us", "result"])
        for case, size, oracle in cases:
            timings = {name: [] for name, _ in programs}
            for trial in range(-args.warmup, args.runs):
                offset = trial % len(programs)
                order = programs[offset:] + programs[:offset]
                for position, (name, binary) in enumerate(order):
                    raw = subprocess.check_output([binary, case, size], cwd=out, timeout=120)
                    result, us = map(int, raw.split())
                    if result != oracle or us <= 0:
                        raise ValueError((case, size, name, result, oracle, us))
                    writer.writerow([case, size, trial, position, name, us, result])
                    if trial >= 0:
                        timings[name].append(us / 1000)
            file.flush()
            for name, times in timings.items():
                p95 = sorted(times)[math.ceil(0.95 * len(times)) - 1]
                print(case, name, oracle, f"median={statistics.median(times):.3f}ms",
                      f"p95={p95:.3f}ms", flush=True)


if __name__ == "__main__":
    main()
