"""Exercise the installed CLI surface with isolated streams and projects."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import unittest

import test_maintenance as suite


COMMANDS = """new init check test learn eval repl doc search interpret run build fmt deps lock package type expand ir emit
              tokens parse recover resolve kinds instances infer doctor completions lsp help""".split()


class Cli(unittest.TestCase):
    setUp = suite.Maintenance.setUp

    def invoke(self, *args, status=0, cwd=None, data="", **overrides):
        env = {**os.environ, "EIDOS_SYSROOT": str(suite.ROOT), "COLUMNS": "80", **overrides}
        p = subprocess.run([self.compiler, *args], cwd=cwd or self.root, env=env,
                           capture_output=True, input=data.encode(), timeout=60)
        self.assertEqual(p.returncode, status, (args, p.stdout, p.stderr))
        return p.stdout.decode(), p.stderr.decode()

    def test_help_has_no_side_effects(self):
        home, err = self.invoke()
        self.assertEqual(err, "")
        self.assertIn("eidosc interpret hello", home)
        self.assertLessEqual(len(home.splitlines()), 20)
        full, err = self.invoke("--help")
        self.assertEqual(err, "")
        for args in [("-h",), ("help",)]:
            self.assertEqual(self.invoke(*args), (full, ""))
        for cmd in COMMANDS:
            with self.subTest(cmd=cmd):
                self.assertIn("    " + cmd + " ", full)
                page, err = self.invoke("help", cmd)
                self.assertEqual(err, "")
                self.assertIn("eidosc " + cmd, page)
                self.assertIn("Examples", page)
                for flag in ("--help", "-h"):
                    self.assertEqual(self.invoke(cmd, flag), (page, ""))
        self.invoke("new", "unused", "--help")
        self.assertEqual(list(self.root.iterdir()), [])

    def test_color_and_layout(self):
        plain, _ = self.invoke("build", "-h", TERM="xterm-256color")
        self.assertNotIn("\x1b", plain)
        colored, _ = self.invoke("--color=always", "build", "-h")
        self.assertIn("\x1b[", colored)
        self.assertIn("Target and linking", colored)
        self.assertEqual(self.invoke("--color=never", "build", "-h"), (plain, ""))
        narrow, _ = self.invoke("build", "-h", COLUMNS="46")
        self.assertIn("--target TRIPLE\n", narrow)
        self.assertLessEqual(max(map(len, narrow.splitlines())), 46)
        self.invoke("--color=invalid", "new", "bad", status=2)
        self.assertFalse((self.root / "bad").exists())

    def test_usage_errors(self):
        for args, suggestion in [
            (["chekc"], "check"), (["help", "biuld"], "build"),
            (["build", ".", "--targte"], "--target"),
            (["check", ".", "--ofline"], "--offline"),
            (["fmt", "--chekc"], "--check"), (["new", "--lbi"], "--lib"),
        ]:
            with self.subTest(args=args):
                out, err = self.invoke(*args, status=2)
                self.assertEqual(out, "")
                self.assertIn("Did you mean " + suggestion + "?", err)
                self.assertIn("usage:", err)
                self.assertLess(len(err), 280)
        _, err = self.invoke("something-unknown", status=2)
        self.assertNotIn("Did you mean", err)
        self.invoke("new", status=2, data="unexpected\n\n\ny\n")
        self.assertFalse(list(self.root.iterdir()))

    def test_wizard_and_preview(self):
        out, _ = self.invoke("new", "nested/app", "--dry-run")
        self.assertIn("src/main.eidos", out)
        self.assertFalse((self.root / "nested").exists())
        for reply in ["n\n", "\n", "anything\n"]:
            out, _ = self.invoke("new", "--interactive", data="demo\n\n2\n" + reply)
            self.assertIn("Cancelled", out)
            self.assertFalse((self.root / "demo").exists())
        self.invoke("new", "--interactive", status=1, data="demo\n\n1\n")
        self.assertFalse((self.root / "demo").exists())
        out, err = self.invoke("new", "--interactive", data="my folder\r\nbad name\r\ndemo\r\n9\r\nlib\r\ny\r\n")
        self.assertEqual(err, "")
        self.assertIn("eidosc check 'my folder'", out)
        self.assertNotIn("eidosc interpret", out)
        project = self.root / "my folder"
        self.assertTrue((project / "src/lib.eidos").is_file())
        self.assertEqual(self.invoke("check", cwd=project), ("", ""))
        self.invoke("new", "my folder", "--name", "demo", "--dry-run", status=1)

    def test_init_keeps_existing_entry(self):
        original = b"main :: () => 42;\r\n"
        self.source.write_bytes(original)
        out, _ = self.invoke("init", "--name", "demo", "--entry", self.source.name, "--dry-run")
        self.assertIn("kept unchanged", out)
        self.assertEqual(list(self.root.iterdir()), [self.source])
        self.invoke("init", "--interactive", "--entry", self.source.name, data="demo\ny\n")
        self.assertEqual(self.source.read_bytes(), original)
        self.assertEqual(self.invoke("interpret"), ("42\n", ""))
        self.assertIn("Current project", self.invoke()[0])
        self.invoke("fmt", status=2)
        self.assertEqual(self.source.read_bytes(), original)

    def test_machine_output_and_delimiter(self):
        self.invoke("new", "--", "--help", cwd=self.root)
        project = self.root / "--help"
        self.assertEqual(self.invoke("--color=always", "interpret", cwd=project), ("Hello, World!\n", ""))
        self.source.write_text("main :: () => args();", encoding="utf8")
        args = ["--help", "-h", "--color=always", "hello world"]
        out, err = self.invoke("interpret", self.source, "--", *args)
        self.assertEqual(err, "")
        self.assertEqual(json.loads(out), args)
        out, err = self.invoke("--color=always", "check", self.source, "--incremental", data="\n")
        self.assertEqual(err, "")
        self.assertEqual(json.loads(out)["status"], 0)
        self.assertEqual(self.invoke("--version"), self.invoke("--color=always", "--version"))

    def test_interactive_lessons(self):
        topics, _ = self.invoke("learn", "--list")
        self.assertIn("compose", topics)
        answers = ["42", ":hint", "x + x", ":doc Array.reverse", "Array.reverse(x)",
                   "map(n => n * n, x)", "Array.get(x, 0) orelse 0", "Text.byteLength(x)",
                   ":solution", "Text.scalarCount(x)", "Array.sort(filter(n => n > 0, x))"]
        out, err = self.invoke("learn", data="\n".join(answers))
        self.assertEqual(err, "")
        self.assertIn("answer(3) returned 42. Expected 6.", out)
        self.assertIn("Array(a) -> Array(a)", out)
        self.assertIn("Expected 2.", out)
        self.assertIn("Try Text.scalarCount(x)", out)
        self.assertEqual(out.count("Passed all three"), 6)
        self.assertIn("6 / 6 completed", out)
        self.assertIn("eidosc learn options", self.invoke("learn", "options", data=":quit\n")[0])
        self.invoke("learn", "wrong", status=2)
        self.assertFalse(list(self.root.iterdir()))

    def test_eval_and_session(self):
        self.assertEqual(self.invoke("eval", "Array.reverse([1,2,3])"), ("[3, 2, 1]\n", ""))
        self.assertEqual(self.invoke("eval", "--type", "println(42)"), ("() ->{IO.ConsoleWrite} ()\n", ""))
        self.assertEqual(json.loads(self.invoke("eval", "args()", "--", "--help", "two words")[0]),
                         ["--help", "two words"])
        self.invoke("eval", "Process.status(7)", status=7)
        self.invoke("eval", "--typo", status=2)
        data = ('println(777)\r\n:def twice :: (x) => x + x;\n:def broken :: (x) => missing;\n'
                'twice(21)\n:type println(42)\n:defs\n:undo\ntwice(3)\n:source Array.get\n'
                ':search reverse\n:reset\n6 * 8')
        out, err = self.invoke("repl", data=data, status=1)
        self.assertEqual(out.count("777"), 1)
        self.assertIn("\n42\n", out)
        self.assertIn("twice :: (x) => x + x;", out)
        self.assertNotIn("broken", out)
        self.assertIn("Array.get: Array(a)", out)
        self.assertIn("Array.reverse", out)
        self.assertIn("missing", err)
        self.assertIn("unknown name twice", err)
        self.assertTrue(out.endswith("48\n"))
        self.assertEqual(self.invoke("repl", data=":quit\nbad\n"), ("", ""))
        self.assertFalse(list(self.root.iterdir()))

    def test_library_index(self):
        raw, err = self.invoke("--color=always", "search", "--json")
        self.assertEqual(err, "")
        items = json.loads(raw)
        names = [item["name"] for item in items]
        self.assertEqual(names, sorted(names))
        self.assertIn("Some", names)
        self.assertIn("Collections.size", names)
        self.assertNotIn("Memory.Range", names)
        self.assertNotIn("Path.Parts", names)
        sources = {}
        for item in items:
            path = Path(item["path"])
            if path not in sources:
                sources[path] = path.read_text(encoding="utf8").splitlines()
            start, end = (item["range"][k] for k in ("start", "end"))
            self.assertEqual(start["line"], end["line"])
            line = sources[path][start["line"]].encode("utf-16-le")
            token = line[2 * start["character"]:2 * end["character"]].decode("utf-16-le")
            self.assertEqual(token, item["name"].split(".")[-1])
        matches = json.loads(self.invoke("search", "consolewrite", "TEXT", "--json")[0])
        self.assertIn("Console.writeText", [s["name"] for s in matches])
        self.assertNotIn("Console.readBytes", [s["name"] for s in matches])
        self.assertIn("Console.readBytes", self.invoke("doc", "Console")[0])
        self.assertIn("pub writeText", self.invoke("doc", "Console.writeText", "--source")[0])
        self.assertIn("Array.get: Array(a)", self.invoke("doc", "Array.get", "--source")[0])
        self.assertIn("Did you mean Console.writeText?", self.invoke("doc", "Console.writeTxet", status=1)[1])
        self.invoke("doc", "--source", status=2)
        self.invoke("search", status=2)

    def test_check_report(self):
        self.invoke("new", "app")
        out, err = self.invoke("check", "--json", cwd=self.root / "app")
        self.assertEqual((json.loads(out), err), ({"ok": True, "diagnostics": []}, ""))
        self.source.write_bytes("// 月🌙\r\nmain :: () => missing;".encode())
        raw, err = self.invoke("--color=always", "check", self.source, "--offline", "--json", status=1)
        self.assertEqual(err, "")
        report = json.loads(raw)
        self.assertFalse(report["ok"])
        issue, = report["diagnostics"]
        self.assertEqual(issue["code"], "E200")
        self.assertEqual(self.source.read_bytes()[issue["startByte"]:issue["endByte"]], b"missing")
        self.assertEqual(Path(issue["path"]), self.source)
        self.assertEqual(issue["related"], [])
        self.source.write_text("op :: () ->{IO} () { () => println(42) }\n"
                               "main :: () -> () { () => op() }", encoding="utf8")
        report = json.loads(self.invoke("check", self.source, "--json", status=1)[0])
        error, = report["diagnostics"]
        self.assertEqual(error["code"], "E304")
        self.assertTrue(any("IO required by op" in note["message"] for note in error["related"]))
        self.source.write_text("main :: () => match { (_) => 4, (true) => 2, }(true);", encoding="utf8")
        raw, err = self.invoke("check", self.source, "--json")
        self.assertFalse(err)
        self.assertTrue(json.loads(raw)["ok"])
        warning, = json.loads(raw)["diagnostics"]
        self.assertEqual((warning["severity"], warning["code"]), ("warning", "W103"))
        self.invoke("check", self.source, "--json", "--incremental", status=2)
        self.assertFalse(json.loads(self.invoke("check", "missing", "--json", status=1)[0])["ok"])

    def test_captured_output_is_ordered_and_private(self):
        self.source.write_text("""@tailrec
