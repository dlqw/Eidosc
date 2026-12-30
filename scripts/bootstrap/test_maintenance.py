"""Exercise post-bootstrap behavior through an explicitly selected executable."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def samples():
    text = (ROOT / "design/experience/samples.md").read_text(encoding="utf8")
    for row in text.splitlines():
        if row.startswith("| " + chr(96)) and row.count("|") == 6:
            name, src, stage, status, expected = (part[1:-1] for part in row[2:-2].split(" | "))
            yield name, src.replace(chr(96) + "<br>" + chr(96), "\n") + "\n", stage, int(status), expected


def rpc(method, params=None, number=None):
    msg = {"jsonrpc": "2.0", "method": method, "params": params}
    if number is not None:
        msg["id"] = number
    data = json.dumps(msg, ensure_ascii=False).encode()
    return f"Content-Length: {len(data)}\r\n\r\n".encode() + data


class Maintenance(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="eidos maintenance ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.source = self.root / "input.eidos"

    def invoke(self, *args, status=0, data=None, timeout=180):
        p = subprocess.run([self.compiler, *args], capture_output=True, cwd=self.root,
                           input=data, timeout=timeout, env=dict(os.environ, EIDOS_SYSROOT=str(ROOT)))
        self.assertEqual(p.returncode, status, (args, p.stdout, p.stderr))
        return p.stdout.decode(), p.stderr.decode()

    def source_text(self, text):
        self.source.write_bytes(text.encode())
        return self.source

    def test_fallible_visitors(self):
        source = ROOT / "tests/fixtures/array_visits.eidos"
        expected = '1\n-2\n4\n5\n6\n-7\n9\n11\n(Ok(()), Err(-2), Ok(()), Err("b"), Ok(19), Ok(21), Ok(10), Ok(23))\n'
        self.assertEqual(self.invoke("interpret", source), (expected, ""))
        self.assertEqual(self.invoke("run", source, "--offline", "--standalone", "--no-cache"),
                         (expected, ""))

    def test_lexer_pairs(self):
        # Compare against the production matcher, including invalid UTF-8.
        source = (ROOT / "compiler/src/lexer.eidos").read_text(encoding="utf8")
        actual = source[source.index("pair :: u8"):source.index("single :: u8")]
        single = source[source.index("single :: u8"):source.index("pub tokenKind ::")]
        candidate = (ROOT / "tests/fixtures/lexer_pairs.eidos").read_text(encoding="utf8")
        program = actual.replace("pair ::", "original ::") + single + candidate + """
@tailrec
verify :: i32 -> bool {
    (65536) => true,
    (i) => {
        a: u8 = Int.wrapCast(i / 256);
        b: u8 = Int.wrapCast(i % 256);
        match {
            (true) => verify(i + 1),
            (false) => false,
        }(pair(a, b) == original(a, b) &&
          (b != 0 || single(a) == contains(a, Text.bytes("-+*/%(),.;:=<>{}[]@?!$|"))))
    },
}
main :: () => verify(0);
"""
        self.assertEqual(self.invoke("run", self.source_text(program), "--offline",
                                     "--standalone", "--no-cache"), ("true\n", ""))

    def test_reserved_identifier_diagnostics(self):
        reserved = ("fn match union module pub unsafe extern opaque impl protocol "
                    "forall dyn where if orelse quote macro").split()
        for word in reserved:
            with self.subTest(word=word):
                source = self.source_text(f"use Array.size as {word};\nmain :: () => missing();\n")
                _, err = self.invoke("check", source, "--offline", "--no-cache", status=1)
                self.assertIn(":1:19 [E001] reserved word cannot be an identifier", err)
                self.assertIn(":2:15 [E200] unknown name missing", err)
                self.assertLess(err.index("[E001]"), err.index("[E200]"))
        names = ", ".join(f"{word}Value" for word in reserved)
        source = self.source_text(f"keep :: ({names}) => ({names});\nmain :: () => 1;\n")
        self.invoke("check", source, "--offline", "--no-cache")

    def test_deeply_nested_standard_macro(self):
        src = "main :: () => @do{ n <- Some(0); " + "n <- Some(n+1);" * 96 + " Some(n) };"
        path = self.source_text(src)
        self.assertEqual(self.invoke("interpret", path), ("Some(96)\n", ""))
        self.assertEqual(self.invoke("run", path, "--standalone", "--offline", "--no-cache"),
                         ("Some(96)\n", ""))

    def test_execution_dependencies(self):
        path = self.source_text("""
Reading :: protocol(a: Type) { amount: a -> i32; }
impl Reading(i32) { amount :: (n) => n + 1; }
impl Reading(bool) { amount :: (_) => 7; }
read :: dyn Reading -> i32 { (r) => amount(r) }
total :: macro Syntax(Expr) -> Syntax(Expr) {
    (_) => Syntax.integer(List.foldLeft(fn(s,x){s+x},0,List.fromArray([1,20,21])))
}
count :: macro Syntax(Expr) -> Syntax(Expr) {
    (_) => Syntax.integer(read(@pack(Reading,41)))
}
main :: () => (
    @total(0), @count(0), @eval(read(@pack(Reading,true))),
    @eval(List.toArray(List.fromArray([1,2,3]).map(x=>x+1))), @eval(@eval(2) + 1)
);
""")
        expected = ("(42, 42, 7, [2, 3, 4], 3)\n", "")
        self.assertEqual(self.invoke("interpret", path), expected)
        self.assertEqual(self.invoke("run", path, "--offline", "--standalone", "--no-cache"), expected)
        _, log = self.invoke("check", path, "--timings")
        detail = re.search(r"expand library=(\d+) project=(\d+) apply=(\d+) ns bodies=(\d+)", log)
        self.assertIsNotNone(detail)
        library, project, apply, bodies = map(int, detail.groups())
        self.assertLessEqual(library + project + apply, int(re.search(r"check expand (\d+)", log)[1]))
        self.assertGreater(bodies, 0)
        self.assertLess(bodies, int(re.search(r"check solve \d+ ns inputs=(\d+)", log)[1]))

    def test_standard_entries_in_local_layers(self):
        # Compiling number needs the earlier layer containing plus. Only an
        # unchanged library can supply verified bodies to the local layers.
        macros = """
