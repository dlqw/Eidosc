"""Compare named fields and positional patterns in a disposable compiler tree."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def named(source, name, fields, derive=False):
    start = source.index(f"pub {name} :: union")
    end = source.index("\n}", start) + 2
    block = source[start:end]
    types = block.split(f"{name}(", 1)[1].rsplit(")", 1)[0]
    items = [s.strip() for s in types.split(",")]
    if len(items) != len(fields):
        raise ValueError(f"changed shape of {name}: {items}")
    declarations = ", ".join(f"{field}: {ty}" for field, ty in zip(fields, items))
    prefix = "@derive(Accessors)\n" if derive else ""
    return source[:start] + prefix + block.replace(types, declarations) + source[end:]


def accessors(source, name, fields, readers):
    source = named(source, name, fields, derive=True)
    for reader, field in readers.items():
        pattern = rf"(pub {reader} :: {name} -> [^{{]+\{{\n)    \({name}\([^\n]+"
        source, count = re.subn(pattern, rf"\1    (record) => {name}.{field}(record),", source)
        if count != 1:
            raise ValueError(f"expected one {name}.{reader} reader")
    return source


def replace_stage(source, derive=True):
    # Both trials use the language implementation, including the setter.
    start = source.index("pub Scope :: union")
    end = source.index("\n}", start)
    declaration = source[start:end]
    if declaration.count("Expand.Pass") != 1:
        raise ValueError("expected the stage field of Typing.Scope")
    declaration = declaration.replace("Expand.Pass", "pass: Expand.Pass")
    prefix = "@derive(Updates)\n" if derive else ""
    source = source[:start] + prefix + declaration + source[end:]
    start = source.index("pub staged ::")
    end = source.index("pub stage ::", start)
    update = "Scope.withPass(scope, pass)" if derive else "scope with { pass = pass }"
    method = ("pub staged :: Expand.Pass -> Scope -> Scope {\n"
              f"    (pass, scope) => {update},\n"
              "}\n\n")
    return source[:start] + method + source[end:]


def evolve(src, module, name):
    # Give Loaded a second Array(Text) to test a meaningful field swap.
    # A new unit field suffices for Body, which already has two usize fields.
    changed = {}
    for path in src.glob("*.eidos"):
        qualifier = "" if path.stem == module.lower() else module + r"\."
        prefix = rf"\b{qualifier}{name}\("
        text = path.read_text(encoding="utf8")
        def replacement(match):
            if name == "Body":
                value = "()"
            else:
                line = text[text.rfind("\n", 0, match.start()) + 1:match.start()]
                value = "[]" if any(op in line for op in (":=", "=>", "Ok(", "protected(")) else "_"
            return match.group() + value + ", "

        replaced, n = re.subn(prefix, replacement, text)
        if n:
            if path.stem == module.lower():
                marker, ty = ("()", "()") if name == "Body" else ("_", "Array(Text)")
                replaced = replaced.replace(f"{name}({marker}, ", f"{name}(spare: {ty}, ", 1)
            path.write_text(replaced, encoding="utf8")
            uses = n - int(path.stem == module.lower())
            if uses:
                changed[path.name] = uses
    return changed


def update_body(source):
    methods = {
        "replace": "(body, bs) => body with { blocks = bs },",
        "withTails": "(body, tails) => body with { tails = tails },",
        "withTypesAndBlocks": "(body, ts, bs) => body with { blocks = bs, types = ts },",
    }
    for name, branch in methods.items():
        index = source.index(f"pub {name} ::")
        start = source.index("\n", index) + 1
        end = source.index("\n}", start)
        source = source[:start] + "    " + branch + source[end:]
    return source


def compare(compiler, base, samples):
    for name in ("Eidos.toml", "Eidos.lock"):
        shutil.copyfile(ROOT / "compiler" / name, base / name)
    src = base / "src"
    shutil.copytree(ROOT / "compiler/src", src)

    def verify(label):
        totals, expansion = [], []
        for _ in range(samples):
            result = subprocess.run([compiler, "check", base, "--locked", "--offline", "--timings"],
                                    env=dict(os.environ, EIDOS_SYSROOT=str(ROOT)), capture_output=True,
                                    timeout=300)
            if result.returncode:
                raise RuntimeError(result.stderr.decode())
            timings = result.stderr.decode()
            print(label, timings, flush=True)
            phases = dict(re.findall(r"check (\w+) (\d+) ns", timings))
            expansion.append(int(phases["expand"]))
            totals.append(sum(map(int, phases.values())))
        print(label, "median ns", json.dumps({"total": statistics.median(totals),
                                               "expand": statistics.median(expansion)}), flush=True)

    verify("original")
    frame = ["context", "name", "body", "physical", "abi", "result", "info", "dispatch"]
    body = ["start", "signature", "arity", "result", "types", "blocks", "schemes", "tails", "bindings"]
    loaded = ["files", "locks", "digest", "paths", "root"]
    lexer = src / "lexer.eidos"
    original = lexer.read_text(encoding="utf8")
    trial = (ROOT / "tests/fixtures/lexer_pairs.eidos").read_text(encoding="utf8")
    generated = (original[:original.index("pair :: u8")] + trial + "\n" +
                 original[original.index("single :: u8"):])
    lexer.write_text(generated, encoding="utf8")
    verify("lexer macro")
    lexer.write_text(original, encoding="utf8")

    scope = src / "typing.eidos"
    original_scope = scope.read_text(encoding="utf8")
    ir = src / "ir.eidos"
    original_ir = ir.read_text(encoding="utf8")
    scope.write_text(replace_stage(original_scope, derive=False), encoding="utf8")
    ir.write_text(update_body(named(original_ir, "Body", body)), encoding="utf8")
    verify("with expressions")
    ir.write_text(original_ir, encoding="utf8")
    for file, name, fields, readers in [
        ("llvm", "Frame", frame, ["context", "name", "body", "result", "info"]),
        ("ir", "Body", body, body),
        ("project", "Loaded", loaded, ["root", "files"]),
    ]:
        path = src / (file + ".eidos")
        text = path.read_text(encoding="utf8")
        candidate = accessors(text, name, fields, {key: key for key in readers})
        path.write_text(candidate, encoding="utf8")
    scope.write_text(replace_stage(original_scope), encoding="utf8")
    verify("named readers and generated setter")
    lexer.write_text(generated, encoding="utf8")
    verify("named readers and generated setter with lexer macro")
    lexer.write_text(original, encoding="utf8")
    ir.write_text(update_body(ir.read_text(encoding="utf8")), encoding="utf8")
    for module, name in [("Ir", "Body"), ("Project", "Loaded")]:
        edits = evolve(src, module, name)
        print(name, json.dumps(edits, sort_keys=True), flush=True)
    verify("extra field")
    # Exercise real readers and the generated setter. Both swapped values
    # are well typed; a check-only run would miss the two logic errors.
    probe = """
