"""Measure clean processes and one incremental session on identical snapshots."""
import argparse
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import threading
import time

import psutil  # Measurement host only. Never imported by the compiler or runtime.

from rebuild import sources
from seed import ROOT, digest, save


def prepare(name, base):
    if name == "compiler":
        sources(base)
        project = base / "compiler"
        file = project / "src/atomic_file.eidos"
        before, after = b"reserve(Location.parent(cwd, to)?, 8)", b"reserve(Location.parent(cwd, to)?, 9)"
    else:
        file = project = base / (name + ".eidos")
        if name == "readings":
            file.write_bytes((ROOT / "examples/readings.eidos").read_bytes())
            before, after = b"inc := add(1)", b"inc := add(2)"
        else:
            file.write_bytes(b"main :: () => 42;\n")
            before, after = b"42", b"43"
    source = file.read_bytes()
    if source.count(before) != 1:
        raise ValueError(f"fixture changed: {file}")
    return project, file, [source, source.replace(before, after)]


def measure(proc, action):
    timer = threading.Timer(300, proc.kill)
    timer.start()
    try:
        child = psutil.Process(proc.pid)
        stop = threading.Event()
        peaks = [0]

        def sample():
            while True:
                try:
                    stats = child.memory_info()
                    peaks[0] = max(peaks[0], getattr(stats, "peak_wset", stats.rss))
                except psutil.NoSuchProcess:
                    break
                if stop.wait(.005):
                    break

        monitor = threading.Thread(target=sample)
        monitor.start()
        try:
            return action(), peaks
        finally:
            stop.set()
            monitor.join()
    finally:
        timer.cancel()


def request(proc):
    proc.stdin.write(b"\n")
    proc.stdin.flush()
    result = json.loads(proc.stdout.readline())
    if result["status"] or result["diagnostics"]:
        raise ValueError(result)
    return result


def trial(cmd, env, session, incremental):
    start = time.perf_counter_ns()
    if incremental:
        reply, peaks = measure(session, lambda: request(session))
    else:
        with subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            (out, err), peaks = measure(proc, proc.communicate)
            if proc.returncode or out or err:
                raise ValueError((out, err))
            reply = {"cache": "clean"}
    return dict(elapsed_ns=time.perf_counter_ns() - start, peak_bytes=peaks[0], **reply)


def compare(name, args, log):
    env = dict(os.environ, EIDOS_SYSROOT=str(ROOT))
    groups = {}
    with tempfile.TemporaryDirectory(prefix="eidos timings ") as temp:
        project, file, variants = prepare(name, Path(temp))
        cmd = [args.compiler, "check", project, "--offline", "--no-cache"]
        if name == "compiler":
            cmd.append("--locked")
        profile = subprocess.run([*cmd, "--timings"], check=True, env=env, timeout=300, capture_output=True)
        (args.output / (name + ".log")).write_bytes(profile.stderr)
        with subprocess.Popen([*cmd, "--incremental"], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, env=env) as session:
            try:
                first, _ = measure(session, lambda: request(session))
                if first["cache"] != "miss":
                    raise ValueError(first)
                for edit in ("unchanged", "local"):
                    for i in range(args.samples):
                        if edit == "local":
                            file.write_bytes(variants[(i + 1) % 2])
                        content = digest(file)
                        for mode in ([False, True] if i % 2 == 0 else [True, False]):
                            data = trial(cmd, env, session, mode)
                            if mode and (edit == "unchanged") != (data["cache"] == "unchanged"):
                                raise ValueError(data)
                            key = "-".join([name, edit, "incremental" if mode else "clean"])
                            groups.setdefault(key, []).append(data)
                            print(json.dumps(dict(group=key, index=i, input=content, **data)),
                                  file=log, flush=True)
            finally:
                session.stdin.close()
                session.wait(timeout=30)
            if session.returncode:
                raise ValueError(f"unexpected compiler exit {session.returncode}")
    for key, values in groups.items():
        times = sorted(v["elapsed_ns"] for v in values)
        result = dict(median_ms=statistics.median(times) / 1e6,
                      p95_ms=times[math.ceil(.95 * len(times)) - 1] / 1e6,
                      peak_mib=max(v["peak_bytes"] for v in values) / 1048576)
        print(key, result, flush=True)
        yield key, result


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("compiler", type=Path)
    cli.add_argument("output", type=Path)
    cli.add_argument("--samples", type=int, default=7)
    args = cli.parse_args()
    if args.samples < 2:
        cli.error("at least two samples per group")
    args.compiler = args.compiler.resolve(strict=True)
    args.output.mkdir(parents=True, exist_ok=False)
    version = subprocess.check_output([args.compiler, "--version"]).decode().strip()
    summary = dict(compiler=str(args.compiler), sha256=digest(args.compiler), version=version,
                   samples=args.samples, results={})
    with (args.output / "samples.jsonl").open("w", encoding="utf8") as stream:
        for name in ("tiny", "readings", "compiler"):
            summary["results"].update(compare(name, args, stream))
            save(args.output / "summary.json", summary)
