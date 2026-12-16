"""Independently check the archived native 5/31 benchmark suite, without executing any binaries."""

import argparse
import csv
import json
import math
from collections import defaultdict
from itertools import product
from pathlib import Path


def require(condition, message):
    if not condition:
        raise ValueError(message)


def rows(path):
    with path.open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


def experiment(root, prefix, arch):
    matches = list(root.glob(prefix + "-*/metadata.json"))
    require(len(matches) == 1, f"expected one {prefix} run under {root}")
    meta = json.loads(matches[0].read_text(encoding="utf-8"))
    require(meta["host"].split("-")[0] == arch and "guest" not in meta, "unexpected target")
    require(meta["warmups"] == 5 and meta["samples"] == 31, "expected 5 warmups and 31 samples")
    require(meta["cpu"] and meta["toolchains"]["clang"] and meta["toolchains"]["rust"], "missing host data")
    return matches[0].parent, meta


def check_series(folder, raw, report, fields, expected, tolerance):
    def key(row):
        return tuple(row[name] for name in fields.split())

    times = defaultdict(dict)
    for row in rows(folder / raw):
        index = int(row["index" if raw == "budget.tsv" else "sample"])
        series = times[key(row)]
        require(index not in series, f"{raw} duplicate sample {key(row)} {index}")
        if raw == "builds.tsv":
            time = int(row["total_ns"]) / 1e6
        else:
            ticks = int(row["ticks"])
            hz = int(row.get("frequency", row.get("hz")))
            steps = int(row.get("iterations", 1))
            require(min(ticks, hz, steps) > 0, f"{raw} invalid timer")
            time = ticks * 1e9 / hz / steps
        require(time > 0, f"{raw} invalid duration")
        series[index] = time

    summary = rows(folder / report)
    require(len(summary) == len(expected) and set(map(key, summary)) == set(times) == expected,
            f"{report} unexpected example groups")
    unit = "ms" if raw == "builds.tsv" else "ns"
    for row in summary:
        series = times[key(row)]
        require(set(series) == set(range(31)), f"{raw} incomplete samples for {key(row)}")
        ordered = sorted(series.values())
        for p, rank in [(50, 16), (95, 30)]:
            value = float(row[f"p{p}_{unit}"])
            require(math.isclose(value, ordered[rank - 1], abs_tol=tolerance, rel_tol=0),
                    f"{report} incorrect p{p} for {key(row)}")
    print(f"{report} verified {len(summary)} groups, {31 * len(summary)} measurements")


def verify(root, arch):
    kernels, meta = experiment(root, "comparison", arch)
    budget, budget_meta = experiment(root, "budget", arch)
    builds, build_meta = experiment(root, "builds", arch)
    for other in (build_meta, budget_meta):
        for field in ("host", "cpu", "kernel", "cpu_affinity"):
            require(meta.get(field) == other.get(field), f"inconsistent {field}")
        for tool in ("clang", "rust", "llvm-objdump", "eidosc"):
            require(meta["toolchains"][tool] == other["toolchains"][tool], f"inconsistent {tool}")
    require(meta["elements"] == 1048576, "unexpected input length")
    cases = ["repeatTwice", "repeatLocal", "readings", "readingsDirect", "rangeChecksum"]
    languages = ["eidos", "rust", "c", "haskell"]
    check_series(kernels, "samples.tsv", "summary.tsv", "language case",
                 set(product(languages, cases)), 0.00051)
    lengths = {0, 1, 2, 3, 4, 5, 9}
    for n in (1024, 65536, 1048576):
        lengths.update(range(n, n + 4))
    modes = ["auto", "scalar", "explicit"]
    check_series(kernels, "vectors.tsv", "vector_summary.tsv", "mode elements",
                 set(product(modes, map(str, lengths))), 0.00051)
    check_series(budget, "budget.tsv", "budget_summary.tsv", "budget",
                 {(str(n),) for n in (0, 1, 16, 32)}, 0.0051)
    check_series(builds, "builds.tsv", "build_summary.tsv", "implementation instances phase",
                 set(product(["manual", "derived"], ["1", "5", "32"], ["full", "unchanged", "edit"])),
                 0.000051)
    memory = rows(kernels / "memory.tsv")
    require(len(memory) == 4 and {(r["reuse_enabled"], r["input"]) for r in memory} ==
            set(product(["0", "1"], ["unique", "shared"])), "incomplete allocation counters")
    for row in memory:
        require(int(row["elements"]) == 1048576 and int(row["peak_live_bytes"]) > 0 and
                int(row["allocations"]) == int(row["frees"]) > 0, "unbalanced allocation counters")
    for name in languages + ["nodes0", "nodes1", "driver"] + ["vector_" + m for m in modes]:
        require((kernels / (name + ".asm")).stat().st_size > 0, f"empty disassembly for {name}")
    print(f'{meta["host"]} / {meta["cpu"]} / allocation counters balanced')


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("arch", choices=("x86_64", "aarch64"))
    args = parser.parse_args()
    verify(args.directory, args.arch)
