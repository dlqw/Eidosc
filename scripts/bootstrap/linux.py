"""Assemble a networkless Linux guest for a native self-hosting pass."""
import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import json
import os
import re
from pathlib import Path, PurePosixPath
import subprocess
import tarfile

import linux_cases
from seed import CASES, digest, inventory, require_equal, save
from selfhost import PACKAGES, inspect, load
from test_runtime import REQUIRED, ROOT

HERE = Path(__file__).resolve().parent


class Initramfs:
    """Write Linux newc entries without depending on the host's file modes."""

    def __init__(self, out):
        self.out = out
        self.entries = {}

    def write(self, payload):
        self.out.write(payload)
        self.out.write(b"\0" * (-self.out.tell() % 4))

    def add(self, path, data=b"", mode=0o100644):
        path = PurePosixPath(path)
        if path.is_absolute() or ".." in path.parts or not path.parts:
            raise ValueError(path)
        for parent in reversed(path.parents):
            if parent.parts and str(parent) not in self.entries:
                self.add(parent, mode=0o40755)
        name = str(path)
        if name in self.entries:
            raise ValueError("duplicate initramfs entry " + name)
        self.entries[name] = [oct(mode), hashlib.sha256(data).hexdigest()]
        encoded = name.encode() + b"\0"
        fields = [len(self.entries), mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(encoded), 0]
        self.write(b"070701" + b"".join(b"%08x" % n for n in fields) + encoded)
        self.write(data)

    def tools(self, archive):
        commands = {"bin/busybox", "bin/strace", "bin/llvm-readobj", "bin/llvm-nm",
                    "tools/opt", "tools/llc", "tools/ld.lld"}
        with tarfile.open(archive) as bundle:
            for entry in bundle:
                if entry.isdir():
                    continue
                name = entry.name
                if name not in commands and not (
                        name.startswith(("lib/", "usr/lib/")) and ".so" in name):
                    raise ValueError("unexpected guest tool " + name)
                if entry.issym() and name not in commands:
                    self.add(name, entry.linkname.encode(), 0o120777)
                elif entry.isfile():
                    self.add(name, bundle.extractfile(entry).read(), 0o100755)
                else:
                    raise ValueError(name)
        missing = commands - self.entries.keys()
        if missing:
            raise ValueError(f"guest tools missing: {missing}")

    def finish(self):
        self.add("TRAILER!!!", mode=0)
        self.out.write(b"\0" * (-self.out.tell() % 512))


def boot(qemu, kernel, arch, image, log, timeout, memory=2560, accel="tcg"):
    arm = arch == "aarch64"
    platform = ["-M", "virt", "-cpu", "max"] if arm else ["-M", "pc", "-cpu", "max"]
    console = "ttyAMA0" if arm else "ttyS0"
    if accel == "whpx":
        platform = ["-M", "pc"]
    args = [qemu, *platform, "-accel", accel, "-smp", "1", "-m", str(memory),
            "-display", "none", "-serial", "stdio", "-monitor", "none", "-nic", "none",
            "-no-reboot", "-kernel", kernel, "-initrd", image,
            "-append", f"console={console} rdinit=/init panic=-1 quiet"]
    with log.open("wb") as stream:
        subprocess.run(args, stdin=subprocess.DEVNULL, stdout=stream, stderr=subprocess.STDOUT,
                       timeout=timeout, check=True,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))


