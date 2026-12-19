"""Exercise short names across the parser, type checker, editor and backends."""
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


SENSOR = """
Sensor :: module {
    pub Reading :: union { Reading(i32) }
    pub magnitude :: Reading -> i32 { (Reading(x)) => x }
    pub adjust :: i32 -> Reading -> Reading { (n, Reading(x)) => Reading(x + n) }
}
"""


class ShortNames(unittest.TestCase):
    setUp = test_maintenance.Maintenance.setUp
    invoke = test_maintenance.Maintenance.invoke
    source_text = test_maintenance.Maintenance.source_text

    def interpret(self, source, expected):
        self.assertEqual(self.invoke("interpret", self.source_text(source), "--offline"),
                         (expected + "\n", ""))

    def fails(self, source, reason):
        _, error = self.invoke("check", self.source_text(source), "--offline", status=1)
        self.assertIn(reason, error)

    def test_backends(self):
        path = ROOT / "tests/fixtures/short_names.eidos"
        expected = ('(1, false, Some(2), Some("hello"), Some(1), true, true, Some(3), '
                    '10, 6, 6, 6, 15, 10)\n', "")
        self.assertEqual(self.invoke("interpret", path, "--offline"), expected)
        for backend in ["llvm", "rust"]:
            with self.subTest(backend=backend):
                self.assertEqual(self.invoke("run", path, "--offline", "--no-cache",
                                             "--backend", backend), expected)

    def test_import_scopes(self):
        self.interpret(SENSOR + """
use Array.{get as fetch, size};
Worker :: module {
    use Sensor.magnitude as measure;
    pub read :: () -> i32 { () => measure(Sensor.Reading(7)) }
}
use :: (x) => x;
main :: () {
    size := (x => x + 1);
    (size(2), Array.size([1]), fetch([4], 0), Worker.read(), use(9))
}
""", "(3, 1, Some(4), 7, 9)")
        self.interpret("use Array.get; main :: () { i: usize = 0; get([5], i) }", "Some(5)")
        self.fails("main :: () { i: usize = 0; get([5], i) }", "expected i32, found usize")
        self.fails(SENSOR + "A :: module { use Sensor.magnitude as m; }\n"
                   "main :: () => m(Sensor.Reading(2));", "unknown name m")
        self.fails(SENSOR + "A :: module { use Sensor.magnitude as m; }\n"
                   "main :: () => A.m(Sensor.Reading(2));", "unknown name A.m")

    def test_import_errors(self):
        for src, message in [
            ("use Missing.x;", "unknown module Missing"),
            ("use Sensor.missing;", "unknown imported name Sensor.missing"),
            ("use Sensor.{};", "expected at least one"),
            ("use Sensor.{magnitude as M};", "preserve the name's case"),
            ("use Sensor.magnitude; use Sensor.magnitude;", "conflicting import magnitude"),
            ("use Sensor.magnitude as f; f :: (x) => x;", "conflicting import f"),
            ("use Array.get; use Dict.get;", "conflicting import get"),
            ("use Sensor.{magnitude as same, adjust as same};", "conflicting import same"),
        ]:
            with self.subTest(source=src):
                self.fails(SENSOR + src + "\nmain :: () => 0;", message)
        self.fails(SENSOR.replace("pub magnitude", "magnitude") +
                   "use Sensor.magnitude; main :: () => 0;", "private name Sensor.magnitude")

    def test_order_and_selection(self):
        self.interpret(SENSOR + "main :: () => trace(Sensor.Reading(1)).adjust(trace(2)).magnitude();",
                       "Reading(1)\n2\n3")
        self.interpret(SENSOR + "main :: () => adjust(trace(2),trace(Sensor.Reading(1))).magnitude();",
                       "2\nReading(1)\n3")
        self.fails(SENSOR + "magnitude :: (x) => x + 1;\n"
                   "main :: () => Sensor.Reading(2).magnitude();", "E202")
        self.fails(SENSOR + "f :: (x) => x.magnitude(); main :: () => f(Sensor.Reading(2));",
                   "specify the argument type")
        self.fails(SENSOR.replace("pub magnitude", "magnitude") +
                   "main :: () => Sensor.Reading(1).magnitude();", "unknown name magnitude")
        pair = """
A :: module { pub A :: union { X } pub pair :: A -> B.B -> i32 { (_, _) => 1 } }
B :: module { pub B :: union { Y } pub pair :: A.A -> B -> i32 { (_, _) => 2 } }
"""
        self.fails(pair + "main :: () => pair(A.X, B.Y);", "A.pair, B.pair")
        self.interpret(pair + "use A.pair; main :: () => (pair(A.X,B.Y), B.pair(A.X,B.Y));",
                       "(1, 2)")

    def test_protocols(self):
        self.interpret("""
main :: () {
    a := List.fromArray([1, 2]);
    q := Queue.fromArray([1, 2]);
    s := Set.insert(Set.empty(), 2);
    h := Result.unwrapOr(HashMap.empty(), HashMap.tryInsert(HashMap.empty(), "k", 4));
    (List.toArray(a.append(3).reverse()), q.append(4).size(), q.foldLeft(fn(x,y){x+y}, 0),
     s.contains(2), h.contains("k"), at(5, a), isEmpty(a), size(s))
}
""", "([3, 2, 1], 3, 3, true, true, None, false, 1)")
        self.fails('main :: () => contains("k", [1, 2]);', "E303")
        self.fails('main :: () => contains(true, Dict.insert(Dict.empty(), "k", 1));', "E303")
        self.interpret("""
use Collections.Sized as Counted;
Box :: union(a) { Box(a) }
impl Counted(Box(a)) { size :: (_) => 1; }
count :: a -> usize where Counted(a) { (a) => size(a) }
main :: () => count(Box(true));
""", "1")

    def test_macro_definition_scope(self):
        self.interpret("""
use Array.size as count;
length :: macro Syntax(Expr) -> Syntax(Expr) {
    (arg) => quote { count($arg) }
}
main :: () { count := (x => x + 1); (@length([1, 2]), count(10)) }
""", "(2, 11)")

    def test_cross_file_scope(self):
        (self.root / "Eidos.toml").write_text(
            '[package]\nname="scope"\nversion="0.1.0"\nentry="main.eidos"\n'
            '[modules]\nOther="other.eidos"\n', encoding="utf8")
        (self.root / "main.eidos").write_text(
            'use Array.size as count;\nmain :: () => (count([3]), Other.n());\n', encoding="utf8")
        other = self.root / "other.eidos"
        other.write_text("pub n :: () -> usize { () => count([1,2]) }\n", encoding="utf8")
        _, error = self.invoke("check", self.root, "--offline", status=1)
        self.assertIn("unknown name count", error)
        other.write_text("use List.size as count;\n"
                         "pub n :: () -> usize { () => count(List.fromArray([1,2])) }\n", encoding="utf8")
        self.assertEqual(self.invoke("interpret", self.root, "--offline"), ("(1, 2)\n", ""))

    def test_incremental_import_target(self):
        src = """use A.pick;
A :: module { pub pick :: () -> i32 { () => 1 } }
B :: module { pub pick :: () -> bool { () => true } }
main :: () => pick() + 1;
"""
        path = self.source_text(src)
        with subprocess.Popen([self.compiler, "check", path, "--offline", "--incremental"],
                              cwd=self.root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=dict(os.environ, EIDOS_SYSROOT=str(ROOT))) as proc:
            timer = threading.Timer(180, proc.kill)
            timer.start()
            try:
                for target, status in [("A", 0), ("A", 0), ("B", 1), ("A", 0)]:
                    self.source_text(src.replace("use A.", "use " + target + "."))
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    result = json.loads(proc.stdout.readline())
                    self.assertEqual(result["status"], status, result)
            finally:
                proc.stdin.close()
                proc.wait(timeout=30)
                timer.cancel()

    def test_format(self):
        path = self.source_text("use Array.{size, get as fetch};\nmain :: () => fetch([1],0);\n")
        self.invoke("fmt", path)
        formatted = path.read_text(encoding="utf8")
        self.assertIn("use Array.{size, get as fetch};", formatted)
        self.invoke("fmt", path, "--check")
        self.assertEqual(self.invoke("interpret", path), ("Some(1)\n", ""))

    def test_editor(self):
        src = SENSOR + """use Sensor.magnitude as readValue;
main :: () { a := Sensor.Reading(7); (a.magnitude(), readValue(a), magnitude(a)) }
"""
        uri = self.source_text(src).as_uri()
        doc = {"uri": uri, "text": src, "version": 1, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        line = src.splitlines()[-1]
        for i, (method, token) in enumerate([
            ("definition", "magnitude()"), ("definition", "readValue("),
            ("hover", "magnitude(a)"), ("completion", "magnitude()"),
            ("completion", "readValue("), ("references", "magnitude()"),
        ], 1):
            data += rpc("textDocument/" + method, {
                "textDocument": {"uri": uri},
                "position": {"line": len(src.splitlines()) - 1, "character": line.index(token) + 2},
                "context": {"includeDeclaration": True},
            }, i)
        raw, _ = self.invoke("lsp", data=data + rpc("shutdown", number=7) + rpc("exit"))
        messages = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", raw) if s]
        results = {m["id"]: m["result"] for m in messages if "result" in m}
        self.assertEqual(results[1]["range"]["start"]["line"], 3)
        self.assertEqual(results[1], results[2])
        self.assertIn("Sensor.magnitude", results[3]["contents"]["value"])
        for i, label in [(4, "magnitude"), (5, "readValue")]:
            self.assertIn(label, [s["label"] for s in results[i]])
        offsets = {ref["range"]["start"]["character"] for ref in results[6]
                   if ref["range"]["start"]["line"] == len(src.splitlines()) - 1}
        self.assertEqual(offsets, {line.index(k) for k in ["magnitude()", "readValue(", "magnitude(a)"]})


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("compiler", type=Path)
    args, remaining = cli.parse_known_args()
    ShortNames.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *(remaining or ["ShortNames"])])
