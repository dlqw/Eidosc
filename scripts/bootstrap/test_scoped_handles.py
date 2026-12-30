"""Check scoped file and socket use across resolved helper calls."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import threading
import unittest

import test_maintenance as suite


class Handles(unittest.TestCase):
    setUp = suite.Maintenance.setUp
    invoke = suite.Maintenance.invoke
    source_text = suite.Maintenance.source_text

    def run_backends(self, source, expected, *, owned_memory=False):
        path = self.source_text(source)
        commands = [["interpret"], ["run", "--standalone", "--no-cache"]]
        if not owned_memory and shutil.which(os.getenv("RUSTC", "rustc")):
            commands.append(["run", "--backend", "rust"])
        for cmd in commands:
            with self.subTest(command=cmd):
                self.assertEqual(self.invoke(cmd[0], path, "--offline", *cmd[1:]), (expected + "\n", ""))

    def reject(self, source):
        _, error = self.invoke("check", self.source_text(source), "--offline", "--no-cache", status=1)
        self.assertIn("[E402]", error)

    def test_file_operations(self):
        source = """use File.tryReadBytes as chunk;
read :: (file) => chunk(file, 2);
twice :: (n, file) => match (n) {
    (0) => read(file),
    (_) => { _ := read(file)?; read(file) },
};
write :: (file, message) => File.tryWriteText(file, message);
fill :: (file) => write(file, "abcd");
folded :: (file) => File.tryFoldBytes(file, 2, fn(sum, bytes) { Ok(sum + size(bytes)) }, 0);
main :: () {
    written := File.tryWithWrite("data", fill);
    first := File.tryWithRead("data", read);
    last := File.tryWithRead("data", input => twice(1, input));
    text := File.tryWithRead("data", File.tryReadText);
    length := File.tryWithRead("data", folded);
    (written, first, last, text, length)
}
"""
        self.run_backends(source, '(Ok(()), Ok([97, 98]), Ok([99, 100]), Ok("abcd"), Ok(4))')
        types = self.invoke("infer", self.source, "--offline")[0]
        self.assertIn("File.Reader ->{IO.FileRead}", types)
        self.assertIn("->{IO.FileWrite}", types)
        self.assertNotIn("IO.Shared", types)
        self.assertNotIn("IO.Sleep", types)

    def test_nested_scopes_and_fold(self):
        (self.root / "source").write_bytes(b"abcd")
        self.run_backends("""copy :: (input, output) => File.tryFoldBytes(input, 2, fn(n, bytes) {
    _ := File.tryWriteBytes(output, bytes)?;
    Ok(n + Array.size(bytes))
}, 0);
duplicate :: (input) => File.tryWithWrite("out", output => copy(input, output));
main :: () => File.tryWithRead("source", duplicate);""", "Ok(4)")
        self.assertEqual((self.root / "out").read_bytes(), b"abcd")

    def test_branching_helpers(self):
        # Each helper has two edges to the same predecessor. Validate a
        # formal once per loan, even if many paths lead to it.
        defs = ["step0 :: (flag, h) => File.readText(h);"]
        for i in range(1, 29):
            defs.append(f"step{i} :: (flag, h) => match (flag) {{ "
                        f"(true) => step{i-1}(false, h), (_) => step{i-1}(true, h), }};")
        defs.append('main :: () => File.withRead("p", h => step28(true, h));')
        self.invoke("check", self.source_text("\n".join(defs)), "--offline", "--no-cache")
        defs[-2] = defs[-2].replace("step27(true, h)", "escape(h)")
        self.reject("escape :: (x) => { _ := [x]; None };\n" + "\n".join(defs))

    def test_recursive_reader(self):
        (self.root / "bytes").write_bytes(b"abc")
        self.run_backends("""@tailrec
consume :: File.Reader -> usize ->{IO.FileRead} Result(File.Error, Array(u8)) {
    (h, 0) => File.tryReadBytes(h, 1),
    (h, n) => {
        _ := File.tryReadBytes(h, 1)?;
        consume(h, n - 1)
    },
}
main :: () => File.tryWithRead("bytes", h => consume(h, 2));""", "Ok([99])")

    def test_loopback(self):
        self.run_backends("""server :: (stream) => Net.read(stream, 1, 5000);
