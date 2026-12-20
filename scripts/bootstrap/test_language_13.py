"""Regression cases for Eidos 1.3 syntax."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import threading
import unittest

import test_maintenance
from test_maintenance import ROOT, rpc


def language_examples():
    text = (ROOT / "design/experience/language-1.3.md").read_text(encoding="utf8")
    blocks = re.findall(r'<a id="([a-z0-9-]+)"></a>\s+```eidos\n(.*?)\n```', text, re.S)
    if len(dict(blocks)) != len(blocks) or len(blocks) != text.count("```eidos\n"):
        raise ValueError("Every runnable example must have a unique anchor")
    return dict(blocks)


class Language13(unittest.TestCase):
    setUp = test_maintenance.Maintenance.setUp
    invoke = test_maintenance.Maintenance.invoke
    source_text = test_maintenance.Maintenance.source_text

    def reject(self, source, code):
        _, diagnostic = self.invoke("check", self.source_text(source), "--offline", status=1)
        self.assertIn(code, diagnostic)
        return diagnostic

    def evaluate(self, source, expected):
        self.assertEqual(self.invoke("interpret", self.source_text(source), "--offline"),
                         (expected + "\n", ""))

    def test_language_examples(self):
        samples = language_examples()
        expected = {
            "expanded": "(Ok((42, 1)), Ok((true, 2)))",
            "aliased": "(Ok((42, 1)), Ok((true, 2)))",
            "concat": '"SALT PIER  HULL 3/5"',
            "interpolate": '"SALT PIER  HULL 3/5"',
            "separate": "(42, 42, 9, 9)",
            "combined": "(42, 42, 9, 9)",
            "binding": "(1, 2, 0)",
            "guard": "2",
        }
        self.assertEqual(set(samples), set(expected) | {"accessors", "named-fields", "field-order"})
        for name, output in expected.items():
            with self.subTest(example=name):
                self.evaluate(samples[name], output)

    def test_execution(self):
        fixture = ROOT / "tests/fixtures/language_13.eidos"
        expected = ('1\n3\n1\n(Ok("reading {42}"), Ok("reading {7}"), Err("negative"), '
                    'Err("no reading"), "Ion", "42", 2, Ok("1 2 3"), Err("missing"))\n', "")
        self.assertEqual(self.invoke("interpret", fixture, "--offline"), expected)
        for backend in ("llvm", "rust"):
            with self.subTest(backend=backend):
                flags = ["--standalone"] if backend == "llvm" else []
                self.assertEqual(self.invoke("run", fixture, "--backend", backend,
                                             "--offline", "--no-cache", *flags), expected)

    def test_aliases(self):
        self.evaluate("""
use Model.Value as Item;
Model :: module { pub Value :: alias(a) Inner(a); pub Inner :: alias(a) Option(a); }
Family :: alias(f, a) f(a);
Byte :: alias(n) UInt(n);
getItem :: Item(Byte(8)) -> Family(Option, u8) { (value) => value }
main :: () { x: Item(u8) = Some(42); getItem(x) }
""", "Some(42)")
        self.evaluate("""
Forest :: alias(a) Array(Tree(a));
Tree :: union(a) { Leaf(a), Node(Forest(a)) }
main :: () => Node([Leaf(42)]);
""", "Node([Leaf(42)])")
        opaque = """
Boxed :: module {
    pub Box :: opaque union { Box(i32) }
    pub Item :: alias Box;
    pub make :: () -> Item { () => Box(42) }
}
"""
        self.evaluate(opaque + "main :: () { x: Boxed.Item = Boxed.make(); 42 }", "42")
        self.reject(opaque + "main :: () => Boxed.Box(42);", "private representation")
        self.reject(opaque + "main :: () => Boxed.Item(42);", "unknown name")
        for prefix, reason in [
            ("A :: alias(a) A(a);", "cyclic type alias"),
            ("A :: alias B; B :: alias A;", "cyclic type alias"),
            ("A :: alias(a) Result(e, a);", "undeclared type parameter"),
            ("A :: alias(a,a) a;", "duplicate type parameter"),
            ("A :: alias(a) a; B :: alias A(i32, bool);", "expects 1"),
            ("A :: alias(a) UInt(a); B :: alias A(Text);", "E301"),
            ("M :: module { Hidden :: union { Hidden } pub A :: alias Hidden; }", "E401"),
            ("A :: alias i32; A :: union { A }", "E302"),
        ]:
            with self.subTest(prefix=prefix):
                self.reject(prefix + " main :: () => 1;", reason)

    def test_alias_dependencies(self):
        source = """use Model.Item;