lines :: i32 ->{IO} bool {
    (0) => true,
    (n) => {
        _ := println(n);
        lines(n - 1)
    },
}
test_batch :: () => lines(4096);
test_empty :: () => true;
test_tail :: () => { _ := print(7); _ := println(9); true };
""", encoding="utf8")
        data = json.loads(self.invoke("test", self.source, "--offline", "--json")[0])
        self.assertTrue(data["ok"])
        self.assertEqual({t["name"]: t["output"] for t in data["tests"]}, {
            "test_batch": "".join(f"{i}\n" for i in range(4096, 0, -1)),
            "test_empty": "",
            "test_tail": "79\n",
        })

        expr = "Array.all(n => { _ := println(n); true }, range(0, 4096))"
        self.assertEqual(self.invoke("eval", expr)[0],
                         "".join(f"{i}\n" for i in range(4096)) + "true\n")

    def test_project_tests(self):
        self.assertIn("includes two tests", self.invoke("new", "demo", "--with-tests", "--dry-run")[0])
        self.assertFalse((self.root / "demo").exists())
        self.invoke("new", "--interactive", data="demo\n\n3\ny\n")
        self.invoke("new", "library", "--lib", "--with-tests")
        for name in ["demo", "library"]:
            path = self.root / name
            self.invoke("fmt", path, "--check")
            self.assertIn("2 passed", self.invoke("test", "--locked", "--offline", cwd=path)[0])
        self.assertEqual(self.invoke("interpret", "demo")[0], "Hello, World!\n")
        self.source.write_text("test_a :: () => false;\ntest_b :: () => 42;\n"
                               "test_ok :: () => true;\nmain :: () => println(999);", encoding="utf8")
        names, _ = self.invoke("test", self.source, "--list")
        self.assertEqual(names.splitlines(), ["test_a", "test_b", "test_ok"])
        all_tests, _ = self.invoke("test", self.source, status=1)
        self.assertIn("1 passed   2 failed", all_tests)
        self.assertIn("return bool", all_tests)
        self.assertNotIn("999", all_tests)
        self.assertIn("2 skipped", self.invoke("test", self.source, "--fail-fast", status=1)[0])
        self.assertIn("1 passed", self.invoke("test", self.source, "--filter", "ok")[0])
        self.invoke("test", self.source, "--filter", "unknown", status=1)
        self.invoke("test", self.source, "--list", "--fail-fast", status=2)

    def test_discovery_excludes_dependency_tests(self):
        self.invoke("new", "demo")
        self.invoke("new", "demo/lib", "--lib", "--with-tests")
        project = self.root / "demo"
        with (project / "Eidos.toml").open("a", encoding="utf8") as manifest:
            manifest.write('\n[modules]\nSuite = "src/suite.eidos"\n\n[dependencies]\n'
                           'Lib = { path = "lib", package = "lib", version = "0.1.0" }\n')
        (project / "src/suite.eidos").write_text("test_local :: () => Lib.add(3, 4) == 7;", encoding="utf8")
        self.assertEqual(self.invoke("test", "demo", "--list")[0], "Suite.test_local\n")
        self.assertIn("1 passed", self.invoke("test", "demo", "--filter", "Suite.")[0])

    def test_doctor(self):
        out, err = self.invoke("doctor")
        self.assertIn("Console.writeText", out)
        self.assertIn("verified standalone object", out)
        self.assertEqual(err, "")
        out, err = self.invoke("doctor", EIDOS_SYSROOT=str(self.root),
                               EIDOS_RUNTIME_ROOT=str(self.root), status=1)
        self.assertIn("EIDOS_SYSROOT", out)
        self.assertIn("EIDOS_RUNTIME_ROOT", out)
        self.assertEqual(out.count("FAIL"), 2)
        self.assertEqual(err, "")
        self.assertFalse(list(self.root.iterdir()))

    def test_completion_scripts(self):
        for shell in ["powershell", "bash", "fish", "zsh"]:
            out, err = self.invoke("--color=always", "completions", shell)
            self.assertEqual(err, "")
            self.assertNotIn("\x1b", out)
            for name in [*COMMANDS, "--dry-run", "--specialization-budget", "--check"]:
                self.assertIn(name, out)
        self.invoke("completions", "unknown", status=2)

    def test_new_project_sdk_definitions(self):
        self.invoke("new", "hello #测试", "--name", "hello")
        entry = self.root / "hello #测试/src/main.eidos"
        src = entry.read_text(encoding="utf8")
        doc = {"uri": entry.as_uri(), "languageId": "eidos", "version": 1, "text": src}
        messages = suite.rpc("initialize", {"capabilities": {}}, 0)
        messages += suite.rpc("textDocument/didOpen", {"textDocument": doc})
        words = ("Console", "writeText")
        for i, word in enumerate(words, 1):
            line = next(j for j, s in enumerate(src.splitlines()) if word in s)
            messages += suite.rpc("textDocument/definition", {
                "textDocument": {"uri": entry.as_uri()},
                "position": {"line": line, "character": src.splitlines()[line].index(word) + 1}}, i)
        messages += suite.rpc("eidos/librarySymbols", {}, 3)
        messages += suite.rpc("shutdown", number=4) + suite.rpc("exit")
        raw, err = self.invoke("--color=always", "lsp", data=messages.decode())
        self.assertEqual(err, "")
        responses = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", raw) if s]
        replies = {m["id"]: m["result"] for m in responses if "result" in m}
        self.assertTrue(replies[0]["capabilities"]["experimental"]["eidosLibraryDefinitions"])
        self.assertTrue(replies[0]["capabilities"]["experimental"]["eidosLibrarySymbols"])
        self.assertEqual(replies[3], json.loads(self.invoke("search", "--json")[0]))
        target = (suite.ROOT / "stdlib/system.eidos").resolve()
        for i, word in enumerate(words, 1):
            self.assertEqual(replies[i]["uri"], target.as_uri())
            start, end = (replies[i]["range"][k] for k in ("start", "end"))
            line = target.read_text(encoding="utf8").splitlines()[start["line"]]
            self.assertEqual(line[start["character"]:end["character"]], word)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    cli, rest = parser.parse_known_args()
    Cli.compiler = cli.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *rest])
