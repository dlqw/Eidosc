"""Switch a verified stage 2 to the Eidos runtime and rebuild in clean roots."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

from rebuild import (FLAGS, ROOT, behavior, copy, damaged, digest, inventory, isolated, mutation,
                     require_equal, save, sources, tools)

WINDOWS = "x86_64-pc-windows-msvc"
PACKAGES = {WINDOWS: "win64", "x86_64-unknown-linux-gnu": "linux-x64",
            "aarch64-unknown-linux-gnu": "linux-arm64"}


def load(path):
    return json.loads(path.read_bytes())


def runtime_sources(root):
    directory = ROOT / "runtime/native"
    for item in sorted(directory.rglob("*")):
        if item.is_file() and item.suffix in {".toml", ".lock", ".eidos", ".hex"}:
            copy(item, root / item.relative_to(ROOT))


def prepare(verified, folder):
    recorded = load(verified / "verified.json")
    current = {name: digest(verified / name) for name in ("stage2.exe", "stage3.exe")}
    require_equal("previous compiler hashes", recorded, current)
    if len(set(current.values())) != 1:
        raise ValueError("previous compiler did not reach a fixed point")
    previous = load(verified / "inputs.json")
    require_equal("previous source snapshot", previous["inputs"], inventory(verified / "inputs"))
    folder.mkdir(parents=True, exist_ok=False)
    root = folder / "inputs"
    sources(root)
    for path, checksum in inventory(root).items():
        require_equal("source since verification " + path, previous["inputs"].get(path), checksum)
    runtime_sources(root)
    shutil.copytree(verified / "inputs/fixtures", root / "fixtures")
    versions = tools(root, {"LD_LLD": "ld.lld"})
    for key, old in previous["tools"].items():
        require_equal(key + " version", old, versions[key])
    files = inventory(root)
    for name in files:
        if Path(name).suffix in {".o", ".obj", ".rs", ".bc", ".artifact"}:
            raise ValueError("unexpected compiler input " + name)
    metadata = dict(previous=current, target=WINDOWS, inputs=files, tools=versions,
                    flags=[*FLAGS, "--locked", "--target", WINDOWS])
    save(folder / "inputs.json", metadata)
    save(folder / "expected.json", load(verified / "expected.json"))
    return metadata


def inspect(path, target):
    args = ["--needed-libs"]
    if target != WINDOWS:
        args += ["--program-headers"]
    listing = subprocess.run([os.getenv("LLVM_READOBJ", "llvm-readobj"), *args, path],
                             capture_output=True, check=True).stdout.decode()
    needed = listing.split("NeededLibraries [", 1)[1].split("]", 1)[0].lower().split()
    arch = "aarch64" if target.startswith("aarch64") else "x86_64"
    if "Arch: " + arch + "\n" not in listing.replace("\r\n", "\n"):
        raise ValueError("unexpected machine for " + str(path))
    if target == WINDOWS:
        allowed = {"kernel32.dll", "shell32.dll", "bcrypt.dll", "ws2_32.dll"}
        if not needed or any(lib not in allowed and not lib.startswith("api-ms-win-core-synch-")
                             for lib in needed):
            raise ValueError(f"unexpected PE imports {path}: {needed}")
    elif needed or "PT_INTERP" in listing or "PT_DYNAMIC" in listing:
        raise ValueError(f"dynamic ELF {path}: {listing}")
    return dict(sha256=digest(path), imports=needed, target=target)


def build(folder, metadata, compiler, target, label):
    out = folder / label
    out.mkdir()
    path = out / ("eidosc.exe" if target == WINDOWS else "eidosc")

    def generate(run):
        runtime = run.runtime(PACKAGES[target], target)
        image = run.build(run.root / "compiler", "eidosc")
        if set(run.work.iterdir()) != {runtime, image}:
            raise ValueError(f"unexpected build files {list(run.work.iterdir())}")
        copy(runtime, out / "runtime.o")
        copy(image, path)
        if digest(run.compiler) != digest(compiler):
            raise ValueError("compiler changed during build")

    isolated(folder, metadata, compiler, label, generate)
    record = inspect(path, target)
    record.update(compiler=digest(compiler), runtime=digest(out / "runtime.o"))
    save(out / "artifacts.json", record)
    print(label, record["sha256"], record["runtime"], flush=True)
    return path, record


def check(folder, metadata, compiler, label, expected):
    def exercise(run):
        runtime = run.runtime(PACKAGES[WINDOWS], WINDOWS)
        observed = behavior(run, expected)
        for path in run.work.glob("*.exe"):
            inspect(path, WINDOWS)
        return {"runtime": digest(runtime), "behavior": observed}

    cases = isolated(folder, metadata, compiler, label + "-tests", exercise)
    save(folder / label / "behavior.json", cases)
    damaged(folder, metadata, compiler, label + "-damaged")
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("verified", type=Path, help="verified Windows rebuild.py output")
    parser.add_argument("output", type=Path, help="new directory for the clean-room tests")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("the switching compiler must run on Windows x64")
    previous = args.verified.resolve(strict=True)
    folder = args.output.resolve()
    metadata = prepare(previous, folder)
    expected = load(folder / "expected.json")
    verified = previous / "stage2.exe"
    # Cross-compilation supplies only the executable seed. The runtime
    # for each Linux generation has to be built again inside the guest.
    for target, package in sorted(PACKAGES.items()):
        if target != WINDOWS:
            build(folder, metadata, verified, target, package)
    seed, _ = build(folder, metadata, verified, WINDOWS, "win64")
    first, a = build(folder, metadata, seed, WINDOWS, "first")
    second, b = build(folder, metadata, first, WINDOWS, "second")
    for field in ("runtime", "sha256", "imports"):
        require_equal("two generations " + field, a[field], b[field])
    initial = check(folder, metadata, first, "first", expected)
    final = check(folder, metadata, second, "second", expected)
    require_equal("runtime rebuilt by the last compiler", a["runtime"], final["runtime"])
    require_equal("behavior across generations", initial, final)
    mutation(folder, metadata, second, final["behavior"], PACKAGES[WINDOWS])
    require_equal("input integrity", metadata["inputs"], inventory(folder / "inputs"))
    save(folder / "windows-verified.json", {"first": a, "second": b})
    print("verified", folder / "windows-verified.json", flush=True)


if __name__ == "__main__":
    main()
