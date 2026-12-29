"""Check every standalone allocation, worker and join on three targets."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from linux import Initramfs, boot
from linux_cases import cases, include, module_bytes
from seed import ROOT
from selfhost import inspect
from test_runtime import WINDOWS, ARM, STATUS, failure_runtime, link_probe


def run(cmd, out=None):
    result = subprocess.run(cmd, capture_output=True, timeout=180,
                            env=dict(os.environ, EIDOS_SYSROOT=str(ROOT)))
    if result.returncode or result.stderr or (out is not None and result.stdout != out):
        raise ValueError((cmd, result.returncode, result.stdout, result.stderr))


def checked(args, folder, target, name, count):
    llvm = folder / (name + ".ll")
    run([args.compiler, "build", ROOT / "tests/fixtures" / (name + ".eidos"),
         "--offline", "--no-cache", "--target", target, "--emit", "llvm", "-o", llvm])
    return instrument(llvm, target, args.runtime, count)


def instrument(llvm, target, runtime, count):
    folder, name = llvm.parent, llvm.stem
    text = llvm.read_text(encoding="utf8")
    hooks = ["host_alloc", "host_free", "host_realloc", "main"]
    if count:
        hooks.extend(["launch", "join"])
    for key in hooks:
        old = "@eidos_" + key + "("
        if old not in text:
            raise ValueError("missing instrumentation point " + old)
        text = text.replace(old, "@checked_" + key.removeprefix("host_") + "(")
    llvm.write_text(text, encoding="utf8")
    objects = []
    for src in (llvm, ROOT / "tests/fixtures/async_lifetimes.c"):
        obj = folder / (src.stem + ".o")
        flags = ["-mno-outline-atomics"] if target == ARM else []
        if src == llvm:
            attrs = ["-mattr=-outline-atomics"] if target == ARM else []
            run([os.getenv("LLC", "llc"), "-mtriple=" + target, "-O2", "-filetype=obj",
                 *attrs, src, "-o", obj])
        else:
            run([os.getenv("CLANG", "clang"), "-target", target, "-ffreestanding", "-O2",
                 "-fno-stack-protector", "-DEXPECTED=" + str(count), *flags, "-c", src, "-o", obj])
        objects.append(obj)
    return link_probe(target, folder / (name + (".exe" if target == WINDOWS else "")),
                      runtime, *objects)


def exercise(args, folder):
    arch = args.arch
    target = WINDOWS if arch == "win64" else arch + "-unknown-linux-gnu"
    programs = {}
    for name, count in [("async_generations", 3), ("async_race", 64),
                        ("async_slots", 0), ("async_slot_race", 66)]:
        programs[name] = checked(args, folder, target, name, count)
    if target == WINDOWS:
        for name, binary in programs.items():
            for i in range(8):
                run([binary], out=b"true\n")
            print("PASS", target, name, "8 repetitions")
        return
    rt = folder / "failure.o"
    for name, text, mode, dest in (
        ("heap", failure_runtime(target), ["--freestanding", "--emit", "runtime"], rt),
        ("failure", STATUS, ["--standalone", "--runtime-object", rt], folder / "failure"),
    ):
        src = folder / (name + ".eidos")
        src.write_text(text, encoding="utf8")
        run([args.compiler, "build", src, "--offline", "--no-cache", "--target", target,
             *mode, "-o", dest])
    programs["failure"] = folder / "failure"
    names = {"host_permissions", "file_pair", "ranked_effects", "open_fields", "quantified_results"}
    subset = {k: v for k, v in cases().items() if Path(k).name.removesuffix("_variant") in names}
    image = folder / "guest.cpio"
    with image.open("wb") as stream:
        fs = Initramfs(stream)
        fs.tools(args.tools)
        fs.add("proc", mode=0o40755)
        include(fs, arch, folder, subset)
        for name, binary in programs.items():
            inspect(binary, target)
            fs.add("probe/" + name, binary.read_bytes(), 0o100755)
        for key in subset:
            name = Path(key).name
            src = folder / (name + ".eidos")
            src.write_bytes(module_bytes(key))
            binary = folder / name
            run([args.compiler, "build", src, "--offline", "--no-cache", "--target", target,
                 "--standalone", "--runtime-object", args.runtime, "-o", binary])
            inspect(binary, target)
            fs.add("cell/work/" + name, binary.read_bytes(), 0o100755)
        fs.add("init", INIT.encode(), 0o100755)
        fs.finish()
    log = args.output / "guest.log"
    boot(args.qemu, args.kernel, arch, image, log, 1200, 1280)
    lines = log.read_text(errors="replace").splitlines()
    required = ["PASS-" + name for name in programs] + ["PASS-" + Path(s).name for s in subset]
    if "FINISHED" not in lines or [s for s in lines if s.startswith("PASS-")] != required:
        raise ValueError(lines[-20:])
    print(target, required)


INIT = r"""#!/bin/busybox sh
export PATH=/bin
/bin/busybox --install -s /bin
set -eu
trap 'poweroff -f' EXIT
mount -t proc proc /proc
mkdir -p /dev
if [ ! -c /dev/null ]; then mknod /dev/null c 1 3; fi
ulimit -s 65536
for name in async_generations async_race async_slots async_slot_race; do
    for i in 1 2 3 4 5 6 7 8; do
        echo RUN-$name-$i
        timeout 60 "/probe/$name" >/out 2>/err || { echo exit-$?; exit 1; }
        test ! -s /err
        echo true | cmp - /out
    done
    echo PASS-$name
done
rc=0
timeout 60 /probe/failure >/out 2>/err || rc=$?
test "$rc" = 87 && test ! -s /out && test ! -s /err || exit 1
echo PASS-failure
mkdir /denied /invalid
echo original >/denied/input.txt
echo target >/denied/target.txt
chmod 000 /denied
touch "/invalid/$(printf '\377')"
while read -r name; do
    echo TEST-$name
    if [ "$name" = host_permissions ]; then
        su -s /bin/sh nobody -c /cell/work/host_permissions </dev/null >/out 2>/err
        echo original | cmp - /denied/input.txt
        echo target | cmp - /denied/target.txt
        test ! -e /denied/new.txt
    else
        timeout 60 "/cell/work/$name" </dev/null >/out 2>/err
    fi
    test ! -s /err
    cmp /out "/expected/$name" || { cat /out; exit 1; }
    echo PASS-$name
done </cases
echo FINISHED
"""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("compiler", "runtime", "output"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("arch", choices=["win64", "x86_64", "aarch64"])
    for arg in ("tools", "kernel", "qemu"):
        parser.add_argument("--" + arg, type=Path)
    cli = parser.parse_args()
    if cli.arch != "win64" and not (cli.tools and cli.kernel and cli.qemu):
        parser.error("Linux tests require --tools, --kernel, and --qemu")
    cli.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=cli.output) as work:
        exercise(cli, Path(work))
