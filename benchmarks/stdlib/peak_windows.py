"""Measure process working sets separately from the timed runs on Windows."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import time

import psutil


def peak(binary, folder, case, size, expected):
    # Query the OS high-water mark during the run. An allocation made
    # after the last successful poll may not be reflected in the result.
    with psutil.Popen([binary, case, size], cwd=folder, stdout=subprocess.PIPE) as child:
        maximum = 0
        deadline = time.monotonic() + 120
        while child.poll() is None:
            if time.monotonic() > deadline:
                child.kill()
                raise TimeoutError((binary, case))
            try:
                maximum = max(maximum, child.memory_info().peak_wset)
            except psutil.NoSuchProcess:
                break
            time.sleep(0.001)
        stdout, _ = child.communicate(timeout=120)
        if child.returncode or not maximum or int(stdout.split()[0].strip(b'"')) != expected:
            raise RuntimeError((binary, case, stdout, child.returncode, maximum))
        return maximum


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for name in ("before", "current", "koka", "report"):
        cli.add_argument("--" + name, type=Path, required=True)
    cli.add_argument("--prior", type=Path, help="the extra Eidos revision used with measure.py")
    cli.add_argument("--runs", type=int, default=3)
    args = cli.parse_args()
    folder = args.report.resolve()
    host = json.loads((folder / "host.json").read_text(encoding="utf-8"))
    if ("prior" in host["programs"]) != bool(args.prior):
        cli.error("--prior must match the timed run")
    programs = []
    for name, program in host["programs"].items():
        binary = getattr(args, name).resolve(strict=True)
        if hashlib.sha256(binary.read_bytes()).hexdigest() != program["sha256"]:
            raise ValueError(f"executable differs from timed run: {name}")
        programs.append((name, binary))
    with (folder / "times.csv").open(encoding="utf-8") as file:
        cases = {(r["case"], r["input"]): int(r["result"]) for r in csv.DictReader(file)}
    with (folder / "peak.csv").open("x", newline="", encoding="utf-8") as file:
        writer = csv.writer(file)
        writer.writerow(["case", "program", "round", "peak_wset_bytes"])
        for (case, size), expected in cases.items():
            values = {name: [] for name, _ in programs}
            for trial in range(args.runs):
                offset = trial % len(programs)
                for name, binary in programs[offset:] + programs[:offset]:
                    size_bytes = peak(binary, folder, case, size, expected)
                    values[name].append(size_bytes)
                    writer.writerow([case, name, trial, size_bytes])
            for name, samples in values.items():
                print(case, name, round(statistics.median(samples) / 2**20, 2), "MiB")


if __name__ == "__main__":
    main()
