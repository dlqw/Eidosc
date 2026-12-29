"""Check the Eidos 1.4 effect rules against an independent finite-set model."""
import argparse
import itertools
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import threading
import unittest

import test_maintenance as suite


MEMBERS = ("Arguments Clock ConsoleRead ConsoleWrite Entropy Environment FileRead FileWrite "
           "Hardware Memory Network Process Shared Sleep Wait").split()
ROOT = suite.ROOT


def expand(bits):
    # Bit 3 stands for the unnameable remainder in an expanded set.
    return bits | 7 if bits & 8 else bits


def canonical(bits):
    return bits & ~7 if bits & 8 else bits


class Effects(unittest.TestCase):
    setUp = suite.Maintenance.setUp
    invoke = suite.Maintenance.invoke
    compiler_fixture = suite.Maintenance.compiler_fixture
    source_text = suite.Maintenance.source_text

    def test_builtin_contracts(self):
        # Private primitives such as rawPrepareEdit do not occur in the API
        # reference. Audit them independently of the names of their wrappers.
        groups = {
            "IO.Arguments": "args",
            "IO.Clock": "Clock.unixMillis Clock.monotonicNanos",
            "IO.ConsoleRead": "Console.readBytes",
            "IO.ConsoleWrite": "trace print println Console.writeBytes Console.errorBytes",
            "IO.Entropy": "Random.systemSeed",
            "IO.Environment": "Env.get Directory.current",
            "IO.FileRead": ("Directory.readNames File.canonicalPath File.identity File.rawMetadata "
                            "File.rawSymlinkMetadata File.tryReadText File.tryReadBytes File.readText File.readBytes"),
            "IO.FileRead, ..e": "File.tryWithRead File.tryFoldBytes File.withRead File.foldBytes",
            "IO.FileRead, IO.FileWrite": "File.rawPrepareEdit",
            "IO.FileWrite": ("Directory.create Directory.removeEmpty File.remove File.sync File.rawReplace "
                             "File.rawPublish File.tryWriteText File.tryWriteBytes File.writeText File.writeBytes"),
            "IO.FileWrite, ..e": ("File.tryWithWrite File.tryWithCreate File.tryWithLock "
                                  "File.withWrite File.withCreate"),
            "IO.FileWrite, IO.Process": "Process.invokeOutput Process.invokeCapture",
            "IO.Hardware": ("Cpu.spinHint Cpu.memoryBarrier Cpu.disableInterrupts Cpu.enableInterrupts "
                            "Cpu.waitForInterrupt Mmio.read8 Mmio.read16 Mmio.read32 Mmio.read64 "
                            "Mmio.write8 Mmio.write16 Mmio.write32 Mmio.write64 IoPort.read8 IoPort.read16 "
                            "IoPort.read32 IoPort.write8 IoPort.write16 IoPort.write32"),
            "IO.Memory": ("Memory.rawRead8 Memory.rawReserve Memory.rawRelease Memory.rawWrite8 "
                          "Memory.rawRead16 Memory.rawWrite16 Memory.rawRead32 Memory.rawWrite32 "
                          "Memory.rawRead64 Memory.rawWrite64"),
            "IO.Network": "Net.request",
            "IO.Process": "Process.invoke Process.invokeTool Process.id",
            "IO.Shared": "Async.create Async.change Async.word",
            "IO.Shared, IO.Wait": "Async.park",
            "IO.Sleep": "Thread.sleepMillis",
            "IO.Wait": "Async.pause",
        }
        expected = {name: [row] for row, names in groups.items() for name in names.split()}
        expected["Async.fork"] = ["IO", "IO", "IO"]
        actual = {}
        for line in (ROOT / "src/builtins.txt").read_text(encoding="utf8").splitlines():
            rows = [s for s in re.findall(r"->\{([^}]+)\}", line) if re.search(r"\bIO\b", s)]
            if rows:
                name = line.split(":", 1)[0]
                self.assertNotIn(name, actual)
                actual[name] = rows
        self.assertEqual(actual, expected)

    def test_library_format(self):
        for path in sorted((ROOT / "stdlib").glob("*.eidos")):
            text = path.read_text(encoding="utf8")
            if "IO." not in text:
                continue
            with self.subTest(path=path):
                formatted, _ = self.invoke("fmt", self.source_text(text), "--stdout")
                self.assertEqual(re.findall(r"\bIO\.\w+", formatted), re.findall(r"\bIO\.\w+", text))
                self.assertEqual(self.invoke("fmt", self.source_text(formatted), "--stdout")[0], formatted)

    def test_published_effects(self):
        def signatures(file):
            text = (ROOT / file).read_text(encoding="utf8")
            return dict(re.findall(r"^([\w.]+) :: (.*->\{IO[^\n]+)$", text, re.M))

        entries = signatures("docs/api.md")
        self.assertEqual(entries, signatures("docs/en/api.md"))
        self.assertEqual(set(re.findall(r"IO\.(\w+)", " ".join(entries.values()))), set(MEMBERS))
        self.source_text("main :: () => 42;")
        for name, expected in entries.items():
            with self.subTest(name=name):
                actual, _ = self.invoke("type", self.source, "--entry", name, "--offline")
                self.assertEqual(actual.strip(), expected)

    def test_solver(self):
        self.compiler_fixture("effect_rows.eidos")
        out, err = self.invoke("run", self.root, "--locked", "--offline", "--standalone",
                               "--no-cache", timeout=600)
        self.assertFalse(err)
        pairs, tails, opaque = json.loads(out)
        self.assertEqual(len(pairs), 128 ** 2)
        for code, result in enumerate(pairs):
            a, b = code % 128, code // 128
            self.assertEqual(result % 128, canonical(a | b), (a, b))
            self.assertEqual(result >= 128, expand(a) & ~expand(b) == 0, (a, b))
        for domain, answers in [(range(8), tails), ([0, 1, 2, 3, 8], opaque)]:
            bases = [0] if domain == range(8) else domain
            constraints = list(itertools.product(domain, domain, bases, domain))
            self.assertEqual(len(answers), len(constraints))
            for case, answer in zip(constraints, answers):
                right, left, base, demand = map(expand, case)
                valid = {(a, b) for a, b in itertools.product(domain, repeat=2)
                         if not expand(a) & ~left and not expand(b) & ~right
                         and not demand & ~(base | expand(a) | expand(b))}
                if not valid:
                    self.assertEqual(answer, -1, case)
                    continue
                picked = answer % 128, answer // 128
                self.assertIn(picked, valid, case)
                a, b = map(expand, picked)
                self.assertFalse(any(not expand(x) & ~a and not expand(y) & ~b
                                     for x, y in valid - {picked}), (case, picked))

    def reject(self, code, source, *messages):
        _, error = self.invoke("check", self.source_text(source), "--offline", status=1)
        for fragment in ("[" + code + "]", *messages):
            self.assertIn(fragment, error)
        return error

    def infer(self, source):
        return self.invoke("infer", self.source_text(source), "--offline")[0]

    def test_grammar_and_format(self):
        src = ("f :: () ->{ IO . Clock, IO.ConsoleWrite, IO.Clock } () { () => println(1) }\n"
               "g :: () ->{ IO.Clock, IO } () { () => f() }\n"
               "h :: (a ->{e} b) -> a ->{IO.Clock, IO, ..e} b { (op,x) => op(x) }\n"
               "main :: () => f();\n")
        types = self.infer(src)
        self.assertIn("f :: () ->{IO.Clock, IO.ConsoleWrite} ()", types)
        self.assertIn("g :: () ->{IO} ()", types)
        self.assertRegex(types, r"h :: .*->\{IO, \.\.\w+\} b")
        self.invoke("fmt", self.source)
        first = self.source.read_bytes()
        self.assertIn(b"IO.Clock", first)
        self.invoke("fmt", self.source)
        self.assertEqual(self.source.read_bytes(), first)
        self.assertEqual(self.invoke("infer", self.source, "--offline")[0], types)
        for row in ("Other.Clock", "IO.File.Read", "..e, IO.Clock", "IO.Netwrok", "IO.clock"):
            with self.subTest(row=row):
                error = self.reject("E304", f"main :: () ->{{{row}}} () {{ () => () }}")
                if row == "IO.Netwrok":
                    self.assertIn("Did you mean IO.Network?", error)
                    self.assertIn("^~~~~~~", error)
        for row in ("", "IO.", "IO..Clock"):
            self.invoke("check", self.source_text(f"main :: () ->{{{row}}} () {{ () => () }}"), status=1)
        self.infer("IO :: module { pub test :: () -> i32 { () => 1 } }\nmain :: () => IO.test();")

    def test_complete_order(self):
        all_members = ", ".join("IO." + x for x in MEMBERS)
        broad = "op :: () ->{IO} () { () => println(42) }\n"
        self.reject("E304", broad + f"main :: () ->{{{all_members}}} () {{ () => op() }}",
                    "public IO signature")
        for name in MEMBERS:
            label = "IO." + name
            source = f"op :: () ->{{{label}}} () {{ () => () }}\n"
            with self.subTest(label=label):
                self.infer(source + "wide :: () ->{IO} () { () => op() }\n"
                           f"main :: () ->{{{label}}} () {{ () => op() }}")
                for cap in ("", "{" + name + "}", "{IO.Sleep}" if name == "Network" else "{IO.Network}"):
                    self.reject("E304", source + "main :: () ->" + cap + " () { () => op() }", label)
        for label in ("Network", "Build", "FFI"):
            self.reject("E304", f"op :: () ->{{{label}}} () {{ () => () }}\n"
                        "main :: () ->{IO} () { () => op() }", label)

    def test_higher_order(self):
        example = (ROOT / "tests/fixtures/effect_union.eidos").read_text(encoding="utf8")
        precise = example.replace("->{IO}", "->{IO.ConsoleWrite}")
        self.assertEqual(self.invoke("interpret", self.source_text(precise))[0],
                         "42\n43\n44\n45\n46\n47\n49\n50\n(42, 43, 44, 45, 46, 47, 49, 49, 50)\n")
        self.reject("E304", precise.replace("IO.ConsoleWrite", "IO.FileRead"))
        ranked = (ROOT / "tests/fixtures/ranked_effects.eidos").read_text(encoding="utf8")
        self.infer(ranked.replace("->{IO}", "->{IO.ConsoleWrite}"))
        self.reject("E303", "leak :: (a ->{e} b) -> a ->{e} b { "
                    "(f,x) => { println(1); f(x) } }\nmain :: () => leak(x => x, 1);",
                    "{IO.ConsoleWrite, ..e}")
        constrained = ("Box :: union(a) { Box(a) }\nwrap :: (f) => Box(f);\n"
                       "expect :: Box(Text ->{IO} ()) -> () { (_) => () }\n"
                       "broad :: Text ->{IO} () { (s) => println(s) }\n")
        self.infer(constrained + "main :: () { expect(wrap(println)); expect(wrap(broad)); }")
        self.infer(constrained + "main :: () { x := wrap(broad); expect(x); }")
        self.reject("E304", constrained + "main :: () { x := wrap(println); expect(x); }",
                    "incompatible effect rows")
        self.reject("E304", constrained + 'main :: () ->{IO.ConsoleWrite} () { () => broad("x") }',
                    "public IO signature")
        self.infer("Output :: alias Text ->{IO.ConsoleWrite} ();\n"
                   "loop :: i32 -> Output { (0) => println, (x) => loop(x - 1), }\n"
                   'main :: () ->{IO.ConsoleWrite} () { () => loop(2, "ok") }')
        partial = self.infer("stage :: i32 ->{IO.Clock} i32 ->{IO.ConsoleWrite} i32 "
                             "{ (x) => { _ := Clock.unixMillis(); y => trace(x + y) } }\n"
                             "main :: () => stage(1);")
        self.assertIn("main :: () ->{IO.Clock} i32 ->{IO.ConsoleWrite} i32", partial)

    def test_local_effect_annotation(self):
        prefix = ("Box :: union(a) { Box(a) }\n"
                  "wrap :: (f) => Box(f);\n"
                  "expect :: Box(Text ->{IO} ()) -> () { (_) => () }\n"
                  "narrow :: Box(Text ->{IO.ConsoleWrite} ()) -> () { (_) => () }\n"
                  "broad :: Text ->{IO} () { (s) => println(s) }\n")
        suggestion = "x: Box(Text ->{IO} ()) = ..."
        source = prefix + "main :: () { x := wrap(println); expect(x); }"
        self.reject("E304", source, "incompatible effect rows", suggestion, "input.eidos:6:14")
        annotated = source.replace("x :=", "x: Box(Text ->{IO} ()) =")
        self.infer(annotated)
        # Related spans point to the declaration in both byte and UTF-16 clients.
        text = source.replace("x :=", '_ := "汉🙂"; x :=')
        path = self.source_text(text)
        output, _ = self.invoke("check", path, "--offline", "--json", status=1)
        note = json.loads(output)["diagnostics"][0]["related"][0]
        byte = text.encode().index(b"x :=")
        self.assertEqual((note["startByte"], note["endByte"]), (byte, byte + 1))
        self.assertIn(suggestion, note["message"])
        messages = self.session(path, text)
        issues = next(m["params"]["diagnostics"] for m in messages
                      if m.get("method") == "textDocument/publishDiagnostics")
        info = issues[0]["relatedInformation"][0]
        column = len(text.splitlines()[-1].split("x :=")[0].encode("utf-16-le")) // 2
        self.assertEqual(info["location"]["range"]["start"], {"line": 5, "character": column})
        self.assertIn(suggestion, info["message"])
        # An annotation cannot narrow a function's effects or override an
        # explicit binding type. Keep the ordinary error for those inputs.
        for body in ["x := wrap(broad); narrow(x);",
                     "x: Box(Text ->{IO.ConsoleWrite} ()) = wrap(println); expect(x);",
                     "x := wrap(println); x: Box(Text ->{IO.ConsoleWrite} ()) = wrap(println); expect(x);"]:
            with self.subTest(body=body):
                error = self.reject("E304", prefix + "main :: () { " + body + " }")
                self.assertNotIn("callback effects were fixed", error)

    def test_restrictions(self):
        for expr in ["map(trace, [1])", "Parallel.join(fn() { trace(1) }, fn() { 0 })",
                     "@eval(trace(1))", 'buildArray(b => { println("a"); push(b, 1) })']:
            self.reject("E304", "main :: () => " + expr + ";", "IO.ConsoleWrite")
        self.reject("E304", "f :: match { (x) if (trace(true)) => x, (_) => 0, }\nmain :: () => f(1);")
        self.reject("E304", "bad :: macro Syntax(Expr) -> Syntax(Expr) { (x) => trace(x) }\n"
                    "main :: () => 42;")
        self.reject("E402", "main :: () -> Array(i32) { () => buildArray(b => { "
                    "saved := b; push(saved, 1) }) }")
        ext = 'extern "C" ext: i32 ->{FFI} i32;\n'
        self.reject("E401", ext + "main :: () => ext(1);")
        self.reject("E304", ext + "main :: () ->{IO} i32 { () => unsafe { ext(1) } }", "FFI")

    def test_callback_and_protocol(self):
        protocol = ("Printer :: protocol(a: Type) { log: a ->{IO.ConsoleWrite} (); }\n"
                    "impl Printer(i32) { log :: (n) => println(n); }\n")
        self.reject("E304", protocol + "main :: () -> () { () => log(42) }", "declared here: log")
        self.reject("E304", protocol.replace("IO.ConsoleWrite", "IO.FileRead") +
                    "main :: () => log(42);", "IO.ConsoleWrite", "IO.FileRead")
        capture = ("main :: () ->{IO.FileRead} Result(File.Error, Text) { () => "
                   'File.tryWithRead("p", h => { println("audit"); File.tryReadText(h) }) }')
        self.reject("E304", capture, "File.tryWithRead -> callback -> println")
        self.reject("E402", 'main :: () => File.tryWithRead("p", h => Ok(h));')
        registered = self.infer("main :: () => Callback.withRegistered(trace, k => Callback.invoke(k, 42));")
        self.assertIn("main :: () ->{FFI, IO.ConsoleWrite} Option(Option(i32))", registered)
        recursive = ("loop :: i32 ->{IO.ConsoleWrite} () { (0) => println(0), (x) => loop(x-1), }\n"
                     "main :: () -> () { () => loop(1) }")
        self.reject("E304", recursive, "loop -> println")
        short = ("deep :: (i) => println(i);\naudit :: (x) => { deep(x); println(x); };\n"
                 "main :: () -> () { () => audit(1) }")
        self.reject("E304", short, "audit -> println")

    def test_quantified_backend(self):
        # A producer has a narrow row while its consumer requests a rank-2
        # function with a broader one. Instantiate the producer before widening.
        sample = ROOT / "tests/fixtures/ranked_effects.eidos"
        expected = "true\n42\n(11, 42, 42, 11, 42, ([42], Some(true)))\n"
        self.assertEqual(self.invoke("run", sample, "--offline", "--no-cache", "--standalone")[0],
                         expected)
        if shutil.which(os.getenv("RUSTC", "rustc")):
            self.assertEqual(self.invoke("run", sample, "--offline", "--backend", "rust")[0], expected)

    def test_wrappers(self):
        expected = {
            'File.tryWithRead("p", _ => Ok(trace(42)))': "IO.ConsoleWrite, IO.FileRead",
            'File.withByteReader("p", _ => Ok(1))': "IO.FileRead, IO.Shared, IO.Sleep",
            'File.withByteWriter("p", true, _ => Ok(1))': "IO.FileWrite, IO.Shared, IO.Sleep",
            'File.withExclusive("p", fn() { println(42) })': "IO.ConsoleWrite, IO.FileWrite",
            'Net.withTcp("h", 42, 1, _ => Ok(1))': "IO.Network",
            'Net.withTcpService("h", 42, 1, _ => Ok(1))': "IO.Network, IO.Shared, IO.Sleep",
            'Process.runToFile("p", [], "log")': "IO.FileWrite, IO.Process",
            'Async.waitForChange(Async.condition(), 0, 0)': "IO.Clock, IO.Shared, IO.Wait",
            'Memory.withBuffer(1, _ => trace(1))': "IO.ConsoleWrite, IO.Memory",
            'Random.fromSystem()': "IO.Entropy",
            'Clock.monotonicNanos()': "IO.Clock",
            'mapEffect(trace, [1])': "IO.ConsoleWrite",
            'unsafe { Callback.register(println) }': "FFI",
        }
        for expr, labels in expected.items():
            with self.subTest(expr=expr):
                inferred = self.infer("main :: () => " + expr + ";")
                self.assertIn(f"main :: () ->{{{labels}}} ", inferred)
                if "Callback" in expr:
                    self.assertIn("Callback(a ->{IO.ConsoleWrite} ())", inferred)
        self.assertIn("main :: () -> Random.State", self.infer("main :: () => Random.seed(1);"))
        results = {
            'Process.runToFile("p", [], "log")': "Result(System.Error, Process.Exit)",
            'File.withByteReader("p", _ => Ok(1))': "Result(File.Error, i32)",
            'File.withByteWriter("p", true, _ => Ok(1))': "Result(File.Error, i32)",
            'Net.withTcpService("h", 42, 1, _ => Ok(1))': "Result(Net.Error, i32)",
            'Async.waitForChange(Async.condition(), 0, 0)': "Result(Async.Error, ())",
        }
        for expr, result in results.items():
            required = expected[expr].split(", ")
            for omitted in required:
                with self.subTest(expr=expr, omitted=omitted):
                    labels = ", ".join(x for x in required if x != omitted)
                    self.reject("E304", f"main :: () ->{{{labels}}} {result} {{ () => {expr} }}", omitted)

    def test_scoped_slots(self):
        update = "Async.withSlot(1, s => Async.modifySlot(s, x => (x + 1, x)))"
        self.assertIn("main :: () ->{IO.Shared} Result(Async.Error, i32)",
                      self.infer("main :: () => " + update + ";"))
        self.assertIn("main :: () ->{IO.ConsoleWrite, IO.Shared} bool",
                      self.infer("main :: () => Async.withSlot(1, s => trace(Async.closeSlot(s)));"))
        self.reject("E304", "main :: () -> Result(Async.Error, i32) { () => " + update + " }",
                    "IO.Shared")
        self.reject("E304", "main :: () => Async.withSlot(1, s => "
                    "Async.modifySlot(s, x => (x, println(x))));", "IO.ConsoleWrite")
        self.reject("E401", "main :: () => Async.withSlot(1, s => "
                    "match (s) { (Async.Slot(cell)) => cell });", "private representation of Async.Slot")
        self.reject("E401", "main :: () => Async.Slot(Async.mutex(Some(1)));",
                    "private representation of Async.Slot")

    def test_diagnostics(self):
        src = ('audit :: (x) => println(x);\n'
               'main :: () -> () { () => { _ := "汉🙂"; audit(42); audit(43); } }')
        message = self.reject("E304", src, "audit -> println")
        self.assertIn(f":2:{src.splitlines()[1].index('audit')+1} [E304]", message)
        macro = ("log :: macro Syntax(Expr) -> Syntax(Expr) { (x) => quote { trace($x) } }\n"
                 "main :: () -> i32 { () => @log(42) }")
        self.reject("E304", macro, ":2:27", "IO.ConsoleWrite")
        both = ('f :: () { println("yes"); Clock.unixMillis() }\n'
                'main :: () -> Option(i64) { () => f() }')
        self.reject("E304", both, "{IO.Clock, IO.ConsoleWrite}", "f -> Clock.unixMillis", "f -> println")
        deep = "f0 :: (x) => println(x);\n" + "".join(
            f"f{i} :: (x) => f{i - 1}(x);\n" for i in range(1, 10))
        self.reject("E304", deep + "main :: () -> () { () => f9(1) }", "3 edges omitted")
        self.reject("E304", "main :: () -> Array(i32) { () => mapEffect(trace, [1]) }",
                    "mapEffect -> trace")

    def test_backends(self):
        sample = ROOT / "tests/fixtures/effects_14.eidos"
        output = '"ready"\n"event"\n2\n3\n[2, 3]\n'
        self.assertEqual(self.invoke("interpret", sample, "--offline"), (output, ""))
        self.assertEqual(self.invoke("run", sample, "--offline", "--standalone", "--no-cache")[0], output)
        if shutil.which(os.getenv("RUSTC", "rustc")):
            self.assertEqual(self.invoke("run", sample, "--offline", "--backend", "rust")[0], output)

    def session(self, path, text, *requests, links=True):
        doc = {"uri": path.as_uri(), "text": text, "languageId": "eidos", "version": 1}
        options = {"textDocument": {"publishDiagnostics": {"relatedInformation": links}}}
        data = suite.rpc("initialize", {"capabilities": options}, 0)
        data += suite.rpc("textDocument/didOpen", {"textDocument": doc})
        for method, params, number in requests:
            data += suite.rpc("textDocument/" + method, params, number)
        data += suite.rpc("shutdown", number=99) + suite.rpc("exit")
        raw, _ = self.invoke("lsp", data=data)
        return [json.loads(body) for body in re.split(r"Content-Length: \d+\r\n\r\n", raw) if body]

    def test_lsp(self):
        text = ('audit :: (x) => println(x);\n'
                'main :: () -> () { () => { _ := "汉🙂"; audit(42); } }')
        path = self.source_text(text)
        change = {"textDocument": {"uri": path.as_uri(), "version": 2},
                  "contentChanges": [{"text": text.replace("println(x)", "()")}]}
        messages = self.session(path, text, ("didChange", change, None))
        published = [m["params"]["diagnostics"] for m in messages
                     if m.get("method") == "textDocument/publishDiagnostics"]
        self.assertEqual(published[-1], [])
        issue = published[0][0]
        self.assertEqual(issue["code"], "E304")
        column = len(text.splitlines()[1].split("audit")[0].encode("utf-16-le")) // 2
        self.assertEqual(issue["range"], {"start": {"line": 1, "character": column},
                                          "end": {"line": 1, "character": column + 9}})
        related = issue["relatedInformation"]
        self.assertTrue(any("println" in n["message"] and
                            n["location"]["range"]["start"]["line"] == 0 for n in related), related)
        self.assertTrue(any("declared here" in n["message"] for n in related), related)
        self.assertNotIn("relatedInformation", json.dumps(self.session(path, text, links=False)))

    def test_editor_signatures(self):
        text = "main :: () => println(42);"
        path = self.source_text(text)

        def query(token):
            return {"textDocument": {"uri": path.as_uri()},
                    "position": {"line": 0, "character": text.index(token)}}

        replies = self.session(path, text, ("signatureHelp", query("42"), 1), ("hover", query("println"), 2))
        results = {m["id"]: m["result"] for m in replies if m.get("id") in (1, 2)}
        expected = "println :: a ->{IO.ConsoleWrite} ()"
        self.assertEqual(results[1]["signatures"][0]["label"], expected)
        self.assertEqual(results[2]["contents"]["value"], expected)

    def test_member_completion(self):
        for prefix in ("IO.", "IO.C", "IO . "):
            before = "main :: () ->{" + prefix
            text = before + "} () { () => () }"
            path = self.source_text(text)
            at = {"textDocument": {"uri": path.as_uri()},
                  "position": {"line": 0, "character": len(before)}}
            messages = self.session(path, text, ("completion", at, 1))
            reply = next(m for m in messages if m.get("id") == 1)
            self.assertEqual(sorted(x["label"] for x in reply["result"]),
                             sorted(n for n in MEMBERS if not prefix.endswith("C") or n.startswith("C")))
        text = "main :: () ->{IO.Netwrok} () { () => () }"
        path = self.source_text(text)
        pos = {"line": 0, "character": text.index("Netwrok") + 1}
        request = {"textDocument": {"uri": path.as_uri()}, "range": {"start": pos, "end": pos},
                   "context": {"diagnostics": []}}
        replies = self.session(path, text, ("codeAction", request, 1))
        reply = next(m for m in replies if m.get("id") == 1)
        self.assertIn("Use IO.Network", json.dumps(reply))

    def test_modules(self):
        (self.root / "Eidos.toml").write_text(
            '[package]\nname = "demo"\nversion = "0.1.0"\nentry = "input.eidos"\n'
            '[modules]\nAudit = "audit.eidos"\n', encoding="utf8")
        other = self.root / "audit.eidos"
        other.write_text("pub log :: i32 ->{IO.ConsoleWrite} () { (n) => println(n) }", encoding="utf8")
        source = "main :: () -> () { () => Audit.log(42) }"
        path = self.source_text(source)
        _, err = self.invoke("check", self.root, "--offline", status=1)
        self.assertIn("Audit.log -> println", err)
        self.assertIn("audit.eidos:1:", err)
        reports = self.session(path, source)
        issues = [item for m in reports if m.get("method") == "textDocument/publishDiagnostics"
                  for item in m["params"]["diagnostics"]]
        self.assertTrue(any(n["location"]["uri"].endswith("audit.eidos") for n in
                            issues[0]["relatedInformation"]), issues)

    def test_incremental(self):
        sdk = self.root / "sdk"
        shutil.copytree(ROOT / "stdlib", sdk / "stdlib")
        (sdk / "src").mkdir()
        for name in ("prelude.eidos", "builtins.txt"):
            shutil.copyfile(ROOT / "src" / name, sdk / "src" / name)
        path = self.source_text("main :: () -> i32 { () => trace(42) }")
        table = sdk / "src/builtins.txt"
        original = table.read_bytes()
        env = dict(os.environ, EIDOS_SYSROOT=str(sdk))
        args = [self.compiler, "check", path, "--offline"]
        with subprocess.Popen([*args, "--incremental"], cwd=self.root, env=env,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            timer = threading.Timer(180, proc.kill)
            timer.start()
            try:
                for label, expression, status in [
                        (b"IO.ConsoleWrite", "trace(42)", 1),
                        (b"IO.ConsoleWrite", "42", 0),
                        (b"IO.ConsoleWrite", "trace(42)", 1),
                        (b"IO", "trace(42)", 1),
                        (b"IO.ConsoleWrite", "42", 0)]:
                    table.write_bytes(original.replace(b"IO.ConsoleWrite", label, 1))
                    self.source_text("main :: () -> i32 { () => " + expression + " }")
                    proc.stdin.write(b"\n")
                    proc.stdin.flush()
                    result = json.loads(proc.stdout.readline())
                    fresh = subprocess.run(args, capture_output=True, cwd=self.root, env=env, timeout=60)
                    self.assertEqual((result["status"], fresh.returncode), (status, status))
                    self.assertEqual("\n".join(result["diagnostics"]).strip(), fresh.stderr.decode().strip())
                    if label == b"IO":
                        self.assertIn("matching Eidos SDK", fresh.stderr.decode())
            finally:
                proc.stdin.close()
                timer.cancel()
                proc.wait(timeout=10)

    def test_artifact_key(self):
        sdk = self.root / "root"
        shutil.copytree(ROOT / "stdlib", sdk / "stdlib")
        (sdk / "src").mkdir()
        for name in ("prelude.eidos", "builtins.txt"):
            shutil.copyfile(ROOT / "src" / name, sdk / "src" / name)
        table = sdk / "src/builtins.txt"
        shutil.copytree(ROOT / "src/llvm", sdk / "src/llvm")
        src = self.source_text("main :: () => 42;\n")
        cache = self.root / "cache"
        cmd = [self.compiler, "build", src, "--offline", "--standalone", "--cache-dir", cache,
               "--cache-stats", "-o", self.root / "probe.exe"]
        for i, count in enumerate((1, 1, 2)):
            if i == 1:
                self.source_text("// Different position\nmain :: () => 42;\n")
            if i == 2:
                table.write_bytes(table.read_bytes().replace(b"print: a ->{IO.ConsoleWrite}",
                                                            b"print: a ->{IO}"))
            result = subprocess.run(cmd, cwd=self.root, capture_output=True, timeout=180,
                                    env=dict(os.environ, EIDOS_SYSROOT=str(sdk)))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(len(list(cache.rglob("*.artifact"))), count, result.stderr)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    args, remaining = parser.parse_known_args()
    Effects.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
