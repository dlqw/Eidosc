"""Exercise project creation through the rebuilt self-hosted compiler."""
import argparse
import concurrent.futures
import os
from pathlib import Path
import shutil
import subprocess
import unittest

import test_maintenance as suite


class Scaffold(unittest.TestCase):
    setUp = suite.Maintenance.setUp
    invoke = suite.Maintenance.invoke

    def snapshot(self):
        files = {}
        for path in self.root.rglob("*"):
            data = os.readlink(path) if path.is_symlink() else path.read_bytes() if path.is_file() else None
            files[path.relative_to(self.root).as_posix()] = path.lstat().st_ino, data
        return files

    def rejected(self, *args, status=1):
        before = self.snapshot()
        out, err = self.invoke(*args, status=status)
        self.assertEqual(out, "")
        self.assertTrue(err)
        self.assertEqual(self.snapshot(), before)
        return err

    def test_application(self):
        self.invoke("new", "apps/hello-world")
        project = self.root / "apps/hello-world"
        self.assertEqual((project / "Eidos.toml").read_bytes(),
                         b'[package]\nname = "hello-world"\nversion = "0.1.0"\nentry = "src/main.eidos"\n')
        self.assertEqual((project / "Eidos.lock").read_bytes(), b"format = 1\npackages = []\n")
        self.assertEqual(self.invoke("fmt", project, "--offline", "--check"), ("", ""))
        self.assertEqual(self.invoke("check", project, "--locked", "--offline"), ("", ""))
        self.assertEqual(self.invoke("interpret", project, "--locked", "--offline"), ("Hello, World!\n", ""))
        self.assertFalse(list(self.root.rglob(".eidos-*")))
        self.assertIn("already exists", self.rejected("new", project))
        self.assertIn("Eidos.toml", self.rejected("init", project))

    def test_native_application(self):
        self.invoke("new", "--bin", "demo")
        self.assertEqual(self.invoke("run", "demo", "--locked", "--offline", "--standalone", "--no-cache"),
                         ("Hello, World!\n", ""))

    def test_library_dependency(self):
        self.invoke("new", "math", "--lib", "--name", "my_math")
        self.invoke("check", "math", "--locked", "--offline")
        self.invoke("fmt", "math", "--check", "--offline")
        self.invoke("new", "client")
        project = self.root / "client"
        with (project / "Eidos.toml").open("ab") as f:
            f.write(b'\n[dependencies]\nMath = { path = "../math", package = "my_math", version = "^0.1" }\n')
        (project / "src/main.eidos").write_bytes(b"main :: () => Math.add(20, 22);\n")
        self.invoke("lock", project, "--offline")
        self.assertEqual(self.invoke("interpret", project, "--locked", "--offline"), ("42\n", ""))

    def test_init_default_directory(self):
        # The temporary directory's name contains spaces.
        self.assertIn("--name", self.rejected("init"))
        self.source.write_bytes(b"unrelated")
        self.invoke("init", "--name", "demo")
        self.assertEqual(self.source.read_bytes(), b"unrelated")
        self.assertEqual(self.invoke("interpret", ".", "--locked", "--offline"), ("Hello, World!\n", ""))
        self.assertIn("Eidos.toml", self.rejected("init", "--name", "demo"))

    def test_existing_sources(self):
        for entry in ("main.eidos", "lib.eidos", "src/main.eidos", "src/lib.eidos"):
            with self.subTest(entry=entry):
                project = self.root / entry.replace("/", "_").replace(".", "_")
                path = project / entry
                path.parent.mkdir(parents=True)
                path.write_bytes(b"// preserve bytes\r\nmain :: () => 42;")
                identity = path.stat().st_ino
                self.invoke("init", project)
                self.assertIn(f'entry = "{entry}"', (project / "Eidos.toml").read_text())
                self.assertEqual(self.invoke("interpret", project, "--locked", "--offline"), ("42\n", ""))
                self.assertEqual((path.stat().st_ino, path.read_bytes()),
                                 (identity, b"// preserve bytes\r\nmain :: () => 42;"))
                self.assertEqual(list(project.rglob("*.eidos")), [path])

    def test_ambiguous_entry_and_selection(self):
        (self.root / "src").mkdir()
        (self.root / "src/main.eidos").write_bytes(b"main :: () => 1;")
        (self.root / "lib.eidos").write_bytes(b"pub f :: () => 2;")
        message = self.rejected("init", "--name", "demo")
        for fragment in ("src/main.eidos", "lib.eidos", "--entry"):
            self.assertIn(fragment, message)
        self.invoke("init", "--bin", "--name", "demo")
        self.assertEqual(self.invoke("interpret", ".", "--locked", "--offline"), ("1\n", ""))

    def test_explicit_entry(self):
        project = self.root / "my project"
        directory = project / "code"
        directory.mkdir(parents=True)
        path = directory / "问 候.eidos"
        path.write_bytes(b"main :: () => 123;\n")
        self.invoke("init", project, "--name", "demo", "--entry", r".\code\问 候.eidos")
        self.assertIn('entry = "code/问 候.eidos"', (project / "Eidos.toml").read_text(encoding="utf8"))
        self.assertFalse((project / "src").exists())
        self.assertEqual(self.invoke("interpret", project, "--locked", "--offline"), ("123\n", ""))

    def test_reject_invalid_entries(self):
        project = self.root / "project"
        project.mkdir()
        self.source.write_bytes(b"must not be adopted")
        (project / "directory.eidos").mkdir()
        for entry in ("missing.eidos", "../input.eidos", "file.txt", r"C:\other.eidos",
                      "/abs.eidos", str(self.source), "directory.eidos", "src/../../input.eidos"):
            with self.subTest(entry=entry):
                self.rejected("init", project, "--entry", entry)

    def test_collisions(self):
        project = self.root / "demo"
        self.rejected("init", project)
        project.mkdir()
        self.rejected("new", project)
        for name in ("Eidos.toml", "Eidos.lock", "src"):
            path = project / name
            path.write_bytes(b"keep")
            self.assertIn(name, self.rejected("init", project))
            path.unlink()
        (project / "src/main.eidos").mkdir(parents=True)
        self.rejected("init", project)
        self.source.write_bytes(b"keep")
        self.rejected("new", self.source, "--name", "demo")
        self.rejected("init", self.source, "--name", "demo")

    def test_links(self):
        project = self.root / "demo"
        project.mkdir()
        target = self.root / "outside"
        target.mkdir()
        try:
            (project / "src").symlink_to(target, target_is_directory=True)
        except OSError as error:
            if os.name == "nt" and error.winerror == 1314:
                self.skipTest("Windows requires permission to create symbolic links")
            raise
        self.rejected("init", project)
        self.assertEqual(list(target.iterdir()), [])
        (project / "src").unlink()
        (project / "main.eidos").symlink_to(target / "missing")
        self.rejected("init", project)
        self.assertTrue((project / "main.eidos").is_symlink())

    def test_help_and_usage(self):
        for cmd in ("new", "init"):
            out, _ = self.invoke(cmd, "--help")
            self.assertIn(f"eidosc {cmd}", self.invoke("--help")[0])
            self.assertIn("--lib", out)
            self.assertEqual(self.invoke(cmd, "-h"), (out, ""))
        self.assertEqual(self.snapshot(), {})
        for args in [("new",), ("new", "--name", "demo"), ("new", "--bad"), ("new", "a", "b"),
                     ("new", "demo", "--entry", "a.eidos"), ("init", "--lib", "--bin"),
                     ("init", "--entry"), ("init", "--bin", "--entry", "input.eidos"),
                     ("init", "--name", "--lib"), ("new", "demo", "--name"),
                     ("init", "--name", "a", "--name", "b"), ("init", "--lib", "--lib"),
                     ("new", "a", "--name", "a.b"), ("new", "--")]:
            with self.subTest(args=args):
                self.assertIn("usage:", self.rejected(*args, status=2))
        self.rejected("new", "no parent/bad name")
        self.invoke("new", "--name", "Demo-1", "--", "-demo")
        self.invoke("check", "./-demo", "--locked", "--offline")

    def test_init_library(self):
        project = self.root / "库 项目"
        (project / "src").mkdir(parents=True)
        keep = project / "src/data.txt"
        keep.write_bytes(b"keep")
        self.invoke("init", "--lib", project, "--name", "tools")
        self.assertEqual(keep.read_bytes(), b"keep")
        self.assertTrue((project / "src/lib.eidos").is_file())
        self.invoke("check", project, "--locked", "--offline")

    def test_late_conflict_rollback(self):
        # Call the real writer after preflight, with a destination that another
        # writer has already claimed. Both the source and lock must roll back.
        fixture = self.root / "compiler"
        shutil.copytree(suite.ROOT / "compiler", fixture)
        (fixture / "src/main.eidos").write_text("""
attempt :: Text ->{IO} Result(Text, ()) {
    (path) => {
        root := Location.child(Location.current()?, path)?;
        ScaffoldFiles.install(root, false, "src/main.eidos", Some("new"), "new manifest")
    },
}
main :: () => (attempt("late"), attempt("occupied"), attempt("empty"));
""", encoding="utf8")
        for name in ("late", "occupied", "empty"):
            project = self.root / name
            project.mkdir()
            if name != "late":
                (project / "src").mkdir()
            conflict = "src/main.eidos" if name == "occupied" else "Eidos.toml"
            (project / conflict).write_bytes(b"untouched")
        before = self.snapshot()
        out, _ = self.invoke("interpret", fixture, "--locked", "--offline")
        self.assertEqual(out.count("Err("), 3, out)
        self.assertNotIn("cleanup failed", out)
        self.assertEqual(self.snapshot(), before)

    def test_concurrent_writers(self):
        for command, name in (("new", "new"), ("init", "empty"), ("init", "existing")):
            project = self.root / name
            if command == "init":
                project.mkdir()
            if name == "existing":
                (project / "src").mkdir()

            def create(index):
                kind = "--lib" if index % 2 else "--bin"
                return subprocess.run([self.compiler, command, project, kind], cwd=self.root,
                                      timeout=30, capture_output=True).returncode

            with concurrent.futures.ThreadPoolExecutor(max_workers=6) as executor:
                results = list(executor.map(create, range(6)))
            self.assertEqual(sorted(results), [0, 1, 1, 1, 1, 1])
            self.assertEqual(len(list(project.rglob("*.eidos"))), 1)
            entry = "lib.eidos" if results.index(0) % 2 else "main.eidos"
            self.assertTrue((project / "src" / entry).is_file())
            self.assertFalse(list(self.root.rglob(".eidos-*")))
            self.invoke("check", project, "--locked", "--offline")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("compiler", type=Path)
    args, remaining = cli.parse_known_args()
    Scaffold.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