plus :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { $x + 1 } }
number :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(@plus(41)) }
main :: () => @number(0);
"""
        for declaration, inherit in [
            ("", True),
            ("Key :: union { Key }", True),
            ("Option :: union(a) { None, Some(a) }", False),
            ("checkedAdd :: a -> a -> Option(a) where Integer(a) { (x,_) => Some(x) }", False),
            ("Measure :: protocol(a: Type) { measure: a -> i32; }", False),
            ("Key :: union { Key }\nimpl Hashable(Key) { hash :: (_) => 0; }", False),
        ]:
            with self.subTest(declaration=declaration):
                path = self.source_text(declaration + macros)
                _, log = self.invoke("check", path, "--timings")
                count = re.search(r"\binherited=(\d+)", log)
                self.assertIsNotNone(count, log)
                self.assertEqual(int(count[1]) > 0, inherit, log)
                self.assertEqual(self.invoke("interpret", path), ("42\n", ""))

        # Replacing Option also removes the original constructor bindings.
        path = self.source_text("Option :: union(a) { Absent, Present(a) }" + macros)
        _, error = self.invoke("check", path, status=1)
        self.assertIn("[E200] unknown name None", error)

    def compiler_fixture(self, name):
        entry = ROOT / "tests/support" / name
        for name in ("Eidos.lock", "Eidos.toml"):
            shutil.copyfile(ROOT / "compiler" / name, self.root / name)
        shutil.copytree(ROOT / "compiler/src", self.root / "src")
        shutil.copyfile(entry, self.root / "src/main.eidos")

    def test_local_name_resolution_and_dependencies(self):
        self.compiler_fixture("local_names.eidos")
        out, errors = self.invoke("interpret", self.root, "--locked", "--offline")
        self.assertEqual(errors, "")
        self.assertEqual(json.loads(out), [True] * 6)

    def test_cached_type_references(self):
        self.compiler_fixture("cache_codecs.eidos")
        out, errors = self.invoke("interpret", self.root, "--locked", "--offline")
        self.assertEqual(errors, "")
        self.assertEqual(json.loads(out), [True] * 10)

    def test_compiler_items(self):
        self.compiler_fixture("items.eidos")
        out, errors = self.invoke("interpret", self.root, "--locked", "--offline")
        self.assertEqual(errors, "")
        self.assertEqual(json.loads(out), [True] * 31)

        entry = self.root / "src/main.eidos"
        entry.write_text("main :: () -> Array(f64) { () => Items.sortedUnique([1.0, 2.0]) }\n",
                         encoding="utf8")
        _, errors = self.invoke("check", self.root, "--locked", "--offline", status=1)
        self.assertIn("Key", errors)
        self.assertIn("f64", errors)

    def test_solver(self):
        self.compiler_fixture("solver.eidos")
        out, errors = self.invoke("run", self.root, "--locked", "--offline", "--standalone", "--no-cache",
                                  timeout=600)
        self.assertEqual(errors, "")
        answers = json.loads(out)
        self.assertEqual(len(answers), 4096)
        # Each three-bit row includes either variable and/or a fixed IO label.
        # Enumerate all assignments independently of the compiler's solver.
        for code, answer in enumerate(answers):
            rows = [(code >> shift) & 7 for shift in (0, 3, 6, 9)]
            valid = set()
            for mask in range(4):
                a, b, c, d = (bool(row & (mask | 4)) for row in rows)
                if (not a or b) and (not c or d):
                    valid.add(mask)
            self.assertIn(answer, valid or {-1}, code)

    def test_ir_transfers(self):
        self.compiler_fixture("ownership.eidos")
        out, errors = self.invoke("interpret", self.root, "--locked", "--offline")
        self.assertEqual(errors, "")
        self.assertEqual(json.loads(out), [True] * 14)

    def test_standard_macro_bootstrap(self):
        # Compare the scheduler's cached layers to a single fresh compilation
        # of the fully expanded declarations, including every lifted body.
        self.compiler_fixture("macros.eidos")
        out, errors = self.invoke("run", self.root, "--locked", "--offline", "--standalone", "--no-cache",
                                  timeout=600)
        self.assertEqual(errors, "")
        self.assertEqual(json.loads(out), [True] * 6)

    def test_typed_macro_dependencies(self):
        # The reference to List.foldLeft is invisible before the typed call expands.
        path = self.source_text("""
increment :: macro Typed(i32) -> Typed(i32) {
    (x) => quote { List.foldLeft(fn(s,n){s+n},$x,List.fromArray([1])) }
}
number :: macro Syntax(Expr) -> Syntax(Expr) { (_) => Syntax.integer(@increment(41)) }
main :: () => @number(0);
""")
        self.assertEqual(self.invoke("interpret", path), ("42\n", ""))

    def test_execution_diagnostics(self):
        cases = [
            ("loop :: macro Syntax(Expr) -> Syntax(Expr) { (x) => loop(x) } "
             "main :: () => @loop(0);", "E503", "evaluation budget exhausted"),
            ("bad :: macro Syntax(Expr) -> Syntax(Expr) { (x) => trace(x) } "
             "main :: () => 42;", "E304", "no effects allowed"),
            ("a :: macro Syntax(Expr) -> Syntax(Expr) { (x) => @b(x) } "
             "b :: macro Syntax(Expr) -> Syntax(Expr) { (x) => @a(x) } "
             "main :: () => @a(0);", "E502", "cyclic compile-time dependency"),
            ("bad :: () => 1 + true; main :: () => @eval(42);", "E202", "expected bool, found numeric literal"),
        ]
        for source, code, reason in cases:
            with self.subTest(code=code):
                _, errors = self.invoke("check", self.source_text(source), status=1)
                self.assertIn(code, errors)
                self.assertIn(reason, errors)

    def test_incremental_standard_macro(self):
        import threading
        sdk = self.root / "sdk"
        shutil.copytree(ROOT / "stdlib", sdk / "stdlib")
        (sdk / "src").mkdir()
        for name in ("prelude.eidos", "builtins.txt"):
            shutil.copyfile(ROOT / "src" / name, sdk / "src" / name)
        syntax = sdk / "stdlib/syntax.eidos"
        original = syntax.read_bytes()
        changed = original.replace(b"(None) => Syntax.parse(input),", b"(None) => quote { true },")
        self.assertNotEqual(original, changed)
        path = self.source_text("main :: () -> i32 { () => @pipe{42} }")
        env = dict(os.environ, EIDOS_SYSROOT=str(sdk))
        args = [self.compiler, "check", path, "--offline"]
        with subprocess.Popen([*args, "--incremental"], cwd=self.root, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, env=env) as proc:
            timer = threading.Timer(180, proc.kill)
            timer.start()
            try:
                for contents, status in [(original, 0), (changed, 1), (original, 0)]:
                    syntax.write_bytes(contents)
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    reply = json.loads(proc.stdout.readline())
                    fresh = subprocess.run(args, cwd=self.root, capture_output=True, env=env, timeout=60)
                    self.assertEqual((reply["status"], fresh.returncode), (status, status))
                    self.assertEqual("\n".join(reply["diagnostics"]).strip(), fresh.stderr.decode().strip())
            finally:
                proc.stdin.close()
                timer.cancel()
                proc.wait(timeout=10)
            self.assertEqual(proc.returncode, 0)

    def test_arithmetic_operations(self):
        # The same input exercises all numeric descriptors and both overflow modes.
        source = self.source_text("""
