"""Exercise source simplifications and range-aware editor actions."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_maintenance import ROOT, rpc


PROGRAM = """Info :: union { Info(label: Text, count: i32) }
Model :: union { Model(info: Info, step: i32) }
Flow :: union { Idle, Receiving(i32, Text, i32, i32) }
pick :: Flow -> i32 {
    (Receiving(_, _, n, _)) => n,
    (_) => 0
}
third :: (_, _, item) => item;
main :: () {
    label := "é";
    count := 3;
    info := Info { label = label, count = count };
    m := Model { info = info, step = 2 };
    updated := m with { info = m.info with { count = m.info.count + trace(1), label = label }, step = m.step * trace(3) };
    Info { count = count, .. } := updated.info;
    ids := map(t => t.info.count, [m, updated]);
    steps := map(fn(t) { t.step }, [m, updated]);
    selected := match ([1, 2, 3]) { ([_, _, ..tail]) => tail, (_) => [] };
    (ids, steps, count, selected, pick(Receiving(1, "x", 4, 3)), third(1, true, 9))
}
"""
RESULT = b"1\n3\n([3, 4], [2, 6], 4, [3], 4, 9)\n"


class SimplifyTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="simplify project ")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.file = self.root / "main.eidos"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        LOCALAPPDATA=tmp.name, XDG_CACHE_HOME=tmp.name)

    def invoke(self, *args, status=0, data=None):
        p = subprocess.run([self.compiler, *args], cwd=self.root, input=data, env=self.env,
                           capture_output=True, timeout=180)
        self.assertEqual(p.returncode, status, (args, p.stdout, p.stderr))
        return p.stdout, p.stderr

    def simplify(self, path, *args, status=0):
        return self.invoke("simplify", path, "--offline", *args, status=status)

    def test_check_write_recheck(self):
        raw = PROGRAM.replace("\n", "\r\n").encode()
        self.file.write_bytes(raw)
        self.assertEqual(self.invoke("interpret", self.file, "--offline"), (RESULT, b""))
        report, errors = self.simplify(self.file, "--check", status=1)
        self.assertIn(b"main.eidos", report)
        self.assertEqual(errors, b"")
        self.assertEqual(self.file.read_bytes(), raw)
        self.assertEqual(self.simplify(self.file, "--write"), (report, b""))
        new = self.file.read_bytes()
        self.assertEqual(raw.count(b"\r\n"), new.count(b"\r\n"))
        for part in (b"Receiving(2.., n, _)", b"third :: (2.., item)", b"Info { label, count }",
                     b"Info { count, .. }", b"Model { info, step = 2 }", b"[2.., ..tail]",
                     b"map(.info.count,", b"map(.step,",
                     b"info.count += trace(1), info.label, step *= trace(3)"):
            self.assertIn(part, new)
        self.assertEqual(self.invoke("interpret", self.file, "--offline"), (RESULT, b""))
        self.assertEqual(self.invoke("run", self.file, "--standalone", "--offline", "--no-cache"),
                         (RESULT, b""))
        self.assertEqual(self.simplify(self.file, "--check"), (b"", b""))
        self.assertEqual(self.simplify(self.file, "--write"), (b"", b""))
        self.assertEqual(self.file.read_bytes(), new)

    def test_pattern_collection_holes_and_record_sequences(self):
        raw = """Row :: union { Row(id: i32, name: Text), Missing }
