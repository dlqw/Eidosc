"""Exercise aliases, refined union fields and filtering generators."""
import argparse
import json
import re
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_maintenance import rpc


ROOT = Path(__file__).resolve().parents[2]


class PatternBindings(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="branch bindings ")
        self.addCleanup(tmp.cleanup)
        self.source = Path(tmp.name) / "test.eidos"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        LOCALAPPDATA=tmp.name, XDG_CACHE_HOME=tmp.name)

    def invoke(self, text, command, *flags, status=0):
        self.source.write_bytes(text.encode())
        proc = subprocess.run([self.compiler, command, self.source, *flags], cwd=self.source.parent,
                              env=self.env, capture_output=True, text=True, encoding="utf-8", timeout=180)
        self.assertEqual(proc.returncode, status, (text, proc.stdout, proc.stderr))
        return proc.stdout, proc.stderr

    def evaluate(self, text, expected):
        for command, flags in (("interpret", []), ("run", ["--standalone", "--no-cache"])):
            with self.subTest(command=command):
                self.assertEqual(self.invoke(text, command, "--offline", *flags), (expected + "\n", ""))

    def test_aliases_and_coverage(self):
        self.evaluate("""
Item :: union { Done, Row(id: i32, text: Text) }
pick :: Item -> Item {
    (Row { id, .. } as whole) if (id > 0) => whole,
    (Row(2..) as other | Done as other) => other
}
head :: Array(i32) -> i32 {
    ([x, ..] as xs) => x + Int.saturatingCast(size(xs)),
    ([] as empty) => Int.saturatingCast(size(empty))
}
pair :: (i32, i32) -> (i32, (i32, i32)) {
    ((x, _) as p) => (x, p)
}
main :: () {
    (x, _) as p := (3, 4);
    as := 9;
    (pick(Row(1, "a")), pick(Row(0, "b")), pick(Done),
     head([5, 8]), head([]), pair(p), x, as)
}
""", '(Row(1, "a"), Row(0, "b"), Done, 7, 0, (3, (3, 4)), 3, 9)')
        text = "f :: Option(i32) -> i32 { (Some(x) as whole) => x, (Some(_)) => 1, (None) => 0 }"
        _, err = self.invoke(text, "check", "--offline")
        self.assertIn("[W103]", err)
        _, err = self.invoke(text.replace(", (None) => 0", ""), "check", "--offline", status=1)
        self.assertIn("[E102]", err)

    def test_generic_union_nested_paths_and_eval_order(self):
        self.evaluate("""
Meta :: union { Meta(played: i32, saved: i32) }
Entry :: union(a) { Waiting, Track(id: i32, meta: Meta, text: a) }
change :: Entry(a) ->{IO} Entry(a) {
    (Track(3..) as t) => {
        saved := t;
        saved with { meta.played += trace(1), id = trace(2), meta.saved += trace(3) }
    },
    (other) => other
}
main :: () {
    old := Track(8, Meta(7, 6), "t");
    new := change(old);
    (new, old, new is Waiting)
}
""", '1\n2\n3\n(Track(2, Meta(8, 9), "t"), Track(8, Meta(7, 6), "t"), false)')

    def test_escaping_reads_and_updates(self):
        text = """
Flow :: union { Empty, Receiving(key: i32, pipe: Text, declared: i64, written: i64) }
advance :: Flow -> i64 -> Flow {
    (Receiving(4..) as flow, bytes) => flow with { written += bytes },
    (flow, _) => flow
}
changed :: Flow -> (i64 -> Flow) {
    (Receiving(1, 3..) as f | Receiving(2, 3..) as f) => x => f with { written = x },
    (f) => _ => f
}
read :: Flow -> (i32 -> i64) {
    (Receiving(4..) as f) => _ => f.written,
    (_) => _ => 0
}
guarded :: Flow -> Flow {
    (f) if (f is Receiving(4..) && f.key > 0) => f with { written += 1 },
    (f) => f
}
positive :: Flow -> bool { (f) => f is Receiving(4..) && f.written > 0 }
main :: () {
    f := Receiving(2, "p", 8, 1);
    g := advance(f, 3);
    h := changed(g)(5);
    (read(g)(0), h, guarded(h), guarded(Empty), positive(f), positive(Empty), f)
}
"""
        self.evaluate(text, '(4, Receiving(2, "p", 8, 5), Receiving(2, "p", 8, 6), Empty, true, false, Receiving(2, "p", 8, 1))')
        ir, _ = self.invoke(text, "ir", "--offline")
        captured = ir.split("fn read$lambda0 ::", 1)[1].split("fn ", 1)[0]
        self.assertIn("b0(%0: i64", captured)
        self.assertNotIn("Flow", captured)

    def test_is_guard_projects_another_field_without_an_update(self):
        # The tag test must dominate both the short-circuited x read and
        # the independent y read in the body, even without a record update.
        source = """
Event :: union { Leave, Move(x: i32, y: i32) }
offset :: Event -> i32 {
    (e) if (e is Move(2..) && e.x > 0) => e.y,
    (_) => 0
}
height :: Event -> i32 {
    (e) if (e is Move(2..)) => e.y,
    (_) => 0
}
main :: () {
    events := [Move(2, 3), Leave, Move(-2, 4)];
    (map(offset, events), map(height, events))
}
"""
        self.evaluate(source, "([3, 0, 0], [3, 0, 4])")

    def test_nested_aliases_and_shadowing(self):
        self.evaluate("""
Node :: union { Leaf(id: i32), Void }
lookupNode :: Option(Node) -> i32 {
    (Some(Leaf(_) as f) as outer) => {
        saved := f;
        f := Leaf(9);
        match (f) {
            (Leaf(_) as f) => saved.id + f.id,
            (Void) => 0
        }
    },
    (_) => 0
}
main :: () => (lookupNode(Some(Leaf(4))), lookupNode(Some(Void)), lookupNode(None));
""", "(13, 0, 0)")

    def test_refinement_does_not_escape(self):
        pre = "X :: union { A(n: i32), B(n: i32), Empty }\n"
        for code, error in [
            ("f :: X -> X { (A(n) as n) => n, (x) => x }", "E103"),
            ("f :: X -> X { (A(_) as x | B(_)) => x, (x) => x }", "E103"),
            ("f :: X -> X { (A(_) as x | B(_) as x) => x with { n = 1 }, (x) => x }", "E101"),
            ("f :: X -> X { (A(_) as x) => { x := Empty; x with { n = 1 } }, (x) => x }", "E101"),
            ("f :: X -> X { (A(_) as x) => x, (x) => x with { n = 1 } }", "E101"),
            ("f :: X -> X { (x) if (x is A(_) || true) => x with { n = 1 }, (x) => x }", "E101"),
            ("f :: X -> bool { (x) => x is A(_) || x.n > 0 }", "E101"),
            ("f :: X -> X { (x) if (!(x is A(_))) => x with { n = 1 }, (x) => x }", "E101"),
            ("f :: X -> X { (A(_) as x) => x with { bad = 1 }, (x) => x }", "E101"),
            ("f :: X -> X { (A(_) as x) => x with { n = true }, (x) => x }", "E202"),
            ("f :: X -> X { (A(_) as _) => Empty, (x) => x }", "E001"),
            ("f :: X -> X { (A(_) as Bad) => Empty, (x) => x }", "E001"),
            ("f :: X -> bool { (x) => x is A(_) as a }", "E103"),
            ("f :: X -> X { (x) => { A(_) as a := x; a } }", "E102"),
        ]:
            with self.subTest(code=code):
                _, err = self.invoke(pre + code, "check", "--offline", status=1)
                self.assertIn(f"[{error}]", err)

    def test_editor_rename_and_field_locations(self):
        uri = self.source.as_uri()
        source = """Flow :: union { Idle, Run(id: i32, count: i32) }
read :: Flow -> Flow {
    (Run(2..) as old) if (old.id > 0) => old with { count += 1 },
    (other) => other
}
"""
        lines = source.splitlines()
        doc = {"uri": uri, "version": 1, "text": source, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        calls = [("definition", "old.id"), ("definition", "id"), ("definition", "count"),
                 ("hover", "old with"), ("rename", "old.id"), ("rename", "count")]
        for i, (method, word) in enumerate(calls, 1):
            args = {"textDocument": {"uri": uri},
                    "position": {"line": 2, "character": lines[2].index(word)}}
            if method == "rename":
                args["newName"] = "updated"
            data += rpc("textDocument/" + method, args, i)
        data += rpc("shutdown", number=7) + rpc("exit")
        raw = subprocess.run([self.compiler, "lsp"], input=data, cwd=self.source.parent,
                             env=self.env, capture_output=True, check=True, timeout=60).stdout
        messages = [json.loads(m) for m in re.split(rb"Content-Length: \d+\r\n\r\n", raw) if m]
        results = {m["id"]: m["result"] for m in messages if "id" in m and "result" in m}
        for i, (line, name) in enumerate([(2, "old"), (0, "id"), (0, "count")], 1):
            self.assertEqual(results[i]["range"]["start"],
                             {"line": line, "character": lines[line].index(name)})
        self.assertEqual(results[4]["contents"]["value"], "old :: Flow")
        for i, name in [(5, "old"), (6, "count")]:
            edits = results[i]["changes"][uri]
            expected = [(j, hit.start()) for j, line in enumerate(lines) for hit in re.finditer(name, line)]
            actual = [(e["range"]["start"]["line"], e["range"]["start"]["character"]) for e in edits]
            self.assertEqual(sorted(actual), expected)

    def test_declaration_guards_and_repeated_reads(self):
        self.evaluate("""
M :: module { pub Point :: union { P(x: i32, y: i32) } }
Message :: union { SomeText(Text, count: i32), Absent }
counted :: Message -> Message {
    (m) if (m is SomeText(2..)) => m with { count = m.count + m.count },
    (m) => m
}
main :: () {
    M.P(x, _) as p := M.P(2, 3);
    (p.x, x, counted(SomeText("a", 5)), counted(Absent))
}
""", '(2, 2, SomeText("a", 10), Absent)')

    def test_filtering_comprehensions(self):
        self.evaluate("""
Entry :: union { Song(id: i32, active: bool), Other }
main :: () {
    entries := [Song(1, false), Other, Song(3, true)];
    a := @collect{ case Song(2..) as t <- entries; if t.active; t.id };
    b := @collect{ case Some(x) <- [None, Some(2), Some(4)];
                   case Some(y) <- [Some(x), None, Some(1)]; x + y };
    c := @collect{ case <- [1, 2]; case + 1 };
    d := @collect{ case x <- [4, 5]; x };
    (a, b, c, d)
}
""", "([3], [4, 3, 8, 5], [2, 3], [4, 5])")
        _, err = self.invoke("main :: () => @collect{ Some(x) <- [Some(2), None]; x };",
                             "check", "--offline", status=1)
        self.assertIn("[E102]", err)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    PatternBindings.compiler = cli.compiler.resolve(strict=True)
    PatternBindings.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