sample :: i8 -> i8 -> (Option(i8), Option(i8), Option(i8), i8, i8, i8) {
    (x, y) => (checkedAdd(x,y), checkedSub(x,y), checkedMul(x,y),
               saturatingAdd(x,y), saturatingSub(x,y), saturatingMul(x,y)),
}
main :: () => (sample(120,10), sample(-120,10), fma(2.0,3.0,4.0) == 10.0);
""")
        expected = ("((None, Some(110), None, 127, 110, 127), "
                    "(Some(-110), None, None, -110, -128, -128), true)\n")
        self.assertEqual(self.invoke("interpret", source), (expected, ""))
        self.assertEqual(self.invoke("run", source, "--offline", "--standalone", "--no-cache"),
                         (expected, ""))

    def test_samples(self):
        # Preserve the published measurements and assert each intentional change.
        changes = {
            "exposed": ("check", 1, "E003 1:5"),
            "pure": ("check", 1, "E304 1:30"),
            "nested": ("check", 1, "E202 1:15"),
            # Constructor bindings parse in 1.11. The arity check points at the pattern.
            "missing": ("check", 1, "E101 2:14"),
            "dot": ("interpret", 0, "40"),
            "default": ("interpret", 0, "Some(1)"),
            "directRead": ("interpret", 0, "Some(Some(42))"),
            "helper": ("interpret", 0, "Some(Some(0))"),
        }
        messages = {"guard": "unguarded", "badCase": "false", "ifelse": "match {",
                    "pure": "no effects allowed", "nested": "success value"}
        cases = list(samples())
        self.assertEqual(len(set(x[0] for x in cases)), 38)
        for name, src, stage, status, expected in cases:
            with self.subTest(name=name):
                stage, status, expected = changes.get(name, (stage, status, expected))
                path = self.source_text(src)
                if name in {"alloc", "tail"}:
                    self.invoke("infer", path, "--offline")
                if stage == "interpret":
                    self.invoke("check", path, "--offline")
                out, err = self.invoke(stage, path, "--offline", status=status)
                m = re.search(r":(\d+):(\d+) \[(E\d+)]", err)
                actual = f"{m[3]} {m[1]}:{m[2]}" if m else (out.strip() or "∅")
                self.assertEqual(actual, expected, err)
                if name in messages:
                    self.assertIn(messages[name], err)
                if name == "nested":
                    self.assertNotRegex(err, r"\?\d+")

    def test_spans(self):
        for code, token, text in [
            ("E003", "inc", "main :: () => 1;\r\npub inc :: (x) => x;"),
            ("E304", "trace(x)", 'pub f :: i32 -> i32 { (x) => { _ := "汉🙂"; trace(x) } }\nmain :: () => 0;'),
            ("E202", "Array.get([1,2],0)?", 'main :: () { _ := "汉🙂"; Array.get([1,2],0)? }'),
        ]:
            with self.subTest(code=code):
                path = self.source_text(text)
                before = text.split(token)[0].split("\n")
                _, err = self.invoke("check", path, status=1)
                self.assertIn(f":{len(before)}:{len(before[-1])+1} [{code}]", err)
                self.assertIn("^" + "~" * (len(token) - 1), err)
                doc = {"uri": path.as_uri(), "text": text, "version": 1, "languageId": "eidos"}
                request = (rpc("initialize", {"capabilities": {}}, 0) +
                           rpc("textDocument/didOpen", {"textDocument": doc}) +
                           rpc("shutdown", number=1) + rpc("exit"))
                raw, _ = self.invoke("lsp", data=request)
                messages = [json.loads(body) for body in re.split(r"Content-Length: \d+\r\n\r\n", raw) if body]
                hits = [d for msg in messages if msg.get("method") == "textDocument/publishDiagnostics"
                        for d in msg["params"]["diagnostics"] if d.get("code") == code]
                self.assertEqual(len(hits), 1, messages)
                col = len(before[-1].encode("utf-16-le")) // 2
                self.assertEqual(hits[0]["range"], {
                    "start": {"line": len(before)-1, "character": col},
                    "end": {"line": len(before)-1, "character": col + len(token)}})

    def file_modules(self):
        # Compile the production functions inside an isolated program. Leave
        # manifest resolution and formatting (unrelated to publishing) out.
        src = ROOT / "compiler/src"
        location = (src / "location.eidos").read_text(encoding="utf8").split("pub lock ::")[0]
        atomic = (src / "atomic_file.eidos").read_text(encoding="utf8")
        return "Location :: module {\n" + location + "}\nAtomicFile :: module {\n" + atomic + "}\n"

    @unittest.skipUnless(os.name == "nt", "Windows file attributes")
    def test_readonly_path_order(self):
        src = self.source_text('main :: () => (File.prepareEdit("源 文件","目标"), '
                               'File.prepareEdit("目标","源 文件"));')
        a, b = self.root / "源 文件", self.root / "目标"
        a.write_bytes(b"source")
        b.write_bytes(b"dest")
        a.chmod(0o444)
        try:
            for cmd in (["interpret"], ["run", "--standalone", "--no-cache"]):
                self.assertEqual(self.invoke(cmd[0], src, *cmd[1:]),
                                 ("(Err(PermissionDenied), Err(PermissionDenied))\n", ""))
                self.assertEqual((a.read_bytes(), b.read_bytes()), (b"source", b"dest"))
        finally:
            a.chmod(0o666)

    @unittest.skipUnless(os.name == "nt", "Win32 sharing rules")
    def test_locked_file_pairs(self):
        # A Python file handle does not allow FILE_SHARE_DELETE on Windows.
        src = self.source_text('main :: () => (File.replace("源 文件","目标"), '
                               'File.publish("源 文件","新文件"), File.replace("目标","源 文件"));')
        a, b = self.root / "源 文件", self.root / "目标"
        a.write_bytes(b"source")
        b.write_bytes(b"dest")
        with a.open("rb"):
            for cmd in (["interpret"], ["run", "--standalone", "--no-cache"]):
                self.assertEqual(self.invoke(cmd[0], src, *cmd[1:]),
                                 ("(Err(PermissionDenied), Err(PermissionDenied), Err(PermissionDenied))\n", ""))
                self.assertEqual((a.read_bytes(), b.read_bytes()), (b"source", b"dest"))
                self.assertFalse((self.root / "新文件").exists())

    def test_commit_and_cleanup_failures(self):
        contents = self.file_modules() + """
