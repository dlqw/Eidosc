"""Capture the Rust seed once. Verification and comparison do not use Cargo."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SUFFIX = ".exe" if os.name == "nt" else ""
BINARY = "bin/eidosc" + SUFFIX
BUILD = ["cargo", "build", "--locked", "--release", "--bin", "eidosc",
         "--message-format=json"]
FLAGS = ["--standalone", "--no-cache", "--offline"]
CASES = {
    "readings": ("examples/readings.eidos", "(42, [3, 7], [42, 43, 44])"),
    "weather": ("examples/weather", '(("daily", "°C"), [0, 10, 20, 30])'),
    "standalone": ("examples/standalone.eidos", 'Ok(Ok(("ready", 1, true)))'),
    "integer": ("integer.eidos", "17"),
}
INVALID = "main :: () => 1 + true;\n"


def run(argv, cwd, expected=0):
    proc = subprocess.run(argv, cwd=cwd, capture_output=True, timeout=1800)
    if proc.returncode != expected:
        raise ValueError(f"{argv}: expected exit {expected}, got {proc.returncode}\n"
                         + proc.stderr.decode("utf-8", "replace"))
    return proc


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(folder):
    return {p.relative_to(folder).as_posix(): digest(p)
            for p in sorted(folder.rglob("*")) if p.is_file()}


def save(path, content):
    path.write_text(json.dumps(content, ensure_ascii=False, sort_keys=True,
                               indent=2) + "\n", encoding="utf-8", newline="\n")


def inputs():
    files = [ROOT / name for name in ("Cargo.toml", "Cargo.lock", "build.rs")]
    for folder in ("src", "stdlib", "runtime"):
        for path in (ROOT / folder).rglob("*"):
            rel = path.relative_to(ROOT)
            # The older .NET workspace shares src/ with the Rust compiler.
            if rel.parts[1].startswith("Eidos") or "target" in rel.parts:
                continue
            if path.is_file() and path.suffix in (".rs", ".ll", ".eidos", ".txt", ".h"):
                files.append(path)
    for name in ("examples/readings.eidos", "examples/standalone.eidos"):
        files.append(ROOT / name)
    for path in (ROOT / "examples/weather").rglob("*"):
        if path.is_file() and "target" not in path.relative_to(ROOT).parts:
            files.append(path)
    return {p.relative_to(ROOT).as_posix(): digest(p) for p in sorted(files)}


def tools():
    linker = ("LLD_LINK", "lld-link") if os.name == "nt" else ("LD_LLD", "ld.lld")
    result = {}
    for key, default in (("CLANG", "clang"), linker):
        program = os.environ.get(key, default)
        path = shutil.which(program)
        if not path:
            raise ValueError(f"cannot find {program}")
        version = run([path, "--version"], ROOT).stdout.decode().splitlines()[0]
        result[key] = {"version": version, "sha256": digest(Path(path))}
    return result


def require_equal(label, expected, actual):
    if actual != expected:
        if not isinstance(expected, dict) or not isinstance(actual, dict):
            raise ValueError(f"{label}: expected {expected!r}, got {actual!r}")
        keys = sorted(k for k in expected.keys() | actual.keys()
                      if k not in expected or k not in actual or expected[k] != actual[k])
        key = keys[0]
        raise ValueError(f"{label}: mismatch at {key}: "
                         f"expected {expected.get(key)!r}, got {actual.get(key)!r}")


def report(proc):
    return {"stdout": proc.stdout.decode(), "stderr": proc.stderr.decode(),
            "exit": proc.returncode}


def exercise(compiler, fixtures, work, target):
    shutil.copytree(fixtures, work)
    observed = {}
    for name, (source, line) in CASES.items():
        output = work / (name + SUFFIX)
        args = [compiler, "build", source, *FLAGS, "--target", target, "-o", output]
        if name == "weather":
            args.append("--locked")
        build = run(args, work)
        if build.stderr or not output.is_file():
            raise ValueError(f"unexpected build result for {source}: {build.stderr!r}")
        result = report(run([output], work))
        require_equal(name, {"stdout": line + "\n", "stderr": "", "exit": 0}, result)
        observed[name] = result

    error = report(run([compiler, "check", "type-error.eidos", "--no-cache", "--offline"],
                       work, expected=1))
    # Replace only the known input path. Keep byte positions and caret placement.
    path = work / "type-error.eidos"
    error["stderr"] = error["stderr"].replace(str(path), path.name)
    match = re.match(r"^type-error\.eidos:(\d+):(\d+) \[(E\d+)\]", error["stderr"])
    if error["stdout"] or not match or match.groups() != ("1", "15", "E202"):
        raise ValueError(f"incorrect diagnostic: {error}")
    error["line"], error["column"] = map(int, match.groups()[:2])
    error["code"] = match.group(3)
    observed["type-error"] = error
    return observed


def replay(folder, compiler, target):
    with tempfile.TemporaryDirectory(prefix="eidos-seed-") as temp:
        first, second = [exercise(compiler, folder / "fixtures", Path(temp) / name, target)
                         for name in ("a", "second build 中文")]
    require_equal("independent builds", first, second)
    return first


def capture(folder):
    if folder.exists():
        raise ValueError(f"refusing to replace {folder}")
    before = inputs()
    events = [json.loads(line) for line in run(BUILD, ROOT).stdout.splitlines()]
    artifact, = [e for e in events if e.get("executable") and e["target"]["name"] == "eidosc"]
    script, = [e for e in events if e["reason"] == "build-script-executed"
               and e["package_id"] == artifact["package_id"]]
    out = Path(script["out_dir"])
    host = dict(script["env"])["EIDOS_HOST_TARGET"]
    require_equal("source changed during build", before, inputs())
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder.parent, prefix=".seed-") as temp:
        stage = Path(temp) / "snapshot"
        (stage / "bin").mkdir(parents=True)
        shutil.copy2(artifact["executable"], stage / BINARY)
        image = (stage / BINARY).read_bytes()
        for index in ("runtime_index.rs", "standalone_index.rs"):
            lines = (out / index).read_text(encoding="utf-8")
            objects = re.findall(r'include_bytes!\("([^"]+)"\)', lines)
            if not objects:
                raise ValueError(f"missing runtime objects in {index}")
            for obj in objects:
                data = (out / obj).read_bytes()
                if not data or data not in image:
                    raise ValueError(f"compiler does not embed {obj}")
                dest = stage / "objects" / obj
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(data)
        for name, sha in before.items():
            dest = stage / ("fixtures" if name.startswith("examples/") else "source") / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, dest)
            if digest(dest) != sha:
                raise ValueError(f"source changed: {name}")
        (stage / "fixtures/integer.eidos").write_bytes(b"main :: () => 17;\n")
        (stage / "fixtures/type-error.eidos").write_bytes(INVALID.encode())
        baseline = replay(stage, stage / BINARY, host)
        save(stage / "results.json", baseline)
        save(stage / "manifest.json", {
            "format": 1, "host": host, "build": BUILD, "flags": FLAGS,
            "rustc": run([os.environ.get("RUSTC", "rustc"), "-vV"], ROOT).stdout.decode(),
            "cargo": run(["cargo", "--version"], ROOT).stdout.decode().strip(),
            "tools": tools(), "files": inventory(stage),
        })
        stage.rename(folder)


def verify(folder, compiler=None):
    manifest = json.loads((folder / "manifest.json").read_bytes())
    if manifest["format"] != 1 or manifest["flags"] != FLAGS:
        raise ValueError("incompatible seed manifest or build flags")
    files = inventory(folder)
    del files["manifest.json"]
    require_equal("seed integrity", manifest["files"], files)
    require_equal("toolchain", manifest["tools"], tools())
    expected = json.loads((folder / "results.json").read_bytes())
    observed = replay(folder, compiler or folder / BINARY, manifest["host"])
    require_equal("compiler results", expected, observed)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("action", choices=["capture", "verify", "compare"])
    cli.add_argument("seed", type=Path)
    cli.add_argument("--compiler", type=Path)
    args = cli.parse_args()
    if bool(args.compiler) != (args.action == "compare"):
        cli.error("only compare requires --compiler")
    folder = args.seed.resolve()
    if args.action == "capture":
        capture(folder)
    else:
        verify(folder, args.compiler.resolve() if args.compiler else None)
    print(f"{args.action}: {folder} | {len(CASES) + 1} cases x 2 clean builds | "
          f"manifest SHA-256 {digest(folder / 'manifest.json')}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
