"""Rebuild in clean roots from a standalone Eidos SDK or a historical stage 2."""
import argparse
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import zipfile

from rebuild import (FLAGS, ROOT, behavior, copy, damaged, digest, inventory, isolated, mutation,
                     require_equal, save, sources, tools)
from seed import BINARY, CASES, INVALID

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
    return snapshot(folder, current, versions, load(verified / "expected.json"))


def snapshot(folder, current, versions, expected):
    root = folder / "inputs"
    files = inventory(root)
    for name in files:
        if Path(name).suffix in {".o", ".obj", ".rs", ".bc", ".artifact"}:
            raise ValueError("unexpected compiler input " + name)
    metadata = dict(previous=current, target=WINDOWS, inputs=files, tools=versions,
                    flags=[*FLAGS, "--locked", "--target", WINDOWS])
    save(folder / "inputs.json", metadata)
    save(folder / "expected.json", expected)
    return metadata


def sdk_compiler(sdk):
    manifest = load(sdk / "manifest.json")
    require_equal("SDK format", 1, manifest["format"])
    require_equal("SDK host", WINDOWS, manifest["host"])
    files = inventory(sdk)
    del files["manifest.json"]
    require_equal("SDK integrity", manifest["files"], files)
    if BINARY not in files:
        raise ValueError(f"SDK is missing {BINARY}")
    return sdk / BINARY, files[BINARY]


def prepare_sdk(sdk, folder):
    # Only the compiler crosses from the previous SDK. In particular, never
    # copy its runtime objects or its compiler sources into the new inputs.
    compiler, checksum = sdk_compiler(sdk)
    require_equal("SDK executable", checksum, inspect(compiler, WINDOWS)["sha256"])
    folder.mkdir(parents=True, exist_ok=False)
    root = folder / "inputs"
    sources(root)
    runtime_sources(root)
    fixtures = root / "fixtures"
    expected = {}
    for name, (source, output) in CASES.items():
        expected[name] = dict(exit=0, stdout=output + "\n", stderr="")
        path = ROOT / source
        if name == "integer":
            fixtures.mkdir(exist_ok=True)
            (fixtures / source).write_bytes(b"main :: () => 17;\n")
        elif path.is_dir():
            for item in sorted(path.rglob("*")):
                if item.is_file() and "target" not in item.relative_to(path).parts:
                    copy(item, fixtures / item.relative_to(ROOT))
        else:
            copy(path, fixtures / source)
    (fixtures / "type-error.eidos").write_bytes(INVALID.encode())
    (fixtures / "effect-error.eidos").write_bytes(b"f :: i32 -> i32 { (x) => trace(x) }\n")
    expected["type-error"] = dict(
        exit=1, stdout="", code="E202", line=1, column=15,
        stderr="type-error.eidos:1:15 [E202] expected bool, found numeric literal 1\n"
               + INVALID + "              ^\n")
    versions = tools(root, {"LD_LLD": "ld.lld"})
    return snapshot(folder, {BINARY: checksum}, versions, expected)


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


def library_bridge(folder, metadata, sdk, compiler, manifest=None):
    """Build current compiler sources with the verified seed library.

    Only the transitional build sees the old prelude, table and wrappers.
    Runtime sources, compiler sources and tool inputs stay on the new side.
    """
    stage = folder / "library-bridge"
    target = stage / "inputs"
    shutil.copytree(folder / "inputs", target,
                    ignore=lambda p, _: ["stdlib"] if Path(p) == folder / "inputs" else [])
    manifest = manifest or sdk / "manifest.json"
    record = load(manifest)
    files = record["files"] if "files" in record else record["inputs"]
    for name, expected in files.items():
        if name in ("src/prelude.eidos", "src/builtins.txt") or (
                name.startswith("stdlib/") and name.endswith(".eidos")):
            if ".." in Path(name).parts or Path(name).is_absolute():
                raise ValueError(f"invalid SDK library path: {name}")
            require_equal(name, expected, digest(copy(sdk / name, target / name)))
    previous = {BINARY: digest(compiler), "library": digest(manifest)}
    inputs = snapshot(stage, previous, metadata["tools"], load(folder / "expected.json"))
    seed, record = build(stage, inputs, compiler, WINDOWS, "win64")
    require_equal("library bridge inputs", inputs["inputs"], inventory(target))
    require_equal("library bridge compiler", record["sha256"], digest(seed))
    return seed


