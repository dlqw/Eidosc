"""Build the standalone CHeaderIr tool and exercise its output with a native Eidos compiler."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
HEADER = """
typedef __UINT8_TYPE__ uint8_t;
typedef __INT32_TYPE__ int32_t;
typedef __UINT64_TYPE__ uint64_t;
typedef uint8_t Byte;
typedef Byte Octet;
typedef int32_t (*Change)(int32_t);
typedef enum { BAD_VALUE = -7, GOOD_VALUE = 11 } Status;
typedef struct { int32_t count; uint8_t mark; } Pair;
struct payload { Pair items; double weight; const void *address; };

uint64_t probe_width(Octet, int32_t);
int32_t applyOne(Change, int32_t);
Status flip(Status);
const void *get_slot(void);
void set_slot(int32_t);
struct payload transform(struct payload);
"""
C_CODE = """
#include "probe.h"
static int32_t value;
uint64_t probe_width(Octet a, int32_t b) {
    if (a != 255) return 11;
    if (b >= 0) return 22;
    if (b != -2147483647) return 33;
    return 0xFEDCBA9876543210ULL;
}
int32_t applyOne(Change f, int32_t x) { return f(x); }
Status flip(Status s) { return s == BAD_VALUE ? GOOD_VALUE : BAD_VALUE; }
const void *get_slot(void) { return &value; }
void set_slot(int32_t n) { value = n; }
struct payload transform(struct payload p) {
    if (p.address == &value) p.items.count += value;
    p.items.mark += 1;
    p.weight *= 2;
    return p;
}
"""
MAIN = """
@export pub inc :: i32 ->{FFI} i32 { (n) => n + 1 }
@callbackAddress(inc)
address :: () ->{IO} Memory.FunctionAddress(i32 ->{FFI} i32);

