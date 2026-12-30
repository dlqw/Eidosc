"""Check arithmetic in immutable record updates across the compiler front end and backends."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
RECORDS = """Pair :: union { Pair(at: i32, total: i32) }
State :: union { State(left: Pair, right: Pair, label: Text) }
"""
ORDER = RECORDS + """
initial :: () ->{IO} State {
    () => State(Pair(trace(12), 30), Pair(20, 48), "start"),
}
main :: () {
    label := "next";
    value := initial() with {
        left.at += trace(1) + 2,
        right.total /= trace(3) + 1,
        left.total -= trace(4) * 2,
        label,
        right.at *= trace(5) - 1,
    };
    value
}
"""
ORDER_RESULT = '12\n1\n3\n4\n5\nState(Pair(15, 22), Pair(80, 12), "next")\n'


class CompoundUpdates(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="compound updates ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.src = self.root / "main.eidos"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        XDG_CACHE_HOME=str(self.root), LOCALAPPDATA=str(self.root))

    def invoke(self, *args, expected=0, data=None):
        run = subprocess.run([self.compiler, *args], input=data, cwd=self.root, env=self.env,
                             capture_output=True, timeout=180)
        err = run.stderr.decode("utf8", "replace")
        self.assertEqual(run.returncode, expected, (args, err))
        return run.stdout.decode("utf8").replace("\r\n", "\n"), err

    def compare(self, source, expected):
        self.src.write_text(source, encoding="utf8")
        for flags in [("interpret", self.src), ("run", self.src, "--standalone", "--no-cache")]:
            with self.subTest(command=flags[0]):
                self.assertEqual(self.invoke(*flags, "--offline")[0], expected)

    def test_interleaved_paths_and_evaluation_order(self):
        self.compare(ORDER, ORDER_RESULT)

    @unittest.skipUnless(shutil.which("rustc"), "Rust toolchain required")
    def test_rust_backend(self):
        self.src.write_text(ORDER, encoding="utf8")
        self.assertEqual(self.invoke("run", self.src, "--backend", "rust", "--offline",
                                     "--no-cache")[0], ORDER_RESULT)

    def test_value_semantics_chaining_and_nested_receivers(self):
        self.compare(RECORDS + """
change :: () -> (State, State, i32) {
    () => {
        original := State(Pair(10, 30), Pair(7, 40), "same");
        next := original with {
            left = original.right with { at += original.left.at, total /= 2 },
            right.at -= original.left.at,
            right.total *= original.right.at
        } with { left.at += 1 };
        (original, next, (next.left with { at *= -2 }).at)
    },
}
main :: () => (change(), @eval(change()));
""", '(' + ', '.join(['(State(Pair(10, 30), Pair(7, 40), "same"), '
                      'State(Pair(18, 20), Pair(-3, 280), "same"), -36)'] * 2) + ')\n')

    def test_early_exit_stops_remaining_fields(self):
        self.compare(RECORDS + """
attempt :: Option(i32) ->{IO} Option(State) {
    (delta) => Some(State(Pair(trace(10), 4), Pair(3, 6), "a") with {
        left.total *= trace(2), right.at += delta?, left.at -= trace(1)
    }),
}
main :: () => (attempt(None), attempt(Some(5)));
""", '10\n2\n10\n2\n1\n(None, Some(State(Pair(9, 8), Pair(8, 6), "a")))\n')

    def test_deep_paths_and_implicit_receiver(self):
        self.compare(RECORDS + """
Player :: union { Player(nested: State, id: i32) }
main :: () {
    player := Player(State(Pair(24, 12), Pair(40, 18), "kept"), 5);
    changed := player with {
        nested.left.at /= 3,
        id += player.nested.left.total,
        nested.right.total -= 2,
        nested.left.total *= player.id,
        nested.right.at += 6
    };
    (changed, map((.nested with { right.at += 1, left.total -= 2 }), [player, changed]))
}
""", '(Player(State(Pair(8, 60), Pair(46, 16), "kept"), 17), '
             '[State(Pair(24, 10), Pair(41, 18), "kept"), '
             'State(Pair(8, 58), Pair(47, 16), "kept")])\n')

    def test_generic_arithmetic_and_deferred_field_types(self):
        self.compare("""
Box :: union(a) { Box(value: a) }
bump :: Box(a) -> a -> Box(a) where Num(a) {
    (box, n) => box with { value += n },
}
main :: () {
    scale := fn(box) { box with { value *= 2 } };
    n: f64 = 5.5;
    (scale(Box(6)), bump(Box(n), 0.5), bump(Box(2), 5))
}
""", "(Box(12), Box(6.0), Box(7))\n")

    def test_macro_and_tracked_updates(self):
        self.compare(RECORDS + """
