"""Build and run native Linux list comparisons. Run on a matching physical CPU."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import time

from measure import expected


def build(args):
    args.folder.mkdir(parents=True, exist_ok=False)
    for name in ("before", "current"):
        archive = args.folder / (name + ".a")
        compiler = getattr(args, name).resolve(strict=True)
        source = Path(__file__).with_name("materialized.eidos")
        subprocess.run([compiler, "emit", source, "--target", args.arch+"-unknown-linux-musl",
                        "--entry", "main", "--emit", "lib", "-o", archive], check=True)
        subprocess.run(["zig", "cc", "-target", args.arch+"-linux-musl", "-static", "-O2",
                        "-ffp-contract=off", archive, "-lm", "-pthread", "-o", args.folder/name],
                       check=True)


def sample(binary, mode, count, oracle):
    # These programs print just two integers. Collect each child's own high
    # water mark, rather than the maximum across all earlier child processes.
    reader, writer = os.pipe()
    try:
        pid = os.posix_spawn(binary, [str(binary), mode, str(count)], os.environ,
                             file_actions=[(os.POSIX_SPAWN_DUP2, writer, 1)])
    except BaseException:
        os.close(reader)
        raise
    finally:
        os.close(writer)
    try:
        deadline = time.monotonic() + 120
        while True:
            done, status, usage = os.wait4(pid, os.WNOHANG)
            if done:
                break
            if time.monotonic() > deadline:
                os.kill(pid, 9)
                os.waitpid(pid, 0)
                raise TimeoutError((binary, mode))
            time.sleep(.005)
        if os.waitstatus_to_exitcode(status) != 0:
            raise RuntimeError((binary, mode, status))
        result, ns = map(int, os.read(reader, 4096).split())
        if result != oracle or ns <= 0 or usage.ru_maxrss <= 0:
            raise ValueError((binary, mode, result, oracle, ns, usage.ru_maxrss))
        return [ns, usage.ru_maxrss]
    finally:
        os.close(reader)


def run(args):
    import resource
    names = ["before", "current"]
    if platform.system() != "Linux" or platform.machine() != args.arch:
        raise RuntimeError("Run on the matching Linux architecture without emulation")
    metadata = {}
    for name in names:
        data = (args.folder/name).read_bytes()
        machine = {"aarch64": 183, "x86_64": 62}[args.arch]
        if data[:6] != b"\x7fELF\x02\x01" or int.from_bytes(data[18:20], "little") != machine:
            raise ValueError("ELF target mismatch")
        metadata[name] = hashlib.sha256(data).hexdigest()
    limit = args.stack_kib * 1024
    stack = resource.getrlimit(resource.RLIMIT_STACK)
    if stack[1] != resource.RLIM_INFINITY and limit > stack[1]:
        raise ValueError("Requested stack exceeds the host hard limit")
    count = 1048576
    _, unique, shared = expected(count)
    result = {"system": platform.platform(), "programs": metadata, "nodes": count,
              "stack_kib": args.stack_kib, "runs": args.runs, "warmup": 3}
    resource.setrlimit(resource.RLIMIT_STACK, (limit, stack[1]))
    try:
        for mode, oracle in [("unique", unique), ("shared", shared)]:
            observations = {name: [] for name in names}
            for trial in range(-3, args.runs):
                for name in names if trial % 2 == 0 else reversed(names):
                    pair = sample(args.folder/name, mode, count, oracle)
                    observations[name].append(pair)
            summary = {}
            for name, pairs in observations.items():
                ns, peak = zip(*pairs[3:])
                summary[name] = {"median_ms": statistics.median(ns)/1e6,
                                 "p95_ms": sorted(ns)[math.ceil(.95*len(ns))-1]/1e6,
                                 "peak_mib": statistics.median(peak)/1024}
            result[mode] = {"checksum": oracle, "samples_ns_kib": observations, "summary": summary}
    finally:
        resource.setrlimit(resource.RLIMIT_STACK, stack)
    print(json.dumps(result))


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("action", choices=("build", "run"))
    cli.add_argument("--folder", type=Path, required=True)
    cli.add_argument("--arch", choices=("x86_64", "aarch64"), required=True)
    cli.add_argument("--before", type=Path)
    cli.add_argument("--current", type=Path)
    cli.add_argument("--runs", type=int, default=31)
    cli.add_argument("--stack-kib", type=int, default=1024)
    args = cli.parse_args()
    if args.action == "build":
        if not (args.before and args.current):
            cli.error("building requires --before and --current compilers")
        build(args)
    else:
        if args.runs < 1 or args.stack_kib < 1:
            cli.error("runs and stack size must be positive")
        run(args)


if __name__ == "__main__":
    main()
