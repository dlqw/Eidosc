"""Verify tracked projections, dynamic branch selection and incremental expansion."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import unittest


ROOT = Path(__file__).resolve().parents[2]
MODEL = """
Data :: union { Data(a: i32, b: i32, x: bool, y: bool, name: Text, fnc: i32 -> Text) }
Model :: union { Model(info: Data, ignored: i32) }
run :: (m -> (a, m -> bool)) -> m -> m -> (a, bool) {
    (render, before, after) => {
        (value, valid) := render(before);
        (value, valid(after))
    }
}
"""


class TrackedTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="tracked projections ")
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.src = self.dir / "main.eidos"
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        LOCALAPPDATA=str(self.dir / "state"), XDG_CACHE_HOME=str(self.dir / "state"))

    def invoke(self, *args):
        proc = subprocess.run([self.compiler, *args, "--offline"], cwd=self.dir, env=self.env,
                              capture_output=True, timeout=180, text=True, encoding="utf-8")
        self.assertEqual(proc.returncode, 0, (args, proc.stderr))
        return proc

    def compare(self, src, expected):
        self.src.write_text(src, encoding="utf-8")
        self.assertEqual(self.invoke("interpret", self.src).stdout, expected)
        self.assertEqual(self.invoke("run", self.src, "--standalone", "--entry-only",
                                     "--no-cache").stdout, expected)

    def test_nested_and_short_circuit(self):
        self.compare(MODEL + """
choose :: Model -> i32 {
    (m) => {
        s := match (m.info.x && m.info.y) {
            (true) => m.info.a,
            (false) => m.info.b
        };
        s + s
    }
}
inner :: Model -> i32 {
    (m) => match (m.info.x) {
        (true) => match (m.info.y) { (true) => m.info.a, (false) => m.info.b },
        (false) => m.info.a
    }
}
main :: () {
    m := Model(Data(12,42,false,true,"a",show), 0);
    n := Model(Data(12,42,false,false,"b",show), 5);
    q := Model(Data(12,33,false,true,"c",show), 5);
    r := Model(Data(12,33,true,false,"a",show), 5);
    (run(@tracked(choose),m,n), run(@tracked(choose),m,q), run(@tracked(choose),m,r),
     run(@tracked(inner),m,q), run(@tracked(inner),r,m),
     run(@tracked(fn(d) { d.info.a }),m,n))
}
""", "((84, true), (84, false), (84, false), (12, true), (33, false), (12, true))\n")

    def test_shadowing_escapes_and_uncomparable_fields(self):
        self.compare(MODEL + """
helper :: Data -> i32 { (m) => m.a }
delegated :: Data -> i32 { (m) => helper(m) }
title :: Data -> Text { (model) => model.name }
callback :: Data -> Text { (m) => (m.fnc)(7) }
shadow :: Data -> i32 {
    (m) => {
        a := m.a;
        m := Data(22,11,true,false,"q",show);
        a + m.b
    }
}
main :: () {
    m := Data(12,42,false,true,"a",show);
    n := Data(12,33,false,false,"a",fn(x) { show(x + 2) });
    (run(@tracked(title),m,n), run(@tracked(callback),m,n),
     run(@tracked(fn(m) { (m.fnc)(7) }),m,n),
     run(@tracked(delegated),m,n), run(@tracked(shadow),m,n))
}
""", '(("a", true), ("7", false), ("7", false), (12, true), (23, true))\n')

    def test_helpers_follow_only_the_selected_branch(self):
        self.compare(MODEL + """
pick :: i32 -> Data -> i32 -> i32 {
    (a, m, b) => a + match (m.x) { (true) => m.a, (false) => m.b } + b
}
middle :: Model -> i32 { (d) => pick(3, d.info, 4) }
view :: Model -> i32 { (m) => middle(m) }
method :: i32 -> Data -> i32 { (n, d) => pick(n, d, 4) }
receiver :: Model -> i32 { (m) => m.info.method(3) }
main :: () {
    m := Model(Data(12,42,false,true,"a",show), 0);
    n := Model(Data(99,42,false,false,"b",show), 5);
    q := Model(Data(12,33,false,true,"c",show), 5);
    r := Model(Data(12,33,true,false,"a",show), 5);
    (run(@tracked(view),m,n), run(@tracked(view),m,q), run(@tracked(view),m,r),
     run(@tracked(receiver),m,n), run(@tracked(receiver),m,q),
     run(@tracked(fn(m) { middle(m) }),m,n))
}
""", "((49, true), (49, false), (49, false), (49, true), (49, false), (49, true))\n")

    def test_evaluation_order(self):
        self.compare("""