main :: () => AtomicFile.commit(AtomicFile.Stage("stage", "stage/pending", "dest"));
"""
        path = self.source_text(contents)
        folder = self.root / "stage"
        dest = self.root / "dest"
        for cmd in (["interpret"], ["run", "--standalone", "--no-cache"]):
            with self.subTest(cmd=cmd[0]):
                folder.mkdir()
                dest.write_bytes(b"original")
                identity = dest.stat().st_ino
                extra = folder / "other"
                extra.write_bytes(b"keep")
                out, _ = self.invoke(cmd[0], path, *cmd[1:])
                self.assertIn("dest: NotFound; cleanup failed: stage:", out)
                self.assertEqual((dest.read_bytes(), dest.stat().st_ino), (b"original", identity))
                (folder / "pending").write_bytes(b"changed")
                out, _ = self.invoke(cmd[0], path, *cmd[1:])
                self.assertIn("dest: already updated; cleanup failed: stage:", out)
                self.assertNotEqual(dest.stat().st_ino, identity)
                self.assertEqual(dest.read_bytes(), b"changed")
                self.assertEqual(list(folder.iterdir()), [extra])
                self.assertEqual(extra.read_bytes(), b"keep")
                extra.unlink()
                folder.rmdir()

    def test_prepare_failures(self):
        # Inject a failed callback, then a failed sync after a successful write.
        # Keep the real success type. A bare Err leaves it unconstrained in a statement.
        for call, kind, failure in [
            ("File.tryWriteBytes(w, bytes)", "File", "NotFound"),
            ("File.sync(path)", "System", "PermissionDenied"),
        ]:
            with self.subTest(failure=failure):
                src = self.file_modules()
                self.assertEqual(src.count(call), 1)
                injected = f"{{ failed: Result({kind}.Error, ()) = Err({kind}.{failure}); failed }}"
                path = self.source_text(src.replace(call, injected) +
                    'main :: () => AtomicFile.write("dest", Text.bytes("changed"));')
                dest = self.root / "dest"
                dest.write_bytes(b"initial")
                identity = dest.stat().st_ino
                out, _ = self.invoke("interpret", path)
                self.assertIn(failure, out)
                self.assertEqual((dest.read_bytes(), dest.stat().st_ino), (b"initial", identity))
                self.assertEqual(list(self.root.glob(".eidos-*")), [])

    def test_format_publish_conflict_and_retry(self):
        src = (ROOT / "compiler/src/format_project.eidos").read_text(encoding="utf8")
        publish = src[src.index("verify ::"):src.index("changed ::")]
        driver = self.file_modules() + src[src.index("Edit ::"):src.index("identity ::")] + publish + """