accept :: (listener) => Net.withAccepted(listener, 5000, server);
port :: (listener) => Net.port(listener);
send :: (stream) => Net.writeAll(stream, [42], 5000);
tcp :: () => Net.withListener("127.0.0.1", 0, listener => {
    n := port(listener)?;
    Net.withTcp("127.0.0.1", n, 5000, client => {
        _ := send(client)?;
        accept(listener)
    })
});
local :: (socket) => Net.udpPort(socket);
write :: (port, socket) => Net.sendTo(socket, "127.0.0.1", port, [255], 5000);
receive :: (socket) => Net.receiveFrom(socket, 5000);
datagram :: Net.Socket ->{IO.Network} Result(Net.Error, bool) {
    (s) => {
        n := local(s)?;
        _ := write(n, s)?;
        packet := receive(s)?;
        Ok(packet == Net.Datagram("127.0.0.1", n, [255]))
    },
}
main :: () => (tcp(), Net.withUdp("127.0.0.1", 0, datagram));""", "(Ok([42]), Ok(true))")

    def test_loan_scope_and_shadowing(self):
        (self.root / "data").write_bytes(b"example")
        self.run_backends("""read :: (h) => File.readText(h);
grab :: (f) => {
    _ := map(read => read, [1]);
    _ := map(f => f + 1, [1]);
    v := read(f);
    read := 42;
    (v, read)
};
count :: (h) => File.foldBytes(h, 1, fn(h, xs) { h + size(xs) }, 0);
main :: () => (File.withRead("data", grab), File.withRead("data", count));
""", '(Some((Some("example"), 42)), Some(Some(7)))')
        # A local binding in the same scope still hides the global function.
        self.reject("""read :: (h) => File.readText(h);
bad :: (h) => { _ := read(h); read := x => x; read(h) };
main :: () => File.withRead("data", bad);""")
        self.reject("""bad :: (h) => { _ := map(h => h, [1]); fn() { File.readText(h) } };
main :: () => File.withRead("data", bad);""")

    def test_macro_inputs_can_consume_read_results(self):
        source = """Display :: protocol(a: Type) { display: a -> Text; }
impl Display(u8) { display :: (x) => show(x); }
render :: dyn Display -> Text { (v) => display(v) }
ident :: macro Typed(u8) -> Typed(u8) { (x) => quote { $x } }
peek :: (b) => (@typeName(Memory.blockRead8(b, 0)),
    render(@pack(Display, Memory.blockRead8(b, 0) orelse 0)),
    @ident(Memory.blockRead8(b, 0) orelse 0));
main :: () => Memory.withBuffer(1, b => { _ := Memory.blockWrite8(b, 0, 7); peek(b) });
"""
        # Owned blocks require the interpreter or the standalone runtime.
        self.run_backends(source, 'Some(("Option(u8)", "7", 7))', owned_memory=True)
        self.reject("""Display :: protocol(a: Type) { display: a -> Text; }
