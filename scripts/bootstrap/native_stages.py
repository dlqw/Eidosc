"""Rebuild the native runtime and compiler to a reproducible fixed point."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
TARGETS = {
    "win64": "x86_64-pc-windows-msvc",
    "linux-x64": "x86_64-unknown-linux-gnu",
    "linux-arm64": "aarch64-unknown-linux-gnu",
}


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def build_stage(compiler: Path, root: Path, folder: Path, target: str) -> tuple[Path, Path]:
    env = dict(os.environ, EIDOS_SYSROOT=str(root), EIDOS_RUNTIME_ROOT=str(root))
    flags = ["--locked", "--offline", "--no-cache", "--target", TARGETS[target]]
    runtime = folder / "runtime.o"
    binary = folder / ("eidosc.exe" if target == "win64" else "eidosc")
    for project, options, path in [
        (f"runtime/native/{target}", ["--freestanding", "--emit", "runtime"], runtime),
        ("compiler", ["--standalone", "--runtime-object", runtime], binary),
    ]:
        subprocess.run([compiler, "build", project, *flags, *options, "-o", path],
                       stdin=subprocess.DEVNULL, env=env, cwd=root, check=True)
    return runtime, binary


def needs_library_bridge(seed: Path, target: str, env: dict[str, str]) -> bool:
    """Detect seeds missing either native byte operations or filtering patterns."""
    probe = subprocess.run(
        [seed, "check", f"runtime/native/{target}", "--locked", "--offline", "--no-cache"],
        cwd=ROOT, env=env, stdin=subprocess.DEVNULL, capture_output=True,
    )
    # Leave other errors to the normal build, which shows the original
    # diagnostics. A bridge still has to compile the entire current runtime.
    return probe.returncode != 0 and any(
        (b"bytes.eidos:" in line and b"[E401]" in line) or
        (b"syntax.eidos:" in line and b"[E200]" in line and b"Syntax.matchPattern" in line)
        for line in probe.stderr.splitlines()
    )


def legacy_sources(root: Path, *, legacy_macros: bool = True) -> None:
    """Build the transition compiler in a private sysroot."""
    for directory in ["compiler", "runtime/native", "stdlib", "src/llvm"]:
        shutil.copytree(ROOT / directory, root / directory, ignore=shutil.ignore_patterns("target"))
    for name in ["builtins.txt", "prelude.eidos"]:
        shutil.copyfile(ROOT / "src" / name, root / "src" / name)

    # Only stage zero uses the byte-at-a-time implementation. The compiler
    # it produces knows the new platform operations and rebuilds the runtime
    # from the checkout before linking stage one.
    shutil.copyfile(Path(__file__).with_name("legacy_bytes.eidos"), root / "runtime/native/bytes.eidos")
    # Through 1.10, constructor patterns are valid in match arms but not in
    # local bindings. Only the transition compiler needs these projections.
    store = root / "compiler/src/syntax_store.eidos"
    data = store.read_bytes()
    data = data.replace(
        b"Row(_, expected, _, _) := rows.at(i)?;",
        b"expected := match (rows.at(i)?) { (Row(_, original, _, _)) => original };",
    )
    data = data.replace(
        b"Base(_, old) := baseImage;",
        b"old := match (baseImage) { (Base(_, stored)) => stored };",
    )
    store.write_bytes(data)

    if not legacy_macros:
        # Stage zero does not use filtering generators. Keep the seed's
        # ordinary binding operation until the new macro host is available.
        syntax = root / "stdlib/syntax.eidos"
        source = syntax.read_text(encoding="utf8")
        first = source.index('            project := match (Syntax.split(name, "case"))')
        last = source.index("            args := Cons(acc,", first)
        binding = "            project := Syntax.bindPattern(Syntax.parsePattern(name), body);\n"
        syntax.write_bytes((source[:first] + binding + source[last:]).encode())
        return

    # Earlier seeds have a fixed list of prelude files. Only the binary
    # derives are needed to compile the compiler. Validation uses reflection
    # primitives the bridge itself will provide to the next stage.
    lib = root / "stdlib"
    with (lib / "collections.eidos").open("ab") as stream:
        stream.write(b"\n" + (lib / "binary.eidos").read_bytes())
    shutil.copyfile(Path(__file__).with_name("legacy_macros.eidos"), lib / "syntax.eidos")
    derive = lib / "derive.eidos"
    codecs, marker, _ = derive.read_bytes().partition(b"ValidationDerivation :: module")
    if not marker:
        raise SystemExit("Cannot locate the boundary of the legacy derive library")
    derive.write_bytes(codecs)

    # Stage zero only builds native programs. It has no protocol stream
    # to protect and runs tools with stdin already closed. Its old backend
    # cannot interpret the new float conversions. Keep the interpreter's
    # explicit unsupported-operation error rather than approximating bits.
    system = lib / "system.eidos"
    data = system.read_bytes()
    for new, old in [(b"invokeTool(", b"invoke("), (b"invokeCapture(", b"invokeOutput(")]:
        if data.count(new) != 1:
            raise SystemExit("Unexpected process API in the legacy system library")
        data = data.replace(new, old)
    system.write_bytes(data)
    primitive = root / "compiler/src/primitive.eidos"
    data, count = re.subn(rb'^    \(_, "Float\.(?:bits|fromBits)(?:32|64)",[^\n]*\n', b"",
                          primitive.read_bytes(), flags=re.MULTILINE)
    if count != 4:
        raise SystemExit("Unexpected float interpreter in the legacy compiler")
    primitive.write_bytes(data)


def rebuild(seed: Path, target: str, output: Path) -> None:
    output.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(ROOT))
    banner = subprocess.check_output([seed, "--version"], env=env, cwd=ROOT, text=True)
    with tempfile.TemporaryDirectory(prefix="eidos-stage0-") as temporary:
        compiler = seed
        legacy_macros = re.match(r"eidosc 1\.[789]\.", banner) is not None
        if legacy_macros or needs_library_bridge(seed, target, env):
            root = Path(temporary)
            legacy_sources(root, legacy_macros=legacy_macros)
            _, compiler = build_stage(seed, root, root, target)
        fixed_point(compiler, target, output, env)


def fixed_point(compiler: Path, target: str, output: Path, env: dict[str, str]) -> None:
    version = None
    previous = None
    for stage in range(1, 4):
        folder = output / f"stage{stage}"
        folder.mkdir()
        runtime, compiler = build_stage(compiler, ROOT, folder, target)
        current = subprocess.check_output([compiler, "--version"], env=env, cwd=ROOT, text=True)
        if version is not None and version != current:
            raise SystemExit("Compiler version changed between rebuilds")
        version = current
        hashes = (digest(runtime), digest(compiler))
        print(stage, current.strip(), *hashes, flush=True)
        if stage == 3 and previous != hashes:
            raise SystemExit("The second and third native stages differ")
        previous = hashes
    subprocess.run([compiler, "check", "compiler", "--locked", "--offline", "--timings"],
                   cwd=ROOT, env=env, check=True)

    # The seed supplies the first executable only. Subsequent programs must
    # link the same host runtime that passed the fixed-point check.
    root = output / "runtime"
    triple = TARGETS[target]
    name = f"objects/{triple}/standalone/eidos_format.o"
    (root / name).parent.mkdir(parents=True)
    shutil.copyfile(runtime, root / name)
    manifest = {"format": 1, "host": triple, "files": {name: hashes[0]}}
    (root / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("seed", type=Path)
    parser.add_argument("target", choices=TARGETS)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    rebuild(args.seed.resolve(strict=True), args.target, args.output.resolve())
