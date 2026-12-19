"""Regression tests for the 1.3.1 expression forms."""
import argparse
import json
import re
from pathlib import Path
import unittest

import test_language_13
import test_named_fields
from test_maintenance import ROOT, rpc


class Expressions131(unittest.TestCase):
    setUp = test_language_13.Language13.setUp
    invoke = test_language_13.Language13.invoke
    source_text = test_language_13.Language13.source_text
    reject = test_language_13.Language13.reject
    evaluate = test_language_13.Language13.evaluate
    editor = test_named_fields.NamedFields.editor

    def test_execution(self):
        path = ROOT / "tests/fixtures/language_131.eidos"
        expected = ('1\n2\n"values"\n"index"\n'
                    '(3, Some(20), Some(1), Some(99), 7, Some(2), None, Some(42), Some(1), true)\n', "")
        self.assertEqual(self.invoke("interpret", path, "--offline"), expected)
        for backend in ("llvm", "rust"):
            with self.subTest(backend=backend):
                flags = ["--standalone"] if backend == "llvm" else []
                self.assertEqual(self.invoke("run", path, "--backend", backend,
                                             "--offline", "--no-cache", *flags), expected)

    def test_subjects_and_scope(self):
        self.evaluate("""
main :: () {
    x := 4;
    old := match { (a, b) => a + b, };
    captured := old(x);
    a := match ((x, 5)) { ((x, y)) => x + y, };
    b := match (x, 5) { (x, y) => x + y, };
    c := match () { () => 9, };
    (a, b, c, captured(5), match (x) { (x) => x + 1, }, x)
}
""", "(9, 9, 9, 9, 5, 4)")
        self.evaluate("""
read :: Option(i32) -> Option(i32) {
    (arg) => {
        x := match (arg?) { (n) => n + 1, };
        y := match (arg) { (v) => Some(v? + x), }?;
        Some(y)
    },
}
main :: () => (read(None), read(Some(2)));
""", "(None, Some(5))")
        self.evaluate("""
main :: () => match (Some(2)) {
    (Some(1) | Some(2)) => match (true) { (false) => 0, (true) => 42, },
    (_) => 1,
};
""", "42")

    def test_prefix_precedence(self):
        self.evaluate("""
Flag :: union { Flag(on: bool) }
enabled :: Option(bool) -> Option(bool) { (x) => Some(!x?) }
inverted :: Array(bool) -> Option(bool) { (xs) => Some(!xs[0]?) }
main :: () {
    xs := [Flag(true)];
    (!false && false, !true || true, !!false, !Flag(true).on, !isEmpty(xs),
        !false != false, enabled(None), enabled(Some(true)), !([false][0] orelse true),
        inverted([false]), inverted([]))
}
""", "(false, true, false, false, true, true, None, Some(false), true, Some(true), None)")
        self.evaluate('main :: () => !trace(false) || trace(false);', 'false\ntrue')

    def test_indexable(self):
        self.evaluate("""
main :: () {
    d: Dict.Map(usize, i32) = Dict.insert(Dict.empty(), 3, 42);
    h: HashMap.Map(usize, i32) = Result.unwrapOr(HashMap.empty(), HashMap.tryInsert(HashMap.empty(), 4, 43));
    xs := List.fromArray([10, 20]);
    (d[3], d[0], h[4], xs[1], xs[4], [1, 2][1], [[7]][0] orelse [])
}
""", "(Some(42), None, Some(43), Some(20), None, Some(2), [7])")
        self.evaluate("""
getFirst :: f(a) -> Option(a) where Collections.Indexable(f) { (xs) => xs[0] }
main :: () => (getFirst([1]), getFirst(List.fromArray([true])));
""", "(Some(1), Some(true))")

        self.evaluate("""
Single :: union(a) { Single(a) }
impl Collections.Indexable(Single) {
    at :: match {
        (0, Single(x)) => Some(x),
        (_, _) => None,
    }
}
main :: () => (Single(42)[0], Single("x")[1]);
""", "(Some(42), None)")

    def test_map_and_match(self):
        self.evaluate("""
main :: () {
    unwrap := match { (Some(n)) => n, (None) => 0, };
    xs := [Some(3), None];
    (map(unwrap, xs), xs.map(unwrap), match (xs[1]) { (Some(v)) => unwrap(v), (None) => -1, })
}
""", "([3, 0], [3, 0], 0)")
        self.evaluate("""
add :: i32 -> i32 -> i32 { (n, x) => n + x }

readValues :: () ->{IO} Array(i32) {
    () => {
        println("data");
        [1, 2]
    },
}

makeStep :: () ->{IO} (i32 -> i32) {
    () => {
        println("rule");
        add(10)
    },
}

main :: () {
    xs := [1, 2];
    shift := map(add(10));
    plain := map(makeStep(), readValues());
    chain := readValues().map(makeStep());
    (plain, chain, shift(xs), shift([3, 4]))
}
""", '"rule"\n"data"\n"data"\n"rule"\n([11, 12], [11, 12], [11, 12], [13, 14])')

    def test_guide_examples(self):
        samples = {
            "firstDisabled": "(true, false)",
            "shift := map(add(10))": "([11, 12], [13, 14], [11, 12], [2, 3], [2, 4])",
            "last := match": "(7, 7, [7, 0])",
            "readScore :: Point": "([2, 3], [2, 3])",
        }
        for file in ("design/language.md", "docs/en/language.md"):
            guide = (ROOT / file).read_text(encoding="utf8")
            examples = re.findall(r"```eidos\n(.*?)\n```", guide, re.S)
            for marker, expected in samples.items():
                with self.subTest(file=file, example=marker):
                    [sample] = [example for example in examples if marker in example]
                    self.evaluate(sample, expected)

    def test_map_arguments(self):
        prelude = "add :: i32 -> i32 -> i32 { (n, x) => n + x }\n"
        self.evaluate(prelude + "main :: () => map(add(10))([1, 2]);", "[11, 12]")
        self.reject(prelude + "main :: () => map([1, 2], add(10));", "E202")
        self.evaluate("""
main :: () {
    step := match { (x, y) => x + y, }(10);
    step(32)
}
""", "42")

    def test_macro_and_interpolation(self):
        self.evaluate("""
read :: macro Syntax(Expr) -> Syntax(Expr) {
    (xs) => quote { match ($xs[0]) { (None) => false, (Some(v)) => !v, } },
}
main :: () {
    at := fn(i, xs) { Some(true) };
    (@read([false]), @eval(!false), f"value={[42][0] orelse 0}")
}
""", '(true, true, "value=42")')

    def test_diagnostics(self):
        for text, code in [
            ("match (1, 2) { (x) => x, }", "E101"),
            ("match (1) { (x, y) => y, }", "E101"),
            ("match (true) { (true) => 0, }", "E102"),
            ("match (true) {}", "E102"),
            ("[1][]", "E001"), ("[1][0, 1]", "E001"), ("[1][0", "E001"),
            ("[1][false]", "E202"), ("!1", "E202"), ("!Some(true)", "E202"),
        ]:
            with self.subTest(text=text):
                self.reject("main :: () => " + text + ";", code)
        self.reject("bad :: i32 -> usize -> i32 { (xs, i) => xs[i] orelse 0 }", "E202")

    def test_formatter(self):
        src = "main::(){xs:=[true];match(xs [ 0 ]){(Some(x))=>! x,(None)=>!!false,}}"
        result, _ = self.invoke("fmt", self.source_text(src), "--stdout")
        self.assertIn("match (xs[0])", result)
        self.assertIn("!x", result)
        self.assertIn("!!false", result)
        self.assertEqual(self.invoke("fmt", self.source_text(result), "--stdout"), (result, ""))
        self.evaluate(result, "false")

    def test_syntax_tree(self):
        src = "main :: () => match ([true][0]) { (Some(x)) => !x, (None) => false, };"
        uri = self.source_text(src).as_uri()
        doc = {"uri": uri, "text": src, "version": 1, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        data += rpc("eidos/syntaxTree", {"textDocument": {"uri": uri}}, 1)
        raw, _ = self.invoke("lsp", data=data + rpc("shutdown", number=2) + rpc("exit"))
        replies = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", raw) if s]
        tree = next(r["result"] for r in replies if r.get("id") == 1)
        self.assertEqual(tree["errors"], 0)
        labels = [n["label"] for n in tree["nodes"] if n["kind"] in {"Operator", "Match"}]
        self.assertEqual(labels, ["match", "[]", "!"])
        self.assertNotIn("::Collections.at", raw)

    def test_editor(self):
        src = """main :: () {
    xs := [true];
    match (xs[0]) { (Some(x)) => !x, (None) => false, }
}"""
        uri, result = self.editor(src, [
            ("definition", 2, "xs[", 0, ""),
            ("rename", 2, "!x", 1, "active"),
            ("rename", 1, "xs", 0, "items"),
        ])
        self.assertEqual(result[1]["range"]["start"]["line"], 1)
        for i, replacement in [(2, "active"), (3, "items")]:
            self.assertEqual([edit["newText"] for edit in result[i]["changes"][uri]], [replacement] * 2)


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("compiler", type=Path)
    args, remaining = cli.parse_known_args()
    Expressions131.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *(remaining or ["Expressions131"])])