increase :: macro Syntax(Expr) -> Syntax(Expr) {
    (item) => quote { $item with { at += 1 } },
}
view :: Pair -> Pair { (p) => Pair(10, 20) with { at += p.at } }
main :: () {
    p := Pair(4, 8);
    (a, valid) := @tracked(view)(p);
    (b, check) := @tracked(fn(m) {
        Pair(8, 30) with {
            at *= m.at, total -= match (m.at) { (4) => 3, (_) => m.total }
        }
    })(p);
    (@increase(p), a, valid(Pair(4, 9)), valid(Pair(5, 8)),
        b, check(Pair(4, 9)), check(Pair(5, 8)))
}
""", "(Pair(5, 8), Pair(14, 20), true, false, Pair(32, 27), true, false)\n")

    def test_invalid_updates(self):
        prefix = RECORDS + 'main :: () { s := State(Pair(1,2), Pair(3,4), "a"); '
        for expr, diagnostic in [
            ("s with { left.at += 1, left.at /= 2 }", "duplicate field in update"),
            ("s with { left.at = 2, left.at -= 1 }", "duplicate field in update"),
            ("s with { left.at += 1, left = Pair(1, 2) }", "overlapping update paths for left"),
            ("s with { left = Pair(1, 2), left.at += 1 }", "overlapping update paths for left"),
            ("s with { left.missing *= 3 }", "unknown field missing"),
            ("s with { missing.at -= 1 }", "unknown field missing"),
            ("s with { left.at += true }", "E202"),
            ('s with { label += "bad" }', "Num"),
            ("s with { left.at /= }", "E001"),
            ("s with { left.at %= 2 }", "E001"),
            ("Pair { at += 1, total = 2 }", "E001"),
            ("s.left.at += 2", "E001"),
        ]:
            with self.subTest(expr=expr):
                self.src.write_text(prefix + expr + " }", encoding="utf8")
                self.assertIn(diagnostic, self.invoke("check", self.src, "--offline", expected=1)[1])

    def test_opaque_fields_keep_their_access_checks(self):
        self.src.write_text("""
Lib :: module {
    pub Secret :: opaque union { Secret(count: i32) }
    pub make :: () -> Secret { () => Secret(3) }
}
main :: () => Lib.make() with { count += 2 };
""", encoding="utf8")
        self.assertIn("E401", self.invoke("check", self.src, "--offline", expected=1)[1])

    def test_format_preserves_compound_tokens(self):
        self.src.write_text(re.sub(r" ([+*/-]=) ", r"\1", ORDER), encoding="utf8")
        command = ("fmt", self.src, "--stdout", "--offline")
        formatted = self.invoke(*command)[0]
        for op in ("+=", "-=", "*=", "/="):
            self.assertIn(f" {op} ", formatted)
        self.src.write_text(formatted, encoding="utf8")
        self.assertEqual(self.invoke(*command)[0], formatted)
        self.assertEqual(self.invoke("interpret", self.src, "--offline")[0], ORDER_RESULT)

    def test_nested_field_rename(self):
        # A compound assignment reads and writes one source label. It
        # needs one rename edit at that label, with no shorthand rewrite.
        self.src.write_text(RECORDS + """main :: () {
    s := State(Pair(1, 2), Pair(3, 4), "s");
    s with { left.at += 2, right.at *= 3 }
}
""", encoding="utf8")
        uri = self.src.as_uri()

        def rpc(method, params=None, number=None):
            payload = {"jsonrpc": "2.0", "method": method, "params": params or {}}
            if number is not None:
                payload["id"] = number
            data = json.dumps(payload).encode("utf8")
            return f"Content-Length: {len(data)}\r\n\r\n".encode() + data

        messages = rpc("initialize", {"capabilities": {}}, 0)
        messages += rpc("textDocument/didOpen", {"textDocument": {
            "uri": uri, "version": 1, "languageId": "eidos", "text": self.src.read_text("utf8")}})
        messages += rpc("textDocument/rename", {
            "textDocument": {"uri": uri}, "position": {"line": 0, "character": RECORDS.index("at:")},
            "newName": "index"}, 1)
        out, _ = self.invoke("lsp", data=messages + rpc("shutdown", number=2) + rpc("exit"))
        replies = [json.loads(m) for m in re.split(r"Content-Length: \d+\n\n", out) if m]
        result = next(m for m in replies if m.get("id") == 1)
        self.assertIn("result", result)
        changes = result["result"]["changes"][uri]
        self.assertCountEqual([e["newText"] for e in changes], ["index"] * 3)
        self.assertCountEqual([e["range"]["start"]["line"] for e in changes], [0, 4, 4])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    args, remaining = parser.parse_known_args()
    CompoundUpdates.compiler = args.compiler.resolve(strict=True)
    CompoundUpdates.runtime = args.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
