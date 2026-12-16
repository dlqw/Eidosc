"""Isolate allocator choice for the Windows x64 FIFO list workload."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import struct
import subprocess

from measure import describe
from widths import expected


def machine_code(path):
    # Read the executable section of an ordinary AMD64 COFF object before linking.
    data = path.read_bytes()
    machine, sections = struct.unpack_from("<HH", data)
    if machine != 0x8664:
        raise ValueError("This comparison requires Windows x86_64 COFF")
    start = 20 + struct.unpack_from("<H", data, 16)[0]
    code = []
    for offset in range(start, start + 40*sections, 40):
        size, pointer = struct.unpack_from("<II", data, offset + 16)
        flags, = struct.unpack_from("<I", data, offset + 36)
        if flags & 0x20 and size:
            code.append(data[pointer:pointer+size])
    if not code:
        raise ValueError("No machine code was generated")
    return code


def check_allocation_size(obj, size):
    # Only route the isolated list module to the small-object API. Fail
    # closed if a compiler upgrade changes either allocation site.
    lines = subprocess.check_output(
        ["llvm-objdump", "--no-show-raw-insn", "-dr", "--print-imm-hex", obj],
        text=True,
    ).splitlines()
    calls = [i for i, line in enumerate(lines) if line.split()[-1:] == ["malloc"]]
    if len(calls) != 2 or any(
        i < 2 or "callq" not in lines[i-1]
        or not re.search(rf"movl\s+\$0x{size:x},\s*%ecx$", lines[i-2])
        for i in calls
    ):
        raise ValueError(f"Cannot prove all allocation sizes are {size} bytes in {obj}")


def layouts(compiler, source, out):
    # The fixture contains exactly one heap type. Keep the tag, header
    # and tail pointer naturally aligned while removing two padding gaps.
    ll = out / "fifo.ll"
    subprocess.run([compiler, "emit", source, "--emit", "llvm", "-o", ll], check=True)
    emitted = ll.read_text(encoding="utf-8")
    original = emitted.replace("<{i32, ptr}>", "{i32, ptr}")
    packed = original.replace("{i32, ptr}", "<{i32, ptr}>")
    if "{i32, {}, {i32, ptr}}" not in original or emitted not in (original, packed):
        raise ValueError("Unexpected list representation")
    for size, code in [(48, original), (40, packed)]:
        path = out / f"fifo-{size}.ll"
        path.write_text(code, encoding="utf-8")
        obj = out / f"system-{size}.obj"
        subprocess.run(["clang", "-O2", "-Wno-override-module", "-c", "-x", "ir",
                        path, "-o", obj], check=True)
        check_allocation_size(obj, size)
        yield obj, f"-{size}"


def build(compiler, kklib, out, compare_layouts):
    here = Path(__file__).resolve().parent
    source = here / "fifo.eidos"
    variants = [("system", "malloc", "free"), ("mimalloc", "mi_malloc", "mi_free")]
    if compare_layouts:
        variants.append(("small", "mi_malloc_small", "mi_free_small"))
        bases = layouts(compiler, source, out)
    else:
        obj = out / "system.obj"
        subprocess.run([compiler, "emit", source, "--emit", "obj", "-o", obj], check=True)
        bases = [(obj, "")]
    programs = {}
    for system, suffix in bases:
        for key, alloc, free in variants:
            obj = out / f"{key}{suffix}.obj"
            if key != "system":
                subprocess.run(["llvm-objcopy", "--redefine-sym", f"malloc={alloc}",
                                "--redefine-sym", f"free={free}", system, obj], check=True)
                if machine_code(system) != machine_code(obj):
                    raise ValueError("Only allocator symbols may change within a layout")
            symbols = subprocess.check_output(["llvm-nm", "--undefined-only", obj], text=True)
            if {s.split()[-1] for s in symbols.splitlines() if s.strip()} != {alloc, free}:
                raise ValueError(f"Unexpected imports in {obj}: {symbols}")
            binary = obj.with_suffix(".exe")
            subprocess.run(["clang", "-O2", here/"fifo.c", here/"ticks.c", obj, kklib,
                            "-luser32", "-ladvapi32", "-lshell32", "-lpsapi", "-lbcrypt",
                            "-o", binary], check=True)
            programs[obj.stem] = binary
    return programs


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for key in ("compiler", "kklib", "koka", "out"):
        cli.add_argument("--"+key, type=Path, required=True)
    cli.add_argument("--runs", type=int, default=31)
    cli.add_argument("--peaks", type=int, default=0)
    cli.add_argument("--layouts", action="store_true",
                     help="compare 48 and 40 byte list nodes and the small-object API")
    args = cli.parse_args()
    if args.runs < 1 or args.peaks < 0:
        cli.error("runs must be positive and peaks must be nonnegative")
    if args.peaks:
        from peak_windows import peak
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    programs = build(args.compiler.resolve(strict=True), args.kklib.resolve(strict=True), out, args.layouts)
    programs["koka"] = args.koka.resolve(strict=True)
    meta = {name: describe(binary) for name, binary in programs.items()}
    meta["runtime_sha256"] = hashlib.sha256(args.kklib.read_bytes()).hexdigest()
    (out/"programs.json").write_text(json.dumps(meta, indent=2), encoding="utf-8")
    names = list(programs)
    oracle = expected("queue", 131072)
    timings = {k: [] for k in names}
    peaks = {k: [] for k in names}
    with (out/"samples.csv").open("w", newline="", encoding="ascii") as f:
        writer = csv.writer(f)
        writer.writerow(["trial", "program", "us", "result", "peak_bytes"])
        for trial in range(-3, args.runs + args.peaks):
            n = trial % len(names)
            for key in names[n:] + names[:n]:
                binary = programs[key]
                if trial >= args.runs:
                    size = peak(binary, out, "queue", "131072", oracle)
                    peaks[key].append(size)
                    writer.writerow([trial, key, "", oracle, size])
                    continue
                raw = subprocess.check_output([binary, "queue", "131072"], cwd=out, timeout=120)
                value, us = map(int, raw.split())
                if value != oracle or us <= 0:
                    raise ValueError((key, value, oracle, us))
                writer.writerow([trial, key, us, value, ""])
                if trial >= 0:
                    timings[key].append(us / 1000)
    for key, samples in timings.items():
        p95 = sorted(samples)[math.ceil(0.95 * len(samples)) - 1]
        memory = f"{statistics.median(peaks[key])/2**20:.2f}MiB" if peaks[key] else ""
        print(key, f"{statistics.median(samples):.3f}", f"{p95:.3f}", memory)


if __name__ == "__main__":
    main()
