"""Grafo UI regressions against an explicitly selected 1.4 compiler and runtime."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import unittest

import test_maintenance as suite


FIXTURES = suite.ROOT / "tests/fixtures"


CALLBACK = """
@export pub step :: i32 -> i32 { (x) => x + 1 }
@callbackAddress(step)
address :: () ->{IO} Memory.FunctionAddress(i32 -> i32);
@utf16z("窗口")
wide :: () ->{IO} usize;
@utf8z("ok")
narrow :: () ->{IO} usize;
@indirect extern "C" call: usize -> i32 ->{FFI} i32;
main :: () => unsafe {
    p := Memory.functionValue(address());
    (call(p, 41), wide() == wide(), narrow() != 0)
};
"""

PARTITION = """
Entry :: union(h, m) { Entry(key: i32, handle: h, model: m) }
partition :: Array(Entry(h, m)) -> i32 -> (Array(Entry(h, m)), Array(Entry(h, m))) {
    (xs, target) => {
        live := match { (Entry(id, _, _)) => id == target, };
        keep := filter(live, xs);
        closing := Array.reverse(filter(v => !live(v), xs));
        (keep, closing)
    },
}
main :: () => partition([Entry(0, "a", 11), Entry(1, "b", 12)], 0);
"""

MULTIPLE = """
Entry :: union(h, m) { Entry(key: i32, handle: h, model: m) }
main :: () => {
    target: i32 = 0;
    live := match { (Entry(id, _, _)) => id == target, };
    keep := filter(live, [Entry(0, "a", 11)]);
    closing := filter(v => !live(v), [Entry(1, 12, true)]);
    (keep, closing)
};
"""


class Grafo(unittest.TestCase):
    setUp = suite.Maintenance.setUp
    invoke = suite.Maintenance.invoke
    source_text = suite.Maintenance.source_text

    def outputs(self, text, expected):
        source = self.source_text(text)
        for command in (["interpret"], ["run", "--standalone", "--no-cache"],
                        ["run", "--backend", "rust", "--no-cache"]):
            with self.subTest(command=command):
                self.assertEqual(self.invoke(command[0], source, "--offline", *command[1:]),
                                 (expected + "\n", ""))

    def ir(self, source, *args):
        path = self.root / "out.ll"
        self.invoke("build", source, "--offline", "--no-cache", "--emit", "llvm", *args, "-o", path)
        return path.read_text(encoding="utf8")

    def test_entry_roots(self):
        text = """
extern "C" UnusedGrafoCapture: () ->{FFI} u32;
pub capture :: () ->{FFI} u32 { () => unsafe { UnusedGrafoCapture() } }
main :: () => 42;
"""
        src = self.source_text(text)
        self.assertIn("@UnusedGrafoCapture", self.ir(src))
        _, error = self.invoke("build", src, "--emit", "lib", "--entry-only", status=2)
        self.assertIn("requires an executable", error)
        flags = ("--standalone", "--offline", "--no-cache")
        self.assertEqual(self.invoke("run", src, *flags, "--entry-only"), ("42\n", ""))
        for body, args in [("42", ()), ("capture()", ("--entry-only",))]:
            src = self.source_text(text.replace("=> 42", "=> " + body))
            _, error = self.invoke("build", src, *flags, *args, status=1)
            self.assertIn("UnusedGrafoCapture", error)

    def test_entry_cache_and_required_simd(self):
        src = self.source_text("""
