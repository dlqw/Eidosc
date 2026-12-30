"""Check overlapping union storage, projections and managed reference lifetimes."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from seed import ROOT
from test_lifetimes import instrument
from test_runtime import HOST


EVENT = """Event :: union {
    Idle,
    Open(Text, Array(Text), Text, Text, Text, Text, Text),
    Tick(i64, i64, i64, i64, i64, i64, i64),
    Close(Text),
    Value(i32, bool)
}

Wrapper :: union { Wrapped(Event, Text), Empty, Count(i64, i64, i64, i64, i64, i64, i64) }
Box :: union { Box(value: Event, old: Option(Box)) }

opened :: i32 -> Event {
    (n) => Open(show(n), [show(n+1), show(n+2)], show(n+3), show(n+4), show(n+5), show(n+6), show(n+7)),
}

item :: Event -> Text {
    (Open(key, names, _, _, _, _, z)) => Text.concat([key, names.at(1) orelse "", z]),
    (Tick(n, _, _, _, _, _, z)) => show(n+z),
    (Close(key)) => key,
    (Value(n,true)) => show(n),
    (_) => "-",
}

take :: Wrapper -> Text {
    (Wrapped(value, extra)) => Text.concat([item(value), extra]),
    (_) => "",
}

selectItem :: Box -> Event { (Box(v, _)) => v }