def assemble(args, seed, mode, out, corpus=None):
    metadata = load(args.source / "inputs.json")
    root = args.source / "inputs"
    require_equal("sources", metadata["inputs"], inventory(root))
    with out.open("xb") as stream:
        fs = Initramfs(stream)
        fs.tools(args.tools)
        fs.add("proc", mode=0o40755)
        fs.add("target", args.target.encode())
        fs.add("package", PACKAGES[args.target].encode())
        fs.add("mode", mode.encode())
        fs.add("init", (HERE / "guest.sh").read_bytes().replace(b"\r\n", b"\n"), 0o100755)
        fs.add("seed/eidosc", seed.read_bytes(), 0o100755)
        for name, checksum in metadata["inputs"].items():
            if name.startswith(("tools/", "lib/")):
                continue
            if Path(name).suffix not in {".eidos", ".txt", ".ll", ".lock", ".toml", ".hex"}:
                raise ValueError("unexpected source " + name)
            fs.add("source/" + name, (root / name).read_bytes())
            require_equal(name, checksum, fs.entries["source/" + name][1])
        fs.add("expected/exports", ("\n".join(sorted(REQUIRED)) + "\n").encode())
        if mode == "test":
            fs.add("test.sh", (HERE / "guest_test.sh").read_bytes().replace(b"\r\n", b"\n"))
            fs.add("source/services.eidos", (ROOT / "tests/fixtures/runtime_services.eidos").read_bytes())
            for name, case in load(args.source / "expected.json").items():
                fs.add("expected/" + name, (case["stderr"] or case["stdout"]).encode())
        if mode == "regression":
            objdump = args.tools.with_name(args.arch + "-objdump")
            fs.add("tools/llvm-objdump", objdump.read_bytes(), 0o100755)
            fs.add("regression.sh", (HERE / "guest_cases.sh").read_bytes().replace(b"\r\n", b"\n"))
            linux_cases.include(fs, args.arch, out.parent, corpus)
        fs.finish()
    save(out.with_suffix(".json"), fs.entries)


def extract(log, folder, name):
    start = b"\nBEGIN " + name.encode() + b"\n"
    end = b"\nEND " + name.encode() + b"\n"
    if log.count(start) != 1 or log.count(end) != 1:
        raise ValueError("missing guest output " + name)
    content = log.split(start)[1].split(end)[0].replace(b"\n", b"")
    raw = gzip.decompress(base64.b64decode(content, validate=True))
    sha256 = hashlib.sha256(raw).hexdigest()
    if log.splitlines().count((sha256 + "  /cell/work/" + name).encode()) != 1:
        raise ValueError("corrupt serial transfer " + name)
    with (folder / name).open("xb") as stream:
        stream.write(raw)


def run(args, seed, label, mode, corpus=None):
    folder = args.output / label
    folder.mkdir()
    image = folder / "initrd"
    log = folder / "serial.log"
    record = dict(seed=inspect(seed, args.target), mode=mode, target=args.target)
    assemble(args, seed, mode, image, corpus)
    print("booting", label, log, flush=True)
    boot(args.qemu, args.kernel, args.arch, image, log, args.timeout, args.memory, args.accel)
    output = log.read_bytes().replace(b"\r", b"")
    if f"VERIFIED {args.target} {mode}\nGuest terminated with status 0\n".encode() not in output:
        raise ValueError(f"{label} failed: {output[-1200:]!r}")
    if mode == "rebuild":
        for name in ("runtime.o", "eidosc"):
            extract(output, folder, name)
        record.update(image=inspect(folder / "eidosc", args.target), runtime=digest(folder / "runtime.o"))
    elif mode == "test":
        record["behavior"] = results(output)
    else:
        record["passed"] = re.findall(r"^PASSED (\w+)$", output.decode(), re.M)
        require_equal("Linux regression", [Path(name).name for name in corpus],
                      record["passed"])
        record["runtime"] = re.search(r"^([a-f0-9]{64})  /cell/work/runtime.o$",
                                      output.decode(), re.M).group(1)
    save(folder / "artifacts.json", record)
    print(label, record, flush=True)
    image.unlink()
    return record


def results(output):
    pairs = re.findall(r"^RESULT ([\w.-]+) ([0-9a-f]{64})$", output.decode(), re.M)
    expected = {"runtime", "type-error", "effect-error", "invalid-args", "changed", "broken", "services"}
    expected.update(name + "." + kind for name in CASES for kind in ("types", "ir", "binary", "stdout"))
    require_equal("observations", sorted(expected), sorted(name for name, _ in pairs))
    return dict(pairs)


