"""Check field projections, their input scope and editor spans."""
import argparse
import os
import re
from pathlib import Path
import unittest

import test_named_fields


SAMPLE = '''Artist :: union { Artist(name: Text) }
Track :: union { Track(id: i32, artist: Artist, available: bool, duration: i32, next: Option(i32)) }
main :: () {
    tracks := [Track(2, Artist("A"), true, 5, Some(1)), Track(3, Artist("B"), false, 0, None)];
    names := map(.artist.name);
    id := 3;
    (
        tracks.filter((.available && .duration > 0)).map(.artist.name),
        map(.id, tracks),
        map((.duration - .id), tracks),
        map((.next is Some(_)), tracks),
        Option.map(.id, Array.find((.id == id), tracks)),
        names(tracks),
        map((.id == id || !.available), tracks)
    )
}
'''
EXPECTED = '(["A"], [2, 3], [3, -3], [true, false], Some(3), ["A", "B"], [false, true])'
FIELDS = """Row :: union { Row(x: i32, y: i32, active: bool) }
"""


class Projections(unittest.TestCase):
    setUp = test_named_fields.NamedFields.setUp
    invoke = test_named_fields.NamedFields.invoke
    source_text = test_named_fields.NamedFields.source_text
    editor = test_named_fields.NamedFields.editor
    reject = test_named_fields.NamedFields.reject

    def compare(self, text, result, extra=()):
        source = self.source_text(text)
        for command, opts in [("interpret", []), ("run", ["--standalone", "--no-cache"]), *extra]:
            with self.subTest(command=command, opts=opts):
                self.assertEqual(self.invoke(command, source, "--offline", *opts), (result + "\n", ""))

    def test_nested_fields_and_partial_map(self):
        self.compare(SAMPLE, EXPECTED, [
            ("run", ["--debug", "--standalone", "--no-cache"]),
            ("run", ["--backend", "rust", "--no-cache"]),
        ])

    def test_share_repeated_projections(self):
        text = """Item :: union { Item(key: Text, id: i32) }
Row :: union { Row(item: Item, id: i32) }
one :: Option(Item) -> Option(Text) { (x) => Option.map(.key, x) }
two :: Option(Item) -> Option(Text) { (x) => Option.map(.key, x) }
main :: () {
    i := Item("A", 2);
    xs := [Row(i, 3)];
    (one(Some(i)), two(Some(i)), map(.item.key, xs), map(.item.key, xs), map(.id, xs))
}
"""
        expected = '(Some("A"), Some("A"), ["A"], ["A"], [3])'
        source = self.source_text(text)
        ir, _ = self.invoke("ir", source, "--optimized", "--offline")
        names = re.findall(r"^fn (\S+\$lambda\d+) ::", ir, re.M)
        self.assertEqual(len(names), 3, ir)
        # Option.map calls the projection directly. Array.map keeps the closure.
        for op, counts in [("Invoke", [2]), ("Closure", [1, 2])]:
            targets = re.findall(op + r'\("([^"]+\$lambda\d+)"', ir)
            self.assertTrue(set(targets) <= set(names), targets)
            self.assertEqual(sorted(targets.count(k) for k in set(targets)), counts, ir)
        for flags, count in [([], 3), (["--debug"], 5)]:
            output, report = self.invoke("run", source, "--offline", "--standalone", "--no-cache",
                                         "--function-report", *flags)
            self.assertEqual(output, expected + "\n")
            self.assertEqual(len(re.findall(r"^function \S+\$lambda\d+ @", report, re.M)), count, report)
        self.assertEqual(self.invoke("run", source, "--offline", "--backend", "rust", "--no-cache"),
                         (expected + "\n", ""))

    def test_keep_distinct_slots_types_and_captures(self):
        text = FIELDS + """
Other :: union { Other(x: i32, y: i32, active: bool) }
Box :: union(a) { Wrap(x: a) }
main :: () {
    rows := [Row(3, 8, false)];
    a := 5;
    b := 7;
    (map(.x, rows), map(.x, rows), map(.y, rows), map(.x, [Other(4, 2, true)]),
     map(.x, [Wrap("abc")]), map(.x, [Wrap(6)]), map((.x + a), rows), map((.x + b), rows))
}
"""
        ir, _ = self.invoke("ir", self.source_text(text), "--optimized", "--offline")
        targets = re.findall(r'Closure\("([^"]+\$lambda\d+)"', ir)
        self.assertEqual(len(targets), 8, ir)
        self.assertEqual(targets[0], targets[1])
        self.assertEqual(len(set(targets)), 7, targets)
        self.compare(text, '([3], [3], [8], [4], ["abc"], [6], [8], [10])')

    def test_incremental_changes_to_shared_projection(self):
        (self.root / "Eidos.toml").write_text(
            '[package]\nname="projections"\nversion="0.1.0"\nentry="input.eidos"\n'
            '[modules]\nData="data.eidos"\nFirst="first.eidos"\nSecond="second.eidos"\n',
            encoding="utf8")
        (self.root / "data.eidos").write_text("pub " + FIELDS, encoding="utf8")
        self.source_text("""main :: () {
    item := Some(Data.Row(3, 8, false));
    (First.read(item), Second.read(item))
}
""")
        for first, second, expected in [("x", "x", (3, 3)), ("y", "x", (8, 3)),
                                        ("y", "y", (8, 8)), ("x", "x", (3, 3))]:
            for module, field in [("first", first), ("second", second)]:
                (self.root / (module + ".eidos")).write_text(
                    "pub read :: Option(Data.Row) -> Option(i32) "
                    f"{{ (x) => Option.map(.{field}, x) }}\n", encoding="utf8")
            output, _ = self.invoke("run", self.root, "--standalone", "--offline", "--incremental",
                                    "--cache-dir", self.root / "cache")
            self.assertEqual(output, f"(Some({expected[0]}), Some({expected[1]}))\n")

    def test_one_receiver_across_groups_and_operators(self):
        self.compare(FIELDS + """
main :: () {
    item := 3;
    data := [Row(2, 5, true), Row(7, 0, false)];
    check := (.active && 10 / .y >= 2);
    (map((.x * (.x + .y)), data), map(((.x + .y) * .x), data),
     map((.y, .x), data), map(check, data), map((!.active || .x > item), data),
     map((item < .x), data), (.x)(Row(8, 0, true)))
}
""", "([14, 49], [14, 49], [(5, 2), (0, 7)], [true, false], [false, true], [false, true], 8)")

    def test_nested_callbacks_have_distinct_receivers(self):
        self.compare(FIELDS + """
ListView :: union { ListView(x: Text, rows: Array(Row)) }
main :: () {
    lists := [ListView("first", [Row(5, 7, true), Row(6, 8, false)]), ListView("next", [])];
    keys := map((.x, .rows.filter(.active).map(.x)), lists);
    (keys, map(.x, lists))
}
""", '([("first", [5]), ("next", [])], ["first", "next"])')

    def test_captures_and_macro_expansion(self):
        self.compare(FIELDS + """
shift :: macro Syntax(Expr) -> Syntax(Expr) { (delta) => quote { (.x + $delta) } }
main :: () {
    item := 4;
    pick: Row -> i32 = @shift(item);
    item := 5;
    first := Row(2, 3, true);
    get := @tracked(.x);
    (n, valid) := get(first);
    (pick(first), n, valid(first with { y += item }), valid(first with { x += item }))
}
""", "(6, 2, true, false)")

    def test_invalid_receivers(self):
        for expr, code in [(".missing", "E101"), ("map(.unknown, [Row(1, 2, true)])", "E101"),
                           ("map(.x, [42])", "E101"), (".", "E001"),
                           ("._", "E001"), (".Invalid", "E001")]:
            with self.subTest(expression=expr):
                error = self.reject(FIELDS + "main :: () => " + expr + ";", code)
                self.assertNotIn("#item", error)

    def test_format_and_reparse(self):
        formatted, _ = self.invoke("fmt", self.source_text(SAMPLE), "--stdout")
        for part in ("map(.artist.name)", "(.duration - .id)", "(.id == id || !.available)"):
            self.assertIn(part, formatted)
        path = self.source_text(formatted)
        self.assertEqual(self.invoke("fmt", path, "--stdout"), (formatted, ""))
        self.assertEqual(self.invoke("interpret", path, "--offline"), (EXPECTED + "\n", ""))

    def test_editor_renames_only_fields_of_the_selected_type(self):
        src = FIELDS + """Other :: union { Other(x: Text) }
main :: () {
    (map(.x, [Row(1, 2, true)]), map(.x, [Other("a")]), map((.x + .y), [Row(2, 3, false)]))
}
"""
        uri, result = self.editor(src, [
            ("definition", 3, "map(.x", 5, ""),
            ("rename", 3, "map(.x", 5, "first"),
        ])
        self.assertEqual(result[1]["range"]["start"], {"line": 0, "character": FIELDS.index("x:")})
        edits = result[2]["changes"][uri]
        self.assertCountEqual([e["newText"] for e in edits], ["first"] * 3)
        self.assertCountEqual([e["range"]["start"]["line"] for e in edits], [0, 3, 3])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    args, extra = parser.parse_known_args()
    Projections.compiler = args.compiler.resolve(strict=True)
    os.environ["EIDOS_RUNTIME_ROOT"] = str(args.runtime.resolve(strict=True))
    unittest.main(argv=[__file__, *extra])