impl Display(Memory.Block) { display :: (x) => "block"; }
leak :: (b) => { _ := Memory.blockRead8(b, 0); @pack(Display, b) };
main :: () => Memory.withBuffer(1, b => leak(b));""")

    def test_rejected_uses(self):
        for body in (
            "h", "[h]", "Some(h)", "(h, 0)", "fn() { File.readText(h) }",
            "Async.runFor(10, _ => File.readText(h))",
            "{ _ := File.readText(h); h }",
            "{ _ := File.readText(h); save(h) }",
            "{ _ := File.readText(h); again(h) }",
            "{ k := h; File.readText(k) }",
            "{ k := takeOne; k(h) }",
            "match (true) { (true) => File.readText(h), (_) => save(h) }",
            "File.readBytes(h)", "File.writeText(h, \"x\")",
        ):
            with self.subTest(body=body):
                self.reject("save :: (x) => x;\ntakeOne :: (x) => File.readText(x);\n"
                            "again :: (x) => save(x);\nbad :: (h) => " + body + ";\n"
                            'main :: () => File.withRead("p", h => bad(h));')
        for defs, call in [
            ("bad :: (h) => h;", "bad"),
            ("bad :: (x, h) => File.readBytes(h, x);", "h => bad(h)"),
            ("bad :: (h, x) => File.readBytes(h, x);", "h => bad(h)"),
            ("bad :: (h) => bad(h);", "h => bad(h)"),
            ("bad :: (h, k) => k(h);", "h => bad(h, x => x)"),
            ("read :: (f) => File.readText(f);\nbad :: (read, h) => read(h);", "h => bad(x => x, h)"),
            ("read :: (f) => File.readText(f);\nbad :: (h) => { read := x => x; read(h) };", "h => bad(h)"),
            ("bad :: (x, y) => (File.readText(x), y);", "h => bad(h, h)"),
            ("bad :: (x, y) => (File.readText(x), y);", "h => { _ := bad(h, 1); bad(h, h) }"),
            ("capture :: (f) => fn() { File.readText(f) };\nbad :: (h) => capture(h);", "h => bad(h)"),
        ]:
            with self.subTest(defs=defs, call=call):
                self.reject(defs + '\nmain :: () => File.withRead("p", ' + call + ');')
        self.reject('main :: () => File.withRead("p", file => { read := h => h; read(file) });')
        self.reject('main :: () => File.withRead("p", file => fn() { File.readText(file) });')
        self.reject('bad :: (h) => Ok([h]);\nmain :: () => File.tryWithWrite("p", bad);')
        self.reject('main :: () => File.withRead("p", f => File.foldBytes(f, 1, '
                    'fn(acc, bytes) { Some(f) }, None));')
        self.reject('bad :: (f) => File.foldBytes(f, 1, fn(acc, bytes) { '
                    'fn() { File.readText(f) } }, fn() { None });\nmain :: () => File.withRead("p", bad);')
        for op in ['withTcp("unused", 1, 1', 'withListener("unused", 1', 'withUdp("unused", 1']:
            with self.subTest(op=op):
                self.reject('leak :: (h) => Ok(fn() { h });\nmain :: () => Net.' + op + ', h => leak(h));')

    def test_recheck_transitive_body(self):
        (self.root / "Eidos.toml").write_text(
            '[package]\nname="loans"\nversion="1.0.0"\nentry="input.eidos"\n'
            '[modules]\nReader="reader.eidos"\n', encoding="utf8")
        self.source_text('main :: () => File.withRead("input.eidos", f => Reader.read(f));')
        helper = self.root / "reader.eidos"
        good = ("leaf :: (h) => File.readText(h);\n"
                "pub read :: File.Reader ->{IO.FileRead} Option(Text) { (f) => leaf(f) }")
        # This body keeps the same signature but captures the formal.
        bad = good.replace("File.readText(h)", "{ k := fn() { File.readText(h) }; k() }")
        # With an indirect capture only the caller owns a scoped handle.
        # A restored caller still has to prove the updated helper's body.
        indirect = good.replace("leaf(f)", "{ k := fn() { leaf(f) }; k() }")
        with subprocess.Popen([self.compiler, "serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              cwd=self.root, env=dict(os.environ, EIDOS_SYSROOT=str(suite.ROOT))) as proc:
            timeout = threading.Timer(150, proc.kill)
            timeout.start()
            try:
                for i, (text, status) in enumerate([(good, 0), (bad, 1), (good, 0), (indirect, 1), (good, 0)]):
                    helper.write_bytes(text.encode())
                    request = {"id": i, "jsonrpc": "2.0", "method": "eidos/check",
                               "params": {"path": str(self.root), "args": ["--offline"]}}
                    proc.stdin.write(json.dumps(request).encode() + b"\n")
                    proc.stdin.flush()
                    response = json.loads(proc.stdout.readline())
                    self.assertEqual(response["id"], i)
                    self.assertEqual(response["result"]["status"], status, response)
                    if status:
                        self.assertIn("E402", str(response))
                    if text == indirect:
                        diagnostic = Path(response["result"]["diagnostics"][0]["path"])
                        self.assertTrue(diagnostic.samefile(self.source), (diagnostic, self.source))
                proc.stdin.close()
                self.assertEqual(proc.wait(timeout=15), 0)
            finally:
                timeout.cancel()
                if proc.poll() is None:
                    proc.kill()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    args, remaining = parser.parse_known_args()
    Handles.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