main :: () => keep(true);
keep :: Item -> Item { (x) => x }
Model :: module { pub Item :: alias Value; pub Value :: alias bool; }
"""
        path = self.source_text(source)
        with subprocess.Popen([self.compiler, "check", path, "--offline", "--incremental"],
                              cwd=self.root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=dict(os.environ, EIDOS_SYSROOT=str(ROOT))) as proc:
            timer = threading.Timer(120, proc.kill)
            timer.start()
            try:
                for ty, status in [("bool", 0), ("Text", 1), ("bool", 0)]:
                    self.source_text(source.replace("alias bool", "alias " + ty))
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    reply = json.loads(proc.stdout.readline())
                    self.assertEqual(reply["status"], status, reply)
                    if status:
                        self.assertIn("E202", str(reply["diagnostics"]))
            finally:
                proc.stdin.close()
                proc.wait(timeout=30)
                timer.cancel()

    def test_alias_diagnostics(self):
        diagnostic = self.reject("A :: alias Option(B);\nB :: alias A;\nmain :: () => 1;", "E301")
        self.assertIn(":1:19", diagnostic)
        self.assertIn(":2:12", diagnostic)
        bad = "Bad :: alias(a) Result(e, a);"
        self.assertIn(f":1:{bad.index('(e') + 2} [E301]",
                      self.reject(bad + " main :: () => 1;", "undeclared type parameter"))
        extra = "Id :: alias(a) a; Both :: alias Id(i32, bool);"
        self.assertIn(f":1:{extra.index('bool') + 1} [E301]",
                      self.reject(extra + " main :: () => 1;", "expects 1 argument, found 2"))
        prefix = "Number :: alias i32; "
        for program in [
            "read :: Number -> i32 { (x) => x } main :: () => read(true);",
            "main :: () { value: Number = true; value }",
            "read :: () -> Number { () => true } main :: () => read();",
        ]:
            with self.subTest(source=program):
                diagnostic = self.reject(prefix + program, "E202")
                self.assertIn("i32", diagnostic)
                self.assertIn("Number", diagnostic.split("[E202]", 1)[1].splitlines()[0])

    def test_parenthesized_aliases(self):
        self.evaluate("""
Done :: alias ();
Pair :: alias (i32, i32);
Transform :: alias (i32 -> i32);
apply :: Transform -> Pair -> Pair {
    (f, (a,b)) => (f(a), f(b)),
}
main :: () { ready: Done = (); (ready, apply(x => x + 1, (1, 2))) }
""", "((), (2, 3))")

    def test_alias_interactions(self):
        self.evaluate("""
Lookup :: alias(b) (forall a. a -> b);
Box :: union(a) { Box(Lookup(a)) }
invoke :: Box(i32) -> (i32, i32) { (Box(f)) => (f(true), f(42)) }
main :: () => invoke(Box(x => 7));
""", "(7, 7)")
        self.reject("""
Metric :: protocol(a: Type) { weight: a -> i32; }
Index :: alias i32;
impl Metric(Index) { weight :: (x) => x; }
impl Metric(i32) { weight :: (x) => x; }
main :: () => 0;
""", "overlapping instance")
        self.evaluate("""
Tag :: alias(a) Option(a);
showTag :: macro Syntax(Expr) -> Syntax(Expr) {
    (n) => quote { x: Tag(i32) = Some($n); x }
}
main :: () => @showTag(42);
""", "Some(42)")
        chain = ["A0 :: alias i32;"]
        chain += [f"A{i} :: alias (A{i-1}, A{i-1});" for i in range(1, 22)]
        self.reject("\n".join(chain + ["main :: () => 1;"]), "E503")

    def test_interpolation(self):
        self.evaluate(r"""
main :: () {
    show := x => "shadow";
    name := "Ion";
    (f"温度 {{室内}} {1+2}", f"{{{name}}}", f"{Text.concat(["A", "B"])}",
        f"nested {f"inner {42}"}", "{name}", f"{name} {42}", f"{{}}")
}
""", '("温度 {室内} 3", "{Ion}", "AB", "nested inner 42", "{name}", "Ion 42", "{}")')
        self.evaluate("""
