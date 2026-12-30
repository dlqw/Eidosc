"""Exercise formatting through the stdio language server, including unsaved documents."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import threading
import unittest

from test_maintenance import rpc


ROOT = Path(__file__).resolve().parents[2]
UNTITLED = "untitled:Untitled-1"
TARGET_SOURCE = "pub target :: i32 -> i32 { (x) => x }\n"


def semantic_project(root, dependency="dep.eidos"):
    (root / "Eidos.toml").write_text(
        '[package]\nname="views"\nversion="0.1.0"\nentry="main.eidos"\n'
        f'[modules]\nDep="{dependency}"\n', encoding="utf8")
    path = root / "main.eidos"
    src = "main :: () => Dep.target(7);\n"
    path.write_bytes(src.encode())
    return {"uri": path.resolve().as_uri()}, src


def units(text):
    return len(text.encode("utf-16-le")) // 2


def span(row, start, end_row, end):
    return {"start": {"line": row, "character": start},
            "end": {"line": end_row, "character": end}}


def opened(text, uri=UNTITLED):
    return rpc("textDocument/didOpen", {"textDocument": {
        "uri": uri, "version": 1, "text": text, "languageId": "eidos"}})


def change(version, text, region=None):
    edit = {"text": text}
    if region is not None:
        edit["range"] = region
    return rpc("textDocument/didChange", {"textDocument": {"uri": UNTITLED, "version": version},
                                          "contentChanges": [edit]})


def format_request(number, region=None, uri=UNTITLED, **config):
    options = {"tabSize": 8, "insertSpaces": True}
    if config:
        options["eidos"] = config
    args = {"textDocument": {"uri": uri}, "options": options}
    if region is not None:
        args["range"] = region
    return rpc("textDocument/" + ("rangeFormatting" if region else "formatting"), args, number)


def typed(number, line, column, ch, **config):
    return rpc("textDocument/onTypeFormatting", {
        "textDocument": {"uri": UNTITLED}, "position": {"line": line, "character": column},
        "ch": ch, "options": {"tabSize": 4, "insertSpaces": True, "eidos": config},
    }, number)


class LspFormat(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="eidos language server ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        LOCALAPPDATA=folder.name, XDG_CACHE_HOME=folder.name)

    def session(self, *requests, service=False):
        params = {"capabilities": {}, "initializationOptions": {"compilerService": service}}
        data = rpc("initialize", params, 0) + b"".join(requests)
        data += rpc("shutdown", number=99) + rpc("exit")
        proc = subprocess.run([self.compiler, "lsp"], input=data, cwd=self.root,
                              env=self.env, capture_output=True, timeout=60)
        self.assertEqual(proc.returncode, 0, (proc.stdout, proc.stderr))
        messages = [json.loads(m) for m in re.split(rb"Content-Length: \d+\r\n\r\n", proc.stdout) if m]
        replies = {m["id"]: m for m in messages if "id" in m}
        providers = replies[0]["result"]["capabilities"]
        self.assertTrue(providers["documentFormattingProvider"])
        self.assertTrue(providers["documentRangeFormattingProvider"])
        triggers = providers["documentOnTypeFormattingProvider"]
        self.assertEqual({triggers["firstTriggerCharacter"], *triggers["moreTriggerCharacter"]}, {";", "}"})
        return replies

    def apply(self, text, reply, region=None):
        lines = text.splitlines(keepends=True)
        if not lines or text.endswith(("\n", "\r")):
            lines.append("")

        def offset(point):
            row, col = point["line"], point["character"]
            self.assertLess(row, len(lines))
            line = lines[row].rstrip("\r\n")
            self.assertLessEqual(col, units(line))
            prefix = line.encode("utf-16-le")[:col * 2].decode("utf-16-le")
            return sum(map(len, lines[:row])) + len(prefix)

        lower, upper = (offset(region["start"]), offset(region["end"])) if region else (0, len(text))
        chunks, cursor = [], 0
        for edit in reply["result"]:
            start, end = offset(edit["range"]["start"]), offset(edit["range"]["end"])
            self.assertLessEqual(max(lower, cursor), start)
            self.assertLessEqual(start, end)
            self.assertLessEqual(end, upper)
            self.assertNotEqual(text[start:end], edit["newText"])
            chunks.extend([text[cursor:start], edit["newText"]])
            cursor = end
        return "".join(chunks) + text[cursor:]

    def test_selected_lines_and_crlf(self):
        text = 'main::(){\r\n x:=1;\r\nname:="🎵";\r\n (x,name)\r\n}\r\n'
        region = span(1, 0, 3, 0)
        full = 'main :: () {\r\n    x := 1;\r\n    name := "🎵";\r\n    (x, name)\r\n}\r\n'
        replies = self.session(opened(text), format_request(1, region, align=False),
                               format_request(2, align=False), change(2, full),
                               format_request(3, align=False), format_request(4, region, align=False))
        self.assertEqual(self.apply(text, replies[1], region),
                         'main::(){\r\n    x := 1;\r\n    name := "🎵";\r\n (x,name)\r\n}\r\n')
        self.assertEqual(self.apply(text, replies[2]), full)
        self.assertEqual(replies[3]["result"], [])
        self.assertEqual(replies[4]["result"], [])

    def test_cli_parity_with_comments_and_wrapping(self):
        text = ('main::(){\r\n'
                'a:="🎵 // here"; // 歌词\r\n'
                'longer:=f"{a} := 🎵"; // 原文\r\n'
                'pair:=(a,longer,"12345678901234567890","12345678901234567890");\r\n'
                'pair\r\n}\r\n')
        path = self.root / "compare.eidos"
        path.write_bytes(text.encode())
        proc = subprocess.run([self.compiler, "fmt", path, "--stdout", "--offline", "--line-width", "40",
                               "--indent-width", "3", "--max-padding", "5"], cwd=self.root,
                              env=self.env, capture_output=True, timeout=60)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        expected = proc.stdout.decode().replace("\r\n", "\n").replace("\n", "\r\n")
        settings = dict(lineWidth=40, indentWidth=3, maxPadding=5)
        region = span(3, 0, 4, 0)
        replies = self.session(opened(text), format_request(1, **settings),
                               format_request(2, region, **settings), change(2, expected),
                               format_request(3, **settings))
        self.assertEqual(self.apply(text, replies[1]), expected)
        self.assertIn('f"{a} := 🎵"', expected)
        self.assertRegex(expected, r"   pair +:= \(\r\n")
        start, end = expected.index("   pair "), expected.index("\r\n   pair\r\n")
        partial = text[:text.index("pair:=")] + expected[start:end] + "\r\npair\r\n}\r\n"
        self.assertEqual(self.apply(text, replies[2], region), partial)
        self.assertEqual(replies[3]["result"], [])

    def test_utf16_columns_and_incremental_changes(self):
        prefix = 'main::(){ ("🎧",'
        text = prefix + "1+2) }"
        start = units(prefix)
        region = span(0, start, 0, start + 3)
        inside_emoji = start - 3
        replies = self.session(opened(text), format_request(1, region),
                               format_request(2, span(0, inside_emoji, 0, start)),
                               format_request(3, span(0, start, 0, 1)),
                               format_request(4, span(0, 0, 1, 0)),
                               change(2, "1 + 2", region), change(1, text),
                               format_request(5, span(0, start, 0, start + 5)))
        self.assertEqual(self.apply(text, replies[1], region), prefix + "1 + 2) }")
        self.assertEqual(replies[1]["result"], [
            {"range": span(0, start + 1, 0, start + 2), "newText": " + "}])
        for number in (2, 3, 4):
            self.assertEqual(replies[number]["error"]["code"], -32602)
        self.assertEqual(replies[5]["result"], [])

    def test_unsaved_no_newline_and_invalid_code(self):
        text = "main::()=>1+2;"
        region = span(0, 0, 0, len(text))
        replies = self.session(opened(text), format_request(1, region), format_request(2),
                               change(2, "main :: () {"), format_request(3),
                               format_request(4, span(0, 0, 0, 10)),
                               rpc("textDocument/didClose", {"textDocument": {"uri": UNTITLED}}),
                               format_request(5))
        self.assertEqual(self.apply(text, replies[1], region), "main :: () => 1 + 2;")
        self.assertEqual(self.apply(text, replies[2]), "main :: () => 1 + 2;\n")
        self.assertEqual(replies[3]["result"], [])
        self.assertEqual(replies[4]["result"], [])
        self.assertEqual(replies[5]["error"]["code"], -32602)

    def test_complete_declarations_next_to_invalid_code(self):
        body = 'main::(){\nfoo:=1;\nlonger:=2;\nfoo+longer\n}\n'
        cases = [
            ('', 'unfinished :: () {\n'),
            ('', '\nunfinished :: () {\n'),
            ('before :: () {\n', ''),
            ('broken :: () => ;\n', ''),
            ('bad :: () => "unterminated\n\n', ''),
            ('head :: () => "🎵";\n\n', 'bad :: () => "unterminated\n'),
        ]
        for prefix, suffix in cases:
            with self.subTest(prefix=prefix, suffix=suffix):
                text = prefix + body + suffix
                row = prefix.count('\n') + 1
                selection = span(row, 0, row + 1, 0)
                replies = self.session(opened(text), format_request(1, selection), format_request(2),
                                       format_request(3, selection, align=False))
                self.assertEqual(self.apply(text, replies[1], selection),
                                 text.replace('foo:=1;', '    foo    := 1;'))
                self.assertEqual(replies[2]["result"], [])
                self.assertEqual(self.apply(text, replies[3], selection),
                                 text.replace('foo:=1;', '    foo := 1;'))

    def test_invalid_selected_declaration_never_uses_synthetic_tokens(self):
        for text in ('main::(){\na:=1;\n', 'main::(){\na:=;\n}\n', 'main::(){\na:="bad;\n}\n'):
            with self.subTest(text=text):
                replies = self.session(opened(text), format_request(1, span(1, 0, 2, 0)))
                self.assertEqual(replies[1]["result"], [])

    def test_independent_selection_keeps_alignment_and_cache_isolation(self):
        text = ('start::()=>"🎵";\r\n\r\n'
                'x::()=>1;\r\nlongName::()=>2;\r\n\r\nend::()=>3;\r\n')
        region = span(2, 0, 3, 0)
        other = 'untitled:another'
        second = text.replace('x::()=>1;', 'q::()=>8;').replace('longName', 'mid')
        replies = self.session(opened(text), opened(second, other), format_request(1, region),
                               format_request(2, region, other), format_request(3), format_request(4, region),
                               change(2, second), format_request(5, region),
                               rpc("textDocument/didClose", {"textDocument": {"uri": UNTITLED}}),
                               opened(text), format_request(6, region))
        for n in (1, 4, 6):
            self.assertEqual(self.apply(text, replies[n], region),
                             text.replace('x::()=>1;', 'x        :: () => 1;'))
        for n in (2, 5):
            self.assertEqual(self.apply(second, replies[n], region),
                             second.replace('q::()=>8;', 'q   :: () => 8;'))
        self.assertIn('start :: () => "🎵";', self.apply(text, replies[3]))

    def test_on_type_restricts_edits_to_trigger_line_and_honors_config(self):
        text = ('head::()=>1;\r\n\r\nmain::(){\r\nx:="🎵"; // trailing\r\n'
                'longName:=1;\r\n(x,longName)\r\n  }\r\n\r\ntail :: () {\r\n')
        end = units('x:="🎵";')
        replies = self.session(opened(text), typed(1, 3, end, ';', indentWidth=2),
                               typed(2, 6, 3, '}'), typed(3, 3, end, '}', indentWidth=2),
                               typed(4, 3, end, ';', indentWidth=3, align=False),
                               typed(5, 3, end - 1, ';'), typed(6, 3, end, 'x'),
                               typed(7, 3, end, ';', maxPadding=41),
                               typed(8, 3, units('x:="') + 1, ';'))
        self.assertEqual(self.apply(text, replies[1], span(3, 0, 3, end)),
                         text.replace('x:="🎵";', '  x        := "🎵";'))
        self.assertEqual(self.apply(text, replies[2], span(6, 0, 6, 3)),
                         text.replace('  }', '}'))
        self.assertEqual(self.apply(text, replies[4], span(3, 0, 3, end)),
                         text.replace('x:="🎵";', '   x := "🎵";'))
        for n in (3, 5, 6):
            self.assertEqual(replies[n]["result"], [])
        for n in (7, 8):
            self.assertEqual(replies[n]["error"]["code"], -32602)

    def test_on_type_ignores_quoted_and_commented_triggers(self):
        text = 'main::(){\nx:="a;b"; // };\ny:=f"{x}";\n(x,y)\n}\n'
        requests = [typed(i, row, units(prefix), prefix[-1]) for i, (row, prefix) in enumerate([
            (1, 'x:="a;'), (1, 'x:="a;b"; // }'), (1, 'x:="a;b"; // };'), (2, 'y:=f"{x}'),
        ], 1)]
        replies = self.session(opened(text), *requests, format_request(5))
        for n in range(1, 5):
            self.assertEqual(replies[n]["result"], [])
        self.assertTrue(replies[5]["result"])

    def test_long_binding_run_recomputes_alignment_after_edits(self):
        rows = [f"item{i:05d}:={i};" for i in range(10000)]
        rows[4999] = "x:=5000;"
        text = "\n".join(["main :: () {", *rows, "x", "}", ""])
        region = span(5000, 0, 5001, 0)
        changed = text.replace("item09998", "longerName")
        replies = self.session(opened(text), format_request(1, region),
                               change(2, "longerName", span(9999, 0, 9999, 9)),
                               format_request(2, region), typed(3, 5000, len(rows[4999]), ";"),
                               format_request(4, region, maxPadding=0),
                               change(3, "", span(9999, 12, 9999, 16)),
                               format_request(5, region))
        self.assertEqual(self.apply(text, replies[1], region),
                         text.replace(rows[4999], "    x         := 5000;"))
        self.assertEqual(self.apply(changed, replies[2], region),
                         changed.replace(rows[4999], "    x          := 5000;"))
        self.assertEqual(replies[2]["result"], replies[3]["result"])
        self.assertEqual(self.apply(changed, replies[4], region),
                         changed.replace(rows[4999], "    x := 5000;"))
        self.assertEqual(replies[5]["result"], [])

    def test_binding_ranges_match_full_layout_across_boundaries(self):
        rows = [f"a{i:03d}:={i};" for i in range(200)]
        rows[21] += " // 🌙"
        rows[48] = "a:=2;"
        rows[55] = ""
        rows[56] = "aVeryLongName:=1234567890123456789012345;"
        rows[80] = "z:=call(1,2);"
        rows[115] = "result:=a001;"
        rows[152] = "b:=3;"
        text = "\r\n".join(["// 🎵", "main::(){", *rows, "a000", "}", ""])
        regions = [span(i, 0, i + 1, 0) for i in (50, 58, 2, 23, 82, 117, 154, 201)]
        for opts in (dict(indentWidth=3), dict(lineWidth=40, maxPadding=2), dict(align=False)):
            with self.subTest(options=opts):
                requests = [format_request(i, region, **opts) for i, region in enumerate(regions, 1)]
                answers = self.session(opened(text), *requests, format_request(20, **opts))
                full = self.apply(text, answers[20]).splitlines(keepends=True)
                for i, region in enumerate(regions, 1):
                    row = region["start"]["line"]
                    expected = text.splitlines(keepends=True)
                    expected[row] = full[row]
                    self.assertEqual(self.apply(text, answers[i], region), "".join(expected))

    def test_configuration_and_buffer_precedence(self):
        path = self.root / "src" / "example file.eidos"
        path.parent.mkdir()
        path.write_bytes(b"main :: () => 42;\n")
        uri = path.as_uri()
        (self.root / "eidosfmt.toml").write_text("align = false\nindent_width = 2\n", encoding="utf8")
        text = "main::(){\nx:=1;\ncount:=2;\nx+count\n}\n"
        region = span(1, 0, 3, 0)
        replies = self.session(opened(text, uri), format_request(1, uri=uri),
                               format_request(2, region, uri, indentWidth=3, align=True),
                               format_request(3, uri=uri, align=True, maxPadding=0),
                               format_request(4, uri=uri, align=False, maxPadding=20),
                               opened(text), format_request(5, align=False))
        self.assertEqual(self.apply(text, replies[1]), "main :: () {\n  x := 1;\n  count := 2;\n  x + count\n}\n")
        self.assertEqual(self.apply(text, replies[2], region),
                         "main::(){\n   x     := 1;\n   count := 2;\nx+count\n}\n")
        for number in (3, 4):
            self.assertEqual(replies[number]["result"], replies[1]["result"])
        self.assertIn("\n    x := 1;\n", self.apply(text, replies[5]))
        self.assertEqual(path.read_bytes(), b"main :: () => 42;\n")

    def test_invalid_options_and_config_isolation(self):
        path = self.root / "example.eidos"
        (self.root / "eidosfmt.toml").write_text("line_width = 0\n", encoding="utf8")
        text = "main::()=>42;"
        options = [{"align": 1}, {"maxPadding": -1}, {"maxPadding": 41}, {"indentWidth": 0},
                   {"indentWidth": 9}, {"lineWidth": 39}, {"lineWidth": 241}, {"lineWidth": "100"}]
        requests = [format_request(i, **opts) for i, opts in enumerate(options, 1)]
        replies = self.session(opened(text), *requests, format_request(9, lineWidth=40),
                               opened(text, path.as_uri()), format_request(10, uri=path.as_uri()))
        for number in [*range(1, len(options) + 1), 10]:
            self.assertEqual(replies[number]["error"]["code"], -32602)
        self.assertEqual(self.apply(text, replies[9]), "main :: () => 42;\n")

    @contextmanager
    def live_session(self):
        with tempfile.TemporaryFile() as errors, subprocess.Popen(
                [self.compiler, "lsp"], cwd=self.root, env=self.env, stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=errors) as server:
            timeout = threading.Timer(120, server.kill)
            timeout.start()
            number = 0

            def call(method, params=None, notify=False):
                nonlocal number
                number += 1
                server.stdin.write(rpc(method, params, None if notify else number))
                server.stdin.flush()
                if notify:
                    return
                while True:
                    header = server.stdout.readline()
                    self.assertTrue(header.startswith(b"Content-Length: "), header)
                    size = int(header.split(b":", 1)[1])
                    self.assertEqual(server.stdout.readline(), b"\r\n")
                    reply = json.loads(server.stdout.read(size))
                    if "id" in reply:
                        self.assertEqual(reply["id"], number)
                        self.assertNotIn("error", reply)
                        return reply["result"]

            try:
                call("initialize", {"capabilities": {}, "initializationOptions": {"compilerService": True}})
                call("initialized", {}, True)
                yield call
                call("shutdown")
                call("exit", notify=True)
                server.stdin.close()
                self.assertEqual(server.wait(timeout=15), 0)
            finally:
                timeout.cancel()
                if server.poll() is None:
                    server.kill()

    def test_semantic_queries_follow_project_inputs(self):
        # The open document never changes. Queries must recheck its dependency
        # even if the client sends no file watcher notification.
        doc, src = semantic_project(self.root)
        dep = self.root.resolve() / "dep.eidos"
        dep.write_bytes(TARGET_SOURCE.encode())
        at = {"textDocument": doc, "position": {"line": 0, "character": src.index("target") + 1}}
        with self.live_session() as call:
            def definition(row):
                for _ in range(2):
                    point = call("textDocument/definition", at)
                    if row is None:
                        self.assertIsNone(point)
                    else:
                        self.assertEqual(point["uri"], dep.as_uri())
                        self.assertEqual(point["range"]["start"], {"line": row, "character": 4})

            def check():
                result = call("eidos/check", {"path": str(self.root), "args": ["--offline"]})
                self.assertEqual(result["status"], 0, result)

            call("textDocument/didOpen", {"textDocument": dict(doc, version=1, text=src, languageId="eidos")}, True)
            definition(0)
            check()
            definition(0)
            signature = dict(at, position={"line": 0, "character": src.index("7")})
            self.assertEqual(call("textDocument/signatureHelp", signature)["activeParameter"], 0)
            dep.write_bytes(b"\n\n" + TARGET_SOURCE.encode())
            definition(2)
            dep.write_bytes(b"\npub target :: (\n")
            definition(None)
            dep.write_bytes(b"\n" + TARGET_SOURCE.encode())
            check()
            definition(1)
            call("textDocument/didOpen", {"textDocument": {
                "uri": dep.as_uri(), "version": 1, "languageId": "eidos", "text": "\n" * 4 + TARGET_SOURCE}}, True)
            definition(4)
            dep.write_bytes(b"\n\n\n" + TARGET_SOURCE.encode())
            check()
            definition(4)
            call("textDocument/didClose", {"textDocument": {"uri": dep.as_uri()}}, True)
            definition(3)
            call("eidos/clear")
            definition(3)

    def test_definition_follows_retargeted_module(self):
        doc, src = semantic_project(self.root, "live/dep.eidos")
        link = self.root / "live"
        with self.live_session() as call:
            for folder in ("first", "second"):
                target = self.root.resolve() / folder
                target.mkdir()
                dep = target / "dep.eidos"
                dep.write_bytes(TARGET_SOURCE.encode())
                if link.exists():
                    link.rename(self.root / "previous")
                if os.name == "nt":
                    # Directory junctions work without a symlink privilege.
                    try:
                        import _winapi
                        _winapi.CreateJunction(str(target), str(link))
                    except (ImportError, AttributeError, OSError) as error:
                        self.skipTest(f"Windows directory junctions unavailable: {error}")
                else:
                    link.symlink_to(target, target_is_directory=True)
                # Both sites must follow the new path even when the bytes match.
                for token in ("Dep", "target"):
                    with self.subTest(folder=folder, token=token):
                        pos = {"line": 0, "character": src.index(token) + 1}
                        point = call("textDocument/definition", {"textDocument": doc, "position": pos})
                        self.assertEqual(point["uri"], dep.as_uri())

    def test_open_dependency_does_not_pin_unopened_projects(self):
        dep = self.root.resolve() / "dep.eidos"
        dep.write_bytes(TARGET_SOURCE.encode())
        with self.live_session() as call:
            def mode(path):
                result = call("eidos/check", {"path": str(path), "args": ["--offline"]})
                self.assertEqual(result["status"], 0, result)
                return result["cache"]

            call("textDocument/didOpen", {"textDocument": {
                "uri": dep.as_uri(), "version": 1, "languageId": "eidos", "text": TARGET_SOURCE}}, True)
            # Exceed the four cached projects without opening another document.
            projects = [dep.parent / f"project{i}" for i in range(5)]
            for project in projects:
                project.mkdir()
                doc, src = semantic_project(project, "../dep.eidos")
                pos = {"line": 0, "character": src.index("target") + 1}
                point = call("textDocument/definition", {"textDocument": doc, "position": pos})
                self.assertEqual(point["uri"], dep.as_uri())
            self.assertEqual(mode(dep), "unchanged")
            self.assertIn("miss", [mode(project) for project in projects])

    def test_virtual_documents_do_not_block_existing_build_output(self):
        path, output = self.root / "input.eidos", self.root / "result.ll"
        other = self.root / "other.eidos"
        path.write_bytes(b"main :: () => 42;\n")
        other.write_bytes(b"main :: () => 123;\n")
        output.write_bytes(b"previous output\n")
        # A long virtual name is a valid URI, but cannot be stat'ed as a file.
        uri = "untitled:" + "z" * 512
        text = "main::()=>1;"
        build = {"path": str(path), "args": ["--offline", "--no-cache", "--emit", "llvm"]}
        replies = self.session(opened(text, uri), format_request(1, uri=uri), opened(text, other.as_uri()),
                               rpc("eidos/build", dict(build, output=str(output)), 2),
                               rpc("eidos/build", dict(build, output=str(other)), 3), service=True)
        self.assertEqual(self.apply(text, replies[1]), "main :: () => 1;\n")
        self.assertEqual(replies[2]["result"]["status"], 0, replies[2])
        self.assertIn(b"define ", output.read_bytes())
        self.assertNotEqual(replies[3]["result"]["status"], 0)
        self.assertIn("refusing to overwrite source", str(replies[3]["result"]["diagnostics"]))
        self.assertEqual(other.read_bytes(), b"main :: () => 123;\n")
        self.assertEqual(path.read_bytes(), b"main :: () => 42;\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    LspFormat.compiler = cli.compiler.resolve(strict=True)
    LspFormat.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
