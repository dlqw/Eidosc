"""Prepare the existing Linux corpus separately from the two clean builds."""
from pathlib import Path
import os
import re
import runpy
import subprocess

from seed import ROOT, digest, save


VARIANTS = {
    "ranked_effects": ("pureUse(choose(true))", "pureUse({ f := choose(true); f })"),
    "open_fields": ("value := make([40, 2]);", "(value, _) := (make([40, 2]), true);"),
    "quantified_results": ("pair(42, true)", "pair(42)(true)"),
}


# Check binding relationships and the concrete calls, independent of register IDs.
CONTRACTS = {
    "ranked_effects": (
        "main :: () ->{IO} (i32, i32, i32, i32, i32, (Array(i32), Option(bool)))",
        ["bool ->{IO} bool", "i32 ->{IO} i32", "i32 -> i32",
         "(forall b. b -> b) -> Array(i32) ->{IO} Array(i32)",
         "(forall b. b -> b) -> Option(bool) ->{IO} Option(bool)"]),
    "open_fields": (
        "main :: () -> ((i32, bool), (bool, Array(i32)), (i32, bool))",
        ["(Array(i32), bool) -> (bool, Array(i32))", "Option((Array(i32), bool))",
         "Record(i32)", "Record(bool)", "Record(i32)",
         "(bool, i32) -> (i32, bool)", "Option((bool, i32))"]),
    "quantified_results": (
        "main :: () -> ((i32, Array(i32)), (bool, Array(i32)), (i32, bool), i32, bool, i32, bool, (bool, i32))",
        ["i32 -> i32", "bool -> bool", "i32 -> (i32, Array(i32))",
         "i32 -> i32", "bool -> (bool, Array(i32))", "bool -> bool",
         "i32 -> i32", "Option(i32)", "bool -> bool", "Option(bool)",
         "Array(i32)", "Array(bool)", "bool -> (bool, i32)"]),
}


def contract(name):
    signature, types = CONTRACTS[name.removesuffix("_variant")]
    if name.endswith("_variant"):
        types = [re.sub(r"\bb\b", "inner", t) for t in types]
    return signature, types


def module_bytes(source):
    if not source.endswith("_variant"):
        return (ROOT / (source + ".eidos")).read_bytes()
    base = source.removesuffix("_variant")
    original, change = VARIANTS[Path(base).name]
    text = (ROOT / (base + ".eidos")).read_text(encoding="utf8")
    if text.count(original) != 1:
        raise ValueError(f"changed polymorphic fixture: {base}")
    renamed = re.sub(r"\ba\b", "element", re.sub(r"\bb\b", "inner", text))
    return renamed.replace(original, change).encode()


def cases():
    fixtures = runpy.run_path(str(ROOT / "tests/cross_linux.py"))
    corpus = fixtures["CASES"]
    corpus["tests/fixtures/host_permissions"] = fixtures["PERMISSIONS"]
    corpus["tests/fixtures/effects_14"] = '"ready"\n"event"\n2\n3\n[2, 3]'
    for name in VARIANTS:
        source = "tests/fixtures/" + name
        corpus[source + "_variant"] = corpus[source]
    return corpus


def foreign_object(folder, source, arch):
    # Only external ABI tests have C partners. No startup code, libraries,
    # Zig objects or C compiler are placed in the compiler rebuild images.
    output = folder / (source.stem + ".o")
    zig = os.environ.get("ZIG", "zig")
    args = [zig, "cc", "-target", arch + "-linux-musl", "-O2", "-ffp-contract=off",
            "-fno-stack-protector", "-fno-sanitize=all", "-fno-unwind-tables",
            "-fno-asynchronous-unwind-tables", "-mno-outline-atomics" if arch == "aarch64"
            else "-mno-avx", "-DEIDOS_STANDALONE_TEST", "-c", str(source), "-o", str(output)]
    subprocess.run(args, cwd=folder, check=True)
    symbols = subprocess.run([os.getenv("LLVM_NM", "llvm-nm"), "--undefined-only",
                              "--just-symbol-name", output], check=True, capture_output=True)
    if any(not s.startswith(b"ed_") and s not in {b"eidos_join", b"eidos_launch"}
           for s in symbols.stdout.split()):
        raise ValueError(f"external dependencies in {source}: {symbols.stdout}")
    save(output.with_suffix(".json"), dict(source=digest(source), command=args, sha256=digest(output)))
    return output.read_bytes()


def groups(count):
    # The stream probe reads the file produced by the bytes probe.
    result = [{} for _ in range(count)]
    for i, (source, expected) in enumerate(cases().items()):
        k = (i - 1 if source == "tests/fixtures/stream" else i) % count
        result[k][source] = expected
    return result


def include(fs, arch, folder, corpus):
    manifest = []
    for source, expected in corpus.items():
        name = Path(source).name
        module = module_bytes(source)
        if name == "rounding":
            module = (ROOT / "examples/simd.eidos").read_bytes() + b"\n" + module
        fs.add("source/cases/" + name + ".eidos", module)
        if name.removesuffix("_variant") in CONTRACTS:
            signature, types = contract(name)
            fs.add("expected/" + name + ".type", (signature + "\n").encode())
            fs.add("expected/" + name + ".instances", ("\n".join(types) + "\n").encode())
        native = ROOT / (source + ".c")
        if native.is_file():
            fs.add("source/cases/" + name + ".o", foreign_object(folder, native, arch))
        fs.add("expected/" + name, (expected + "\n").encode())
        manifest.append(name)
    fs.add("cases", ("\n".join(manifest) + "\n").encode())
    fs.add("tmp/in", bytes(8192) + b"\xff")
    fs.add("etc/passwd", b"root:x:0:0:root:/:/bin/sh\nnobody:x:65534:65534:nobody:/:/bin/sh\n")
    fs.add("etc/group", b"root:x:0:\nnogroup:x:65534:\n")
    fs.add("etc/shells", b"/bin/sh\n")
