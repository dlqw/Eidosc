"""Measure a local application build or summarize a saved --function-report log.

Use a locked project and repeat --link for the application's native inputs.
The process memory sample includes the compiler and its live descendants.
No application is launched. For a cache comparison, supply --cache-dir and
invoke again with the same inputs. A whole-program run without a cache
profiles functions by default. Use --codegen-units to time parallel code
generation without profiling, or --debug --incremental with a cache.
"""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import subprocess
import time
import tempfile


def summarize(lines):
    phases, functions, frames = {}, {}, {}
    cache = units = None
    for line in lines:
        if match := re.match(r"build (\w+) (\d+) ns", line):
            phases[match[1]] = int(match[2])
        elif match := re.match(r"function (.+) @(\S+) irBytes=(\d+) emitNs=(\d+)", line):
            name, symbol, size, elapsed = match.groups()
            functions[symbol] = (name, int(size), int(elapsed))
        elif match := re.search(r"(\d+) stack bytes in function '([^']+)'", line):
            frames[match[2]] = int(match[1])
        elif match := re.match(r"codegen units=(\d+)", line):
            units = int(match[1])
        elif line.startswith("LLVM cache "):
            cache = line.strip()

    def owner(symbol):
        # The by-address worker and loan variants belong to the same source.
        key = symbol.removeprefix("value.")
        name = functions.get(key, (symbol,))[0]
        return functions.get(name, (name,))[0]

    groups = defaultdict(lambda: {"definitions": 0, "irBytes": 0, "emitNs": 0})
    for key, (_, size, elapsed) in functions.items():
        group = groups[owner(key)]
        group["definitions"] += 1
        group["irBytes"] += size
        group["emitNs"] += elapsed

    def largest(field):
        rows = ((name, row) for name, row in groups.items() if name != "<helper>")
        return [{"name": name, **row} for name, row in
                sorted(rows, key=lambda item: item[1][field], reverse=True)[:20]]

    return {
        "buildNs": phases, "cache": cache, "codegenUnits": units,
        "reportedDefinitions": len(functions),
        "reportedFrames": len(frames),
        "largestFrames": [
            {"name": owner(key), "symbol": key, "stackBytes": frames[key]}
            for key in sorted(frames, key=frames.get, reverse=True)[:20]],
        "largestDefinitionsBySource": largest("irBytes"),
        "slowestEmissionBySource": largest("emitNs"),
        "mostDefinitionsBySource": largest("definitions"),
        "helpers": groups.get("<helper>"),
    }


def build(args):
    try:
        import psutil
    except ImportError:
        psutil = None
    target = args.output.resolve()
    target.parent.mkdir(parents=True, exist_ok=True)
    cmd = [args.compiler, "build", args.project, "--entry-only", "--locked", "--offline",
           "--standalone", "--timings", "--cache-stats", "--specialization-budget",
           str(args.specialization_budget), "-o", target]
    if args.codegen_units:
        cmd.extend(["--codegen-units", args.codegen_units])
    if args.debug:
        cmd.append("--debug")
    if args.cache_dir:
        cmd.extend(["--cache-dir", args.cache_dir])
        if args.incremental:
            cmd.append("--incremental")
    else:
        cmd.append("--no-cache")
        if not args.codegen_units:
            cmd.append("--function-report")
    for link in args.link:
        cmd.extend(["--link", link])
    peak = None
    start = time.perf_counter_ns()
    with tempfile.NamedTemporaryFile(dir=target.parent, prefix=target.name + ".",
                                     suffix=".build.log", delete=False) as log:
        with subprocess.Popen(cmd, stdout=log, stderr=log) as process:
            while process.poll() is None:
                if psutil:
                    try:
                        root = psutil.Process(process.pid)
                        total = root.memory_info().rss
                        for child in root.children(recursive=True):
                            try:
                                total += child.memory_info().rss
                            except psutil.Error:
                                pass
                        peak = max(peak or 0, total)
                    except psutil.Error:
                        pass
                try:
                    process.wait(timeout=0.1)
                except subprocess.TimeoutExpired:
                    pass
    wall = time.perf_counter_ns() - start
    if process.returncode:
        raise SystemExit(f"Build failed with status {process.returncode}. See {log.name}")
    return Path(log.name), {"log": log.name, "wallNs": wall, "sampledProcessTreeRssBytes": peak,
                            "executableBytes": target.stat().st_size}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--log", type=Path)
    mode.add_argument("--project", type=Path)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--link", action="append", default=[], type=Path)
    parser.add_argument("--specialization-budget", type=int, default=25000)
    parser.add_argument("--debug", action="store_true")
    parser.add_argument("--cache-dir", type=Path)
    parser.add_argument("--incremental", action="store_true")
    parser.add_argument("--codegen-units", choices=["auto", *map(str, range(1, 17))])
    parser.add_argument("--max-frame-bytes", type=int)
    args = parser.parse_args()
    if args.project and not (args.compiler and args.output):
        parser.error("--project requires --compiler and --output")
    if args.incremental and not args.cache_dir:
        parser.error("--incremental requires --cache-dir")
    if args.codegen_units and (args.incremental or args.debug):
        parser.error("--codegen-units requires a whole optimized build")
    if (args.cache_dir or args.codegen_units) and args.max_frame_bytes is not None:
        parser.error("Frame limits require a profiled build")
    log, metrics = (args.log, {}) if args.log else build(args)
    with log.open(encoding="utf-8", errors="replace") as lines:
        report = summarize(lines)
    print(json.dumps({**metrics, **report}, indent=2, ensure_ascii=False))
    if args.max_frame_bytes is not None:
        if not report["largestFrames"] or "total" not in report["buildNs"]:
            raise SystemExit("Incomplete build or missing frame data")
        if report["largestFrames"][0]["stackBytes"] > args.max_frame_bytes:
            raise SystemExit("Fixed stack frame exceeded limit")


if __name__ == "__main__":
    main()