Point :: union { Point(x: i32, y: i32, z: i32) }
copy :: Row -> (i32, Row) {
    (Row(id, name)) => (id, Row(id, name)),
    (Missing) => (0, Missing)
}
test :: Row -> bool {
    (row) => match (row) { (Row(_, _)) => true, (_) => false }
}
digits :: (x, y, z) => x * 100 + y * 10 + z;
main :: () {
    rows := [Row(7, "a"), Missing, Row(8, "b")];
    ids := Array.filterMap(r => match (r) { (Row(id, _)) => Some(id), (_) => None }, rows);
    names := Array.flatMap(match { (Row(_, name)) => [name], (_) => [] }, rows);
    add := x => digits(1, x, 3);
    both := fn(x, z) { digits(x, 2, z) };
    m := Point(1, 2, 3);
    m := m with { x = 4 };
    m := m with { y = 5 };
    a := m with { x += trace(1) } with { z = trace(2) };
    b := { m := m with { x += 1 }; m with { y += 2 } };
    (ids, names, map(copy, rows), map(test, rows), add(4), both(5, 6), a, b)
}
"""
        self.file.write_bytes(raw.encode())
        before, errors = self.invoke("interpret", self.file, "--offline")
        self.assertEqual(errors, b"")
        self.assertTrue(before.startswith(b"1\n2\n"))
        report, _ = self.simplify(self.file, "--check", status=1)
        self.assertIn(b"main.eidos", report)
        self.assertEqual(self.file.read_bytes(), raw.encode())
        self.simplify(self.file, "--write")
        new = self.file.read_text(encoding="utf8")
        for expected in (
            "(Row(id, name) as whole) => (id, whole)",
            "row is Row(2..)",
            "@collect{ case Row(id, _) <- rows; id }",
            "@collect{ case Row(_, name) <- rows; name }",
            "digits(1, _, 3)", "digits(_, 2, _)",
            "m := m with { x = 4, y = 5 };",
            "m with { x += trace(1), z = trace(2) }",
            "{ m with { x += 1, y += 2 } }",
        ):
            self.assertIn(expected, new)
        self.assertEqual(self.invoke("interpret", self.file, "--offline"), (before, b""))
        self.assertEqual(self.invoke("run", self.file, "--standalone", "--offline", "--no-cache"),
                         (before, b""))
        self.assertEqual(self.simplify(self.file, "--check"), (b"", b""))

    def test_dependent_updates_captures_and_guards(self):
        raw = """pub Box :: union(a) { Box(a) }
pub keep :: Box(a) -> Box(a) { (Box(x)) => Box(x) }
Row :: union { Row(id: i32, name: Text), Missing }
Point :: union { Point(x: i32, y: i32) }
copy :: Row -> Row {
    (Row(id, name)) => { id := id + 1; Row(id, name) },
    (Missing) => Missing
}
test :: Row -> bool {
    (row) => match (row) { (Row(id, _)) if (id > 0) => true, (_) => false }
}
digits :: (x, y, z) => x * 100 + y * 10 + z;
main :: () {
    rows := [Row(7, "a"), Missing];
    ids := Array.filterMap(match { (Row(id, _)) => Some(trace(id)), (_) => None }, rows);
    commented := x => digits(1, // retain this comment
                             x, 3);
    add := x => digits(1, x, x);
    both := fn(x, z) { digits(z, 2, x) };
    side := x => digits(1, x, trace(3));
    m := Point(1, 2);
    m := m with { x = 4 };
    m := m with { y = m.x };
    a := m with { x = 1 } with { x = 2 };
    (ids, map(copy, rows), map(test, rows), add(4), both(5, 6), side(3), commented(4), a)
}
"""
        self.file.write_bytes(raw.encode())
        self.assertEqual(self.simplify(self.file, "--write"), (b"", b""))
        self.assertEqual(self.file.read_bytes(), raw.encode())

    def test_shadowed_macro_and_fresh_pattern_alias(self):
        raw = """Row :: union { Row(n: i32), Missing }
collect :: macro Syntax(Tokens) -> Syntax(Expr) { (_) => quote { [99] } }
copy :: i32 -> Row -> (i32, Row) {
    (whole, row) => match (row) { (Row(n)) => (whole, Row(n)), (Missing) => (whole, Missing) }
}
main :: () {
    rows := [Row(1), Missing];
    a := Array.filterMap(match { (Row(n)) => Some(n), (_) => None }, rows);
    b := match (trace(Row(3))) { (Row(_)) => false, (_) => true };
    (a, b, copy(4, Row(5)))
}
"""
        self.file.write_bytes(raw.encode())
        before = self.invoke("interpret", self.file, "--offline")
        self.simplify(self.file, "--write")
        result = self.file.read_text(encoding="utf8")
        self.assertIn("Array.filterMap(match", result)
        self.assertIn("(Row(n) as original) => (whole, original)", result)
        self.assertIn("!(trace(Row(3)) is Row(_))", result)
        self.assertEqual(self.invoke("interpret", self.file, "--offline"), before)

    def test_local_constructor_names_are_not_global_symbols(self):
        text = """Item :: union { Hit(i32), No }
