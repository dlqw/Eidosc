"""Prepare the existing Linux corpus separately from the two clean builds."""
from pathlib import Path
import os
import runpy
import subprocess

from seed import ROOT, digest, save


def cases():
    corpus = runpy.run_path(str(ROOT / "tests/cross_linux.py"))["CASES"]
    corpus["tests/fixtures/host_permissions"] = (
        "(Err(PermissionDenied), Err(PermissionDenied), Err(PermissionDenied), "
        "Err(NotFound), Err(InvalidEncoding))"
    )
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
        module = (ROOT / (source + ".eidos")).read_bytes()
        if name == "rounding":
            module = (ROOT / "examples/simd.eidos").read_bytes() + b"\n" + module
        fs.add("source/cases/" + name + ".eidos", module)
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
