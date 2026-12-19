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


SEQUENCE_ROW = "[" + ", ".join(["true"] * 21) + "]"
PARSED_VALUES = (
    "(Ok(-64), Err(Overflow(2)), Err(Overflow(2)), Err(EmptyInput), Err(InvalidDigit(1)), "
    "Err(InvalidDigit(1)), Err(NegativeUnsigned), Ok(63), Ok(340282366920938463463374607431768211456))"
)

CASES = {
    "tests/fixtures/sequence": f"({SEQUENCE_ROW}, {SEQUENCE_ROW}, {SEQUENCE_ROW})",
    "tests/fixtures/parse_integer": f"({PARSED_VALUES}, {PARSED_VALUES})",
    "tests/fixtures/scalars": '((1, -25, -26, 30, -62, -8, 0, -1, 7), (None, 16777087, 0, -129, -64), (None, 0, 16777215, 16777216, 63), ([86, 52, 18], [18, 52, 86], Some(1193046), Some(1193046), Some(-1), None), (-18446744073709551616, 127, 63, 0), (-18446744073709551616, 127, 63, 0))',
    "tests/fixtures/generic_bits": '((-18, None, 8, [1, 247], -5, 0), (246, Some(123), -124, [0, 123], 61, 0))',
    "tests/fixtures/integer_layout": '(([false, false, true], true, false), ([false, false, true], true, false))',
    "tests/fixtures/wide_division": '((true, Some(-1), true, Some(0)), (true, Some(-1), true, Some(0)))',
    "tests/fixtures/max_integer": '((65535, 8192, Some(-1), Some(-1)), (65535, 8192, Some(-1), Some(-1)))',
    "tests/fixtures/decimal_precision": '(Ok("-0.00012"), Ok("-12000"), Ok("1000000"), Err(ZeroPrecision), Ok(-64), Err(Overflow))',
    "tests/fixtures/decimal_rounding": '(Ok("-2.34"), Ok("-2.36"), Ok("-0.01"), Ok("0.00"), Err(Inexact), Ok("0.666666666666667"), Ok("-66.6"), Err(DivisionByZero))',
    "tests/fixtures/option_result": '12\n7\n4\n"missing"\n7\n(0, 12, None, Some(7), Err("missing"), Ok(4), Ok(4), Err("missing"), 4, 7)',
    "examples/integer_bytes": '([18, 52, 86], Some(1193046), (None, 86, 255))',
    "examples/bigint": 'Ok(("10000000000000000000200000000000000000001", Ok(("3333333333333333333400000000000000000000", "1"))))',
    "examples/decimal": '(Ok("3.33"), Ok("-0.01"), Err(InvalidDigit(3)))',
    "examples/calendar": "Ok(((1970, 1, 1), (8, 0, 0, 0, 28800), 4, (1970, 1, 2)))",
    "examples/hash_collections": "Ok((Some(2), Some(3), 2))",
    "examples/parser_errors": '(Ok([("a", "b"), ("a", "c")]), Err(At(3, Expected("b or c"))))',
    "tests/fixtures/host_services": 'Ok((Ok(()), ["天气.txt"], Ok("雪"), Ok(Ok(Exited(0))), Exited(0), Some("ok"), true, true))',
    "tests/fixtures/containers": "([(1, 3), (2, 6), (3, 9), (5, 15), (6, 18)], Some(12), None, [2, 3, 4], true, [2, 3, 4])",
    "tests/fixtures/parallel_list": "([[0, 4], [1, 4], [2, 3, 4]], [[1, 5], [2, 3, 5]], [[1], [2, 3]])",
    "tests/fixtures/forward_ownership": "1\n2\n([[1, 2], [2, 2], [3, 4, 2]], [2, 2, 3], [1, 2], [[2], [3, 4]], [5, 6])",
    "tests/fixtures/pattern_borrow": "Some(([2], [[3]], [[2], [3]], [[1], [2], [3]], None, Some(Cons(5, Nil)), Some(Cons(5, Nil)), Cons(5, Nil)))",
    "tests/fixtures/mixed_list": "(Cons(65535, Cons(-65536, Nil)), Cons(16777215, Cons(404, Nil)), [16777215, 404], Cons(404, Cons(16777215, Nil)), true, true, [1.25, -3.5], Cons(65535, Nil), Cons(8589934591, Nil))",
    "tests/fixtures/forward_list": "(839385088, 285736960)",
    "examples/time_zones": "(" + ", ".join(['Some(("2026f", -18000, -14400, 27000, 28800, 39600, -18000, true))'] * 2) + ")",
    "examples/async_datagram": "Ok(true)",
    "examples/network": "(Ok(true), Ok(true))",
    "examples/async_tasks": 'Ok(Ok(Ok((Some("task"), Some("task!"), Ok(4), true))))',
    "tests/fixtures/async_race": "true",
    "tests/fixtures/async_generations": "true",
    "tests/fixtures/file_pair": "true",
    "tests/fixtures/indexed_errors": '0\n1\n0\n1\n0\n1\n0\n1\n0\n1\n3\n4\n"file"\n17\ntrue',
    "tests/fixtures/scoped_reads": "(Some(Some((Some(0), Some(8), Some(1286), None, Some(72623859790382856)))), Some((Some(42), Some(42))))",
    "examples/locale": "(" + ", ".join(['Some(("-12,34,567.80", "-1\\u{202f}234\\u{202f}567,80", "2026/3/4", "3/4/26", true))'] * 2) + ")",
    "examples/compression": "(Ok(true), Ok(true))",
    "examples/encoding": "(" + ", ".join(['Ok(("%E6%B5%B7%20%2B%2F", true, Some("foobar"), true))'] * 2) + ")",
    "examples/unicode": "(" + ", ".join(["(" + ", ".join(["true"] * 10) + ")"] * 2) + ")",
    "examples/regex": 'Ok(([(4, 9), (11, 16)], "海 #, #"))',
    "examples/json_decode": "Ok(true)",
    "tests/fixtures/json_numbers": "(Ok((true, true, true, true, true, Err(At(0, Nil, OutOfRange)), Err(At(0, Nil, OutOfRange)), Some(At(2, Nil, OutOfRange)), Some(At(2, Nil, OutOfRange)))), Ok((true, true, true, true, true, Err(At(0, Nil, OutOfRange)), Err(At(0, Nil, OutOfRange)), Some(At(2, Nil, OutOfRange)), Some(At(2, Nil, OutOfRange)))))",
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
        if program == "./host_services":
            program = "EIDOS_HOST_TEST=ok " + program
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


PERMISSIONS = "(" + "Err(PermissionDenied), " * 6 + "Err(NotFound), Err(InvalidEncoding))"


def verify_permissions(image, folder):
    """Use a private tmpfs and an unprivileged UID, even on a root-run daemon."""
    script = r"""touch "/invalid/$(printf '\377')"; ./host_permissions"""
    result = subprocess.run(
        ["docker", "run", "--rm", "--pull=never", "--network", "none", "--read-only",
         "--tmpfs", "/denied:mode=000", "--tmpfs", "/invalid:mode=1777", "--user", "65534:65534",
         "-v", f"{folder.resolve()}:/case:ro", "-w", "/case", image, "sh", "-ec", script],
        stdout=subprocess.PIPE, check=True,
    )
    expected = (PERMISSIONS + "\n").encode()
    if result.stdout != expected:
        raise AssertionError(f"{result.stdout!r} != {expected!r}")


def verify_addresses(compiler, image, folder):
    """Use the compiler's x86_64 GNU runtime and the image's ASan and LSan."""
    cases = (
        "examples/calendar", "examples/parser_errors", "examples/hash_collections",
        "tests/fixtures/host_services", "tests/fixtures/forward_ownership",
        "tests/fixtures/forward_list", "tests/fixtures/parallel_list", "tests/fixtures/pattern_borrow",
        "tests/fixtures/mixed_list", "tests/fixtures/wide_division", "tests/fixtures/integer_layout",
        "examples/async_datagram", "examples/network", "examples/async_tasks", "tests/fixtures/async_race",
        "examples/time_zones", "examples/locale", "examples/compression", "examples/encoding", "examples/unicode",
        "examples/regex", "examples/json_decode", "tests/fixtures/json_numbers",
        "examples/file_results",
    )
    names = []
    for case in cases:
        name = Path(case).name
        names.append(name)
        subprocess.run(
            [compiler, "emit", case + ".eidos", "--target", "x86_64-unknown-linux-gnu",
             "--entry", "main", "--emit", "lib", "--sanitize", "address", "-o", folder / (name + ".a")],
            check=True,
        )
    script = r"""
        export ASAN_OPTIONS=detect_leaks=1:halt_on_error=1
        export EIDOS_HOST_TEST=ok
        for program do
            gcc -no-pie -fsanitize=address "$program.a" -lm -lpthread -o /tmp/test
            if [ "$program" = file_results ]; then
                printf 'example' >/tmp/input
                /tmp/test /tmp/input /tmp/out
                cmp /tmp/input /tmp/out
            else
                /tmp/test
            fi
        done
    """
    result = subprocess.run(
        ["docker", "run", "--rm", "--pull=never", "--network", "none", "--read-only",
         "--tmpfs", "/tmp:exec", "-v", f"{folder.resolve()}:/case:ro", "-w", "/case",
         image, "sh", "-ec", script, "check", *names], stdout=subprocess.PIPE, check=True,
    )
    expected = "".join(CASES[key] + "\n" for key in cases[:-1]) + "Ok(7)\n"
    actual = result.stdout.decode("utf-8")
    if actual != expected:
        raise AssertionError(f"{actual!r} != {expected!r}")
    print(f"x86_64 Linux AddressSanitizer and LeakSanitizer: {len(cases)} passed")


def verify_threads(compiler, image, folder):
    """Link instrumented Linux objects against the Rust image's matching TSan runtime."""
    cases = ("examples/parallel", "tests/fixtures/republish", "examples/async_datagram", "examples/async_tasks", "tests/fixtures/async_race",
             "tests/fixtures/shared_tree", "tests/fixtures/parallel_list", "tests/fixtures/mixed_list", "examples/updates", "tests/fixtures/callbacks")
    objects = []
    for case in cases:
        # Ask the compiler to package precisely the runtime dependencies
        # of this case. Even a list test can need wide integer formatting.
        obj = Path(case).name + ".a"
        subprocess.run(
            [compiler, "emit", case + ".eidos", "--target", "x86_64-unknown-linux-gnu",
             "--entry", "main", "--emit", "lib", "--sanitize", "thread", "-o", folder / obj],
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
            host=${obj%.*}.c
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
    modes = cli.add_mutually_exclusive_group()
    modes.add_argument("--asan", action="store_true",
                       help="run the x86_64 Linux AddressSanitizer and LeakSanitizer suite")
    modes.add_argument("--tsan", action="store_true",
                     help="run the x86_64 Linux ThreadSanitizer suite instead of the musl suite")
    args = cli.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    if args.asan:
        with TemporaryDirectory(dir=args.out) as tmp:
            verify_addresses(args.compiler.resolve(), args.image, Path(tmp))
        return
    if args.tsan:
        with TemporaryDirectory(dir=args.out) as tmp:
            verify_threads(args.compiler.resolve(), args.image, Path(tmp))
        return
    for arch in ("x86_64", "aarch64"):
        with TemporaryDirectory(dir=args.out) as tmp:
            for source in CASES:
                build(args.compiler.resolve(), arch, source, Path(tmp))
            build(args.compiler.resolve(), arch, "tests/fixtures/host_permissions", Path(tmp))
            verify(args.image, Path(tmp))
            verify_permissions(args.image, Path(tmp))
            print(f"{arch} Linux musl: {len(CASES) + 1} passed")


if __name__ == "__main__":
    main()
