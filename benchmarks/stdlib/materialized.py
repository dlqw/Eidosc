"""Measure construction, forward map and a custom reducer without fold fusion."""
import argparse
import csv
import json
import math
from pathlib import Path
import statistics
import subprocess

from measure import describe, expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("llvm", "rust", "interpreter", "out"):
        parser.add_argument("--" + arg, type=Path, required=True)
    parser.add_argument("--runs", type=int, default=31)
    parser.add_argument("--peaks", type=int, default=0)
    args = parser.parse_args()
    if args.runs < 1 or args.peaks < 0:
        parser.error("runs must be positive and peaks cannot be negative")
    if args.peaks:
        from peak_windows import peak
    args.out.mkdir(parents=True, exist_ok=False)
    binaries = {k: getattr(args, k).resolve(strict=True) for k in ("llvm", "rust", "interpreter")}
    source = Path(__file__).with_suffix(".eidos").resolve()
    metadata = {k: describe(v) for k, v in binaries.items()}
    (args.out / "programs.json").write_text(json.dumps(metadata, indent=2), encoding="utf-8")
    with (args.out / "samples.csv").open("w", newline="", encoding="utf-8") as f:
        log = csv.writer(f)
        log.writerow(["mode", "n", "program", "trial", "result", "ns", "peak_bytes"])
        for n in (8192, 1048576):
            programs = list(binaries) if n == 8192 else ["llvm", "rust"]
            _, unique, shared = expected(n)
            for mode, goal in [("unique", unique), ("shared", shared)]:
                times = {k: [] for k in programs}
                for trial in range(-3, args.runs):
                    offset = trial % len(programs)
                    for k in programs[offset:] + programs[:offset]:
                        cmd = [binaries[k]]
                        if k == "interpreter":
                            cmd += ["interpret", source, "--"]
                        raw = subprocess.check_output(cmd + [mode, str(n)], timeout=120)
                        result, ns = map(int, raw.split())
                        if result != goal or ns <= 0:
                            raise ValueError((cmd, n, mode, result, goal, ns))
                        log.writerow([mode, n, k, trial, result, ns, ""])
                        if trial >= 0:
                            times[k].append(ns / 1e6)
                for k, samples in times.items():
                    peaks = []
                    if k != "interpreter":
                        for i in range(args.peaks):
                            size = peak(binaries[k], args.out, mode, str(n), goal)
                            log.writerow([mode, n, k, args.runs+i, goal, "", size])
                            peaks.append(size)
                    memory = f"{statistics.median(peaks)/2**20:.2f}MiB" if peaks else ""
                    p95 = sorted(samples)[math.ceil(0.95 * len(samples)) - 1]
                    print(mode, n, k, f"{statistics.median(samples):.4f}", f"{p95:.4f}",
                          memory, flush=True)
                f.flush()


if __name__ == "__main__":
    main()