make :: Text ->{IO} Result(Text, Edit) {
    (path) => {
        id := Result.mapError(show, File.identity(path))?;
        name := Result.mapError(show, File.canonicalPath(path))?;
        Ok(Edit(path, name, id, "original", "edited"))
    },
}
main :: () ->{IO} Result(Text, ()) {
    () => write(Array.tryMap(make, FILES)?, 0, []),
}
"""
        files = [self.root / x for x in ("a", "b", "c")]
        for f in files:
            f.write_bytes(b"original")
        files[1].write_bytes(b"concurrent")
        ids = [f.stat().st_ino for f in files]
        out, _ = self.invoke("interpret", self.source_text(driver.replace("FILES", '["a","b","c"]')))
        self.assertIn("b: source changed during formatting", out)
        self.assertIn('previously updated: ["a"]; not attempted: ["c"]', json.loads(out[4:-2]))
        self.assertEqual([f.read_bytes() for f in files], [b"edited", b"concurrent", b"original"])
        self.assertEqual([f.stat().st_ino for f in files[1:]], ids[1:])
        self.assertEqual(list(self.root.glob(".eidos-*")), [])
        first = files[0].stat().st_ino
        files[1].write_bytes(b"original")
        out, _ = self.invoke("interpret", self.source_text(driver.replace("FILES", '["b","c"]')))
        self.assertEqual(out, "Ok(())\n")
        self.assertEqual([f.read_bytes() for f in files], [b"edited"] * 3)
        self.assertEqual(files[0].stat().st_ino, first)
        self.assertEqual(list(self.root.glob(".eidos-*")), [])

    def test_commands(self):
        path = self.source_text("main :: () => 42;")
        self.assertEqual(self.invoke("check", path, "--no-cache"), ("", ""))
        _, err = self.invoke("check", path, "--not-an-option", status=2)
        self.assertIn("unknown check option", err)
        self.assertEqual(self.invoke("check", path), ("", ""))
        _, log = self.invoke("check", path, "--timings")
        for phase in ("project", "parse", "library", "resolve", "expand", "solve", "ir"):
            self.assertRegex(log, rf"check {phase} \d+ ns inputs=\d+")
        self.invoke("build", path, "--standalone", "--no-cache", "-o", self.root / "result.exe")
        self.source_text("main :: () { xs := [1,2]; (xs, xs) }")
        for extra in ([], ["--no-node-reuse"]):
            ir, _ = self.invoke("ir", path, *extra)
            explained, _ = self.invoke("ir", path, "--explain-ownership", *extra)
            self.assertIn(ir, explained)
            self.assertIn("transferred at last use", explained)
            self.assertIn("copied:", explained)
            self.assertIn("input.eidos:1:", explained)

    def test_derived_field_boundaries(self):
        module = ("Lib :: module { @derive(Accessors) pub Key :: opaque union { Key(secret: i32) }\n"
                  "pub read :: Key -> i32 { (x) => Key.secret(x) }\n"
                  "pub key :: () -> Key { () => Key(42) }\n}\n")
        path = self.source_text(module + "main :: () => Lib.read(Lib.key());")
        self.assertEqual(self.invoke("interpret", path), ("42\n", ""))
        self.source_text(module + "main :: () => Lib.Key.secret(Lib.key());")
        self.assertIn("E401", self.invoke("check", path, status=1)[1])
        self.source_text("@derive(Accessors) Both :: union { Yes, No }\nmain :: () => Yes;")
        self.assertIn("E501", self.invoke("check", path, status=1)[1])

    def test_record_updates(self):
        source = ROOT / "tests/fixtures/record_updates.eidos"
        sample = '(Packet(11, 42, ["kept"]), Packet(21, 7, ["kept"]), Packet(3, 7, ["new"]))'
        expected = f'1\n3\n4\n8\n(Packet(4, 3, "kept"), {sample}, {sample}, None, Some(Packet(8, 5, "kept")))\n'
        self.assertEqual(self.invoke("interpret", source), (expected, ""))
        self.assertEqual(self.invoke("run", source, "--offline", "--standalone", "--no-cache"),
                         (expected, ""))
        record = "Box :: union(a) { Box(value: a) } main :: () => Box(true) with "
        for edits, code in [("{}", "E001"), ("{ value = true, value = false }", "E001"),
                            ("{ unknown = false }", "E101"), ("{ value = 2 }", "E202")]:
            path = self.source_text(record + edits + ";")
            self.assertIn(code, self.invoke("check", path, status=1)[1])
        module = ("Lib :: module { pub Key :: opaque union { Key(secret: i32) }\n"
                  "pub key :: () -> Key { () => Key(11) with { secret = 42 } } }\n")
        self.invoke("check", self.source_text(module + "main :: () => Lib.key();"))
        path = self.source_text(module + "main :: () => Lib.key() with { secret = 0 };")
        self.assertIn("E401", self.invoke("check", path, status=1)[1])
        path = self.source_text("Flag :: union { On(x: i32), Off } main :: () => On(2) with { x = 1 };")
        self.assertIn("E101", self.invoke("check", path, status=1)[1])

    def test_derived_field_updates(self):
        source = ROOT / "tests/fixtures/derived_updates.eidos"
        sample = '(11, 7, ["a", "b"], ["a", "b"], ["new"], Pair(3, 9))'
        expected = f"1\n3\n(3, {sample}, {sample})\n"
        self.assertEqual(self.invoke("interpret", source), (expected, ""))
        self.assertEqual(self.invoke("run", source, "--offline", "--standalone", "--no-cache"),
                         (expected, ""))
        module = ("Lib :: module { @derive(Accessors, Updates) pub Key :: opaque union { Key(secret: i32) }\n"
                  "pub read :: Key -> i32 { (x) => Key.secret(Key.withSecret(x, 42)) }\n"
                  "pub key :: () -> Key { () => Key(11) }\n}\n")
        path = self.source_text(module + "main :: () => Lib.read(Lib.key());")
        self.assertEqual(self.invoke("interpret", path), ("42\n", ""))
        for program, code in [
            (module + "main :: () => Lib.Key.withSecret(Lib.key(), 0);", "E401"),
            ("@derive(Updates) Flag :: union { On, Off }\nmain :: () => On;", "E501"),
            ("@derive(Updates) Box :: union(a) { Box(value: a) }\n"
             "main :: () => Box.withValue(Box(true), 2);", "E202"),
        ]:
            self.assertIn(code, self.invoke("check", self.source_text(program), status=1)[1])

    def test_native_ownership_report(self):
        sources = [
            ("tests/fixtures/shared_read.eidos", ["result stays borrowed", "owner remains live", "borrow argument"]),
            ("examples/updates.eidos", ["same index overwritten", "copy if shared"]),
        ]
        for source, markers in sources:
            path = ROOT / source
            dest = self.root / "program.ll"
            for extra in ([], ["--no-node-reuse"]):
                with self.subTest(source=source, options=extra):
                    args = ["build", path, "--offline", "--no-cache", "--emit", "llvm", "-o", dest, *extra]
                    self.invoke(*args)
                    plain = dest.read_bytes()
                    dest.unlink()
                    _, report = self.invoke(*args, "--memory-report")
                    self.assertEqual(plain, dest.read_bytes())
                    for marker in markers:
                        self.assertIn(marker, report)
                    self.assertRegex(report, r"\.eidos:\d+:\d+ bb\d+")
                    dest.unlink()

    def test_scoped_memory(self):
        for method in ("withBuffer", "withPages"):
            with self.subTest(method=method):
                src = """peek :: (b) => Memory.blockRead8(b, 0);
read :: (x,b) => (x, peek(b));
main :: () {
    missing := Memory.METHOD(0, b => peek(b));
    result := Memory.METHOD(8, b => {
        _ := Memory.blockWrite64(b, 0, 72623859790382856);
        bad := Memory.blockWrite32(b, 6, 0);
        word := Memory.blockRead16(b, 2);
        more := Memory.METHOD(8, c => (peek(c), read(true, b)));
        (bad, word, more, Memory.blockRead8(b, 8), Memory.blockRead64(b, 0))
    });
    (missing, result)
}""".replace("METHOD", method)
                path = self.source_text(src)
                expected = "(None, Some((false, Some(1286), Some((Some(0), (true, Some(8)))), None, Some(72623859790382856))))\n"
                for cmd in (["interpret"], ["run", "--standalone", "--no-cache"]):
                    self.assertEqual(self.invoke(cmd[0], path, *cmd[1:]), (expected, ""))

    def test_expired_storage(self):
        # The private builtins are intentionally inaccessible to user code.
        # Drive the actual interpreter state in a temporary compiler project.
        for name in ("Eidos.lock", "Eidos.toml"):
            shutil.copyfile(ROOT / "compiler" / name, self.root / name)
        shutil.copytree(ROOT / "compiler/src", self.root / "src")
        (self.root / "src/main.eidos").write_text("""
