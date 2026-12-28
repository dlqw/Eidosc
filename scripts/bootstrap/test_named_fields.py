"""Direct fields and named patterns in the self-hosted compiler."""
import argparse
import json
from pathlib import Path
import re
import unittest

import test_language_13
from test_maintenance import ROOT, rpc


class NamedFields(unittest.TestCase):
    setUp = test_language_13.Language13.setUp
    invoke = test_language_13.Language13.invoke
    source_text = test_language_13.Language13.source_text
    reject = test_language_13.Language13.reject
    evaluate = test_language_13.Language13.evaluate

    def test_backends(self):
        project = ROOT / "tests/fixtures/named_fields.eidos"
        expected = ('Session(Pilot(5, 0, 50), 7)\n'
                    '(50, 150, 5, 5, 50, 13, 6, "score 50")\n', "")
        self.assertEqual(self.invoke("interpret", project, "--offline"), expected)
        for backend in ("llvm", "rust"):
            with self.subTest(backend=backend):
                flags = ["--standalone"] if backend == "llvm" else []
                self.assertEqual(self.invoke("run", project, "--backend", backend, "--offline",
                                             "--no-cache", *flags), expected)

    def test_examples_and_evolution(self):
        samples = test_language_13.language_examples()
        before, after = samples["accessors"], samples["named-fields"]
        experiment = samples["field-order"]
        self.evaluate(before, "(50, 150, 5)")
        self.evaluate(after, "(50, 150, 5)")
        changed = after.replace("hull: i32, shield: i32", "shield: i32, lives: i32, hull: i32")
        self.evaluate(changed.replace("Pilot(5, 16, 50)", "Pilot(16, 3, 5, 50)"), "(50, 150, 5)")
        self.evaluate(experiment, "(false, false)")
        named = experiment.replace("Pilot(_, _, 0, _, _)", "Pilot { shield = 0, .. }")
        swapped = named.replace("shield: i32, freeze: i32", "freeze: i32, shield: i32")
        self.evaluate(swapped.replace("5, 16, 0, 50", "5, 0, 16, 50"), "(false, false)")

    def test_generics_and_methods(self):
        self.evaluate("""
Box :: union(a) { Wrap(item: a, i32) }
extractValue :: Box(a) -> a { (b) => b.item }
main :: () {
    Wrap { item = (n, flag), .. } : Box((i32, bool)) = Wrap((42, true), 3);
    (extractValue(Wrap(n, 0)), extractValue(Wrap("hi", 1)), flag)
}
""", '(42, "hi", true)')
        self.evaluate("""
use Point.x;
@derive(Accessors)
Point :: union { Point(x: i32, y: i32) }
main :: () { p := Point(1,2); (Point.x(p), p.x(), p.x, (p with { x = p.x + 1 }).x) }
""", "(1, 1, 1, 2)")
        self.reject("Op :: union { Op(fnValue: i32 -> i32) } "
                    "main :: () { o := Op(x => x); o.fnValue(42) }", "E200")

    def test_patterns_and_coverage(self):
        self.evaluate("""
M :: module { pub Event :: union { Received(n: i32), Sent(n: i32), Idle } }
use M.Received as Inbound;
readEvent :: M.Event -> i32 {
    (Inbound { n } | M.Sent { n }) if (n > 0) => n,
    (_) => 0,
}
main :: () => (readEvent(Inbound(42)), readEvent(M.Sent(-1)), readEvent(M.Idle));
""", "(42, 0, 0)")
        self.evaluate("""
Point :: union { Point(x: i32, y: i32) }
pick :: Point -> i32 { (Point { y, x = 0 | 1 }) => y, (_) => 0 }
main :: () => (pick(Point(0,3)),pick(Point(1,4)),pick(Point(5,6)));
""", "(3, 4, 0)")
        choice = "Event :: union { Hit(damage: i32), Rest } "
        self.reject(choice + "main :: () => Hit(1).damage;", "single constructor")
        self.reject(choice + "main :: () { Hit { damage } := Hit(1); damage }", "E102")
        self.reject(choice + "readEvent :: Event -> i32 { (Hit {damage}) => damage } "
                    "main :: () => readEvent(Rest);", "E102")

    def test_invalid_fields(self):
        prefix = "Point :: union { Point(x: i32, y: i32) } "
        for pattern, reason in [
            ("x", "missing field y"), ("xx, ..", "unknown field xx"),
            ("x, x, ..", "duplicate field x"), ("x = n, y = n", "duplicate binding n"),
            ("x = 0, ..", "refutable local pattern"), ("x, .., y", "E001"),
            ("x, .., ..", "E001"), ("..", "E001"), ("", "E001"),
        ]:
            with self.subTest(pattern=pattern):
                self.reject(prefix + f"main :: () {{ Point {{ {pattern} }} := Point(1,2); 42 }}", reason)
        self.reject(prefix + "main :: () => Point(1,2).nope;", "unknown field nope")
        # A concrete call supplies the receiver type to a private field reader.
        reader = prefix + "readX :: (p) => p.x; "
        self.evaluate(reader + "main :: () => readX(Point(1,2));", "1")
        self.reject(reader + "main :: () => readX;", "add a type annotation")
        self.reject("P :: union { P(a:Option(i32)) } "
                    "main :: () { P { a = Some(n) } := P(Some(1)); n }", "E102")
        self.reject("P :: union { P(x:i32, i32) } main :: () { P { x } := P(1,2); x }",
                    "unnamed field")

    def test_visibility_and_hygiene(self):
        module = """
M :: module {
    pub Box :: opaque union { Box(data: i32) }
    pub make :: () -> Box { () => Box(3) }
    pub unbox :: Box -> i32 { (p) => p.data }
}
"""
        self.evaluate(module + "main :: () => M.unbox(M.make());", "3")
        self.reject(module + "main :: () => M.make().data;", "E401")
        self.reject(module + "main :: () { M.Box { data } := M.make(); data }", "E401")
        self.evaluate("""
Point :: union { Point(x:i32, y:i32) }
readX :: macro Syntax(Expr) -> Syntax(Expr) {
    (p) => quote { Point { x, .. } := $p; x }
}
main :: () { x := 2; (@readX(Point(3,4)), x) }
""", "(3, 2)")

    def test_formatter(self):
        source = "Op::union{Op(f:i32->i32,n:i32)}\nmain::(){p:=Op(x=>x+1,4);Op{n,..}:=p;(p.f)(n)}"
        out, _ = self.invoke("fmt", self.source_text(source), "--stdout", "--offline")
        self.assertIn("Op { n, .. }", out)
        self.assertIn("(p.f)(n)", out)
        self.assertEqual(self.invoke("fmt", self.source_text(out), "--stdout", "--offline"), (out, ""))
        self.evaluate(out, "5")

    def editor(self, src, queries):
        uri = self.source_text(src).as_uri()
        doc = {"uri": uri, "text": src, "version": 1, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        for i, (method, row, word, offset, name) in enumerate(queries, 1):
            column = src.splitlines()[row].index(word) + offset
            data += rpc("textDocument/" + method, {
                "textDocument": {"uri": uri}, "position": {"line": row, "character": column},
                "newName": name,
            }, i)
        raw, _ = self.invoke("lsp", data=data + rpc("shutdown", number=len(queries)+1) + rpc("exit"))
        messages = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", raw) if s]
        self.assertEqual([m["error"] for m in messages if "error" in m], [])
        return uri, {m["id"]: m["result"] for m in messages if "result" in m}

    def test_rename_is_scoped_to_the_constructor(self):
        source = """@derive(Accessors)
Pilot :: union { Pilot(score: i32, hp: i32) }
Enemy :: union { Enemy(score: i32) }
readScore :: Pilot -> i32 { (Pilot { score, .. }) => score }
main :: () { p := Pilot(1,2); (Pilot.score(p), p.score, readScore(p), Enemy(2).score) }"""
        uri, result = self.editor(source, [("rename", 4, "p.score", 2, "points")])
        edits = result[1]["changes"][uri]
        self.assertCountEqual([e["newText"] for e in edits], ["points"] * 3 + ["points = score"])
        self.assertCountEqual([e["range"]["start"]["line"] for e in edits], [1, 3, 4, 4])

    def test_nested_field_completion(self):
        source = """Pilot :: union { Pilot(score: i32, hp: i32) }
Game :: union { Game(pilot: Pilot) }
main :: () { g := Game(Pilot(1,2)); g.pilot.score }"""
        _, result = self.editor(source, [
            ("completion", 2, "pilot.score", 6, ""),
            ("definition", 2, "pilot.score", 6, ""),
        ])
        self.assertCountEqual([x["label"] for x in result[1] if x["kind"] == 5], ["hp", "score"])
        self.assertEqual(result[2]["range"]["start"], {"line": 0, "character": source.index("score")})

    def test_incomplete_receiver(self):
        for prefix in ("p.", "p.sc"):
            source = f"""Pilot :: union {{ Pilot(score: i32, hp: i32) }}
award :: Pilot -> i32 {{ (p) => {prefix} }}
main :: () => award(Pilot(1,2));"""
            _, result = self.editor(source, [("completion", 1, prefix, len(prefix), "")])
            fields = [x["label"] for x in result[1] if x["kind"] == 5]
            self.assertCountEqual(fields, ["hp", "score"] if prefix == "p." else ["score"])
        private = """M :: module { pub Pilot :: opaque union { Pilot(score: i32) } }
award :: M.Pilot -> i32 { (p) => p. }
main :: () => 42;"""
        _, result = self.editor(private, [("completion", 1, "p.", 2, "")])
        self.assertNotIn("score", [x["label"] for x in result[1]])

    def test_editor(self):
        source = """Pilot :: union { Pilot(score: i32, hp: i32) }
award :: Pilot -> Pilot { (p) => p with { score = p.score + 1 } }
main :: () { Pilot { score, .. } := award(Pilot(1,2)); score }"""
        uri, result = self.editor(source, [
            ("definition", 1, "p.score", 2, ""),
            ("hover", 1, "p.score", 2, ""),
            ("completion", 1, "p.score", 2, ""),
            ("rename", 0, "score", 0, "points"),
            ("rename", 2, "score }", 0, "total"),
        ])
        self.assertEqual(result[1]["range"]["start"], {"line": 0, "character": source.index("score")})
        self.assertIn("i32", result[2]["contents"]["value"])
        self.assertIn("hp", [x["label"] for x in result[3] if x["kind"] == 5])
        self.assertCountEqual([e["newText"] for e in result[4]["changes"][uri]],
                              ["points"] * 3 + ["points = score"])
        self.assertCountEqual([e["newText"] for e in result[5]["changes"][uri]],
                              ["score = total", "total"])


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("compiler", type=Path)
    args, remaining = cli.parse_known_args()
    NamedFields.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