Model :: union { Model(active: bool, count: i32, total: i32) }
part :: i32 ->{IO.ConsoleWrite} i32 -> i32 {
    (x) => {
        first := trace(x);
        fn(y) { first + y }
    }
}
label :: Text -> Text -> i32 -> Text { (key, text, role) => text }
view :: Model -> Text { (m) => label("value", show(m.total), 1) }
main :: () {
    model := Model(true, 3, 8);
    (value, valid) := @tracked(fn(m) {
        (trace(100), match (trace(m.active)) {
            (true) => trace(m.total),
            (false) => trace(m.count)
        }, trace(200), Some(4) orelse match (trace(true)) {
            (true) => trace(3),
            (false) => trace(5)
        })
    })(model);
    (r, retry) := @tracked(fn(m) {
        part(1, match (trace(m.count)) { (3) => trace(5), (_) => trace(6) })
    })(model);
    (text, keep) := @tracked(view)(model);
    (value, valid(model with { count = 9 }), valid(model with { total = 4 }),
     r, retry(model), text, keep(model with { count = 9 }), keep(model with { total = 4 }))
}
""", '100\ntrue\n8\n200\n1\n3\n5\n((100, 8, 200, 4), true, false, 6, false, "8", true, false)\n')

    def test_dynamic_targets_recursion_and_shadowing(self):
        self.compare(MODEL + """
helper :: Data -> i32 { (m) => m.a }
indirect :: Data -> i32 { (m) => { helper := fn(v) { v.b }; helper(m) } }
format :: i32 -> i32 { (n) => n + 1 }
formatted :: Data -> i32 { (m) => m.a.format() }
method :: Data -> i32 {
    (m) => {
        helper: Data -> i32 = fn(d) { d.b };
        m.helper()
    }
}
loop :: i32 -> Data -> i32 {
    (n, m) => match (n == 0) { (true) => m.a, (false) => loop(n - 1, m) }
}
recursive :: Data -> i32 { (m) => loop(2, m) }
shadow :: Data -> i32 {
    (m) => match (Some(m.b)) { (Some(m)) => m + 2, (None) => m.a }
}
shadowed :: Data -> i32 { (m) => shadow(m) }
alias :: Data -> i32 { (m) => match (m.b) { (_ as m) => m + 1 } }
aliased :: Data -> i32 { (m) => alias(m) }
main :: () {
    m := Data(12,42,false,true,"a",show);
    n := m with { b = 35 };
    helper: Data -> i32 = fn(v) { v.b };
    format: i32 -> i32 = fn(n) { n + 9 };
    (run(@tracked(indirect),m,n), run(@tracked(recursive),m,n),
     run(@tracked(shadowed),m,n), run(@tracked(fn(v) { helper(v) }),m,n),
     run(@tracked(aliased),m,n), run(@tracked(aliased),m,m with { a = 7 }),
     run(@tracked(method),m,n), m.helper(), run(@tracked(fn(v) { v.helper() }),m,n),
     run(@tracked(formatted),m,n), m.a.format())
}
""", "((42, false), (12, false), (44, false), (42, false), (43, false), (43, true), "
     "(42, false), 42, (42, false), (13, true), 21)\n")

    def test_inaccessible_helper_remains_at_its_definition_site(self):
        self.compare("""
Parts :: module {
    pub Model :: union { Model(a: i32, b: i32) }
    hidden :: i32 -> i32 { (v) => v + 1 }
    pub read :: Model -> i32 { (m) => hidden(m.a) }
    privateRead :: Model -> i32 { (m) => m.a }
    pub view :: Model -> i32 { (m) => privateRead(m) }
}
main :: () {
    first := Parts.Model(4,5);
    next := Parts.Model(4,6);
    (a, x) := @tracked(fn(d) { Parts.read(d) })(first);
    (b, y) := @tracked(Parts.view)(first);
    (a, x(next), b, y(next))
}
""", "(5, false, 4, false)\n")

    def test_helper_arguments_execute_once_in_order(self):
        self.compare(MODEL + """