@requireSimd pub twice :: Simd(f32, 4) -> Simd(f32, 4) -> Simd(f32, 4) {
    (x, y) => (x * y) + (x * y)
}
main :: () => 42;
""")
        flags = ("build", src, "--standalone", "--offline", "-o", self.root / "simd.exe")
        _, err = self.invoke(*flags, "--no-cache", "--entry-only", "--scalar", status=1)
        self.assertIn("E602", err)
        for options, result in [((), "miss"), (("--entry-only",), "miss"), (("--entry-only",), "hit")]:
            _, err = self.invoke(*flags, "--cache-dir", self.root / "cache", "--cache-stats", *options)
            self.assertIn("cache " + result, err)

    def test_callback_and_static_strings(self):
        src = self.source_text(CALLBACK)
        self.assertEqual(self.invoke("run", src, "--standalone", "--offline", "--no-cache", "--entry-only"),
                         ("(42, true, true)\n", ""))
        ir = self.ir(src)
        self.assertIn("ptrtoint (ptr @ed_step to i64)", ir)
        self.assertIn("[3 x i16] [i16 31383, i16 21475, i16 0]", ir)
        self.assertIn("[3 x i8] [i8 111, i8 107, i8 0]", ir)
        for before, after, message in [
            ("Address(i32 -> i32)", "Address(u32 -> i32)", "signature mismatch"),
            ("@export pub", "pub", "monomorphic @export"),
            ("@callbackAddress(step)", "@callbackAddress(local)", "unknown callback"),
            ("=> unsafe {", "=> {", "unsafe"),
        ]:
            src = self.source_text(CALLBACK.replace(before, after))
            _, error = self.invoke("check", src, "--offline", status=1)
            self.assertIn(message, error)

    @unittest.skipUnless(os.name == "nt", "Win32 message-only window")
    def test_window_lifetime(self):
        dirs = [Path(d) for d in os.getenv("LIB", "").split(os.pathsep) if d]
        kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/Lib"
        dirs.extend(sorted(kits.glob("*/um/x64"), reverse=True))
        lib = next(d / "user32.lib" for d in dirs if (d / "user32.lib").is_file())
        self.assertEqual(self.invoke("run", FIXTURES / "grafo_window.eidos", "--offline",
                                     "--standalone", "--no-cache", "--entry-only", "--link", lib),
                         ("(true, true, 42, true, true)\n", ""))

    def test_vector_updates_and_fallible_captures(self):
        self.outputs((FIXTURES / "grafo_arrays.eidos").read_text(encoding="utf8"),
                     "([[2, 3, 4, 5], [7, 8, 9, 10]], [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]], Ok(51), Err(5))")

    def test_bounded_page_reuse(self):
        # Use the production page and free-list code. Replace the OS with
        # a finite arena so this test is independent of clocks and OS caching.
        # The single-threaded probe does not need the host's synchronization.
        native = suite.ROOT / "runtime/native"
        ram = (native / "ram.eidos").read_text(encoding="utf8")
        heap = (native / "heap.eidos").read_text(encoding="utf8")
        # Omit the public reserve/release wrappers supplied by the host.
        heap = heap[:heap.index("@export")] + heap[heap.index("unlink ::"):]
        probe = self.source_text("Ram :: module {\n" + ram + "\n}\n" + """
Lock :: module {
    pub eidos_lock :: usize -> () { (_) => () }
    pub eidos_unlock :: usize -> () { (_) => () }
}
Os :: module {
    // Two counters, three 64 KiB pages and four 32 KiB mappings.
    @storage(327696, 16)
    pool :: () ->{IO} usize;
    pub maps :: () ->{IO} usize { () => Ram.word(unsafe { pool() }) }
    pub drops :: () ->{IO} usize { () => Ram.word(unsafe { pool() } + 8) }
    pub mapPages :: usize ->{IO} usize {
        (bytes) => match (bytes, maps()) {
            (65536, n) if (n < 3) => {
                base := unsafe { pool() };
                Ram.putWord(base, n + 1);
                base + 16 + 65536 * n
            },
            (32768, n) if (n >= 3 && n < 7) => {
                base := unsafe { pool() };
                Ram.putWord(base, n + 1);
                base + 16 + 3 * 65536 + 32768 * (n - 3)
            },
            (_, _) => 0,
        },
    }
    pub unmap :: usize -> usize ->{IO} () {
        (_, 65536 | 32768) => Ram.putWord(unsafe { pool() } + 8, drops() + 1),
        (_, _) => (),
    }
}
""" + heap + """
distinct :: usize -> usize -> usize -> usize -> bool {
    (a, b, c, d) => a != 0 && b != 0 && c != 0 && d != 0 &&
        a != b && a != c && a != d && b != c && b != d && c != d,
}
pages :: () ->{FFI, IO} bool {
    () => {
        // Three 16 KiB slots fit beside the page header. The fourth
        // allocation needs another page. Only one empty page survives.
        a := allocate(16368);
        b := allocate(16368);
        c := allocate(16368);
        d := allocate(16368);
        release(a);
        release(b);
        release(c);
        release(d);
        again := allocate(16368);
        release(again);
        x := allocate(64);
        release(x);
        y := allocate(64);
        release(y);
        distinct(a, b, c, d) && again == d && x != 0 && x == y &&
            Os.maps() == 3 && Os.drops() == 1
    },
}
@export pub probe :: () ->{FFI, IO} bool {
    () => {
        small := pages();
        // Including the prefix, these requests map exactly 32 KiB each.
        // The cache holds three mappings. The arena has no spare slots.
        a := allocate(32752);
        b := allocate(32752);
        c := allocate(32752);
        d := allocate(32752);
        release(a);
        release(b);
        release(c);
        release(d);
        x := allocate(32752);
        y := allocate(32752);
        z := allocate(32752);
        release(x);
        release(y);
        release(z);
        small && distinct(a, b, c, d) && distinct(x, y, z, d) &&
            Os.maps() == 7 && Os.drops() == 2
    },
}
""")
        obj = self.root / "heap.o"
        self.invoke("build", probe, "--offline", "--no-cache", "--freestanding", "--emit", "obj", "-o", obj)
        caller = self.source_text('extern "C" ed_probe: () ->{FFI} bool;\nmain :: () => unsafe { ed_probe() };\n')
        self.assertEqual(self.invoke("run", caller, "--offline", "--standalone", "--no-cache", "--link", obj),
                         ("true\n", ""))

    def test_concurrent_heap_and_output(self):
        # Both workers check zeroing and alignment across the 32 KiB boundary.
        out, err = self.invoke("run", FIXTURES / "grafo_parallel.eidos", "--offline",
                               "--standalone", "--no-cache")
        self.assertEqual(err, "")
        lines = out.splitlines()
        self.assertEqual(lines.pop(), "Ok((true, Ok(true)))")
        if os.name == "nt":
            self.assertCountEqual(lines, ['"' + c * 4096 + '"' for c in "ab" for _ in range(12)])

    def test_heap_across_tasks(self):
        # Return live arrays to the parent while both threads use the same
        # size classes. Grow the received buffers after the child has exited.
        source = self.source_text("""
