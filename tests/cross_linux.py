"""Build Linux executables from Eidos archives and verify them in Docker."""

import argparse
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


def serialized_packet():
    tree = {"Branch": {"field0": {"Leaf": {"value": 41}}, "field1": {"Leaf": {"value": 42}}}}
    label = 'a"b\n海'
    packet = {"Packet": {"label": label, "payload": tree}}

    def encode(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":")).replace("\\n", "\\u000a")

    values = [label, encode(tree), encode(packet)]
    return "(" + ", ".join(json.dumps(v, ensure_ascii=False) for v in values) + ")"


CASES = {
    "tests/fixtures/containers": "([(1, 3), (2, 6), (3, 9), (5, 15), (6, 18)], Some(12), None, [2, 3, 4], true, [2, 3, 4])",
    "examples/serialization": serialized_packet(),
    "tests/fixtures/stack_usage": "1",
    "examples/parsers": '(Some(["b", "c"]), None, Some(42), None)',
    "tests/fixtures/open_recursion": "(true, false, false, false)",
    "tests/fixtures/ranked_effects": "true\n42\n(11, 42, 42, 11, 42, ([42], Some(true)))",
    "tests/fixtures/higher_order": "42\n2\n3\n(42, Some(42), None, Some(42), None, (Ok(42), 2), (Err(9), 3))",
    "examples/derived_functions": "7\n1\n9\n0\n(Some(40), None, 42, Some(10))",
    "tests/fixtures/open_fields": "((42, true), (false, [40, 2]), (42, true))",
    "examples/updates": "42\n(Some([[10], [20, 42]]), None, Some([[41], [20]]), Some([[10], [20, 7]]), [[10], [20]])",
    "examples/arrays": "((1, 3), Some(4), Some(7), Err(-2), Ok([1, 2, 2, 4, 7]))",
    "tests/fixtures/effect_union": "42\n43\n44\n45\n46\n47\n49\n50\n(42, 43, 44, 45, 46, 47, 49, 49, 50)",
    "tests/fixtures/array_effects": "1\n2\n0\n1\n2\n0\n1\n2\n(Err(0), Err(13), Some(2), Ok([]), Ok(10), None)",
    "tests/fixtures/nested_constructors": "(false, true, false, true)",
    "tests/fixtures/nested_functions": "(((40, 2), (2, 40)), ((true, false), (false, true)), (([1], [2, 3]), ([2, 3], [1])))",
    "tests/fixtures/nested_types": "(Next([1], Next(([2], [3]), Stop)), Earlier(Earlier(Earlier(Start, Some(None)), Some(20)), 22), true, false, true, true)",
    "tests/fixtures/quantified_results": "((42, [40, 2]), (true, [40, 2]), (42, false), 42, true, 2, false, (true, 42))",
    "tests/fixtures/quantified_tuple": "(([40, 2], true), 42, false, (<function>, [40, 2]))",
    "examples/quantified_fields": "((42, true), 42, [40, 2], Box(42, <function>, None), Step(<function>, Step(<function>, Stop)))",
    "examples/consumers": "(([41, 42], true), ([41, 42], true), ([0], false), ([40, 2], true), ([40, 2], false), ([40, 2], true))",
    "examples/constraints": "(42, 24, 42, 6, true, 42, 2.5)",
    "examples/dictionaries": '("42ms", "42ms", 42)',
    "examples/text": '("海 风 / 🌱 雨", Some("海"), 9, 18, true)',
    "examples/collections": "([2, 4, 6, 8], Some(6), 20, [4, 3, 2, 1])",
    "examples/staged": "1\n(42, 6)",
    "examples/reflection": "(Constructor(42), 7, Raw(Expr(5)), Declaration)",
    "tests/fixtures/deep_compare": "(true, true, true)",
    "examples/nested_calls": "0\n7\n7\n((42, true), (9, 10))",
    "examples/ranges": "(9, 0, Cons(1, Cons(0, Cons(-1, Nil))), [[-1, 1], [0, 0], [1, 1]], [1, 2])",
    "tests/fixtures/shared_read": "(2, [40, 2, 0], [7, 1], Some([40, 2]), [[40, 2], [7]], [0])",
    "tests/fixtures/republish": "(([[40, 2, 1, 1], [40, 2, 2, 3]], [40, 2, 2, 1]), ([[40, 2, 1, 3], [40, 2, 2, 5]], [40, 2, 1, 2]), [40, 2], [40, 2, 1, 3], [40, 2, 2, 3])",
    "tests/fixtures/shared_tree": (
        "(Branch([40, 2], Empty, Empty), Leaf([40, 2]), "
        "Branch([1], Leaf([40, 2]), Leaf([40, 2])))"
    ),
    "examples/parallel": "(49995000, 50005000, Some(0))",
    "examples/simd": "([3.0, 5.0, 7.0, 9.0], [3.0, 5.0, 7.0, 9.0, 11.0])",
    "examples/ffi/layout": "(7, 42)",
    "tests/fixtures/abi_records": "1",
    "tests/fixtures/callbacks": "1",
    "tests/fixtures/rounding": "1",
    "examples/dynamic": '["42", "true"]',
    "examples/graph": "(Some(10), None, Some(30), 0)",
    "tests/fixtures/roundtrip": r'(Some(true), Some(Some("天气 ☀\u{fe0f}")))',
    "tests/fixtures/bytes": "Some(Some(Some((None, 0, 4097, 4096, 0, true, true, true))))",
    "tests/fixtures/stream": "Some(Some(Some((true, 8193))))",
}


