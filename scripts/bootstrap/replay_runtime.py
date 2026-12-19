"""Run previously checked raw runtime cases on a Linux target under QEMU."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from linux import Initramfs, boot
from seed import FLAGS, ROOT, digest, save
from selfhost import inspect
from test_runtime import file_request_probe

INPUTS = {"floats.txt", "frames.dat", "integers.txt", "regional.txt", "unicode.dat", "zones.txt"}


def read_case(folder):
    record = json.loads((folder / "case.json").read_bytes())
    name = record["input"]
    if name not in INPUTS or not re.fullmatch(r"[a-z]+-[0-9a-f]{16}", folder.name):
        raise ValueError(f"unexpected case: {folder}")
    files = {file: (folder / file).read_bytes() for file in ["probe.eidos", name, "expected"]}
    hashes = {key: hashlib.sha256(data).hexdigest() for key, data in files.items()}
    if hashes != record["sha256"] or folder.name != Path(name).stem + "-" + hashes["probe.eidos"][:16]:
        raise ValueError(f"modified corpus: {folder}")
    return name, files


def replay(args, work):
    target = args.arch + "-unknown-linux-gnu"
    cases = sorted(p.parent for p in args.corpus.glob("*/case.json"))
    if not cases:
        raise ValueError("empty corpus")
    script = ["#!/bin/busybox sh", "export PATH=/bin", "/bin/busybox --install -s /bin",
              "ulimit -s 65536", "mount -t proc proc /proc"]
    image = work / "guest.cpio"
    records = {}
    with image.open("wb") as stream:
        fs = Initramfs(stream)
        fs.tools(args.tools)
        fs.add("proc", mode=0o40755)
        requests = file_request_probe(work, target, args.runtime)
        records["requests"] = dict(binary=inspect(requests, target))
        fs.add("requests", requests.read_bytes(), 0o100755)
        script += ["timeout 60 /requests >out 2>err && test ! -s out && test ! -s err && "
                   "echo PASS-requests || echo FAIL-requests-$?"]
        for folder in cases:
            key = folder.name
            name, files = read_case(folder)
            binary = work / key
            subprocess.run([args.compiler, "build", folder / "probe.eidos", *FLAGS,
                            "--target", target, "--runtime-object", args.runtime, "-o", binary],
                           env=dict(os.environ, EIDOS_SYSROOT=str(ROOT)), timeout=300, check=True)
            records[key] = dict(binary=inspect(binary, target), manifest=digest(folder / "case.json"))
            fs.add(key + "/probe", binary.read_bytes(), 0o100755)
            fs.add(key + "/" + name, files[name])
            fs.add(key + "/expected", files["expected"])
            script += [f"cd /{key} || exit 1", f"echo START-{key}",
                       f"timeout {args.case_timeout} ./probe >out 2>err && test ! -s err && cmp expected out && "
                       f"echo PASS-{key} || {{ echo FAIL-{key}-$?; head -c 1024 err; }}",
                       "rm -f out err"]
        fs.add("init", ("\n".join(script) + "\necho FINISHED\npoweroff -f\n").encode(), 0o100755)
        fs.finish()
    log = args.output / "guest.log"
    boot(args.qemu, args.kernel, args.arch, image, log, args.timeout, args.memory)
    messages = log.read_text(errors="replace").splitlines()
    if ("FINISHED" not in messages or [s for s in messages if s.startswith("PASS-")] !=
            ["PASS-" + key for key in records]):
        raise ValueError(f"incomplete or mismatched runtime cases: {log}")
    result = dict(compiler=digest(args.compiler), runtime=digest(args.runtime), target=target,
                  tools=digest(args.tools), kernel=digest(args.kernel), qemu=digest(args.qemu),
                  cases=records)
    save(args.output / "verified.json", result)
    print(f"verified {len(cases)} runtime streams and file requests for {target}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for item in ("compiler", "runtime", "corpus", "output"):
        cli.add_argument(item, type=Path)
    cli.add_argument("arch", choices=["x86_64", "aarch64"])
    for item in ("qemu", "kernel", "tools"):
        cli.add_argument("--" + item, type=Path, required=True)
    cli.add_argument("--timeout", type=int, default=7200)
    cli.add_argument("--case-timeout", type=int, default=2400)
    cli.add_argument("--memory", type=int, default=1536)
    options = cli.parse_args()
    if options.case_timeout <= 0 or options.timeout <= 0:
        cli.error("timeouts must be positive")
    options.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=options.output) as work_dir:
        replay(options, Path(work_dir))