buffers :: i32 -> Array(Array(i32)) {
    (seed) => map(i => range(seed, seed + i % 127 + 1), range(0, 4096)),
}
receive :: () ->{IO} bool {
    () => {
        result := Async.withTask(
            _ => buffers(17),
            child => {
                local := buffers(31);
                remote := Async.await(child, Async.Forever)?;
                Ok((local, remote))
            }
        );
        match (result) {
            (Ok(Ok((local, remote)))) => {
                grown := map(xs => xs.append(99), remote);
                local == buffers(31) && grown == map(xs => xs.append(99), buffers(17))
            },
            (_) => false,
        }
    },
}
main :: () => receive();
""")
        self.assertEqual(self.invoke("run", source, "--offline", "--standalone", "--no-cache"),
                         ("true\n", ""))


    def test_compatible_imports(self):
        (self.root / "Eidos.toml").write_text("""
[package]
name = "extern-pair"
version = "0.1.0"
entry = "main.eidos"
[modules]
A = "a.eidos"
B = "b.eidos"
""", encoding="utf8")
        (self.root / "main.eidos").write_text("main :: () => A.id() == B.id();", encoding="utf8")
        symbol = "GetCurrentProcessId" if os.name == "nt" else "getpid"
        text = f'extern "C" {symbol}: () ->{{FFI}} u32;\npub id :: () ->{{FFI}} u32 {{ () => unsafe {{ {symbol}() }} }}\n'
        for name in ("a", "b"):
            (self.root / (name + ".eidos")).write_text(text, encoding="utf8")
        ir = self.ir(self.root)
        self.assertEqual(len(re.findall(r"^declare .*@" + symbol + r"\(", ir, re.M)), 1)
        if os.name == "nt":
            self.assertEqual(self.invoke("run", self.root, "--offline", "--standalone", "--no-cache"),
                             ("true\n", ""))
        bad = text.replace("u32", "u64").replace("id :: () ->{FFI} u64", "id :: () ->{FFI} u32")
        bad = bad.replace(symbol + "() }", "Int.wrapCast(" + symbol + "()) }")
        (self.root / "b.eidos").write_text(bad, encoding="utf8")
        _, err = self.invoke("build", self.root, "--emit", "llvm", "--offline", "--no-cache",
                             "-o", self.root / "bad.ll", status=1)
        self.assertIn("incompatible C declarations for " + symbol, err)
        for name in ("a", "b"):
            self.assertRegex(err, name + r"\.eidos:1:\d+")

    def test_local_polymorphic_capture(self):
        for text in [PARTITION, PARTITION.replace("live :=", "live: Entry(h, m) -> bool =")]:
            self.outputs(text, '([Entry(0, "a", 11)], [Entry(1, "b", 12)])')
        self.outputs(MULTIPLE, '([Entry(0, "a", 11)], [Entry(1, 12, true)])')
        # Neither use occurs directly in the outer body.
        self.outputs(MULTIPLE.replace("filter(live,", "filter(v => live(v),"),
                     '([Entry(0, "a", 11)], [Entry(1, 12, true)])')

    def test_single_precision(self):
        # Form the expected exact integer value without an intervening f64.
        # In particular, the low bit above a halfway point matters at 2**63.
        values = [
            ("i8", -128), ("u16", 65535), ("i32", 0), ("i32", -(1 << 31)),
            ("i32", (1 << 31) - 1), ("u32", (1 << 32) - 1),
            ("i64", -(1 << 63)), ("u64", (1 << 64) - 1), ("i65", -(1 << 64)),
            ("u128", (1 << 128) - (1 << 103) - 1),
            ("i257", -(1 << 126) - (1 << 102) - 1),
        ]
        for ty, exponent in [("i32", 24), ("i128", 63)]:
            for sign in [-1, 1]:
                values.extend((ty, sign * ((1 << exponent) + (n << (exponent - 24)) + offset))
                              for n in (1, 3) for offset in (-1, 0, 1))
        lines = ["main :: () => {"]
        checks = []
        for i, (ty, value) in enumerate(values):
            unit = 1 << max(0, abs(value).bit_length() - 24)
            q, r = divmod(value, unit)
            expected = (q + (2 * r > unit or (2 * r == unit and q % 2))) * unit
            lines.append(f"    v{i}: {ty} = {value};")
            checks.append(f"Int.toF32(v{i}) == {expected}.0")
        lines.extend([
            "    v: Simd(i32, 4) = load([-16777219, 0, 16777217, 16777219], 0) orelse splat(0);",
            "    u: Simd(u32, 4) = splat(4294967295);",
            "    hi: u128 = 340282356779733661637539395458142568448;",
            "    lo: i257 = -340282366920938463463374607431768211456;",
            "    (Array.all(x => x, [" + ", ".join(checks) + "]),",
            "     lanes(Int.toF32Vector(v)), lanes(Int.toF32Vector(u)), Int.toF32(hi), Int.toF32(lo))",
            "};",
        ])
        text = "\n".join(lines)
        self.outputs(text, "(true, [-16777220.0, 0.0, 16777216.0, 16777220.0], "
                     "[4294967300.0, 4294967300.0, 4294967300.0, 4294967300.0], inf, -inf)")
        ir = self.ir(self.source_text(text))
        for op in ("sitofp", "uitofp"):
            self.assertRegex(ir, op + r" i32 %\w+ to float")
            self.assertRegex(ir, op + r" <4 x i32> %\w+ to <4 x float>")

    def test_bytes_and_broken_pipe(self):
        src = self.source_text("""