pick :: i32 -> Data -> i32 -> i32 { (x, m, y) => x + m.a + y }
main :: () {
    m := Data(12,42,false,true,"a",show);
    (value, valid) := @tracked(fn(d) {
        (trace(1), pick(trace(2), d, trace(3)), trace(4))
    })(m);
    (value, valid(m with { b = 7 }), valid(m with { a = 6 }))
}
""", "1\n2\n3\n4\n((1, 17, 4), true, false)\n")

    def test_incremental_named_dependency(self):
        self.exercise_incremental(False)

    @staticmethod
    def report(path, source, token, field, reason="changed"):
        at = source.index(token)
        line = source.count("\n", 0, at) + 1
        column = at - source.rfind("\n", 0, at)
        filename = json.dumps(str(path.resolve()), ensure_ascii=False)
        return f'("{field}", "{reason}", {filename}, {line}, {column})'

    def test_explain_active_reads_without_repeating_effects(self):
        source = MODEL + """
main :: () {
    m := Model(Data(1,2,false,true,"x",show), 0);
    n := Model(Data(3,2,false,false,"y",show), 1);
    q := Model(Data(3,4,true,true,"x",show), 2);
    (answer, changes) := @trackedExplain(fn(d) {
        value := match (trace(d.info.x) && d.info.y) {
            (true) => d.info.a,
            (false) => d.info.b
        };
        value + d.ignored + d.ignored
    })(m);
    (answer, changes(m), changes(n), changes(q))
}
"""
        # Each callback reports reads from the original render. An inactive
        # right operand and the unselected branch have no effect.
        x = self.report(self.src, source, "x) &&", "info.x")
        b = self.report(self.src, source, "b\n        };", "info.b")
        ignored = self.report(self.src, source, "ignored +", "ignored")
        self.compare(source, f"false\n(2, [], [{ignored}], [{x}, {b}, {ignored}])\n")

    def test_explain_helper_source_file_and_nested_path(self):
        (self.dir / "Eidos.toml").write_text(
            '[package]\nname="readers"\nversion="0.1.0"\nentry="main.eidos"\n'
            '[modules]\nParts="parts.eidos"\n', encoding="utf-8")
        helper = self.dir / "parts.eidos"
        source = """pub Item :: union { Item(active: bool, title: Text, count: i32) }
pub choose :: Item -> Text {
    (row) => match (row.active) {
        (true) => Text.concat(["歌曲", row.title]),
        (false) => show(row.count)
    }
}
"""
        helper.write_text(source, encoding="utf-8")
        self.src.write_text("""
Model :: union { Model(item: Parts.Item) }
view :: Model -> Text { (m) => Parts.choose(m.item) }
main :: () {
    m := Model(Parts.Item(true,"A",1));
    (_, why) := @trackedExplain(view)(m);
    (why(Model(Parts.Item(true,"A",9))), why(Model(Parts.Item(false,"B",9))))
}
""", encoding="utf-8")
        active = self.report(helper, source, "active)", "item.active")
        title = self.report(helper, source, "title]", "item.title")
        expected = f"([], [{active}, {title}])\n"
        self.assertEqual(self.invoke("interpret", self.dir).stdout, expected)
        self.assertEqual(self.invoke("run", self.dir, "--standalone", "--entry-only",
                                     "--no-cache").stdout, expected)

    def test_explain_fallback_and_non_equatable_values(self):
        source = MODEL + """
