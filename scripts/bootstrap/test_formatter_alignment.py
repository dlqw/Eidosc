"""End-to-end layout, configuration and non-writing modes of eidosc fmt."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
SHORT = "main::(){b:=2;alpha:=1;b+alpha}"
ALIGNED = """main :: () {
    b     := 2;
    alpha := 1;
    b + alpha
}
"""


class FormatterAlignment(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.config = self.root / "eidosfmt.toml"

    def invoke(self, *args, src=b"", status=0):
        p = subprocess.run(
            [self.compiler, "fmt", *args], cwd=self.root, timeout=30,
            env=dict(os.environ, EIDOS_SYSROOT=str(ROOT)),
            input=src.encode() if isinstance(src, str) else src, capture_output=True)
        self.assertEqual(p.returncode, status, (args, p.stderr[:1024], p.stdout[:300]))
        if not status:
            self.assertEqual(p.stderr, b"")
        return p.stdout.decode(), p.stderr.decode()

    def layout(self, source, *flags):
        result, _ = self.invoke("-", *flags, src=source)
        self.assertEqual(self.invoke(*flags, "-", "--stdout", src=result)[0], result)
        self.assertEqual(self.invoke("-", "--check", *flags, src=result), ("", ""))
        return result

    def test_memo_caption(self):
        expected = """memoCaption :: () -> bool {
    () => {
        playing  := Player(true, "A", "B", 0);
        queued   := playing with { queue = "C" };
        paused   := queued with { playing = false };
        active   := Some(memoize(None, 0, playing, @tracked(caption)));
        preview  := Some(memoize(active, 0, paused, @tracked(caption)));
        kept     := reuse(active, 0, queued) == Some("A");
        switched := Option.isNone(reuse(active, 0, paused));
        hidden   := reuse(preview, 0, paused with { track = "D" }) == Some("C");
        kept && switched && hidden
    }
}
"""
        self.assertEqual(self.layout(" ".join(expected.split())), expected)

    def test_local_groups(self):
        src = """main::(){x:=1;abc:=2;excessivelyLongName:=3;p:=4;abc:=5;

        single:=6;
        // boundary
        a:=1;// foo
        beta:=200;// beta
        x:=0;x}"""
        self.assertEqual(self.layout(src), """main :: () {
    x   := 1;
    abc := 2;
    excessivelyLongName := 3;
    p   := 4;
    abc := 5;

    single := 6;
    // boundary
    a    := 1;   // foo
    beta := 200; // beta
    x    := 0;
    x
}
""")

    def test_alignment_budget_and_width(self):
        unaligned = ALIGNED.replace("b     :=", "b :=")
        self.assertEqual(self.layout(SHORT, "--max-padding", "4"), ALIGNED)
        for flags in (["--max-padding", "0"], ["--max-padding", "3"], ["--no-align"]):
            self.assertEqual(self.layout(SHORT, *flags), unaligned)
        long = 'main::(){a:="123456789012345678901234567";abcdefgh:=2;p:=3;abc:=4;p}'
        self.assertIn("a        :=", self.layout(long))
        narrow = self.layout(long, "--line-width", "40")
        self.assertIn('a := "', narrow)
        self.assertIn("p        := 3;", narrow)
        self.assertLessEqual(max(map(len, narrow.splitlines())), 40)
        # Type, assignment and trailing comment share the same per-line budget.
        short = self.layout("main::(){a:i32=1;// a\nabc:usize=300;// b\na}", "--max-padding", "2")
        self.assertIn("a:   i32 = 1; // a", short)

    def test_declarations_fields_arms_and_generators(self):
        text = self.layout("""Pair::union{Pair(
            id:i32,displayName:Text)}
            one::()=>1;longer::()=>2;

            code::Option(i32)->i32{(Some(value))=>value,(None)=>0}
            main::(){
            a:i32=1;beta:Text=":=";
            p:=Pair {
              id=a,displayName=beta};
            q:=p with {
              id+=1,displayName="大"};
            @collect{x<-[1,2];veryLong<-[3,4];x+veryLong}}""")
        for part in [
            "id:          i32,\n        displayName: Text",
            "one    :: () => 1;\nlonger :: () => 2;",
            "(Some(value)) => value,\n    (None)        => 0",
            'a:    i32  = 1;\n    beta: Text = ":=";',
            "id          = a,\n        displayName = beta",
            'id         += 1,\n        displayName = "大"',
            "x        <- [1, 2];\n        veryLong <- [3, 4];",
        ]:
            self.assertIn(part, text)

    def test_display_columns_and_quoted_tokens(self):
        src = 'f::Text->i32{("中")=>1,("aa")=>2,("😀")=>3,("e\u0301")=>4,(_)=>0}'
        text = self.layout(src)
        for i, s in enumerate(("中", "aa", "😀"), 1):
            self.assertIn(f'("{s}") => {i}', text)
        self.assertIn('("e\u0301")  => 4', text)
        src = 'main::(){s:="// :=";// a\nother:="p";// b\nother}'
        self.assertIn('s     := "// :="; // a\n    other := "p";     // b', self.layout(src))

    def test_stdin_checks_utf8_and_chunk_boundary(self):
        self.assertEqual(self.invoke("-", "--check", src=SHORT, status=1), ("<stdin>\n", ""))
        source = "// " + "a" * 65532 + "😀\n" + SHORT
        self.assertEqual(self.layout(source), source[:-len(SHORT)] + ALIGNED)
        self.assertIn("UTF-8", self.invoke("-", src=b"\xff", status=1)[1])
        self.assertEqual(self.invoke("-", src="main :: () {", status=1)[0], "")

    def test_cli_validation(self):
        for flags in (["--align", "--no-align"], ["--config"], ["--check", "--stdout"],
                      ["--indent-width", "0"], ["--line-width", "241"],
                      ["--line-width", "39"], ["--max-padding", "41"],
                      ["--max-padding", "2", "--max-padding", "3"]):
            with self.subTest(flags=flags):
                self.assertTrue(self.invoke("-", *flags, src=SHORT, status=2)[1])

    def test_config_and_overrides(self):
        self.config.write_bytes(b"align = false # under review\r\nmax_padding = 3\r\nindent_width = 2\r\n")
        off = ALIGNED.replace("b     :=", "b :=").replace("    ", "  ")
        self.assertEqual(self.layout(SHORT), off)
        self.assertEqual(self.layout(SHORT, "--max-padding", "5"), off)
        self.assertEqual(self.layout(SHORT, "--align"), off)
        flags = ("--align", "--max-padding", "4", "--indent-width", "4")
        self.assertEqual(self.layout(SHORT, *flags), ALIGNED)
        (self.root / "other.toml").write_bytes(b"line_width = 110\n")
        self.assertEqual(self.layout(SHORT, "--config", "other.toml"), ALIGNED)

    def test_manifest_boundary_and_explicit_config(self):
        self.config.write_bytes(b"bad_key = 42\n")
        root = self.root / "nested"
        sources = root / "src"
        sources.mkdir(parents=True)
        (root / "Eidos.toml").write_bytes(
            b'[package]\nname = "nested"\nversion = "0.1.0"\nentry = "src/main.eidos"\n')
        file = sources / "main.eidos"
        file.write_bytes(SHORT.encode())
        args = (file, "--offline", "--stdout")
        self.assertEqual(self.invoke(*args)[0], ALIGNED)
        (root / "eidosfmt.toml").write_bytes(b"align = false\n")
        self.assertEqual(self.invoke(*args)[0], ALIGNED.replace("b     :=", "b :="))
        self.assertIn("bad_key", self.invoke(*args, "--config", self.config, status=1)[1])
        self.assertEqual(file.read_bytes(), SHORT.encode())

    def test_long_group_with_trailing_comments(self):
        count = 4096
        body = "".join(f"n{i}:={i};// comment {i}\n" for i in range(count))
        rows = self.layout("main::(){" + body + "n0}").splitlines()[1:-2]
        self.assertEqual(len(rows), count)
        for anchor in (":=", "//"):
            self.assertEqual(len({row.index(anchor) for row in rows}), 1)

    def test_project_scope_preview_and_validation(self):
        sub = self.root / "sub"
        sub.mkdir()
        (self.root / "Eidos.toml").write_bytes(
            b'[package]\nname = "layout"\nversion = "0.1.0"\nentry = "main.eidos"\n'
            b'[modules]\nPart = "sub/part.eidos"\n')
        entry = self.root / "main.eidos"
        module = sub / "part.eidos"
        other = sub / "ignored.eidos"
        for path in (entry, module, other):
            path.write_bytes(SHORT.encode())
        self.config.write_bytes(b"align = false\n")
        config = sub / "eidosfmt.toml"
        for bad, message in (("indent_width = 9", "indent_width"), ("broken = true", "unknown"),
                             ("align = true\nalign = false", "duplicate"), ("max_padding = 1.0", "integer")):
            config.write_bytes(bad.encode())
            err = self.invoke(".", "--offline", status=1)[1]
            self.assertIn(message, err)
            self.assertIn("eidosfmt.toml", err)
            self.assertEqual(entry.read_bytes(), SHORT.encode())
            self.assertEqual(module.read_bytes(), SHORT.encode())
        config.write_bytes(b"indent_width = 2\n")
        unaligned = ALIGNED.replace("b     :=", "b :=")
        self.assertEqual(self.invoke(".", "--offline", "--stdout")[0], unaligned)
        out, _ = self.invoke(".", "--offline", "--check", status=1)
        self.assertEqual({Path(x).name for x in out.splitlines()}, {"part.eidos", "main.eidos"})
        self.assertEqual(entry.read_bytes(), SHORT.encode())
        self.assertEqual(self.invoke("--offline", ".")[0], out)
        self.assertEqual(entry.read_bytes(), unaligned.encode())
        self.assertEqual(module.read_bytes(), ALIGNED.replace("\n    ", "\n  ").encode())
        self.assertEqual(other.read_bytes(), SHORT.encode())
        self.assertEqual(self.invoke(".", "--offline", "--check"), ("", ""))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler", type=Path)
    args, remaining = parser.parse_known_args()
    FormatterAlignment.compiler = args.compiler.resolve()
    unittest.main(argv=[__file__, *remaining])