main :: () => {
    line := Text.join("", map(_ => "窗口", range(0, 32768)));
    print("start");
    println(line);
    _ := trace(17);
    print("end")
};
""")
        image = self.root / ("write.exe" if os.name == "nt" else "write")
        self.invoke("build", src, "--standalone", "--offline", "--no-cache", "-o", image)
        expected = ('"start""' + "窗口" * 32768 + '"\n17\n"end"').encode()
        self.assertEqual(subprocess.check_output([image], timeout=30), expected)
        path = self.root / "bytes.txt"
        with path.open("wb") as output:
            subprocess.run([image], stdout=output, check=True, timeout=30)
        self.assertEqual(path.read_bytes(), expected)
        if os.name == "nt":
            with subprocess.Popen([image], stdout=subprocess.PIPE) as p:
                p.stdout.close()
                self.assertEqual(p.wait(timeout=30), 0)

    def test_short_writes(self):
        files = (suite.ROOT / "runtime/native/files.eidos").read_text(encoding="utf8")
        body = files[files.index("pub writeAll ::"):files.index("@storage", files.index("pub writeAll ::"))]
        source = self.source_text(body.replace("Os.transfer", "transfer") + """
transfer :: bool -> usize -> usize -> usize -> Option(usize) {
    (_, 1, 20, 7) => Some(3),
    (_, 1, 23, 4) => Some(4),
    (_, 2, _, _) => Some(0),
    (_, 3, _, n) => Some(n + 1),
    (_, _, _, _) => None,
}
main :: () => (writeAll(1, 20, 7), writeAll(2, 20, 7), writeAll(3, 20, 7),
               writeAll(4, 20, 7), writeAll(4, 0, 0));
""")
        self.assertEqual(self.invoke("interpret", source, "--offline"), ("(true, false, false, false, true)\n", ""))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    args, remaining = parser.parse_known_args()
    Grafo.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
