"""Check cross-thread release and host I/O with both Windows x64 allocators."""
import argparse
import csv
from pathlib import Path
import subprocess


def build(compiler, kklib, out):
    here = Path(__file__).resolve().parent
    archive = out / "program.lib"
    subprocess.run([compiler, "emit", here/"allocator_check.eidos", "--entry", "main",
                    "--emit", "lib", "-o", archive], check=True)
    subprocess.run(["llvm-ar", "x", archive], cwd=out, check=True)
    original = out / "module.o"
    checked = out / "observed.o"
    redirect = ["llvm-objcopy", "--redefine-sym", "wmain=probe_main"]
    for name in ("malloc", "calloc", "realloc", "free"):
        redirect.extend(["--redefine-sym", f"{name}=probe_{name}"])
    subprocess.run([*redirect, original, checked], check=True)
    # Leave the host runtime object and its CRT calls entirely untouched.
    for key, flags in [("system", []), ("mimalloc", ["-DUSE_MIMALLOC"])]:
        binary = out / f"{key}.exe"
        subprocess.run(["clang", "-O2", "-Wall", "-Werror", *flags,
                        here/"allocator_check.c", checked, out/"eidos_format.o", kklib,
                        "-luser32", "-ladvapi32", "-lshell32", "-lpsapi", "-lbcrypt",
                        "-o", binary], check=True)
        yield binary


def check(binary, data, output, content):
    run = subprocess.run([binary, data, output], capture_output=True, check=True, timeout=30)
    n = len(content)
    expected = f"Ok(Ok(({n}, true, Ok(()), [2, 3, 4], [1, 2, 3])))"
    if run.stdout.decode().strip() != expected or output.read_bytes() != content+b"!":
        raise ValueError((binary, n, run.stdout))
    allocations, frees, resizes, shared = map(int, run.stderr.split())
    if not (allocations == frees and 0 < shared <= frees and resizes > 0):
        raise ValueError((binary, n, run.stderr))
    return allocations, frees, resizes, shared


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for arg in ("compiler", "kklib", "out"):
        cli.add_argument("--"+arg, required=True, type=Path)
    cli.add_argument("--runs", type=int, default=5)
    args = cli.parse_args()
    if args.runs < 1:
        cli.error("runs must be positive")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    programs = list(build(args.compiler.resolve(strict=True), args.kklib.resolve(strict=True), out))
    data = out/"input.txt"
    totals = {binary: [0, 0, 0, 0] for binary in programs}
    with (out/"memory.csv").open("w", encoding="utf-8", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["program", "trial", "bytes", "allocations", "frees", "resizes", "remote_frees"])
        for trial in range(args.runs):
            for capacity in (4096, 8192, 65536):
                previous = {}
                for n in (capacity, capacity+1):
                    content = bytes((k * 31 + trial * 7) % 128 for k in range(n))
                    data.write_bytes(content)
                    for binary in programs:
                        dest = out / f"{binary.stem}-{trial}-{n}.bin"
                        counts = check(binary, data, dest, content)
                        writer.writerow([binary.stem, trial, n, *counts])
                        if n > capacity and counts[2] != previous[binary]+1:
                            raise ValueError((binary, n, previous[binary], counts))
                        previous[binary] = counts[2]
                        totals[binary] = [x+y for x, y in zip(totals[binary], counts)]
    for binary, counts in totals.items():
        print(binary.stem, 6*args.runs, "passed", *counts)


if __name__ == "__main__":
    main()
