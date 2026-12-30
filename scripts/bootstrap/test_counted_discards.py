"""Verify counted positional discards at the syntax and application boundaries."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
SAMPLE = r'''Line :: union { Mark(i32, Text, i32, i32, bool), End }

pick :: i32 -> i32 -> Text -> i32 -> i32 -> bool -> Text {
    (2.., x, 3..) => x,
}
curried :: i32 -> bool -> Text -> Text {
    (2..) => fn(x) { x },
}
extract :: Line -> Text {
    (Mark(1.., title, 3..)) => title,
    (End) => "end",
}
middle :: (2.., x, 1..) => x;

main :: () {
    (2.., third, 1..) := (0, "ignored", 9, true);
    c := curried(1);
    f := fn(2.., x) { x };
    m := match (1, true, 42, "ok") {
        (2.., n, 1..) if (n > 0) => n,
        (4..) => 0,
    };
    cells := match ([3, 4, 5, 6]) {
        ([2.., x, ..tail]) => (x, tail),
        (_) => (0, []),
    };
    (pick(1, 2, "title", 3, 4, true), c(false)("partial"), extract(Mark(1, "song", 2, 3, true)), middle(1, 2, "mid", 3), third, f(true, 1, 7), m, cells)
}'''
EXPECTED = '("title", "partial", "song", "mid", 9, 7, 42, (5, [6]))\n'


class CountedDiscards(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="counted patterns ")
        self.addCleanup(temp.cleanup)
        self.source = Path(temp.name) / "sample.eidos"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        LOCALAPPDATA=temp.name, XDG_CACHE_HOME=temp.name)

    def invoke(self, text, cmd, *extra, expected=0):
        self.source.write_bytes(text.encode())
        p = subprocess.run([self.compiler, cmd, self.source, *extra], cwd=self.source.parent,
                           env=self.env, capture_output=True, timeout=180)
        self.assertEqual(p.returncode, expected, (p.stdout, p.stderr))
        return (p.stderr if expected else p.stdout).decode("utf8").replace("\r\n", "\n")

    def test_raw_tree_has_the_same_slots_and_real_spans(self):
        explicit = re.sub(r"([1-9]\d*)\.\.", lambda m: ", ".join(["_"] * int(m[1])), SAMPLE)
        compact_tree = self.invoke(SAMPLE, "parse")
        explicit_tree = self.invoke(explicit, "parse")
        locations = re.compile(r"\(([A-Za-z]+) \d+ \d+ ")
        self.assertEqual(locations.sub(r"(\1 ", compact_tree), locations.sub(r"(\1 ", explicit_tree))
        offset = SAMPLE.index("3..")
        self.assertEqual(compact_tree.count(f'(Bind {offset} {offset + 3} "_")'), 3)

    def test_currying_and_nested_patterns(self):
        self.assertEqual(self.invoke(SAMPLE, "interpret", "--offline"), EXPECTED)
        for flags in (("--debug",), (), ("--backend", "rust")):
            with self.subTest(flags=flags):
                chosen = [] if "rust" in flags else ["--standalone"]
                self.assertEqual(self.invoke(SAMPLE, "run", "--offline", "--no-cache",
                                             *chosen, *flags), EXPECTED)

    def test_discarded_values_are_evaluated_in_order(self):
        src = """takeThird :: (2.., s, 1..) => s;
main :: () => takeThird(trace("a"), trace("b"), "kept", trace("c"));"""
        for cmd, args in (("interpret", []), ("run", ["--standalone", "--no-cache"])):
            self.assertEqual(self.invoke(src, cmd, "--offline", *args),
                             '"a"\n"b"\n"c"\n"kept"\n')

    def test_named_and_array_rests_are_unchanged(self):
        src = """Pair :: union { Pair(x: i32, y: Text) }
read :: Pair -> i32 { (Pair { x, .. }) => x, }
main :: () => match ([1, 2, 3]) {
    ([first, ..xs]) => (read(Pair(first, "two")), xs),
    ([..]) => (0, []),
};"""
        self.assertEqual(self.invoke(src, "interpret", "--offline"), "(1, [2, 3])\n")

    def test_format_preserves_counted_discards(self):
        text = self.invoke(SAMPLE.replace("2..,", "2 ..,"), "fmt", "--stdout")
        self.assertIn("(2.., x, 3..)", text)
        self.assertIn("[2.., x, ..tail]", text)
        self.assertEqual(self.invoke(text, "fmt", "--stdout"), text)
        self.assertEqual(self.invoke(text, "interpret", "--offline"), EXPECTED)

    def test_wrong_count_and_position(self):
        for expr in ("..", "0..", "1.5..", "1e2..", "-2..", "18446744073709551616.."):
            with self.subTest(expr=expr):
                err = self.invoke(f"f :: i32 -> i32 {{ ({expr}) => 1, }}", "check",
                                  "--offline", "--no-cache", expected=1)
                self.assertIn("[E001]", err)
        for text, code in [
            ("f :: (..) => 0;", "E001"),
            ("f :: (1025..) => 1;", "E004"),
            ("f :: (600.., 600..) => 0;", "E004"),
            ("f :: i32 -> i32 { (2..) => 0, }", "E101"),
            ("f :: match { (2..) => 0, (_) => 1, }", "E101"),
            ("f :: (x, 2.., x) => x;", "E103"),
            ("main :: () => show(2..);", "E001"),
            ("main :: () => match (1, 2) { (..) => 1, };", "E001"),
        ]:
            with self.subTest(text=text):
                self.assertIn(f"[{code}]", self.invoke(text, "check", "--offline", "--no-cache", expected=1))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    args, rest = parser.parse_known_args()
    CountedDiscards.compiler = args.compiler.resolve(strict=True)
    CountedDiscards.runtime = args.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *rest])
