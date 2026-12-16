"""Check arithmetic widths, a FIFO batch and map insert/lookup sequences."""
import argparse
import csv
import json
import math
import platform
from pathlib import Path
import statistics
import subprocess

from measure import describe


def signed(value, width):
    half = 1 << (width - 1)
    return (value + half) % (2 * half) - half


def expected(case, n):
    if case in ("queue", "hash", "dict"):
        check = 0
        for key in range(n, 0, -1):
            value = key if case == "queue" else key + 1
            check = (31 * check + value) & 0xffffffff
        return signed(check, 32)
    width = int(case[1:])
    modulus = 1 << width
    # For x(0)=7 and x(i+1)=31*x(i)+1, use the geometric sum.
    # Keeping the factor 30 makes division exact even for even moduli.
    power = pow(31, n, 30 * modulus)
    value = (7 * power + (power - 1) // 30) % modulus
    return signed(value, width) if case.startswith("i") else value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for binary in ("before", "classic", "extended", "koka"):
        parser.add_argument("--" + binary, type=Path, required=True)
    parser.add_argument("--previous", type=Path,
                        help="also compare the previous fixed-width runtime")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--runs", type=int, default=31)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--peaks", type=int, default=0)
    parser.add_argument("--fifo", action="store_true",
                        help="compare queue removal, queue fold, and equivalent list folds")
    args = parser.parse_args()
    if args.runs < 1 or args.warmup < 0 or args.peaks < 0:
        parser.error("sample counts must be nonnegative, with at least one timed run")
    if args.peaks:
        from peak_windows import peak
    files = {name: getattr(args, name).resolve(strict=True) for name in
             ("before", "classic", "extended", "koka")}
    if args.previous:
        files["previous"] = args.previous.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    metadata = {"platform": platform.platform(), "cpu": platform.processor(),
                "runs": args.runs, "warmup": args.warmup, "peaks": args.peaks,
                "programs": {name: describe(path) for name, path in files.items()}}
    (out / "host.json").write_text(json.dumps(metadata, indent=2), encoding="utf-8")
    cases = {
        "i32": (16777216, ("before", "classic", "koka")),
        "i64": (16777216, ("before", "classic", "koka")),
        "u24": (1048576, ("extended", "koka")),
        "u65": (65536, ("extended", "koka")),
        "u128": (65536, ("extended", "koka")),
        "u257": (65536, ("extended", "koka")),
        "u1024": (16384, ("extended", "koka")),
        "queue": (131072, ("before", "classic", "koka")),
        "dict": (8192, ("before", "classic")),
        "hash": (8192, ("extended",)),
    }
    if args.previous:
        for case, (n, programs) in cases.items():
            if case.startswith("u"):
                cases[case] = (n, ("previous", *programs))
    if args.fifo:
        cases = {"queue": (131072, ("before", "classic", "queue-fold", "list-fold", "koka"))}
    with (out / "samples.csv").open("w", newline="", encoding="utf-8") as file:
        writer = csv.writer(file)
        writer.writerow(["case", "n", "trial", "program", "us", "result", "peak_bytes"])
        for case, (n, programs) in cases.items():
            oracle = expected(case, n)
            times = {name: [] for name in programs}
            peaks = {name: [] for name in programs}
            for trial in range(-args.warmup, args.runs + args.peaks):
                start = trial % len(programs)
                for name in programs[start:] + programs[:start]:
                    if name in ("queue-fold", "list-fold"):
                        program, mode = files["extended"], name
                    else:
                        program, mode = files[name], case
                    if trial >= args.runs:
                        size = peak(program, out, mode, str(n), oracle)
                        peaks[name].append(size)
                        writer.writerow([case, n, trial, name, "", oracle, size])
                        continue
                    cmd = [program, mode, str(n)]
                    raw, elapsed = subprocess.check_output(cmd, cwd=out, timeout=120).split()
                    result = int(raw.strip(b'"'))
                    if result != oracle or int(elapsed) <= 0:
                        raise ValueError((cmd, result, oracle, elapsed))
                    writer.writerow([case, n, trial, name, int(elapsed), result, ""])
                    if trial >= 0:
                        times[name].append(int(elapsed) / 1000)
            file.flush()
            for name, samples in times.items():
                p95 = sorted(samples)[math.ceil(.95 * len(samples)) - 1]
                memory = f"{statistics.median(peaks[name])/2**20:.2f}MiB" if peaks[name] else ""
                print(case, name, f"{statistics.median(samples):.3f}", f"{p95:.3f}", memory, flush=True)


if __name__ == "__main__":
    main()