def verify(folder, target):
    seed = load(folder / "first/artifacts.json")
    next_pass = load(folder / "second/artifacts.json")
    require_equal("seed of second generation", seed["image"], next_pass["seed"])
    behavior = []
    for label, record in [("first", seed), ("second", next_pass)]:
        require_equal(label + " executable", record["image"], inspect(folder / label / "eidosc", target))
        require_equal(label + " object", record["runtime"], digest(folder / label / "runtime.o"))
        require_equal(label + " runtime", seed["runtime"], record["runtime"])
        require_equal(label + " compiler", seed["image"], record["image"])
        test = folder / (label + "-tests")
        require_equal(label + " tested image", record["image"], load(test / "artifacts.json")["seed"])
        for path, mode in [(folder / label, "rebuild"), (test, "test")]:
            transcript = (path / "serial.log").read_bytes().replace(b"\r", b"")
            end = f"VERIFIED {target} {mode}\nGuest terminated with status 0\n".encode()
            if transcript.count(end) != 1:
                raise ValueError("incomplete guest run " + str(path))
        observed = results(transcript)
        require_equal(label + " runtime in behavior tests", record["runtime"], observed["runtime"])
        behavior.append(observed)
    require_equal("two generations of tests", *behavior)
    return {"first": seed, "second": next_pass, "behavior": behavior[0]}


def regression(args, seed):
    folder = args.regression
    verified = verify(folder, args.target)
    require_equal("tools", load(folder / "tools.json"), load(args.output / "tools.json"))
    previous = verified["first"]
    require_equal("initial seed", previous["seed"], inspect(seed, args.target))

    def check(pair):
        index, corpus = pair
        record = run(args, folder / "second/eidosc", f"corpus-{index}", "regression", corpus)
        require_equal("runtime for regression", previous["runtime"], record["runtime"])
        return record

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(check, enumerate(linux_cases.groups(args.jobs))))
    passed = sorted(name for record in results for name in record["passed"])
    require_equal("all tests", sorted(Path(s).name for s in linux_cases.cases()), passed)
    save(args.output / "regression.json", {"shards": results, "passed": passed})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="output of selfhost.py")
    parser.add_argument("output", type=Path)
    parser.add_argument("arch", choices=["x86_64", "aarch64"])
    for name in ["qemu", "kernel", "tools"]:
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--memory", type=int, help="MiB per VM (4608 for AArch64 builds, otherwise 2560)")
    parser.add_argument("--accel", default="tcg", choices=["tcg", "whpx"])
    parser.add_argument("--timeout", type=int, default=10800)
    parser.add_argument("--regression", type=Path, metavar="BUILDS",
                        help="test the last compiler after comparing both generations")
    parser.add_argument("--jobs", type=int, choices=range(1, 9), default=1,
                        help="number of independent VMs for the regression corpus")
    args = parser.parse_args()
    if args.memory is None:
        args.memory = 4608 if args.arch == "aarch64" and not args.regression else 2560
    if args.arch != "x86_64" and args.accel == "whpx":
        parser.error("WHPX requires x86_64")
    args.output.mkdir(parents=True)
    args.target = args.arch + "-unknown-linux-gnu"
    seed = args.source / PACKAGES[args.target] / "eidosc"
    require_equal("seed", load(seed.parent / "artifacts.json")["sha256"], digest(seed))
    save(args.output / "tools.json", {str(p): digest(p) for p in [args.tools, args.kernel, args.qemu]})
    if args.regression:
        regression(args, seed)
        return
    a = run(args, seed, "first", "rebuild")
    first = args.output / "first/eidosc"
    b = run(args, first, "second", "rebuild")
    for key in ("image", "runtime"):
        require_equal("successive " + key, a[key], b[key])
    second = args.output / "second/eidosc"
    run(args, first, "first-tests", "test")
    run(args, second, "second-tests", "test")
    save(args.output / "verified.json", verify(args.output, args.target))


if __name__ == "__main__":
    main()