call :: Eval.State -> Text -> Array(usize) -> Result(Eval.Error, (Eval.State, Value.Data)) {
    (state, op, args) => Services.memory(Eval.Site("probe", 0), state, op, map(Value.size, args)),
}
main :: () -> Result(Eval.Error, bool) {
    () => {
        init := Eval.start(Eval.Runtime);
        (first, v) := call(init, "Memory.rawReserve", [8, 1])?;
        p := Value.index(v);
        (used, _) := call(first, "Memory.rawWrite8", [p, 42])?;
        (_, byte) := call(used, "Memory.rawRead8", [p])?;
        wrong := call(used, "Memory.rawRelease", [p, 8, 0]);
        unaligned := call(used, "Memory.rawRead32", [p + 1]);
        past := call(used, "Memory.rawWrite8", [p + 8, 0]);
        (free, _) := call(used, "Memory.rawRelease", [p, 8, 1])?;
        twice := call(free, "Memory.rawRelease", [p, 8, 1]);
        (live, w) := call(free, "Memory.rawReserve", [8, 1])?;
        stale := call(live, "Memory.rawRead8", [p]);
        (_, fresh) := call(live, "Memory.rawRead8", [Value.index(w)])?;
        Ok(Value.index(byte) == 42 && Value.index(fresh) == 0 && p != Value.index(w) &&
            Array.all(Result.isErr, [wrong, unaligned, past, twice, stale]))
    },
}
""", encoding="utf8")
        self.assertEqual(self.invoke("interpret", ".", "--offline", "--locked"), ("Ok(true)\n", ""))

    def test_rejected_loans(self):
        for helper in ["b", "[b]", "fn() { Memory.blockRead8(b, 0) }",
                       "Memory.blockWrite8(b, 0, 1)", "escape(b)", "peek(b)",
                       "Async.runFor(10, token => Memory.blockRead8(b, 0))",
                       "{ _ := Memory.blockRead8(b, 0); escape(b) }"]:
            with self.subTest(body=helper):
                text = ("escape :: (x) => x;\npeek :: (b) => " + helper + ";\n"
                        "main :: () => Memory.withBuffer(8, b => peek(b));")
                _, err = self.invoke("check", self.source_text(text), status=1)
                self.assertIn("E402", err)

    def test_library_definitions(self):
        # Move the declarations in a second SDK so neither checkout paths nor
        # hard-coded line numbers can satisfy this test.
        sdk = self.root / "SDK #测试"
        shutil.copytree(ROOT / "stdlib", sdk / "stdlib")
        (sdk / "src").mkdir()
        for name in ("prelude.eidos", "builtins.txt"):
            shutil.copyfile(ROOT / "src" / name, sdk / "src" / name)
        for name in ("stdlib/array.eidos", "src/prelude.eidos", "src/builtins.txt"):
            path = sdk / name
            path.write_bytes(("\r\n\r\n" + path.read_text(encoding="utf8").replace("\n", "\r\n")).encode())
        src = """use Array.reverse as flip;