main :: () {
    xs := [Hit(2), No];
    pick := Some => Array.filterMap(match { (Hit(x)) => Some(x), (_) => None }, xs);
    miss := None => Array.filterMap(match { (Hit(x)) => Some(x), (_) => None }, xs);
    make := Hit => match (Hit(2)) { (Hit(n)) => Hit(n), (_) => No };
    (pick(x => Some(x + 10)), miss(Some(90)), make(x => Hit(x + 1)))
}
"""
        self.file.write_bytes(text.encode())
        self.assertEqual(self.simplify(self.file, "--write"), (b"", b""))
        self.assertEqual(self.file.read_bytes(), text.encode())
        self.assertEqual(self.invoke("interpret", self.file, "--offline"),
                         (b"([12], [2, 90], Hit(4))\n", b""))
        # The editor sees only source syntax and cannot rely on signature
        # validation to distinguish a local call from a constructor.
        uri = self.file.as_uri()
        doc = {"uri": uri, "version": 1, "text": text, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        data += rpc("textDocument/codeAction", {"textDocument": {"uri": uri},
                    "range": {"start": {"line": 0, "character": 0},
                              "end": {"line": len(text.splitlines()) - 1, "character": 1}},
                    "context": {"diagnostics": [], "only": ["refactor"]}}, 1)
        raw, _ = self.invoke("lsp", data=data + rpc("shutdown", number=2) + rpc("exit"))
        messages = [json.loads(m) for m in re.split(rb"Content-Length: \d+\r\n\r\n", raw) if m]
        reply = next(msg for msg in messages if msg.get("id") == 1)
        self.assertEqual(reply["result"], [])

    def test_overlapping_update_windows(self):
        raw = """Point :: union { Point(x: i32, y: i32) }
main :: () {
    p := Point(0, 0);
    a := p with { x = 1 } with { y = 2 } with { x = 3 };
    p := p with { x = 4 };
    p := p with { y = 5 };
    p := p with { x = 6 };
    (a, p)
}
"""
        self.file.write_bytes(raw.encode())
        self.simplify(self.file, "--write")
        new = self.file.read_text(encoding="utf8")
        self.assertIn("p with { x = 1, y = 2 } with { x = 3 }", new)
        self.assertIn("p := p with { x = 4, y = 5 };", new)
        self.assertIn("p := p with { x = 6 };", new)
        self.assertEqual(self.invoke("interpret", self.file, "--offline")[0],
                         b"(Point(3, 2), Point(6, 5))\n")

    def test_scope_comments_and_observable_receivers(self):
        raw = b"""Point :: union { Point(x: i32, y: i32) }
create :: () => Point(trace(1), 0);
ignore :: (_, // leave this separator
           _, n) => n;
