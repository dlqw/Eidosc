"""Compare native fixed-width integer operations with Python 3.11+."""
import argparse
import csv
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import sys

STAGES = ("parse", "division_and_remainder", "multiply", "format")


def run(command, path, expected):
    lines = subprocess.check_output([*command, path.resolve()], timeout=120).decode().splitlines()
    if len(lines) != 2 or json.loads(lines[0]) != expected:
        raise AssertionError(f"{command[0]} returned incorrect values for {path}")
    times = json.loads(lines[1].replace("(", "[").replace(")", "]"))
    if len(times) != len(STAGES) or any(t < 0 for t in times):
        raise AssertionError(lines[1])
    return times


def compile_program(compiler, source, name, backend):
    exe = source.with_name(name + (".exe" if os.name == "nt" else ""))
    subprocess.run([compiler.resolve(), "build", source, "--backend", backend, "-o", exe],
                   check=True, timeout=240)
    return [exe.resolve()]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--current", type=Path, required=True)
    parser.add_argument("--before", type=Path)
    parser.add_argument("--bits", type=int, nargs="+", default=[4096, 16385, 65535])
    parser.add_argument("--runs", type=int, default=11)
    args = parser.parse_args()
    if args.runs < 1 or any(not 65 <= n <= 65535 for n in args.bits):
        parser.error("expected positive runs and widths from 65 to 65535")
    sys.set_int_max_str_digits(20000)
    args.out.mkdir(parents=True, exist_ok=False)
    template = Path(__file__).with_suffix(".eidos").read_text(encoding="utf-8")
    with (args.out / "timings.csv").open("w", newline="", encoding="ascii") as stream:
        log = csv.writer(stream)
        log.writerow(["bits", "backend", "trial", *[s + "_ns" for s in STAGES]])
        for bits in args.bits:
            source = args.out / f"wide-{bits}.eidos"
            source.write_text(template.replace("u65535", f"u{bits}"), encoding="utf-8")
            programs = {"llvm": compile_program(args.current, source, f"llvm-{bits}", "llvm"),
                        "rust": compile_program(args.current, source, f"rust-{bits}", "rust")}
            if args.before:
                programs["before"] = compile_program(args.before, source, f"before-{bits}", "llvm")
            rng = random.Random(bits)
            a = (1 << (bits-1)) | rng.getrandbits(bits-1)
            b = (1 << (bits//2-1)) | rng.getrandbits(bits//2-1)
            path = args.out / f"input-{bits}.txt"
            path.write_text(f"{a}\n{b}\n", encoding="ascii")
            expected = str((a, b, a // b, a % b, a * b % (1 << bits)))
            run([args.current.resolve(), "interpret", source, "--"], path, expected)
            samples = {name: [] for name in programs}
            for trial in range(-2, args.runs):
                for name in (programs if trial % 2 else reversed(programs)):
                    times = run(programs[name], path, expected)
                    log.writerow([bits, name, trial, *times])
                    if trial >= 0:
                        samples[name].append(times)
            stream.flush()
            for name, rows in samples.items():
                for stage, values in zip(STAGES, zip(*rows)):
                    print(bits, name, stage, "median ms", statistics.median(values)/1e6,
                          "p95 ms", sorted(values)[(95*len(values)-1)//100]/1e6, flush=True)


if __name__ == "__main__":
    main()
