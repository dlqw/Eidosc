"""Check unit statements across inference, expansion, editing and execution."""
import argparse
import json
from pathlib import Path
import re
import unittest

import test_maintenance
from test_maintenance import rpc


RECORD = """
record :: (Text ->{e} ()) -> Text ->{e} () {
    (log, event) => log(event),
}
silent :: Text -> () { (_) => (), }
"""


class UnitStatements(unittest.TestCase):
    setUp = test_maintenance.Maintenance.setUp
    invoke = test_maintenance.Maintenance.invoke
    source_text = test_maintenance.Maintenance.source_text

    def reject(self, source, reason="E306"):
        _, error = self.invoke("check", self.source_text(source), "--offline", status=1)
        self.assertIn(reason, error)
        if reason == "E306":
            self.assertIn("_ := expr;", error)
        return error

    def test_execution(self):
        source = RECORD + """
step :: bool -> Result(Text, ()) { (true) => Ok(()), (false) => Err("stop") }
work :: bool ->{IO} Result(Text, i32) {
    (flag) => {
        record(println, "one");
        step(flag)?;
        record(silent, "two");
        println("three");
        Ok(42)
    },
}
main :: () {
    (x, y) := (work(false), work(true));
    _ := trace(7);
    (x, y)
}
"""
        path = self.source_text(source)
        expected = ('"one"\n"one"\n"three"\n7\n(Err("stop"), Ok(42))\n', "")
        self.assertEqual(self.invoke("interpret", path), expected)
        for backend in ("llvm", "rust"):
            with self.subTest(backend=backend):
                flags = ["--standalone"] if backend == "llvm" else []
                self.assertEqual(self.invoke("run", path, "--backend", backend,
                                             "--offline", "--no-cache", *flags), expected)

    def test_optional_tail(self):
        path = self.source_text("""
number :: () => 42;
empty :: () {}
only :: () { x := 1; }
last :: () { println("last"); }
main :: () {
    _ := Some(1);
    x: i32 = number();
    (empty(), only(), last(), { (); x }, { x })
}
""")
        self.assertEqual(self.invoke("interpret", path), ('"last"\n((), (), (), 42, 42)\n', ""))

    def test_non_unit(self):
        for expr in ["1", "true", '"text"', "(1, 2)", "Some(())", "[1]",
                     "record(println)", "silent", "x => x", "trace(42)", "{ 3 }"]:
            with self.subTest(expr=expr):
                self.reject(RECORD + "main :: () { " + expr + "; 42 }")
        self.reject("main :: () { 1; }")
        self.reject("main :: () { 1;; }", "E001")
        self.reject("main :: () { ; }", "E001")
        self.reject("main :: () { x := 1 }", "E001")

    def test_propagation(self):
        self.reject("main :: () { Some(42)?; Some(()) }")
        self.reject("main :: () { Some(())?; 42 }", "E202")
        self.reject("f :: () -> Result(Text, ()) { () => Ok(()) } main :: () { f(); }")
        path = self.source_text("main :: () { Some(())?; Some(42) }")
        self.assertEqual(self.invoke("interpret", path), ("Some(42)\n", ""))

    def test_inference_is_not_guided_by_the_semicolon(self):
        self.reject("f :: (x) { x; 0 } main :: () => f(());")
        self.reject("f :: a -> () { (x) => { x; } } main :: () => f(());")
        self.reject("f :: (x) { x(); } main :: () => f(fn() { () });")
        path = self.source_text("f :: (x) { x; y: () = x; y } main :: () => f(());")
        self.assertEqual(self.invoke("interpret", path), ("", ""))

    def test_effect_and_order(self):
        self.reject('f :: () -> () { () => { println("x"); } } main :: () => f();', "E304")
        path = self.source_text('add :: (x, y) => x + y;\nmain :: () { (); add(1)\n(2) }')
        self.assertEqual(self.invoke("interpret", path), ("3\n", ""))

    def test_macro(self):
        prefix = "then :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { $x; 42 } }\n"
        self.reject(prefix + "main :: () => @then(1);")
        path = self.source_text(prefix + 'main :: () => @then(println("once"));')
        self.assertEqual(self.invoke("interpret", path), ('"once"\n42\n', ""))
        expanded, _ = self.invoke("expand", path)
        self.assertNotIn("_ := println", expanded)
        self.assertIn('println("once");', expanded)

    def test_format(self):
        path = self.source_text('main::(){println("one"); // keep\nprintln("two");}')
        formatted, _ = self.invoke("fmt", path, "--stdout", "--offline")
        self.assertIn('println("one");', formatted)
        self.assertIn("// keep", formatted)
        self.assertNotIn("_ :=", formatted)
        self.assertEqual(self.invoke("fmt", self.source_text(formatted), "--stdout", "--offline"),
                         (formatted, ""))
        self.assertEqual(self.invoke("interpret", path), ('"one"\n"two"\n', ""))

    def test_editor(self):
        source = 'main :: () { println("one"); }'
        uri = self.source_text(source).as_uri()
        doc = {"uri": uri, "text": source, "version": 1, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        data += rpc("eidos/syntaxTree", {"textDocument": {"uri": uri}}, 1)
        data += rpc("textDocument/didChange", {
            "textDocument": {"uri": uri, "version": 2},
            "contentChanges": [{"text": "main :: () { 123; }"}],
        })
        raw, _ = self.invoke("lsp", data=data + rpc("shutdown", number=2) + rpc("exit"))
        messages = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", raw) if s]
        tree = next(m["result"] for m in messages if m.get("id") == 1)
        self.assertNotIn('"Let"', json.dumps(tree))
        self.assertIn("println", json.dumps(tree))
        errors = [d for m in messages if m.get("method") == "textDocument/publishDiagnostics"
                  for d in m["params"]["diagnostics"] if d["code"] == "E306"]
        self.assertEqual(len(errors), 1, messages)
        self.assertEqual(errors[0]["range"]["start"]["character"], 13)
        self.assertEqual(errors[0]["range"]["end"]["character"], 16)


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("compiler", type=Path)
    args, remaining = cli.parse_known_args()
    UnitStatements.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *(remaining or ["UnitStatements"])])