main :: () => unsafe {
    _ := Bind.Probe_ffi.set_slot(40);
    slot := Bind.Probe_ffi.get_slot();
    row := Bind.Probe_ffi.Payload(Bind.Probe_ffi.Pair(2, 248), 1.25, slot);
    result := Bind.Probe_ffi.transform(row);
    (Bind.Probe_ffi.probe_width(255, -2147483647), Bind.Probe_ffi.probe_width(254, -2147483647),
     Bind.Probe_ffi.probe_width(255, 2147483647), Bind.Probe_ffi.probe_width(255, -1),
     Bind.Probe_ffi.apply_one_with_callback(address(), 41),
     Bind.Probe_ffi.flip(Bind.Probe_ffi.bad_value()) == Bind.Probe_ffi.good_value(),
     result.items.count, result.items.mark, result.weight == 2.5, result.address == slot)
};
"""


def ctype(name, kind="typedef", **data):
    return dict(kind=kind, name=name, spelling=name, **data)


def fn(name, result, *args):
    return dict(name=name, return_type=result, params=[dict(type=t) for t in args])


def header():
    i32 = ctype("int32_t")
    ptr = ctype("const void *", "pointer", pointer_depth=1)
    status = ctype("Status", "enum")
    payload = ctype("struct payload", "struct")
    return dict(
        header="probe.h",
        typedefs=[dict(name="Octet", underlying="Byte"), dict(name="Byte", underlying="uint8_t"),
                  dict(name="Change", underlying="int32_t (*)(int32_t)")],
        enums=[dict(typedef_name="Status", underlying_is_signed=True, values=[
            dict(name="BAD_VALUE", value=-7), dict(name="GOOD_VALUE", value=11)])],
        structs=[
            dict(name="payload", size=24, alignment=8, fields=[
                dict(name="items", offset=0, size=8, type=ctype("Pair")),
                dict(name="weight", offset=8, type=ctype("double", "primitive")),
                dict(name="address", offset=16, type=ptr)]),
            dict(typedef_name="Pair", size=8, alignment=4, fields=[
                dict(name="count", offset=0, type=i32), dict(name="mark", offset=4, type=ctype("uint8_t"))])],
        functions=[
            fn("probe_width", ctype("uint64_t", is_unsigned=True), ctype("Octet"), i32),
            fn("applyOne", i32, ctype("Change", "functionPtr"), i32),
            fn("flip", status, status), fn("get_slot", ptr, ctype("void", "void")),
            fn("set_slot", ctype("void", "void"), i32), fn("transform", payload, payload)])


class BindgenTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory(prefix="eidos bindgen tools ")
        cls.addClassCleanup(temp.cleanup)
        tools = Path(temp.name)
        config = tools / "NuGet.Config"
        config.write_text("<configuration><packageSources><clear /></packageSources></configuration>")
        cls.env = dict(os.environ, EIDOS_RUNTIME_ROOT=str(cls.runtime), EIDOS_SYSROOT=str(ROOT),
                       DOTNET_CLI_TELEMETRY_OPTOUT="1", DOTNET_NOLOGO="1", DOTNET_CLI_HOME=str(tools))
        if os.name == "nt":
            import rebuild
            cls.env["LIB"] = str(rebuild.sdk()) + os.pathsep + cls.env.get("LIB", "")
        subprocess.run(["dotnet", "build", "src/Eidosc.Bindgen/Eidosc.Bindgen.csproj", "-c", "Release",
                        "--artifacts-path", tools, "--configfile", config, "--nologo", "-v:q",
                        "-p:UseSharedCompilation=false", "/nr:false"],
                       cwd=ROOT, env=cls.env, check=True, timeout=180)
        cls.dll = tools / "bin/Eidosc.Bindgen/release/Eidosc.Bindgen.dll"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="bindings ")
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.source = self.dir / "probe_ffi.eidos"
        self.checks = self.dir / "probe_shim.c"

    def invoke(self, *args, expected=0):
        run = subprocess.run(args, cwd=self.dir, env=self.env, capture_output=True, text=True,
                             encoding="utf8", errors="replace", timeout=180)
        self.assertEqual(run.returncode, expected, (args, run.stdout, run.stderr))
        return run

    def generate(self, data, *options, expected=0):
        (self.dir / "input.json").write_text(json.dumps(data))
        return self.invoke("dotnet", self.dll, "input.json", "--output", self.dir, *options, expected=expected)

    def test_native_records_scalars_pointers_and_callback(self):
        self.generate(header())
        first = self.source.read_bytes(), self.checks.read_bytes()
        self.generate(header())
        self.assertEqual(first, (self.source.read_bytes(), self.checks.read_bytes()))
        self.invoke(self.compiler, "check", self.source, "--offline")
        (self.dir / "Eidos.toml").write_text('[package]\nname="bindings"\nversion="0.1.0"\n'
                                           'entry="main.eidos"\n[modules]\nBind="probe_ffi.eidos"\n')
        (self.dir / "main.eidos").write_text(MAIN)
        (self.dir / "probe.h").write_text(HEADER)
        (self.dir / "probe.c").write_text(C_CODE)
        cc = [os.environ.get("CLANG", "clang"), "-std=c11", "-Wall", "-Wextra", "-Werror",
              "-ffreestanding", "-fno-stack-protector", "-c"]
        self.invoke(*cc, "probe_shim.c", "-o", "layout.o")
        self.invoke(*cc, "probe.c", "-o", "probe.o")
        p = self.invoke(self.compiler, "run", ".", "--offline", "--standalone", "--link", "probe.o")
        self.assertEqual(p.stdout.strip(), "(18364758544493064720, 11, 22, 33, 42, true, 42, 249, true, true)")

        (self.dir / "main.eidos").write_text(MAIN.replace("i32 ->{FFI} i32", "i64 ->{FFI} i64"))
        bad = self.invoke(self.compiler, "check", ".", "--offline", expected=1).stderr
        self.assertIn("E202", bad)
        self.assertIn("address()", bad)
        (self.dir / "probe.h").write_text(HEADER.replace("uint8_t mark;", "int32_t mark;"))
        self.assertIn("static assertion", self.invoke(*cc, "probe_shim.c", "-o", "bad.o", expected=1).stderr)

    def test_data_models_and_spelling(self):
        cases = [
            ("x86_64-pc-windows-msvc", "i32", "u32", "i8"),
            ("x86_64-unknown-linux-gnu", "i64", "u64", "i8"),
            ("aarch64-unknown-linux-gnu", "i64", "u64", "u8"),
        ]
        for target, signed, unsigned, char in cases:
            with self.subTest(target=target):
                types = ["int8_t", "uint8_t", "int16_t", "uint16_t", "int32_t", "uint32_t", "int64_t",
                         "uint64_t", "ptrdiff_t", "size_t", "const float", "double", "_Bool",
                         "long", "unsigned long", "char"]
                expected = ["i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "isize", "usize",
                            "f32", "f64", "bool", signed, unsigned, char]
                data = {"header": "lib-probe.h", "functions": [
                    fn("identity" + str(i), ctype(t, "primitive"), ctype(t)) for i, t in enumerate(types)]}
                self.generate(data, "--target", target, "--library", "lib-probe")
                source = self.dir / "lib-probe_ffi.eidos"
                text = source.read_text()
                self.assertIn("pub Lib_probe_ffi :: module", text)
                for i, t in enumerate(expected):
                    self.assertIn(f'extern "C" identity{i}: {t} ->{{FFI}} {t};', text)
                self.invoke(self.compiler, "check", source, "--offline")
                self.assertFalse((self.dir / "lib-probe_shim.c").exists())

    def test_explicit_callback_aliases_and_enum_range(self):
        i32 = ctype("int", "primitive")
        callback = ctype("handler", "function_ptr", return_type=i32, params=[dict(type=i32)])
        enums = [dict(name="Wide", underlying_is_signed=False, size=8,
                      values=[dict(name="TOP", value=2**64 - 1)])]
        data = dict(header="probe.h", enums=enums, functions=[
            fn("call", i32, callback), fn("get", callback), fn("addr", ctype("void", "void", pointer_depth=1)),
            fn("f", ctype("big"), ctype("tag", "const_qualified"))],
            typedefs=[dict(name="big", underlying="unsigned long long"), dict(name="tag", underlying="const int")])
        self.generate(data)
        text = self.source.read_text()
        for s in ["Memory.FunctionAddress(i32 ->{FFI} i32)", "top :: () -> u64", "get: () ->{FFI} usize",
                  "addr: () ->{FFI} usize", "f: i32 ->{FFI} u64"]:
            self.assertIn(s, text)
        self.invoke(self.compiler, "check", self.source, "--offline")
        data["functions"][0]["params"][0]["type"]["is_variadic"] = True
        self.assertIn("variadic", self.generate(data, expected=1).stderr)

    def test_explicit_typedefs_and_tags_use_separate_namespaces(self):
        scalar = ctype("bool")
        handle = ctype("node")
        tagged = ctype("node", "struct")
        data = dict(header="probe.h", typedefs=[
            dict(name="bool", underlying="int"), dict(name="node", underlying="struct node *")],
            structs=[dict(name="node", fields=[dict(name="next", type=handle),
                                                 dict(name="active", type=scalar)])],
            functions=[fn("active", scalar, ctype("const node", "const_qualified")),
                       fn("inspect", tagged, tagged), fn("valid", ctype("_Bool", "primitive"))])
        self.generate(data)
        text = self.source.read_text()
        for s in ["next: usize", "active: i32", "active: usize ->{FFI} i32",
                  "inspect: Node ->{FFI} Node", "valid: () ->{FFI} bool"]:
            self.assertIn(s, text)
        self.invoke(self.compiler, "check", self.source, "--offline")
        (self.dir / "probe.h").write_text("typedef int bool; typedef struct node *node;\n"
                                          "struct node { node next; bool active; };\n")
        self.invoke(os.environ.get("CLANG", "clang"), "-std=c11", "-ffreestanding",
                    "-c", self.checks, "-o", "layout.o")

    def test_reject_conflicting_abi_metadata(self):
        data = header()
        i32 = ctype("int", "primitive")
        callback = dict(return_type=i32, params=[dict(type=i32)])
        broken = [
            ("wrong_sign", ctype("int32_t", is_unsigned=True), "signedness"),
            ("wrong_enum", ctype("Status", "enum", is_unsigned=True), "signedness"),
            ("wrong_name", dict(ctype("double", "primitive"), name="int"), "spelling"),
            ("wrong_long", ctype("long", "primitive", size=8 if os.name == "nt" else 4), "size"),
            ("wrong_kind", ctype("int", "void"), "void"),
            ("wrong_text", ctype("double (*)(double)", "function_ptr", **callback), "prototype"),
            ("wrong_alias", ctype("Change", "function_ptr", return_type=ctype("double"),
                                  params=[dict(type=i32)]), "prototype"),
            ("incomplete", ctype("Change", "function_ptr", return_type=i32), "prototype"),
            ("too_deep", ctype("Change", "function_ptr", pointer_depth=2), "pointer"),
            ("bad_convention", ctype("Change", calling_convention="vectorcall"), "convention"),
        ]
        data["functions"].extend(fn(name, i32, t) for name, t, _ in broken)
        result = self.generate(data, expected=1)
        self.assertFalse(self.source.exists())
        self.assertFalse(self.checks.exists())
        for name, _, message in broken:
            self.assertRegex(result.stderr, rf"function {name}: .*{message}")
        result = self.generate(data, "--allow-partial")
        self.assertEqual(result.stderr.count("Skipped:"), len(broken))
        text = self.source.read_text()
        for name, _, _ in broken:
            self.assertNotIn(name, text)
        for good in [ctype("Change", "function_ptr", pointer_depth=1, **callback),
                     ctype("int (*)(int)", "function_ptr", **callback)]:
            data = header()
            data["functions"][1]["params"][0]["type"] = good
            self.generate(data)
            self.assertEqual(self.source.read_text(), text)

    def test_unknown_properties_and_legacy_ir(self):
        data = header()
        data["functions"][0]["is_varadic"] = True
        self.assertIn("is_varadic", self.generate(data, "--allow-partial", expected=1).stderr)
        self.assertFalse(self.source.exists())
        self.assertFalse(self.checks.exists())
        old = dict(Kind=1, name="int", spelling="int", IsPointer=False, IsCharPointer=False,
                   IsVoidPointer=False, IsStructValue=False, IsEnumValue=False)
        data = dict(header="probe.h", functions=[fn("width", ctype("size_t"), old)],
                    typedefs=[dict(name="size_t", underlying="unsigned long long")])
        self.generate(data)
        self.assertIn("width: i32 ->{FFI} usize", self.source.read_text())
        data["typedefs"][0]["underlying"] = "int"
        self.assertIn("conflicting typedef", self.generate(data, expected=1).stderr)
        data = header()
        data["typedefs"].append(dict(name="Pair", underlying="uint64_t"))
        self.assertIn("conflicting typedef", self.generate(data, expected=1).stderr)

    def test_check_default_enum_signedness(self):
        data = dict(header="probe.h", enums=[dict(typedef_name="Status", values=[dict(name="OK", value=0)])])
        self.generate(data)
        (self.dir / "probe.h").write_text("typedef unsigned int Status;\n")
        cc = [os.environ.get("CLANG", "clang"), "-std=c11", "-ffreestanding",
              "-c", self.checks, "-o", "layout.o"]
        self.assertIn("static assertion", self.invoke(*cc, expected=1).stderr)
        data["enums"][0]["underlying_is_signed"] = False
        self.generate(data)
        self.invoke(*cc)

    def test_restore_checks_when_publishing_source_fails(self):
        self.source.mkdir()
        self.generate(header(), expected=1)
        self.assertFalse(self.checks.exists())
        self.checks.write_text("previous checks")
        self.generate(header(), expected=1)
        self.assertEqual(self.checks.read_text(), "previous checks")
        self.assertEqual(set(self.dir.iterdir()), {self.checks, self.source, self.dir / "input.json"})

    def test_report_invalid_declarations_before_publishing(self):
        self.generate(header())
        before = self.source.read_bytes(), self.checks.read_bytes()
        i32 = ctype("int32_t")
        broken = [
            (dict(fn("format", i32), is_variadic=True), "variadic"),
            (fn("raw", i32, ctype("Unknown", "typedef")), "unresolved"),
            (fn("array", i32, ctype("int[3]", "array")), "array"),
            (fn("empty", i32, ctype("void", "void"), i32), "void"),
            (fn("bad_fn", i32, ctype("Callback", "function_ptr")), "prototype"),
            (fn("bad_record", ctype("Unknown", "struct")), "layout"),
            (dict(fn("unsupported", i32), calling_convention="vectorcall"), "convention"),
            (fn("match", i32), "reserved"),
            (dict(fn("internal_func", i32), is_static=True), "externally linked"),
            (fn("bad_width", ctype("uint64_t", size=4)), "size"),
        ]
        data = header()
        data["functions"] += [f for f, _ in broken]
        result = self.generate(data, expected=1)
        for f, message in broken:
            self.assertIn(f["name"], result.stderr)
            self.assertIn(message, result.stderr)
        self.assertEqual(before, (self.source.read_bytes(), self.checks.read_bytes()))
        result = self.generate(data, "--allow-partial")
        self.assertEqual(result.stderr.count("Skipped:"), len(broken))
        self.assertEqual(before, (self.source.read_bytes(), self.checks.read_bytes()))
        self.generate(header(), "--library", "../outside", expected=1)
        self.generate(header(), "--output", expected=1)
        self.generate(header(), "--bad", expected=1)
        self.assertEqual(before, (self.source.read_bytes(), self.checks.read_bytes()))

    def test_invalid_layouts_and_aliases(self):
        for change, spelling in [
            ({"size": 10}, "size"), ({"alignment": 16}, "alignment"),
            ({"is_union": True}, "union"), ({"is_packed": True}, "packed"),
            ({"fields": [dict(name="x", type=ctype("Pair"))]}, "recursive"),
            ({"fields": [dict(name="x", type=ctype("uint8_t"), is_bitfield=True)]}, "bit-field"),
            ({"fields": [dict(name="x", type=ctype("uint8_t"), offset=3)]}, "offset"),
        ]:
            data = header()
            data["structs"][1].update(change)
            self.assertIn(spelling, self.generate(data, expected=1).stderr)
        data = header()
        data["typedefs"][1]["underlying"] = "Octet"
        self.assertIn("cyclic typedef", self.generate(data, expected=1).stderr)
        data = header()
        data["enums"][0]["underlying_is_signed"] = False
        self.assertIn("does not fit", self.generate(data, expected=1).stderr)
        data = header()
        data["functions"].append(fn("flip", ctype("int")))
        self.assertIn("duplicate", self.generate(data, expected=1).stderr)
        self.generate({"header": "probe.h", "functions": [None]}, expected=1)
        self.generate({"header": "probe.h", "functions": [{"name": "foo"}]}, expected=1)
        self.assertFalse(self.source.exists())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("runtime", type=Path)
    cli, remaining = parser.parse_known_args()
    BindgenTest.compiler = cli.compiler.resolve(strict=True)
    BindgenTest.runtime = cli.runtime.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
