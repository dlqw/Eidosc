"""Check argument holes against explicit lambdas, including delayed effects."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
BASE = """
divide :: i32 -> i32 -> i32 { (x, y) => x / y }
digits :: i32 -> i32 -> i32 -> i32 { (a, b, c) => a * 100 + b * 10 + c }
apply :: (a -> b) -> a -> b { (f, x) => f(x) }
"""


class CallHoles(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="call holes ")
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        self.src = self.dir / "sample.eidos"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        LOCALAPPDATA=temp.name, XDG_CACHE_HOME=temp.name)

    def invoke(self, source, cmd, *opts, status=0):
        self.src.write_text(source, encoding="utf-8", newline="\n")
        args = [] if cmd in ("fmt", "parse") else ["--offline"]
        proc = subprocess.run([self.compiler, cmd, self.src, *args, *opts], cwd=self.dir, env=self.env,
                              capture_output=True, timeout=180, encoding="utf-8")
        self.assertEqual(proc.returncode, status, (proc.stdout, proc.stderr))
        return proc.stderr if status else proc.stdout

    def compare(self, source, expected):
        self.assertEqual(self.invoke(source, "interpret"), expected)
        self.assertEqual(self.invoke(source, "run", "--standalone", "--no-cache"), expected)

    def test_nested_calls_currying_and_capture(self):
        self.compare(BASE + """
main :: () {
    callHole := 2;
    half := divide(_, callHole);
    mix := digits(_, callHole, _);
    callHole := 9;
    tail := mix(3);
    nested := apply(divide(_, 2), _);
    curried := digits(_, 6);
    wrap := Some(_);
    (half(18), mix(1, 3), tail(4), nested(14), curried(5)(7), wrap(true), wrap("ok"),
     map(divide(_, 2), [2, 4, 6]), digits(_, 8, _)(7)(callHole))
}
""", '(9, 123, 324, 7, 567, Some(true), Some("ok"), [1, 2, 3], 789)\n')

    def test_delayed_callee_fixed_arguments_and_method_receiver(self):
        self.compare(BASE + """
make :: () ->{IO.ConsoleWrite} i32 -> i32 -> i32 -> i32 {
    () => {
        _ := trace(10);
        digits
    }
}
main :: () {
    delayed := make()(_, trace(2), _);
    method := trace(6).digits(_, trace(5));
    _ := trace(0);
    partial := delayed(trace(1));
    _ := trace(20);
    first := partial(trace(3));
    second := partial(trace(4));
    third := method(trace(7));
    (first, second, third)
}
""", "0\n1\n20\n3\n10\n2\n4\n10\n2\n7\n6\n5\n(123, 124, 756)\n")

    def test_try_propagates_from_the_generated_lambda(self):
        self.compare("""
add :: i32 -> i32 -> Option(i32) { (a, b) => Some(a + b) }
make :: Option(i32) -> i32 -> Option(i32) { (opt) => add(_, opt?) }
main :: () {
    step := make(Some(2));
    stop := make(None);
    (step(4), stop(9), step(7))
}
""", "(Some(6), None, Some(9))\n")

    def test_macro_hygiene_and_existing_patterns(self):
        self.compare(BASE + """
keep :: macro Syntax(Expr) -> Syntax(Expr) { (expr) => expr }
fraction :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { divide(_, $x) } }
read :: macro Syntax(Tokens) -> Syntax(Expr) { (tok) => Syntax.parse(tok) }
Numbers :: module { pub inc :: i32 -> i32 { (x) => x + 1 } }
Imported :: module {
    use Numbers.inc as _;
    pub run :: i32 -> i32 { (x) => apply(_, x) }
}
main :: () {
    x := 2;
    half := @fraction(x);
    mix := @keep(digits(_, x, _));
    _ := 5;
    ignore := fn(1.., value, _) { value };
    answer := match (Some(8)) { (Some(_)) => 9, (_) => 10 };
    fromTokens := @read{ divide(_, 2) };
    (half(12), mix(3, 4), ignore(true, x, ""), answer, apply(_ => 42, 0),
     fromTokens(18), Imported.run(4))
}
""", "(6, 324, 2, 9, 42, 9, 5)\n")

    def test_declared_underscore_is_a_value(self):
        self.compare(BASE + """
_ :: i32 -> i32 { (x) => x + 1 }
Parts :: module {
    pub _ :: i32 -> i32 { (x) => x + 2 }
    pub run :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { apply(_, $x) } }
}
main :: () {
    n := 8;
    (apply(_, n), n.apply(_), map(_, [1, 2]), @Parts.run(n))
}
""", "(9, 9, [2, 3], 10)\n")

    def test_projection_and_call_hole_bind_separately(self):
        self.compare("""
Model :: union { Model(callback: i32 -> i32, amount: i32) }
main :: () {
    model := Model(fn(x) { x + 7 }, 5);
    invoke: Model -> i32 -> i32 = .callback(_);
    (invoke(model)(3), (.callback(_))(model)(4))
}
""", "(10, 11)\n")

    def test_macro_constructor_patterns_keep_their_wildcards(self):
        self.compare("""
test :: macro Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr) -> Syntax(Expr) {
    (v, p, q) => Syntax.apply(Syntax.cases(Cons((Cons(p, Nil), quote { true }),
        Cons((Cons(q, Nil), quote { false }), Nil))), v)
}
main :: () {
    (@test(Some(9), Some(_), None), @test(Some(Some(2)), Some(Some(_)), _))
}
""", "(true, true)\n")

    def test_spans_format_and_type_errors(self):
        text = BASE + "main :: () { digits(_,2,_)(1,3) }\n"
        tree = self.invoke(text, "parse")
        for at, token in enumerate(text):
            if token == "_":
                self.assertIn(f'(Bind {at} {at + 1} "', tree)
                self.assertIn(f'(Variable {at} {at + 1} "', tree)
        formatted = self.invoke(text, "fmt", "--stdout")
        self.assertIn("digits(_, 2, _)", formatted)
        self.assertEqual(self.invoke(formatted, "fmt", "--stdout"), formatted)
        self.assertEqual(self.invoke(formatted, "interpret"), "123\n")
        for expr, code in [('divide(_, "wrong")', "E202"), ('divide(_, 2)("wrong")', "E202"),
                           ('divide(_ + 1, 2)', "E200"), ('[_]', "E200"), ('divide(2.., 1)', "E001")]:
            with self.subTest(expr=expr):
                source = BASE + "main :: () { " + expr + " }"
                error = self.invoke(source, "check", "--no-cache", status=1)
                self.assertIn(f"[{code}]", error)
                self.assertIn(expr, error)
                self.assertNotIn("#callHole", error)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    args, extra = parser.parse_known_args()
    CallHoles.compiler = args.compiler.resolve(strict=True)
    CallHoles.runtime = args.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *extra])