fieldProbe :: () {
    unit := Project.Unit("unit", "sample", 3, Source.fromText("file", "text"), []);
    world := Catalog.World(Dict.empty(), Dict.empty(), [], Kinds.Environment(Dict.empty(), Dict.empty()));
    decl := Library.Decl(Library.User, unit, "", Tree.Node(Tree.Function, 0, 4, "item", []));
    pass := Expand.Active(Expand.Engine(Names.Index(Dict.empty()), Ir.Module(world, Dict.empty()), world), Expand.empty(), 3);
    env := Dict.insert(Dict.empty(), "local", Typing.Mono(Ty.Name("bool")));
    vars := Dict.insert(Dict.empty(), "t", Ty.Name("i32"));
    scope := Typing.Scope(world, decl, env, vars, Ty.Name("bool"), true, Expand.Inactive);
    updated := Typing.staged(pass, scope);
    body := Ir.Body((), 11, Ty.Hole, 42, Ty.Hole, [], [], Set.empty(), Set.empty(), []);
    block := Ir.Block([], [], [], Ir.Fail);
    changed := Ir.withTypesAndBlocks(body, [Ty.Name("i32")], [block]);
    swapped := Ir.Body((), 42, Ty.Hole, 11, Ty.Hole, [], [], Set.empty(), Set.empty(), []);
    project := Project.Loaded(["other"], [unit], [], [], ["kept"], None);
    wrong := Project.Loaded(["kept"], [unit], [], [], ["other"], None);
    (
        Ir.start(body), Ir.arity(body), Ir.start(swapped), Ir.arity(swapped),
        Project.protected(project), Project.protected(wrong), Project.files(project) == [unit],
        updated == Typing.Scope(world,decl,env,vars,Ty.Name("bool"),true,pass),
        Typing.stage(scope) == Expand.Inactive,
        changed == Ir.Body((), 11, Ty.Hole, 42, Ty.Hole, [Ty.Name("i32")], [block], Set.empty(), Set.empty(), []),
        Ir.types(body) == [] && Ir.blocks(body) == []
    )
}
"""
    with (src / "main.eidos").open("a", encoding="utf8") as stream:
        stream.write(probe)
    result = subprocess.run([compiler, "interpret", base, "--entry", "fieldProbe", "--locked", "--offline"],
                            env=dict(os.environ, EIDOS_SYSROOT=str(ROOT)), capture_output=True, timeout=300)
    expected = b'(11, 42, 42, 11, Ok(["kept"]), Ok(["other"]), true, true, true, true, true)\n'
    if result.returncode or result.stdout != expected or result.stderr:
        raise RuntimeError((result.returncode, result.stdout, result.stderr))
    print("checked field swaps and scope update", result.stdout.decode().strip(), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--samples", type=int, default=1)
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    with tempfile.TemporaryDirectory(prefix="eidos fields ") as work:
        compare(args.compiler.resolve(strict=True), Path(work), args.samples)