callback :: Model -> Text { (m) => (m.info.fnc)(7) }
loop :: i32 -> Model -> i32 {
    (n,m) => match (n > 0) {
        (true) => loop(n - 1,m),
        (false) => m.info.a
    }
}
main :: () {
    m := Model(Data(1,2,true,false,"x",show), 0);
    f := fn(v) { v.info.a };
    (_, a) := @trackedExplain(callback)(m);
    (_, b) := @trackedExplain(fn(d) { (d.info.fnc)(8) })(m);
    (_, c) := @trackedExplain(fn(d) { loop(2,d) })(m);
    (_, d) := @trackedExplain(f)(m);
    (_, e) := @trackedExplain(fn(d) { 42 })(m);
    (a(m), b(m), c(m), d(m), e(m))
}
"""
        named = self.report(self.src, source, "fnc)(7)", "info.fnc", "field is not equatable")
        inline = self.report(self.src, source, "fnc)(8)", "info.fnc", "field is not equatable")
        loop = self.report(self.src, source, "loop(n - 1", "", "recursive helper")
        dynamic = self.report(self.src, source, "f)(m)", "", "dynamic view")
        self.compare(source, f"([{named}], [{inline}], [{loop}], [{dynamic}], [])\n")

    def test_explain_keeps_user_macros_and_rejects_wrong_arity(self):
        self.compare("""
trackedExplain :: macro Syntax(Expr) -> Syntax(Expr) { (n) => n }
main :: () { @trackedExplain(9) }
""", "9\n")
        self.src.write_text("main :: () { @trackedExplain(1, 2) }\n", encoding="utf-8")
        proc = subprocess.run([self.compiler, "check", self.src, "--offline", "--no-cache"],
                              cwd=self.dir, env=self.env, capture_output=True, encoding="utf-8", timeout=180)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("[E502] @trackedExplain expects one function or lambda", proc.stderr)

    def test_incremental_transitive_dependency(self):
        self.exercise_incremental(True)

    def exercise_incremental(self, transitive):
        (self.dir / "Eidos.toml").write_text(
            '[package]\nname="readers"\nversion="0.1.0"\nentry="main.eidos"\n'
            '[modules]\nParts="parts.eidos"\n' +
            ('Fields="fields.eidos"\n' if transitive else ''), encoding="utf-8")
        self.src.write_text("""
main :: () -> (i32, bool) {
    () => {
        (x,valid) := @tracked(Parts.view)(Parts.Model(3,5));
        (x,valid(Parts.Model(3,8)))
    }
}
""", encoding="utf-8")
        cache = self.dir / "history"
        args = ["check", self.dir, "--cache-dir"]
        with subprocess.Popen([self.compiler, *args, cache, "--offline", "--incremental"],
                              cwd=self.dir, env=self.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            timer = threading.Timer(180, proc.kill)
            timer.start()
            try:
                for i, (field, expected) in enumerate([("left", "(3, true)"), ("rght", "(5, false)")]):
                    if not transitive or not i:
                        expr = "Fields.middle(m)" if transitive else f"m.{field}"
                        (self.dir / "parts.eidos").write_text(
                            "pub Model :: union { Model(left: i32, rght: i32) }\n"
                            f"pub view :: Model -> i32 {{ (m) => {expr} }}\n", encoding="utf-8")
                    if transitive:
                        (self.dir / "fields.eidos").write_text(
                            "pub middle :: Parts.Model -> i32 { (m) => read(m) }\n"
                            f"pub read :: Parts.Model -> i32 {{ (m) => m.{field} }}\n", encoding="utf-8")
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    row = json.loads(proc.stdout.readline())
                    self.assertEqual(row["status"], 0, row)
                    self.assertEqual(row["cache"], "partial" if i else "miss")
                    fresh = self.dir / f"fresh{i}"
                    self.invoke(*args, fresh)
                    self.assertEqual(next(cache.glob("*.inputs")).read_bytes(),
                                     next(fresh.glob("*.inputs")).read_bytes())
                    self.assertEqual(self.invoke("interpret", self.dir).stdout, expected + "\n")
                    disk = self.invoke(*args, self.dir / "disk", "--explain-cache")
                    if i:
                        self.assertIn("main body or signature changed", disk.stderr)
                        changed = "Fields.read" if transitive else "Parts.view"
                        self.assertIn(f"{changed} body or signature changed", disk.stderr)
                proc.stdin.close()
                self.assertEqual(proc.wait(timeout=20), 0)
            finally:
                timer.cancel()
                if proc.poll() is None:
                    proc.kill()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    TrackedTests.compiler = cli.compiler.resolve(strict=True)
    TrackedTests.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
