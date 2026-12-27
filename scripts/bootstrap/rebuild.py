"""Rebuild the compiler from the recorded seed, with a fresh root per pass."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from seed import BINARY, CASES, FLAGS, ROOT, SUFFIX, digest, inventory, report, require_equal, save

if os.name == "nt":
    from windows import CONHOST, Sandbox, tool_path

LIBRARIES = ("kernel32.lib", "shell32.lib", "ws2_32.lib", "bcrypt.lib", "synchronization.lib")
TOOLS = {"OPT": "opt", "LLC": "llc"}
TOOLS.update({"LLD_LINK": "lld-link"} if os.name == "nt" else {"LD_LLD": "ld.lld"})


def copy(src, dest):
    dest.parent.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(src, dest)
    if os.name != "nt" and os.access(src, os.X_OK):
        dest.chmod(0o755)
    if digest(src) != digest(dest):
        raise ValueError(f"changed during copy: {src}")
    return dest


def sources(root):
    files = [Path("compiler/Eidos.lock"), Path("compiler/Eidos.toml"),
             Path("src/builtins.txt"), Path("src/prelude.eidos")]
    for folder in ("stdlib", "compiler/src"):
        files += sorted(p.relative_to(ROOT) for p in (ROOT / folder).rglob("*.eidos"))
    # Copy only named, source-controlled LLVM helper fragments. No bitcode,
    # prior compilation output, host toolchain or project caches.
    for p in files.copy():
        if p.parts[0] == "compiler" and p.suffix == ".eidos":
            refs = re.findall(r'"([a-zA-Z0-9_][a-zA-Z0-9_/]*\.ll)"',
                              (ROOT / p).read_text(encoding="utf-8"))
            # Output filenames such as the optional Rust backend's eidos.ll
            # are not embedded LLVM input fragments.
            files.extend(Path("src/llvm") / item for item in refs
                         if (ROOT / "src/llvm" / item).is_file())
    for rel in sorted(set(files)):
        copy(ROOT / rel, root / rel)


def sdk():
    if "EIDOS_WINDOWS_LIB" in os.environ:
        return Path(os.environ["EIDOS_WINDOWS_LIB"])
    kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/Lib"
    versions = sorted(kits.glob("*/um/x64"), reverse=True)
    for path in versions:
        if all((path / name).is_file() for name in LIBRARIES):
            return path
    raise ValueError("set EIDOS_WINDOWS_LIB to the Windows SDK um/x64 directory")


def tools(root, extra=None):
    versions = {}
    for key, tool in {**TOOLS, **(extra or {})}.items():
        origin = shutil.which(os.environ.get(key, tool))
        if not origin:
            raise ValueError(f"missing tool: {tool}")
        path = copy(Path(origin), root / "tools" / (tool + SUFFIX))
        version = subprocess.run([path, "--version"], check=True, capture_output=True)
        versions[key] = dict(path=path.relative_to(root).as_posix(), sha256=digest(path),
                             version=version.stdout.decode().strip())
    if os.name == "nt":
        lib = sdk()
        for name in LIBRARIES:
            copy(lib / name, root / "lib" / name)
    return versions


def bundle(seed, root):
    data = json.loads((seed / "manifest.json").read_bytes())
    files = inventory(seed)
    del files["manifest.json"]
    require_equal("seed integrity", data["files"], files)
    target = data["host"]
    runtime = f"objects/{target}/standalone/eidos_format.o"
    copy(seed / runtime, root / runtime)
    save(root / "manifest.json", {"format": 1, "host": target,
                                  "files": {runtime: data["files"][runtime]}})
    for path in sorted((seed / "fixtures").rglob("*")):
        if path.is_file():
            copy(path, root / path.relative_to(seed))
    return target, json.loads((seed / "results.json").read_bytes())


def environment(root, work, bindir):
    env = {"EIDOS_SYSROOT": str(root), "EIDOS_RUNTIME_ROOT": str(root), "PATH": str(bindir),
           "TMP": str(work), "TEMP": str(work), "TMPDIR": str(work), "HOME": str(work)}
    env.update({k: str(bindir / (v + SUFFIX)) for k, v in TOOLS.items()})
    if os.name == "nt":
        env.update({k: os.environ[k] for k in ("SystemRoot", "SystemDrive", "WINDIR",
                                              "USERPROFILE", "LOCALAPPDATA", "APPDATA")})
        env["LIB"] = str(root / "lib")
    return env


def native_expectations(seed_results):
    # The reference compiler retains its original wording. Validate its
    # complete diagnostic before accounting for the deliberate text change.
    case = seed_results["type-error"]
    before = "literal 1 cannot inhabit bool"
    after = "expected bool, found numeric literal 1"
    message = "type-error.eidos:1:15 [E202] " + before + "\nmain :: () => 1 + true;\n              ^\n"
    if case["stderr"] == message.replace(before, after):
        return seed_results
    require_equal("seed numeric diagnostic", message, case["stderr"])
    return {**seed_results, "type-error": {**case, "stderr": message.replace(before, after)}}


def prepare(seed, folder):
    folder.mkdir(parents=True, exist_ok=False)
    root = folder / "inputs"
    target, seed_results = bundle(seed, root)
    expected = native_expectations(seed_results)
    sources(root)
    versions = tools(root)
    (root / "fixtures/effect-error.eidos").write_bytes(b"f :: i32 -> i32 { (x) => trace(x) }\n")
    inputs = inventory(root)
    metadata = {"seed": digest(seed / "manifest.json"), "target": target, "inputs": inputs,
                "tools": versions, "flags": [*FLAGS, "--locked", "--target", target]}
    save(folder / "inputs.json", metadata)
    save(folder / "expected.json", expected)
    return metadata, expected


def first(seed, folder, metadata):
    program = seed / BINARY
    snapshot = folder / "inputs"
    dest = folder / ("stage1" + SUFFIX)
    args = [program, "build", snapshot / "compiler", *metadata["flags"], "-o", dest]
    env = dict(os.environ, EIDOS_SYSROOT=str(snapshot))
    result = subprocess.run(args, cwd=folder, capture_output=True, env=env, timeout=1800)
    if result.returncode or result.stderr or not dest.is_file():
        raise RuntimeError(f"seed compiler failed: {report(result)}")
    require_equal("seed modified inputs", metadata["inputs"], inventory(snapshot))
    if digest(seed / "manifest.json") != metadata["seed"]:
        raise ValueError("seed manifest changed")
    save(folder / "stage1.json", {"compiler": digest(program), "output": digest(dest),
                                  "command": list(map(str, args))})
    return dest


class Pass:
    def __init__(self, box, root, work, bindir, metadata, log):
        self.box = box
        self.root = root
        self.work = work
        self.env = environment(root, work, bindir)
        self.compiler = root / BINARY
        self.bindir = bindir
        self.tools = [root / metadata["tools"][key]["path"] for key in TOOLS]
        self.flags = metadata["flags"]
        self.events = []
        self.log = log

    def call(self, args, *, code=0, link=False, execute=False, compile_only=False):
        program = [] if execute else [self.compiler]
        command = [*program, *args]
        children = self.tools if link else self.tools[:2] if compile_only else []
        expected = [command[0], *children]
        result, children = self.box.run(command, self.work, self.env, expected)
        self.events.append({"command": list(map(str, command)), "exit": result.returncode,
                            "images": list(map(str, children))})
        save(self.log, self.events)
        if [p for p in children if p != CONHOST] != expected:
            raise RuntimeError(f"unexpected process sequence for {command}: {children}")
        if result.returncode != code:
            raise RuntimeError(f"{command} expected exit {code}, got {report(result)}")
        return report(result)

    def runtime(self, package, target):
        output = self.work / "runtime.o"
        if output.exists() or (self.root / "manifest.json").exists():
            raise ValueError("runtime inputs are not clean")
        source = self.root / "runtime/native" / package
        status = self.call(["build", source, "--locked", "--offline", "--no-cache",
                            "--freestanding", "--target", target, "--emit", "runtime",
                            "-o", output], compile_only=True)
        require_equal("build runtime", {"exit": 0, "stdout": str(output) + "\n", "stderr": ""},
                      status)
        if "linux" in target and os.name == "nt":
            self.env["LD_LLD"] = str(self.bindir / "ld.lld.exe")
            self.tools[-1] = self.root / "tools/ld.lld.exe"
        self.flags = [*FLAGS, "--locked", "--target", target, "--runtime-object", output]
        return output

    def build(self, source, name, locked=True):
        output = self.work / (name + SUFFIX)
        if output.exists():
            raise ValueError(f"output exists before build: {output}")
        flags = [f for f in self.flags if locked or f != "--locked"]
        status = self.call(["build", source, *flags, "-o", output], link=True)
        require_equal("build", {"exit": 0, "stdout": str(output) + "\n", "stderr": ""}, status)
        if not output.is_file():
            raise ValueError(f"compiler did not produce {output}")
        return output


def isolated(folder, metadata, compiler, label, task, edit=None):
    from tempfile import TemporaryDirectory

    with TemporaryDirectory(dir=folder, prefix=label + "-") as d:
        root = Path(d)
        shutil.copytree(folder / "inputs", root, dirs_exist_ok=True)
        require_equal("staged inputs", metadata["inputs"], inventory(root))
        copy(compiler, root / BINARY)
        if edit:
            edit(root)
        before = inventory(root)
        work = root / "work"
        work.mkdir()
        with tool_path(root / "tools") as bindir, Sandbox(root) as box:
            box.permissions(root)
            box.permissions(work, True)
            run = Pass(box, root, work, bindir, metadata, folder / (label + ".trace.json"))
            # Same bytes, different ACL. Prove this process cannot read even
            # the parent snapshot from which these inputs were copied.
            outside = folder / "inputs/fixtures/integer.eidos"
            denied = run.call(["tokens", outside], code=1)
            if denied["stdout"] or "PermissionDenied" not in denied["stderr"]:
                raise ValueError(f"source isolation failed: {denied}")
            value = task(run)
            require_equal("changed inputs", before, {k: v for k, v in inventory(root).items()
                                                    if not k.startswith("work/")})
            return value


def rebuild(folder, metadata, compiler, generation):
    name = "stage" + str(generation)
    output = folder / (name + SUFFIX)

    def generate(run):
        built = run.build(run.root / "compiler", name)
        if list(run.work.iterdir()) != [built]:
            raise ValueError(f"unclean build directory: {list(run.work.iterdir())}")
        return copy(built, output)

    isolated(folder, metadata, compiler, name, generate)
    save(folder / (name + ".json"), {"compiler": digest(compiler), "output": digest(output)})
    return output


def behavior(run, expected):
    observed = {}
    empty = {"exit": 0, "stdout": "", "stderr": ""}
    for name, (source, _) in CASES.items():
        path = run.root / "fixtures" / source
        args = [path, "--offline"]
        if name == "weather":
            args.append("--locked")
        require_equal(name, empty, run.call(["check", *args]))
        inferred = run.call(["infer", *args])
        ir = run.call(["ir", *args])
        if not ir["stdout"] or ir["stderr"] or "main ::" not in inferred["stdout"] or inferred["stderr"]:
            raise ValueError(f"missing IR or types for {name}")
        if name == "standalone" and "->{IO}" not in inferred["stdout"]:
            raise ValueError(f"lost IO effect: {inferred}")
        if name == "integer" and inferred["stdout"] != "main :: () -> i32\n":
            raise ValueError(f"unexpected inferred type: {inferred}")
        interpreted = run.call(["interpret", *args])
        require_equal("interpret " + name, expected[name], interpreted)
        exe = run.build(path, name, name == "weather")
        result = run.call([exe], execute=True)
        require_equal("execute " + name, expected[name], result)
        observed[name] = dict(types=inferred["stdout"], ir=ir["stdout"], run=result,
                              binary=digest(exe))
    path = run.root / "fixtures/type-error.eidos"
    diagnostic = run.call(["check", path, "--offline"], code=1)
    diagnostic["stderr"] = diagnostic["stderr"].replace(str(path), path.name)
    require_equal("type error", {k: expected["type-error"][k] for k in empty}, diagnostic)
    observed["type-error"] = diagnostic
    path = run.root / "fixtures/effect-error.eidos"
    error = run.call(["check", path, "--offline"], code=1)
    table = (run.root / "src/builtins.txt").read_text(encoding="utf8").splitlines()
    precise = "trace: a ->{IO.ConsoleWrite} a" in table
    label = "IO.ConsoleWrite" if precise else "IO"
    note = ". IO.ConsoleWrite required by trace" if precise else ""
    message = (f"{path}:1:26 [E304] effects {{{label}}} exceed pure function (no effects allowed) in f{note}\n"
               "f :: i32 -> i32 { (x) => trace(x) }\n                         ^~~~~~~~\n")
    if precise:
        message += f"  declared here: f pure function (no effects allowed) at {path}:1:6\n"
    if error["stdout"] or error["stderr"] != message:
        raise ValueError(f"incorrect effect error: {error}")
    error["stderr"] = error["stderr"].replace(str(path), path.name)
    observed["effect-error"] = error
    invalid = run.call(["check", "--invalid"], code=2)
    if invalid["stdout"] or "usage:" not in invalid["stderr"]:
        raise ValueError(f"incorrect argument error: {invalid}")
    observed["invalid-args"] = invalid
    return observed


def test_pass(folder, metadata, compiler, expected):
    label = compiler.stem + "-behavior"
    observed = isolated(folder, metadata, compiler, label, lambda run: behavior(run, expected))
    save(folder / (label + ".json"), observed)
    return observed


def mutation(folder, metadata, compiler, previous, package=None):
    def edit(root):
        path = root / "fixtures/integer.eidos"
        text = path.read_bytes()
        if text.count(b"17") != 1:
            raise ValueError("incorrect control source")
        path.write_bytes(text.replace(b"17", b"19"))

    def changed(run):
        if package:
            run.runtime(package, metadata["target"])
        path = run.root / "fixtures/integer.eidos"
        dest = run.build(path, "integer", False)
        if digest(dest) == previous["integer"]["binary"]:
            raise ValueError("source change did not change executable")
        correct = {"exit": 0, "stdout": "19\n", "stderr": ""}
        require_equal("changed interpreter", correct, run.call(["interpret", path, "--offline"]))
        require_equal("changed native output", correct, run.call([dest], execute=True))
        return {"source": digest(path), "binary": digest(dest), "run": correct}

    result = isolated(folder, metadata, compiler, "mutation", changed, edit)
    save(folder / "mutation.json", result)


def damaged(folder, metadata, compiler, label=None):
    def corrupt(root):
        path = root / "compiler/src/main.eidos"
        path.write_bytes(b"main :: () => ;\n" + path.read_bytes())

    def reject(run):
        path = run.root / "compiler/src/main.eidos"
        output = run.work / ("broken" + SUFFIX)
        diagnostic = run.call(["build", run.root / "compiler", *run.flags, "-o", output], code=1)
        if diagnostic["stdout"] or not diagnostic["stderr"].startswith(f"{path}:1:15 [E001]"):
            raise ValueError(f"wrong source error: {diagnostic}")
        if any(run.work.iterdir()):
            raise ValueError(f"broken build produced files: {list(run.work.iterdir())}")
        return diagnostic

    label = label or compiler.stem + "-damaged"
    result = isolated(folder, metadata, compiler, label, reject, corrupt)
    save(folder / (label + ".json"), result)


def verify(folder, metadata, stages, expected, baseline):
    for stage in stages:
        observed = test_pass(folder, metadata, stage, expected)
        for name, item in baseline.items():
            require_equal(f"{stage.name} {name}", item, observed[name])
        damaged(folder, metadata, stage)
    require_equal("compiler images", {"sha256": digest(stages[0])},
                  {"sha256": digest(stages[1])})
    require_equal("final inputs", metadata["inputs"], inventory(folder / "inputs"))
    save(folder / "verified.json", {s.name: digest(s) for s in stages})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("seed", type=Path)
    parser.add_argument("output", type=Path, help="new directory for inputs, images and traces")
    args = parser.parse_args()
    seed, folder = args.seed.resolve(strict=True), args.output.resolve()
    if os.name != "nt":
        parser.error("the Windows test requires the Windows x64 AppContainer host")
    if folder.is_relative_to(seed):
        parser.error("the seed must remain read-only")
    metadata, expected = prepare(seed, folder)
    stage1 = first(seed, folder, metadata)
    baseline = test_pass(folder, metadata, stage1, expected)
    mutation(folder, metadata, stage1, baseline)
    print("stage1 verified", digest(stage1), flush=True)
    stage2 = rebuild(folder, metadata, stage1, 2)
    print("stage2 built", digest(stage2), flush=True)
    stage3 = rebuild(folder, metadata, stage2, 3)
    print("stage3 built", digest(stage3), flush=True)
    verify(folder, metadata, [stage2, stage3], expected, baseline)
    print("verified", folder / "verified.json")


if __name__ == "__main__":
    main()
