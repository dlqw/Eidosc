"""Audit the three native runs together and stage local, standalone SDKs."""
import argparse
import hashlib
import os
import re
from pathlib import Path
import subprocess

import linux
import linux_cases
from seed import CASES, ROOT, digest, inventory, require_equal, save
from selfhost import PACKAGES, WINDOWS, copy, inspect, load
from test_runtime import REQUIRED


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def services(obj, target):
    def symbols(flag):
        cmd = [os.getenv("LLVM_NM", "llvm-nm"), flag, "--extern-only", "--just-symbol-name", obj]
        return subprocess.run(cmd, capture_output=True, check=True).stdout.decode().splitlines()

    exported = {s for s in symbols("--defined-only") if s.startswith("eidos_")}
    require_equal("runtime API", sorted(REQUIRED), sorted(exported))
    if target != WINDOWS:
        require_equal("ELF runtime imports", ["eidos_main"], symbols("--undefined-only"))


def windows(folder):
    record = load(folder / "windows-verified.json")
    first = folder / "first"
    second = folder / "second"
    previous = digest(folder / "win64/eidosc.exe")
    for name in ("first", "second"):
        image = inspect(folder / name / "eidosc.exe", WINDOWS)
        obj = folder / name / "runtime.o"
        services(obj, WINDOWS)
        image.update(runtime=digest(obj), compiler=previous)
        require_equal("Windows " + name, record[name], image)
        previous = image["sha256"]
    for key in ("runtime", "sha256", "imports"):
        require_equal("Windows " + key, record["first"][key], record["second"][key])
    behavior = load(second / "behavior.json")
    require_equal("Windows behavior", load(first / "behavior.json"), behavior)
    require_equal("Windows test runtime", record["second"]["runtime"], behavior["runtime"])
    return behavior["behavior"]


def cross_check(behavior, observed):
    for name in CASES:
        item = behavior[name]
        for kind in ("types", "ir", "stdout"):
            text = item["run"][kind] if kind == "stdout" else item[kind]
            key = name + "." + kind
            require_equal("cross-platform " + key, sha(text), observed[key])


def guest(source, folder, regression, target, behavior):
    record = linux.verify(folder, target)
    seed = inspect(source / PACKAGES[target] / "eidosc", target)
    require_equal("switch to Linux", seed, record["first"]["seed"])
    cross_check(behavior, record["behavior"])
    services(folder / "second/runtime.o", target)
    required = sorted(Path(s).name for s in linux_cases.cases())
    completed = load(regression / "regression.json")
    require_equal("regression results", required, completed["passed"])
    require_equal("regression tools", load(folder / "tools.json"), load(regression / "tools.json"))
    cases = []
    for i, shard in enumerate(completed["shards"]):
        require_equal("test compiler", record["second"]["image"], shard["seed"])
        require_equal("test runtime", record["second"]["runtime"], shard["runtime"])
        log = (regression / f"corpus-{i}/serial.log").read_bytes().replace(b"\r", b"").decode()
        if f"VERIFIED {target} regression\nGuest terminated with status 0\n" not in log:
            raise ValueError("incomplete Linux regression")
        seen = [s[7:] for s in log.splitlines() if s.startswith("PASSED ")]
        require_equal("test names in serial log", shard["passed"], seen)
        cases.extend(seen)
    require_equal("complete Linux test suite", required, sorted(cases))


def stage_rust_support(backend, out):
    # The optional emitter inlines these source fragments. They belong to
    # the SDK, never to the isolated self-hosting builds or their toolchain.
    text = backend.read_text(encoding="utf8")
    fragments = set(re.findall(r'"((?:src/(?:native/)?|runtime/)[a-zA-Z0-9_]+\.rs)"', text))
    if not {"src/graph.rs", "src/native/runtime.rs", "runtime/integer.rs"} <= fragments:
        raise ValueError("incomplete Rust runtime source list")
    for name in sorted(fragments):
        original = ROOT / name
        require_equal("Rust fragment " + name, digest(original), digest(copy(original, out / name)))


def stage(source, folders, target, out):
    out.mkdir()
    program = "eidosc.exe" if target == WINDOWS else "eidosc"
    dest = copy(folders[target] / "second" / program, out / "bin" / program)
    if os.name != "nt":
        dest.chmod(0o755)
    for triple, folder in folders.items():
        copy(folder / "second/runtime.o", out / "objects" / triple / "standalone/eidos_format.o")
    for name, checksum in load(source / "inputs.json")["inputs"].items():
        if name.startswith(("stdlib/", "src/", "compiler/", "runtime/native/")):
            path = copy(source / "inputs" / name, out / name)
            require_equal("staged " + name, checksum, digest(path))
    stage_rust_support(out / "compiler/src/rust_unit.eidos", out)
    for license_file in [ROOT / "LICENSE", *sorted((ROOT / "runtime").glob("*-LICENSE.txt"))]:
        copy(license_file, out / license_file.relative_to(ROOT))
    files = inventory(out)
    save(out / "manifest.json", {"format": 1, "host": target, "files": files})
    print(target, dest, digest(dest))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("switch", type=Path)
    parser.add_argument("output", type=Path, help="new output directory")
    parser.add_argument("--x86_64", type=Path, nargs=2, required=True, metavar=("BUILDS", "TESTS"))
    parser.add_argument("--aarch64", type=Path, nargs=2, required=True, metavar=("BUILDS", "TESTS"))
    args = parser.parse_args()
    require_equal("immutable inputs", load(args.switch / "inputs.json")["inputs"],
                  inventory(args.switch / "inputs"))
    behavior = windows(args.switch)
    folders = {WINDOWS: args.switch}
    for arch in ("x86_64", "aarch64"):
        target = arch + "-unknown-linux-gnu"
        builds, tests = getattr(args, arch)
        guest(args.switch, builds, tests, target, behavior)
        folders[target] = builds
    args.output.mkdir(parents=True)
    for target, name in PACKAGES.items():
        stage(args.switch, folders, target, args.output / name)


if __name__ == "__main__":
    main()