def build(compiler, arch, source, folder):
    name = Path(source).name
    archive = folder / (name + ".a")
    module = Path(source + ".eidos")
    entry = "main"
    if name == "rounding":
        entry = "verify"
        joined = folder / module.name
        joined.write_bytes(Path("examples/simd.eidos").read_bytes() + b"\n" + module.read_bytes())
        module = joined
    subprocess.run(
        [compiler, "emit", module, "--target", arch + "-unknown-linux-musl",
         "--emit", "lib", "--entry", entry, "-o", archive],
        check=True,
    )
    native = Path(source + ".c")
    subprocess.run(
        ["zig", "cc", "-target", arch + "-linux-musl", "-static", "-O2", "-ffp-contract=off",
         *([native] if native.is_file() else []), archive, "-lm", "-pthread", "-o", folder / name],
        check=True,
    )


def verify(image, folder):
    commands = []
    for source in CASES:
        program = "./" + Path(source).name
        if program == "./roundtrip":
            program += " '/tmp/测试 文件.txt' '天气 ☀️'"
        if program == "./bytes":
            commands.append(r"""dd if=/dev/zero of=/tmp/in bs=4096 count=2 2>/dev/null && printf '\377' >> /tmp/in""")
            program += " /tmp/in /tmp/out"
        if program == "./stream":
            program += " /tmp/out /tmp/copy"
        commands.append(program)
    commands.append("printf '%s' '天气 ☀️' | cmp - '/tmp/测试 文件.txt'")
    commands.append("cmp /tmp/in /tmp/out && cmp /tmp/in /tmp/copy")
    result = subprocess.run(
        ["docker", "run", "--rm", "--pull=never", "--network", "none", "--read-only",
         "--tmpfs", "/tmp", "-v", f"{folder.resolve()}:/case:ro", "-w", "/case",
         image, "sh", "-ec", "\n".join(commands)],
        stdout=subprocess.PIPE, check=True,
    )
    actual = result.stdout.decode("utf-8")
    expected = "".join(line + "\n" for line in CASES.values())
    if actual != expected:
        raise AssertionError(f"{actual!r} != {expected!r}")


def verify_threads(compiler, image, folder):
    """Link instrumented Linux objects against the Rust image's matching TSan runtime."""
    cases = ("examples/parallel", "tests/fixtures/republish",
             "tests/fixtures/shared_tree", "examples/updates", "tests/fixtures/callbacks")
    objects = []
    for case in cases:
        obj = Path(case).name + ".o"
        subprocess.run(
            [compiler, "emit", case + ".eidos", "--target", "x86_64-unknown-linux-gnu",
             "--entry", "main", "--emit", "obj", "--sanitize", "thread", "-o", folder / obj],
            check=True,
        )
        objects.append(obj)
        host = Path(case + ".c")
        if host.is_file():
            (folder / host.name).write_bytes(host.read_bytes())
    script = """
        test "$(uname -m)" = x86_64
        rt=$(find /usr/local/rustup -path '*/x86_64-unknown-linux-gnu/lib/librustc-stable_rt.tsan.a' -print -quit)
        test -f "$rt"
        for obj in "$@"; do
            echo "checking $obj" >&2
            host=${obj%.o}.c
            extra=
            if test -f "$host"; then
                gcc -std=c11 -O1 -fsanitize=thread -c "$host" -o /tmp/host.o
                extra=/tmp/host.o
            fi
            gcc -no-pie -o /tmp/test "$obj" $extra -Wl,--whole-archive "$rt" -Wl,--no-whole-archive -lpthread -ldl -lm -lrt
            TSAN_OPTIONS=halt_on_error=1 /tmp/test
        done
    """
    run = subprocess.run(
        ["docker", "run", "--rm", "--pull=never", "--network", "none", "--read-only",
         "--tmpfs", "/tmp:exec", "-v", f"{folder.resolve()}:/case:ro", "-w", "/case",
         image, "sh", "-ec", script, "check", *objects], stdout=subprocess.PIPE, check=True,
    )
    expected = "".join(CASES[key] + "\n" for key in cases)
    actual = run.stdout.decode("utf-8")
    if actual != expected:
        raise AssertionError(f"{actual!r} != {expected!r}")
    print(f"x86_64 Linux ThreadSanitizer: {len(cases)} passed")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("compiler", type=Path)
    cli.add_argument("--image", default="rust:1.83-bookworm")
    cli.add_argument("--out", type=Path, default=Path("target"))
    cli.add_argument("--tsan", action="store_true",
                     help="run the x86_64 Linux ThreadSanitizer suite instead of the musl suite")
    args = cli.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    if args.tsan:
        with TemporaryDirectory(dir=args.out) as tmp:
            verify_threads(args.compiler.resolve(), args.image, Path(tmp))
        return
    for arch in ("x86_64", "aarch64"):
        with TemporaryDirectory(dir=args.out) as tmp:
            for source in CASES:
                build(args.compiler.resolve(), arch, source, Path(tmp))
            verify(args.image, Path(tmp))
            print(f"{arch} Linux musl: {len(CASES)} passed")


if __name__ == "__main__":
    main()