result :: Event -> Result(Text, Option(Event)) { (e) => Ok(Some(e)) }
"""
NESTED = EVENT + """main :: () {
    a := opened(10);
    b := Tick(3,4,5,6,7,8,9);
    c := Close(show(20));
    d := Value(39,true);
    e := Wrapped(a, show(30));
    xs := [a,b,c,d,Idle];
    ys := Array.append(xs, opened(20));
    zs := xs.map(item);
    t := Box(a, Some(Box(b,None)));
    q := selectItem(t);
    h := take(Wrapped(opened(11), show(20)));
    i := take(e);
    v := selectItem(Box(opened(30),None));
    (zs, xs, item(ys.at(5) orelse Idle), q == a, v == opened(30), b == a, h, i, item(t.value), result(c))
}
"""
NESTED_OUT = (
    '(["101217", "12", "20", "39", "-"], [Open("10", ["11", "12"], "13", "14", "15", "16", "17"), '
    'Tick(3, 4, 5, 6, 7, 8, 9), Close("20"), Value(39, true), Idle], "202227", true, true, false, '
    '"11131820", "10121730", "101217", Ok(Some(Close("20"))))\n'
)
SAVED = EVENT + """replace :: Box -> Event -> Box { (box,v) => box with { value = v } }
walk :: i32 -> Box -> Text {
    (0, box) => item(box.value),
    (n, box) => walk(n-1, replace(box, opened(n))),
}
main :: () {
    parent := Box(opened(3), None);
    keep := selectItem(parent);
    next := replace(parent, Tick(1,2,3,4,5,6,7));
    last := replace(next, Close(show(27)));
    (item(keep),item(parent.value),item(next.value),item(last.value),walk(2000, last))
}
"""
SAVED_OUT = '("3510", "3510", "8", "27", "138")\n'
SMALL = """Cell :: union {
    A(Text), B(Text), C(Text), D(Text), E(Text), F(Text), G(Text),
    H(Text), I(Text), J(Text), K(Text), L(Text), M(Text), Flag(i32), Count(i32)
}
pick :: Cell -> Text {
    (A(a) | B(a) | C(a) | D(a) | E(a) | F(a) | G(a) | H(a) | I(a) | J(a) | K(a) | L(a) | M(a)) => a,
    (Flag(n) | Count(n)) => show(n),
}
@tailrec
repeat :: i32 -> Cell -> Cell {
    (0, v) => v,
    (n, C(x)) => repeat(n-1, D(x)),
    (n, v) => repeat(n-1, C(pick(v))),
}
main :: () {
    old := G(show(121));
    xs := [old, A(show(8)), Flag(993), Count(993)];
    saved := Array.append(xs, D(show(42)));
    (xs.map(pick), saved, repeat(120,old), old, Flag(4) == Count(4), G("1") == G("1"))
}
"""
SMALL_OUT = (
    '(["121", "8", "993", "993"], [G("121"), A("8"), Flag(993), Count(993), D("42")], '
    'D("121"), G("121"), false, true)\n'
)
GENERIC = """Message :: union(a) {
    Payload(a, Text, Text, Text, Text, Text, Text, Text),
    Numbers(i64, i64, i64, i64, i64, i64, i64, i64),
    Skip(a)
}
readMessage :: Message(a) -> a -> a {
    (Payload(v, _, _, _, _, _, _, _), _) => v,
    (Skip(v), _) => v,
    (_, backup) => backup,
}
main :: () {
    left := Payload(show(19), show(2), show(3), show(4), show(5), show(6), show(7), show(8));
    right := Numbers(13,14,15,16,17,18,19,20);
    x := readMessage(left,"x");
    y := readMessage(right,"y");
    f := fn(n) { Text.concat([x,show(n)]) };
    callback := readMessage(Skip(f), fn(n) { show(n) });
    (x, y, left, right, callback(4), readMessage(Skip(41),3))
}
"""
GENERIC_OUT = (
    '("19", "y", Payload("19", "2", "3", "4", "5", "6", "7", "8"), '
    'Numbers(13, 14, 15, 16, 17, 18, 19, 20), "194", 41)\n'
)
PLAIN = """Signal :: union { A(i64,i64,i64,i64,i64,i64,i64), B(i64,i64,i64,i64,i64,i64,i64), C }
main :: () {
    x := A(1,2,3,4,5,6,7);
    y := B(1,2,3,4,5,6,7);
    (x,y,x==y,x==A(1,2,3,4,5,6,7),x==A(1,2,3,4,5,6,8),C==C)
}
"""
WIDE = """Signal :: union { A(i128,i128,i128,i128), B(i64,i64,i64,i64,i64,i64,i64), C }
main :: () {
    x := A(1,2,3,4);
    y := B(1,2,3,4,5,6,7);
    (x,y,x==y)
}
"""


class CompactUnions(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="compact unions ")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.src = self.root / "main.eidos"
        self.llvm = self.root / "probe.ll"
        self.exe = self.root / ("example.exe" if os.name == "nt" else "example")
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT), EIDOS_RUNTIME_ROOT=str(self.runtime),
                        XDG_CACHE_HOME=str(self.root), LOCALAPPDATA=str(self.root))

    def invoke(self, *command, status=0):
        result = subprocess.run(command, cwd=self.root, env=self.env, capture_output=True,
                                timeout=180, encoding="utf-8", errors="replace")
        self.assertEqual(result.returncode, status, (command, result.stdout, result.stderr))
        return result.stderr if status else result.stdout

    def build(self, source, *args, status=0):
        self.src.write_text(source, encoding="utf-8")
        return self.invoke(self.compiler, "build", self.src, "--offline", "--no-cache", *args,
                           status=status)

    def emit(self, source, *args):
        self.build(source, "--emit", "llvm", "-o", self.llvm, *args)
        return self.llvm.read_text(encoding="utf-8")

    def execute(self, source, expected, *args):
        self.build(source, "--standalone", "-o", self.exe, *args)
        self.assertEqual(self.invoke(self.exe), expected)

    def test_debug_layout(self):
        ir = self.emit(NESTED, "--debug")
        self.assertIn("{i32, [0 x ptr], [7 x i64]}", ir)
        for name, bits in (("Event", 512), ("Wrapper", 640)):
            self.assertIn(f'DW_TAG_union_type, name: "{name}", size: {bits}, align: 64', ir)
        # Even an arm containing just i32 and bool starts on a word boundary.
        case = re.search(r'!(\d+) = distinct !DICompositeType\(tag: DW_TAG_structure_type, '
                         r'name: "Event\.Value\.case"', ir)
        self.assertIsNotNone(case)
        self.assertRegex(ir, rf'name: "fields", scope: !{case[1]}, .*offset: 64\)')
        self.execute(NESTED, NESTED_OUT, "--debug")

    def test_managed_arms(self):
        runtime = self.runtime / "objects" / HOST / "standalone" / "eidos_format.o"
        for source, output in ((NESTED, NESTED_OUT), (SAVED, SAVED_OUT),
                               (SMALL, SMALL_OUT), (GENERIC, GENERIC_OUT)):
            with self.subTest(output=output):
                self.assertIn("[0 x ptr]", self.emit(source))
                self.assertEqual(self.invoke(instrument(self.llvm, HOST, runtime, 0)), output)
                self.execute(source, output, "--opt-level", "0", "--no-node-reuse")
                self.execute(source, output, "--opt-level", "3", "--specialization-budget", "0")

    def test_scalar_comparison(self):
        self.assertIn("{i32, [0 x ptr], [7 x i64]}", self.emit(PLAIN))
        self.execute(PLAIN, "(A(1, 2, 3, 4, 5, 6, 7), B(1, 2, 3, 4, 5, 6, 7), "
                     "false, true, false, true)\n")

    def test_shared_tail_loop_reclaims_temporary_storage(self):
        source = SMALL.replace("repeat(120,old)", "repeat(5000000,old)")
        flags = ("--opt-level", "0", "--specialization-budget", "0")
        ir = self.emit(source, *flags)
        self.assertIn("\nagain:\n", ir)
        loop = ir.split("\nagain:\n", 1)[1].split("\n}", 1)[0]
        self.assertIn("br label %again", loop)
        temps = loop.count("alloca {i32, [0 x ptr]")
        self.assertEqual(loop.count("call ptr @llvm.stacksave."), temps)
        self.assertEqual(loop.count("call void @llvm.stackrestore."), temps)
        self.execute(source, SMALL_OUT, *flags)

    def test_extended_alignment_falls_back(self):
        ir = self.emit(WIDE)
        self.assertIn("{i128, i128, i128, i128}", ir)
        self.assertNotIn("[0 x ptr]", ir)
        self.execute(WIDE, "(A(1, 2, 3, 4), B(1, 2, 3, 4, 5, 6, 7), false)\n")

    def test_c_abi_rejects_tagged_arguments(self):
        source = PLAIN.splitlines()[0] + '\nextern "C" readSignal: Signal ->{FFI} i32;\nmain :: () => 0;'
        diagnostic = self.build(source, "--emit", "llvm", "-o", self.llvm, status=1)
        self.assertIn("[E401] Signal ->{FFI} i32 cannot cross C ABI", diagnostic)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    CompactUnions.compiler = cli.compiler.resolve(strict=True)
    CompactUnions.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