def bridge(folder, metadata, compiler, revision, index=1):
    """Use an older syntax snapshot to teach a verified SDK the current grammar."""
    commit = subprocess.check_output(
        ["git", "rev-parse", "--verify", "--end-of-options", revision + "^{commit}"],
        cwd=ROOT, text=True).strip()
    archive = subprocess.check_output(
        ["git", "archive", "--format=zip", commit, "compiler/Eidos.toml",
         "compiler/Eidos.lock", "compiler/src", "runtime/native", "stdlib",
         "src/builtins.txt", "src/prelude.eidos"], cwd=ROOT)
    stage = folder / ("bridge" if index == 1 else f"bridge-{index}")
    target = stage / "inputs"
    # The runtime and library can already use syntax absent from this seed.
    # The prelude and action table also belong to that compiler generation.
    # Keep the build tools and fixtures fixed across all snapshots.
    shutil.copytree(folder / "inputs", target, ignore=lambda p, _: ["compiler", "runtime", "stdlib"]
                    if Path(p) == folder / "inputs" else [])
    with zipfile.ZipFile(io.BytesIO(archive)) as files:
        for entry in files.infolist():
            path = entry.filename
            if (path in ("compiler/Eidos.toml", "compiler/Eidos.lock",
                         "src/builtins.txt", "src/prelude.eidos") or
                    (path.startswith(("compiler/src/", "stdlib/")) and path.endswith(".eidos")) or
                    (path.startswith("runtime/native/") and path.endswith((".eidos", ".toml", ".lock", ".hex")))):
                files.extract(entry, target)
    previous = {BINARY: digest(compiler), "source_commit": commit}
    inputs = snapshot(stage, previous, metadata["tools"], load(folder / "expected.json"))
    seed, record = build(stage, inputs, compiler, WINDOWS, "win64")
    require_equal("bridge input integrity", inputs["inputs"], inventory(target))
    require_equal("bridge compiler", record["sha256"], digest(seed))
    return seed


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
    parser.add_argument("--sdk", action="store_true", help="start from a verified Windows Eidos SDK")
    parser.add_argument("--bridge", metavar="COMMIT", action="append", default=[],
                        help="build compatible compiler revisions in order (repeat for each step)")
    parser.add_argument("verified", type=Path, help="unpacked SDK with --sdk, otherwise rebuild.py output")
    parser.add_argument("output", type=Path, help="new directory for the clean-room tests")
    args = parser.parse_args()
    if args.bridge and not args.sdk:
        parser.error("--bridge requires --sdk")
    if os.name != "nt":
        parser.error("the switching compiler must run on Windows x64")
    previous = args.verified.resolve(strict=True)
    folder = args.output.resolve()
    if args.sdk:
        metadata = prepare_sdk(previous, folder)
        verified = previous / BINARY
        library, manifest = previous, previous / "manifest.json"
        for index, revision in enumerate(args.bridge, 1):
            verified = bridge(folder, metadata, verified, revision, index)
            library = verified.parent.parent / "inputs"
            manifest = library.parent / "inputs.json"
        table = (library / "src/builtins.txt").read_text(encoding="utf8")
        syntax = library / "stdlib/syntax.eidos"
        derive = library / "stdlib/derive.eidos"
        if ("trace: a ->{IO} a" in table.splitlines() or not syntax.is_file() or
                "Syntax.parsePattern" not in syntax.read_text(encoding="utf8") or
                not derive.is_file() or "Syntax.jsonNames" not in derive.read_text(encoding="utf8")):
            verified = library_bridge(folder, metadata, library, verified, manifest)
    else:
        metadata = prepare(previous, folder)
        verified = previous / "stage2.exe"
    expected = load(folder / "expected.json")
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
