"""Exercise the cross-module inventory without a compiler executable."""
from pathlib import Path
import tempfile
import unittest

from measure_duplicates import bodies, report


class Duplicates(unittest.TestCase):
    def test_parameter_scopes(self):
        source = """
@tailrec
pub run :: Text -> usize ->{IO} Text {
    (_, n) if (n == 0) => "//",
    (s, i) => run(Text.trim(s), i - 1),
}
again :: Text -> usize -> Text {
    (_, x) if (x == 0) => "//", // different parameter names
    (text, pos) => again(Text.trim(text), pos - 1),
}
"""
        a, b = bodies(source)
        self.assertEqual(a[2], b[2])
        self.assertEqual((a[1], b[1]), (3, 7))
        for old, new in [(' "//"', ' "x"'), ("Text.trim", "Text.drop"), ("pos - 1", "text - 1")]:
            with self.subTest(new=new):
                changed = list(bodies(source.replace(old, new, 1)))
                self.assertNotEqual(changed[0][2], changed[1][2])

    def test_manifest_and_locations(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            compiler = root / "compiler"
            compiler.mkdir()
            (compiler / "Eidos.toml").write_text(
                '[package]\nentry="main.eidos"\n[modules]\nB="b.eidos"\nZ="zone_names.eidos"\n',
                encoding="utf8")
            main = """// fold(Array.append, xs, ys)
a :: Text -> Text { (x) => "Array.any(y => y == x, xs)" }
b :: Text -> Text { (x) => "Array.any(y => y == x, xs)" }
join :: Array(a) -> Array(a) -> Array(a) { (x, y) => fold(
    Array.append, x, y) }
"""
            for name in ("main.eidos", "zone_names.eidos", "unlisted.eidos"):
                (compiler / name).write_text(main, encoding="utf8")
            (compiler / "b.eidos").write_text(main[main.index("join ::"):], encoding="utf8")
            result = report(root, minimum=1)
            self.assertEqual(len(result["bodies"]), 1)
            match = result["bodies"][0]
            self.assertEqual(match["tokens"], match["repeated_tokens"])
            self.assertEqual([s["line"] for s in match["sites"]], [1, 4])
            self.assertEqual(result["idioms"]["membership"]["count"], 0)
            self.assertEqual(result["idioms"]["concat"]["files"], 2)
            self.assertEqual(result["idioms"]["concat"]["locations"],
                             {"compiler/b.eidos": [1], "compiler/main.eidos": [4]})
            self.assertEqual(report(root, match["tokens"] + 1)["bodies"], [])


if __name__ == "__main__":
    unittest.main()