read :: File.Timestamp -> i64 { (stamp) => stamp.seconds }
helper :: Option(i32) -> i32 { (Some(x)) => x, (None) => 0 }
main :: () {
    xs := Array.reverse([1,2]);
    (flip(xs), Array.get(xs, 0), size(xs), Some(1), xs.reverse(), @when(true, 1, 2), checkedAdd(1,2))
}
shadow :: () { flip := (x => x); flip(41) }
"""
        entry = self.source_text(src).as_uri()
        uri = entry
        doc = {"uri": uri, "text": src, "version": 1, "languageId": "eidos"}
        requests = rpc("initialize", {"capabilities": {}}, 0) + rpc(
            "textDocument/didOpen", {"textDocument": doc})
        cases = [
            (0, "reverse", "stdlib/array.eidos", "reverse ::", "reverse"),
            (1, "Timestamp", "src/prelude.eidos", "Timestamp :: union", "Timestamp"),
            (1, "seconds", "src/prelude.eidos", "seconds: i64", "seconds"),
            (2, "Option", "src/prelude.eidos", "Option ::", "Option"),
            (2, "Some", "src/prelude.eidos", "Some(a)", "Some"),
            (4, "Array", "stdlib/array.eidos", "Array :: module", "Array"),
            (4, "reverse", "stdlib/array.eidos", "reverse ::", "reverse"),
            (5, "flip", "stdlib/array.eidos", "reverse ::", "reverse"),
            (5, "get", "src/builtins.txt", "Array.get:", "get"),
            (5, "size", "stdlib/collections.eidos", "size: t ->", "size"),
            (5, "Some", "src/prelude.eidos", "Some(a)", "Some"),
            (5, "reverse", "stdlib/collections.eidos", "reverse: t ->", "reverse"),
            (5, "when", "stdlib/syntax.eidos", "when :: macro", "when"),
        ]

        def request(method, row, token, number):
            pos = {"line": row, "character": src.splitlines()[row].index(token) + 1}
            return rpc("textDocument/" + method, {"textDocument": {"uri": uri}, "position": pos}, number)

        for i, (row, token, *_) in enumerate(cases, 1):
            requests += request("definition", row, token, i)
        requests += request("prepareRename", 4, "reverse", 100)
        requests += request("definition", 5, "checkedAdd", 101)
        requests += request("definition", 2, "i32", 102)
        requests += request("definition", 7, "flip(41)", 105)
        local = src.splitlines()[7].index("flip :=")
        # Follow a definition into an open library buffer, then follow its
        # own reference. The SDK module must not be added a second time.
        target = sdk / "stdlib/array.eidos"
        uri = target.as_uri()
        src = "// unsaved\n" + target.read_text(encoding="utf8")
        requests += rpc("textDocument/didOpen", {"textDocument": {
            "uri": uri, "text": src, "version": 1, "languageId": "eidos"}})
        usage = next(i for i, line in enumerate(src.splitlines()) if "Array.size(" in line)
        requests += request("definition", usage, "size", 103)
        declaration = next(i for i, line in enumerate(src.splitlines()) if "pub reverse ::" in line)
        requests += request("prepareRename", declaration, "reverse", 104)
        run = subprocess.run([self.compiler, "lsp"], cwd=self.root, env=dict(os.environ, EIDOS_SYSROOT=str(sdk)),
                             input=requests + rpc("shutdown", number=106) + rpc("exit"),
                             capture_output=True, timeout=180, check=True)
        messages = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", run.stdout.decode()) if s]
        self.assertFalse([m for m in messages if "error" in m])
        self.assertFalse([d for m in messages if m.get("method") == "textDocument/publishDiagnostics"
                          for d in m["params"]["diagnostics"] if d["severity"] == 1])
        replies = {m["id"]: m["result"] for m in messages if "result" in m}
        for i, (_, token, name, marker, word) in enumerate(cases, 1):
            with self.subTest(token=token, name=name):
                path = (sdk / name).resolve()
                lines = path.read_text(encoding="utf8").splitlines()
                row = next(j for j, line in enumerate(lines) if marker in line)
                col = lines[row].index(marker) + marker.index(word)
                self.assertEqual(replies[i], {"uri": path.as_uri(), "range": {
                    "start": {"line": row, "character": col},
                    "end": {"line": row, "character": col + len(word)}}})
        self.assertEqual(replies[103]["uri"], (sdk / "src/builtins.txt").resolve().as_uri())
        self.assertEqual(replies[105]["uri"], entry)
        self.assertEqual(replies[105]["range"]["start"], {"line": 7, "character": local})
        for i in (100, 101, 102, 104):
            self.assertIsNone(replies[i])

    def test_project_definitions(self):
        project = ROOT / "examples/weather"
        entry = project / "src/main.eidos"
        doc = {"uri": entry.as_uri(), "text": entry.read_text(encoding="utf8"),
               "version": 1, "languageId": "eidos"}
        requests = rpc("initialize", {"capabilities": {}}, 0) + rpc(
            "textDocument/didOpen", {"textDocument": doc})
        cases = [(1, "Station", "src/station.eidos"), (1, "readings", "src/station.eidos"),
                 (2, "Units", "units/temperatures.eidos"), (2, "celsius", "units/temperatures.eidos")]
        for i, (row, token, _) in enumerate(cases, 1):
            requests += rpc("textDocument/definition", {
                "textDocument": {"uri": doc["uri"]},
                "position": {"line": row, "character": doc["text"].splitlines()[row].index(token) + 1}}, i)
        raw, _ = self.invoke("lsp", data=requests + rpc("shutdown", number=5) + rpc("exit"))
        messages = [json.loads(s) for s in re.split(r"Content-Length: \d+\r\n\r\n", raw) if s]
        replies = {m["id"]: m["result"] for m in messages if "result" in m}
        for i, (_, token, name) in enumerate(cases, 1):
            self.assertEqual(replies[i]["uri"], (project / name).resolve().as_uri(), token)

    def test_signature_progress(self):
        src = ("Pair :: union { Pair(i32, bool) }\n"
               "pair :: (x,y) => Pair(x,y);\n"
               "main :: () => (pair(1)(true), Pair(2,false));")
        uri = self.source_text(src).as_uri()
        doc = {"uri": uri, "text": src, "version": 1, "languageId": "eidos"}
        requests = rpc("initialize", {"capabilities": {}}, 0) + rpc(
            "textDocument/didOpen", {"textDocument": doc})
        for i, prefix in enumerate(["pair(", "pair(1)(", "Pair(2,"], 1):
            col = src.splitlines()[2].index(prefix) + len(prefix)
            requests += rpc("textDocument/signatureHelp", {"textDocument": {"uri": uri},
                            "position": {"line": 2, "character": col}}, i)
        raw, _ = self.invoke("lsp", data=requests + rpc("shutdown", number=4) + rpc("exit"))
        messages = [json.loads(body) for body in re.split(r"Content-Length: \d+\r\n\r\n", raw) if body]
        for i, remaining in enumerate((2, 1, 1), 1):
            result = next(x["result"] for x in messages if x.get("id") == i)
            note = result["signatures"][0]["documentation"]
            self.assertTrue(note.startswith(str(remaining)), note)
            self.assertIn("constructor" if i == 3 else "defers the body", note)

    def test_constructor(self):
        data = ("Location :: module { pub Root :: union { Root(Text) } }\n"
                "Project :: module { pub Loaded :: union { Loaded(i32, Array(Text), Option(Location.Root)) } }\n")
        bad = "main :: () -> Project.Loaded { () => Project.Loaded(1) }"
        _, err = self.invoke("check", self.source_text(data + bad), status=1)
        self.assertIn("Array(Text), Option(Location.Root)", err)
        self.assertIn("declared at", err)
        good = 'main :: () { f := Project.Loaded(1); f(["test"], None) }'
        self.invoke("check", self.source_text(data + good))
        path = self.source_text("pair :: (a,b) => trace(a + b);\nmain :: () { f := pair(40); _ := trace(1); f(2) }")
        self.assertEqual(self.invoke("interpret", path)[0], "1\n42\n42\n")

    def test_capabilities(self):
        table, _ = self.invoke("--capabilities")
        self.assertIn("Memory.rawRead8: interpreter scoped storage", table)
        self.assertIn("Cpu.waitForInterrupt: bare metal only", table)
        path = self.source_text("main :: () => unsafe { Cpu.waitForInterrupt() };")
        _, err = self.invoke("interpret", path, status=1)
        self.assertIn("bare-metal target", err)
        self.assertIn("input.eidos:1:", err)
        _, err = self.invoke("build", path, "--standalone", "--no-cache", status=1)
        self.assertIn("bare-metal target", err)
        self.source_text("main :: () => @eval(Memory.withBuffer(1, b => Memory.blockRead8(b, 0)));")
        self.invoke("check", path, status=1)

    def test_static_and_selected_calls(self):
        header = ("stop :: () => unsafe { Cpu.waitForInterrupt() };\n"
                  "relay :: () => stop();\n")
        src = self.source_text(header + 'main :: () { _ := File.writeAllText("side","bad"); relay() }')
        _, err = self.invoke("interpret", src, status=1)
        self.assertIn("input.eidos:1:", err)
        self.assertFalse((self.root / "side").exists())
        branch = "choose :: match { (true) => relay(), (false) => (), }\nmain :: () => choose("
        self.source_text(header + branch + "false);")
        self.assertEqual(self.invoke("interpret", src), ("", ""))
        self.source_text(header + branch + "true);")
        self.assertIn("bare-metal target", self.invoke("interpret", src, status=1)[1])
        self.source_text('extern "C" foreignFn: i32 ->{FFI} i32;\n'
                         'main :: () { _ := File.writeAllText("side","bad"); unsafe { foreignFn(1) } }')
        self.assertIn("foreign calls require native compilation", self.invoke("interpret", src, status=1)[1])
        self.assertFalse((self.root / "side").exists())

    def test_incremental(self):
        # An error must not become the next successful snapshot.
        import threading
        original = "id :: (x) => x;\nmain :: () => id(42);\n"
        path = self.source_text(original)
        with subprocess.Popen([self.compiler, "check", path, "--offline", "--incremental", "--timings"],
                              cwd=self.root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=dict(os.environ, EIDOS_SYSROOT=str(ROOT))) as proc:
            timer = threading.Timer(180, proc.kill)
            timer.start()
            try:
                for source, mode in [(original, "miss"), (original, "unchanged"),
                                     (original.replace("42", "43"), "partial"),
                                     (original.replace("42", "unknown"), "error"),
                                     (original.replace("42", "43"), "unchanged"),
                                     (original.replace("42", "true"), "partial")]:
                    self.source_text(source)
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    reply = json.loads(proc.stdout.readline())
                    self.assertEqual(reply["cache"], mode, reply)
                    fresh = self.invoke("check", path, "--offline", status=reply["status"])
                    self.assertEqual("\n".join(reply["diagnostics"]).strip(), fresh[1].strip())
                    if mode == "partial":
                        self.assertGreater(reply["reusedFunctions"], 0)
            finally:
                proc.stdin.close()
                timer.cancel()
                proc.wait(timeout=10)
            self.assertEqual(proc.returncode, 0)

    def test_incremental_dependencies(self):
        import threading
        # The callers precede leaf so their source ranges stay unchanged.
        src = ("unrelated :: () => 11;\nmain :: () => layer();\n"
               "layer :: () => leaf();\npub leaf :: () -> i32 { () => 42 }\n")
        path = self.source_text(src)
        cache = self.root / "object-cache"
        with subprocess.Popen([self.compiler, "check", path, "--offline", "--incremental"],
                              cwd=self.root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=dict(os.environ, EIDOS_SYSROOT=str(ROOT))) as proc:
            timer = threading.Timer(240, proc.kill)
            timer.start()
            try:
                for text, sig, result, mode in [(src, "i32", "42", "miss"), (src, "i32", "42", "unchanged"),
                                                (src.replace("i32", "bool").replace("42", "true"), "bool", "true", "partial"),
                                                (src, "i32", "42", "partial")]:
                    self.source_text(text)
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    reply = json.loads(proc.stdout.readline())
                    self.assertEqual((reply["status"], reply["cache"], reply["diagnostics"]), (0, mode, []))
                    if mode == "unchanged":
                        total = reply["reusedFunctions"]
                    if mode == "partial":
                        self.assertGreater(reply["reusedFunctions"], 0)
                        self.assertLessEqual(reply["reusedFunctions"], total - 3)
                    self.assertIn("main :: () -> " + sig, self.invoke("infer", path, "--offline")[0])
                    cmd = ["run", path, "--standalone", "--offline"]
                    clean = self.invoke(*cmd, "--no-cache")
                    self.assertEqual(clean, (result + "\n", ""))
                    got, stats = self.invoke(*cmd, "--cache-dir", cache, "--cache-stats")
                    self.assertEqual(got, clean[0])
                    self.assertIn("cache", stats)
                    if mode == "unchanged":
                        files = list(cache.iterdir())
                        self.assertEqual(len(files), 1)
                        files[0].write_bytes(b"corrupt")
                        got, stats = self.invoke(*cmd, "--cache-dir", cache, "--cache-stats")
                        self.assertIn("miss", stats)
                        self.assertEqual(got, clean[0])
            finally:
                timer.cancel()
                proc.stdin.close()
                proc.wait(timeout=10)

    def test_incremental_macro_and_resource(self):
        import threading
        manifest = '[package]\nname="sample"\nversion="1.0.0"\nentry="input.eidos"\n'
        manifest += '[resources]\nlabel="label.txt"\n'
        (self.root / "Eidos.toml").write_text(manifest, encoding="utf8")
        label = self.root / "label.txt"
        macro = ('read :: macro Syntax(Expr) -> Syntax(Expr) { '
                 '(_) => Syntax.text(Syntax.resource("label")) }\n'
                 'pub value :: () -> Text { () => @read(0) }\nmain :: () => value();')
        cases = [(macro, "first", '"first"'), (macro, "second", '"second"'),
                 (macro.replace('"label"', '"missing"'), "second", None),
                 (macro.replace('Syntax.resource("label")', '"fixed"'), "second", '"fixed"'),
                 (macro.replace("() -> Text", "() -> bool"), "second", None),
                 (macro, "third", '"third"')]
        with subprocess.Popen([self.compiler, "check", ".", "--incremental", "--offline"],
                              cwd=self.root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=dict(os.environ, EIDOS_SYSROOT=str(ROOT))) as proc:
            timer = threading.Timer(240, proc.kill)
            timer.start()
            try:
                for source, resource, expected in cases:
                    self.source_text(source)
                    label.write_bytes(resource.encode())
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    reply = json.loads(proc.stdout.readline())
                    self.assertNotEqual(reply["cache"], "unchanged")
                    self.assertEqual(reply["status"], int(expected is None))
                    _, errors = self.invoke("check", ".", "--offline", status=reply["status"])
                    self.assertEqual("\n".join(reply["diagnostics"]).strip(), errors.strip())
                    if expected is not None:
                        self.assertEqual(self.invoke("interpret", ".", "--offline"), (expected + "\n", ""))
            finally:
                proc.stdin.close()
                timer.cancel()
                proc.wait(timeout=10)
            self.assertEqual(proc.returncode, 0)

    def test_table_changes(self):
        import runpy
        tables = runpy.run_path(str(ROOT / "runtime/native_tables.py"))
        inventory, changes = tables["inventory"], tables["changes"]
        layout = "pub sample :: usize ->{IO} u16 { (i) if (i < 2) => Ram.half(unsafe { base() } + 0 + i * 2) }"
        before = inventory(layout, "0100 0200")
        after = inventory(layout, "0100 0001")
        self.assertEqual(list(changes(before, before)), [])
        self.assertEqual(list(changes(before, after)), [dict(table="sample", index=1,
            before="0200", after="0001", old_type="u16", new_type="u16")])
        self.assertEqual(len(list(changes({}, before))), 2)
        self.assertEqual(len(list(changes(after, {}))), 2)
        with self.assertRaises(ValueError):
            inventory(layout, "010002")
        with self.assertRaises(ValueError):
            inventory(layout, "0100020000")
        with self.assertRaises(ValueError):
            inventory(layout + layout, "01000200")
        with self.assertRaises(ValueError):
            inventory(layout.replace("u16", "u32"), "01000200")
        strings = tables["Strings"]()
        self.assertEqual(strings.add("汉"), 3)
        self.assertEqual(strings.add("汉"), 3)
        self.assertEqual(strings.add("x" * 255), 3 * 256 + 255)
        with self.assertRaises(ValueError):
            strings.add("x" * 256)

    def test_guard_order(self):
        src = "main :: () => match { (true) => 42, (false) => trace(0), }(trace(true));"
        self.assertEqual(self.invoke("interpret", self.source_text(src))[0], "true\n42\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    cli, remaining = parser.parse_known_args()
    Maintenance.compiler = cli.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