keep :: macro Syntax(Expr) -> Syntax(Expr) { (e) => quote { $e } }
main :: () {
    x := 2;
    p := Point { x = // keep here
                    x, y = 0 };
    q := create() with { x = create().x + 1 };
    other := p with { x = q.x + 1 };
    old := p with { x = p.x // keep the operator on the following line
                           + 3 };
    captured := map(v => p.x, [p]);
    projected := map(v => // retain the closure
                            v.x, [p]);
    missing := @keep(map(v => v.x, [p]));
    (q, other, old, captured, projected, missing, ignore(1, 2, 3))
}
"""
        self.file.write_bytes(raw)
        self.assertEqual(self.simplify(self.file, "--write"), (b"", b""))
        self.assertEqual(self.file.read_bytes(), raw)

    def test_project_boundary_and_failed_validation(self):
        manifest = '[package]\nname="demo"\nversion="0.1.0"\nentry="main.eidos"\n'
        (self.root / "Eidos.toml").write_text(manifest + '[modules]\nTools="tools.eidos"\n'
            '[dependencies]\nLib={ path="lib", package="demo-lib", version="^1.0" }\n', encoding="utf8")
        dep = self.root / "lib"
        dep.mkdir()
        (dep / "Eidos.toml").write_text(
            '[package]\nname="demo-lib"\nversion="1.0.0"\nentry="lib.eidos"\n', encoding="utf8")
        dependency = dep / "lib.eidos"
        original = b"pub select :: i32 -> i32 -> i32 -> i32 { (_, _, x) => x }\n"
        dependency.write_bytes(original)
        local = self.root / "tools.eidos"
        entry = b"pick :: (_, _, x) => x;\nmain :: () => Tools.select(0, 1, Lib.select(1, 2, pick(3, 4, 5)));\n"
        self.file.write_bytes(entry)
        for bad in [original.replace(b"=> x", b"=>"), original.replace(b"=> x", b"=> missing(x)")]:
            local.write_bytes(bad)
            _, err = self.simplify(".", "--write", status=1)
            self.assertIn(b"tools.eidos", err)
            self.assertEqual(local.read_bytes(), bad)
            self.assertEqual(self.file.read_bytes(), entry)
        local.write_bytes(original)
        self.simplify(".", "--write")
        self.assertIn(b"pick :: (2.., x)", self.file.read_bytes())
        self.assertIn(b"{ (2.., x) => x }", local.read_bytes())
        self.assertEqual(dependency.read_bytes(), original)
        self.assertEqual(self.simplify(".", "--check"), (b"", b""))

    def test_invalid_modes_do_not_write(self):
        original = b"main :: () => match (1, 2) { (_, _) => 0 };"
        self.file.write_bytes(original)
        for flags in ([], ["--write", "--check"], ["--write", "--write"], ["--write", "--unsafe"]):
            with self.subTest(flags=flags):
                self.simplify(self.file, *flags, status=2)
                self.assertEqual(self.file.read_bytes(), original)
        help_text, _ = self.invoke("help", "simplify")
        self.assertIn(b"--check", help_text)
        self.assertIn(b"--write", help_text)

    def test_dependency_alias_is_never_written(self):
        (self.root / "Eidos.toml").write_text(
            '[package]\nname="demo"\nversion="0.1.0"\nentry="main.eidos"\n'
            '[dependencies]\nOther={ path="other", package="other", version="^1.0" }\n',
            encoding="utf8")
        other = self.root / "other"
        other.mkdir()
        (other / "Eidos.toml").write_text(
            '[package]\nname="other"\nversion="1.0.0"\nentry="other.eidos"\n', encoding="utf8")
        source = b"pick :: (_, _, x) => x;\nmain :: () => pick(1, 2, 3);\n"
        self.file.write_bytes(source)
        alias = other / "other.eidos"
        try:
            os.link(self.file, alias)
        except OSError as reason:
            self.skipTest(str(reason))
        _, err = self.simplify(".", "--write", status=1)
        self.assertIn(b"overlapping project inputs", err)
        self.assertEqual(self.file.read_bytes(), source)
        self.assertEqual(alias.read_bytes(), source)

    def test_editor_range_filter_and_unsaved_version(self):
        uri = self.file.as_uri()
        text = 'P :: union { P(n: i32) }\nmain :: () { s := "🎧"; n := 2; (s, map(x => x.n, [P { n = n }])) }'
        line = text.splitlines()[1]
        offset = lambda word: len(line[:line.index(word)].encode("utf-16-le")) // 2
        doc = {"uri": uri, "version": 7, "text": text, "languageId": "eidos"}
        data = rpc("initialize", {"capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}}}}, 0)
        data += rpc("textDocument/didOpen", {"textDocument": doc})
        for i, (word, only) in enumerate([("x =>", "refactor"), ("n = n", "refactor.rewrite"),
                                          ("x =>", "quickfix"), ("map", "refactor")], 1):
            point = {"line": 1, "character": offset(word)}
            data += rpc("textDocument/codeAction", {"textDocument": {"uri": uri},
                        "range": {"start": point, "end": point},
                        "context": {"diagnostics": [], "only": [only]}}, i)
        raw, _ = self.invoke("lsp", data=data + rpc("shutdown", number=5) + rpc("exit"))
        messages = [json.loads(m) for m in re.split(rb"Content-Length: \d+\r\n\r\n", raw) if m]
        responses = {m["id"]: m["result"] for m in messages if "id" in m and "result" in m}
        kinds = responses[0]["capabilities"]["codeActionProvider"]["codeActionKinds"]
        self.assertIn("refactor.rewrite.eidos", kinds)
        for i, (old, new) in enumerate([("x => x.n", ".n"), ("n = n", "n")], 1):
            [action] = responses[i]
            self.assertEqual(action["kind"], "refactor.rewrite.eidos")
            [change] = action["edit"]["documentChanges"]
            self.assertEqual(change["textDocument"], {"uri": uri, "version": 7})
            [edit] = change["edits"]
            self.assertEqual(edit["newText"], new)
            self.assertEqual(edit["range"], {
                "start": {"line": 1, "character": offset(old)},
                "end": {"line": 1, "character": offset(old) + len(old)}})
        self.assertEqual(responses[3], [])
        self.assertEqual(responses[4], [])
        self.assertFalse(self.file.exists())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    SimplifyTests.compiler = cli.compiler.resolve(strict=True)
    SimplifyTests.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