message :: macro Syntax(Expr) -> Syntax(Expr) { (n) => quote { f"test {$n}" }, }
main :: () => (@message(42), @pipe{ f"test {42}" | Text.byteLength });
""", '("test 42", 7)')
        self.evaluate('main :: () => @eval(f"n={21 * 2}");', '"n=42"')
        self.reject('main :: () => f"{}";', "expected an expression")
        self.reject('main :: () => f"}";', "unmatched")
        self.reject('main :: () => f"{1";', "E001")
        self.reject('main :: () => f"{42:04}";', "E001")
        self.reject('main :: () -> Text { () => f"{trace(1)}" }', "E304")
        unknown = 'main :: () => f"温度 {unknown}";'
        self.assertIn(f":1:{unknown.index('unknown') + 1} [E200]", self.reject(unknown, "E200"))

    def test_alternatives(self):
        self.evaluate("""
f :: match { (Some(0 | 3), true | false) => 1, (_, _) => 2, }
g :: match { ((0,x) | (x,1)) if (x == 0) => 1, (_) => 2, }
main :: () => (f(Some(3),true), f(Some(1),false), g((0,1)), g((0,0)));
""", "(1, 2, 2, 1)")
        self.reject("f :: match { (Some(x) | None) => x } main :: () => f(None);", "E103")
        self.reject("""Side :: union { Left(i32), Right(Text) }
f :: match { (Left(x) | Right(x)) => x } main :: () => f(Left(0));""", "E202")
        self.reject("f :: match { (true | false) if (true) => 1 } main :: () => f(true);", "E102")
        self.reject("main :: () { (x | x, y) := (1, 2); x }", "alternative patterns require")
        src = "f :: match { (0 | 0) => 1, (_) => 2 } main :: () => f(0);"
        _, warning = self.invoke("check", self.source_text(src), "--offline")
        self.assertIn(f":1:{src.index('0)')+1} [W103]", warning)

    def test_shared_branch_body(self):
        choices = ", ".join(["0 | 1"] * 8)
        fallback = ", ".join(["_"] * 8)
        args = ", ".join(["0", "1"] * 4)
        source = (f"pick :: match {{ ({choices}) => trace(12345), ({fallback}) => 42, }}\n"
                  f"main :: () => pick({args});")
        ir, _ = self.invoke("ir", self.source_text(source), "--offline")
        self.assertEqual(ir.count("direct trace "), 1)
        self.assertEqual(ir.count("branch Equal("), 16)

    def test_format(self):
        source = 'Id::alias(a) a;\nf::Id(i32)->Text{(0|3)=>f"{{{1}}}",(x)=>f"x {x}"}\nmain::()=>f(3);'
        out, _ = self.invoke("fmt", self.source_text(source), "--stdout", "--offline")
        self.assertIn("0 | 3", out)
        self.assertIn('f"{{{1}}}"', out)
        self.assertEqual(self.invoke("fmt", self.source_text(out), "--stdout", "--offline"), (out, ""))
        self.evaluate(out, '"{1}"')

    def test_editor(self):
        src = """Base :: alias i32; Item :: alias Base;
Side :: union { Left(Item), Right(Item) }
label :: Side -> Text { (Left(n) | Right(n)) => f"温度 {n}" }
main :: () => label(Right(42));"""
        uri = self.source_text(src).as_uri()
        doc = {"uri": uri, "text": src, "version": 1, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        for i, (method, row, word) in enumerate([
            ("definition", 1, "Item"), ("definition", 2, "n}"),
            ("rename", 2, "n}"), ("hover", 1, "Item"),
        ], 1):
            data += rpc("textDocument/" + method, {
                "textDocument": {"uri": uri},
                "position": {"line": row, "character": src.splitlines()[row].index(word)},
                "newName": "reading",
            }, i)
        raw, _ = self.invoke("lsp", data=data + rpc("shutdown", number=5) + rpc("exit"))
        messages = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", raw) if s]
        results = {m["id"]: m["result"] for m in messages if "result" in m}
        self.assertEqual(results[1]["range"]["start"]["line"], 0)
        self.assertEqual(results[1]["range"]["start"]["character"], src.index("Item"))
        self.assertEqual(len(results[2]), 2)
        self.assertIn(3, results, messages)
        self.assertEqual(len(results[3]["changes"][uri]), 3)
        self.assertIn("i32", results[4]["contents"]["value"])


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("compiler", type=Path)
    args, remaining = cli.parse_known_args()
    Language13.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *(remaining or ["Language13"])])
