"""Rebuild the native runtime and compiler to a reproducible fixed point."""
from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
TARGETS = {
    "win64": "x86_64-pc-windows-msvc",
    "linux-x64": "x86_64-unknown-linux-gnu",
    "linux-arm64": "aarch64-unknown-linux-gnu",
}


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def rebuild(seed: Path, target: str, output: Path) -> None:
    output.mkdir(parents=True, exist_ok=False)
    name = "eidosc.exe" if target == "win64" else "eidosc"
    env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(ROOT))
    flags = ["--locked", "--offline", "--no-cache", "--target", TARGETS[target]]
    compiler = seed
    version = None
    previous = None
    for stage in range(1, 4):
        folder = output / f"stage{stage}"
        folder.mkdir()
        runtime = folder / "runtime.o"
        binary = folder / name
        for project, options, path in [
            (f"runtime/native/{target}", ["--freestanding", "--emit", "runtime"], runtime),
            ("compiler", ["--standalone", "--runtime-object", runtime], binary),
        ]:
            subprocess.run([compiler, "build", project, *flags, *options, "-o", path],
                           env=env, cwd=ROOT, check=True)
        compiler = binary
        current = subprocess.check_output([compiler, "--version"], env=env, cwd=ROOT, text=True)
        if version is not None and version != current:
            raise SystemExit("Compiler version changed between rebuilds")
        version = current
        hashes = (digest(runtime), digest(compiler))
        print(stage, current.strip(), *hashes, flush=True)
        if stage == 3 and previous != hashes:
            raise SystemExit("The second and third native stages differ")
        previous = hashes
    subprocess.run([compiler, "check", "compiler", "--locked", "--offline", "--timings"],
                   cwd=ROOT, env=env, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("seed", type=Path)
    parser.add_argument("target", choices=TARGETS)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    rebuild(args.seed.resolve(strict=True), args.target, args.output.resolve())
