"""Check context-sensitive pattern tests, their scope, and subject evaluation."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]


class PatternTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="pattern tests ")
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

    def test_guards_fields_and_generics(self):
        self.evaluate("""
Flow :: union { Empty, Receiving(i32, Text, i64, i64) }
Status :: union { Job(n: i32), Retry, Done }
State :: union { State(status: Status, is: bool) }
enabled :: State -> bool {
    (s) if (s.status is (Job(_) | Retry) && s.is) => true,
    (_) => false
}
ready :: (flow) => flow is Receiving(4..);
present :: (value) => value is Some(_);
is :: (is) => is + 1;
main :: () {
    is := is(2);
    (ready(Receiving(1, "a", 2, 3)), ready(Empty),
     enabled(State(Job(1), true)), enabled(State(Retry, true)),
     enabled(State(Retry, false)), enabled(State(Done, true)),
     present(Some("x")), present(Some(2)), present(None), is is 3)
}
""", "(true, false, true, true, false, false, true, true, false, true)")

    def test_grouping_tuples_arrays_and_total_patterns(self):
        self.evaluate("""
M :: module { pub Entry :: union { Row(id: i32, done: bool), End } }
main :: () {
    e := M.Row(3, false);
    (e is M.Row { done = false, .. }, e is M.Row { id = 4, .. },
     Some(2) is (Some((1 | 2)) | None), (1, true) is (1, _),
     () is (), [1, 2, 3] is [1, ..], [1] is [2.., ..],
     -3 is (-3), "a" is "b", false is (true | false), e is _)
}
""", "(true, false, true, true, true, true, false, true, false, true, true)")
        for pat, count in (("((1))", 0), ("(1,)", 1), ("((1,), _)", 2)):
            with self.subTest(pattern=pat):
                tree, _ = self.invoke(f"f :: (x) => x is {pat};", "parse")
                self.assertEqual(tree.count("(TuplePattern "), count)

    def test_evaluation_order_precedence_and_propagation(self):
        self.evaluate("""
read :: Option(Option(i32)) -> Option(bool) { (value) => Some(value? is Some(_)) }
main :: () {
    a := trace(1) + trace(2) is 3 && trace(false);
    b := true || trace(9) is 9;
    c := false && trace(8) is 8;
    d := trace(Some(5)) is (Some(6) | None);
    e := trace(42) is _;
    (a, b, c, d, e, !(3 is 2), (1 is 1) == true, read(None), read(Some(None)), read(Some(Some(3))))
}
""", "1\n2\nfalse\nSome(5)\n42\n(false, true, false, false, true, true, true, None, Some(false), Some(true))")

    def test_tracked_projection_and_short_circuit(self):
        self.evaluate("""
Item :: union { Item(id: i32, selected: bool) }
guarded :: Item -> bool {
    (m) => match (m.id) {
        (1) if (m.selected) => true,
        (_) => false
    }
}
visible :: Item -> bool { (m) => m.id is 1 && m.selected }
main :: () {
    before := Item(1, true);
    changed := Item(1, false);
    other := Item(2, true);
    (first, keep) := @tracked((.id is 1))(before);
    (value, valid) := @tracked(visible)(other);
    (second, same) := @tracked(guarded)(before);
    (first, keep(changed), keep(other), value, valid(Item(2, false)), valid(before), second, same(before))
}
""", "(true, true, false, false, true, false, true, false)")
        ir, _ = self.invoke("main :: () => Some(4) is Some(_);", "ir", "--offline")
        self.assertNotIn("branch True", ir)

    def test_no_bindings_even_in_nested_patterns(self):
        for pattern in ("name", "Some(name)", "(Some(_) | Some(name))", "(1, name)",
                        "[_, ..name]", "Job { name, .. }", "Job { id = name, .. }"):
            with self.subTest(pattern=pattern):
                src = f"f :: (x) => x is {pattern};"
                _, err = self.invoke(src, "check", "--offline", status=1)
                self.assertIn(f":1:{src.index('name') + 1} [E103]", err)
                self.assertIn("cannot bind names", err)

    def test_diagnostics_and_exhaustiveness(self):
        for text, error in (
            ("main :: () => 3 is;", "expected a pattern after 'is'"),
            ("main :: () => 1 is 1 is true;", "comparison operators do not chain"),
            ("main :: () => 1 == 1 is true;", "comparison operators do not chain"),
            ("main :: () => 1 is 1 == true;", "comparison operators do not chain"),
            ("main :: () => Some(1) is Some(2..);", "[E101]"),
            ("main :: () => true is Some(_);", "[E202]"),
            ("main :: () => 3 is (1,);", "[E202]"),
            ("f :: bool -> bool { (x) if (x is _) => true }", "[E102]"),
        ):
            with self.subTest(text=text):
                _, err = self.invoke(text, "check", "--offline", status=1)
                self.assertIn(error, err)
        src = "main :: () => 1 is (1 | 1);"
        _, warning = self.invoke(src, "check", "--offline")
        self.assertIn(f":1:{src.rindex('1') + 1} [W103]", warning)
        src = "main :: () => match (1) { (_) => true, (_) => false };"
        _, warning = self.invoke(src, "check", "--offline")
        self.assertIn(f":1:{src.index('false') + 1} [W103]", warning)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    PatternTests.compiler = cli.compiler.resolve(strict=True)
    PatternTests.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
