"""Test the order of a runtime build without installing a previous runtime."""
import argparse
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import unittest

from seed import ROOT

WINDOWS = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"
ARM = "aarch64-unknown-linux-gnu"
HOST = WINDOWS if os.name == "nt" else ARM if platform.machine() == "aarch64" else LINUX
BARE = ("x86_64-unknown-none-elf", "aarch64-none-elf")
SERVICES = {"eidos_host_" + key for key in ("alloc", "realloc", "free", "abort")}
PUBLIC = set("""arg atomic category clock close codec codec_size f32 f64 fixed
    locale matches net net_capacity open parse_f32 parse_f64 parse_integer pause
    read_block render replace_copy replace_length scalars seed shift sleep split
    stdio system terminal text trim try_close try_open unicode unicode_size utf8 valid_prefix
    wait_word wide write zone zone_offset""".split())
REQUIRED = {"eidos_rt_" + key for key in PUBLIC} | SERVICES | {
    "eidos_start", "eidos_host_main", "eidos_host_putchar", "eidos_cpu_count", "eidos_join", "eidos_launch",
    "eidos_lock", "eidos_unlock", "eidos_release", "eidos_reserve",
}
ARENA = (ROOT / "examples/freestanding/arena.eidos").read_text(encoding="utf-8")
MANAGED = (ROOT / "examples/freestanding/managed.eidos").read_text(encoding="utf-8")
# This test host only exercises exit status and the arena. An attempted
# write is a test failure. The production hosts have separate I/O tests.
START = """
@host(putchar) @noalloc
rejectOutput :: i32 ->{IO} i32 { (_) => -1, }
extern "C" eidos_main: i32 -> usize ->{FFI} i32;
"""
WIN_ENTRY = """
extern "C" ExitProcess: i32 ->{FFI} ();
@export
pub eidos_start :: () ->{FFI} () {
    () => unsafe { ExitProcess(eidos_main(0,0)) },
}
"""
UNIX_ENTRY = """
extern "C" eidos_syscall: usize -> usize -> usize -> usize -> usize -> usize -> usize ->{FFI} usize;
@export
pub eidos_start :: usize ->{FFI} () {
    (stack) => unsafe {
        code := eidos_main(0, stack + 8);
        _ := eidos_syscall(EXIT_GROUP, Int.wrapCast(code), 0, 0, 0, 0, 0);
        ()
    },
}
"""
STATUS = """main :: () {
    a := Array.append([40], 2);
    Process.status(Int.wrapCast(fold(fn(x,y) { x+y }, 0, a)))
}"""


def file_request_probe(directory, target, runtime):
    """Call the runtime ABI directly with data which Text cannot express."""
    cases = [(b"", 2), (b"a", 2), (b"\0b", 2), (b"a\0", 2), (b"a\0b\0c", 2),
             (b"a\0\x80", 6), (b"\xc0\x80\0b", 6), (b"x" * 65536 + b"\0b", 2)]
    module = ["declare i32 @eidos_rt_system(i32, i64, i64, i64, i64, i64)"]
    calls = [("0", 1, 2), ("-2", 4, 2)]
    for i, (data, status) in enumerate(cases):
        encoded = "".join(f"\\{x:02x}" for x in data)
        module.append(f'@p{i} = private constant [{len(data)} x i8] c"{encoded}"')
        calls.append((f"ptrtoint (ptr @p{i} to i64)", len(data), status))
    module += ["define i32 @eidos_main(i32 %argc, i64 %argv) {", "%result = alloca i64",
               "store i64 73, ptr %result", "%out = ptrtoint ptr %result to i64"]
    previous = "0"
    for op in (10, 12, 13):
        for i, (p, length, code) in enumerate(calls):
            key = op * 10 + i
            module += [f"%r{key} = call i32 @eidos_rt_system(i32 {op}, i64 {p}, i64 {length}, "
                       "i64 0, i64 0, i64 %out)",
                       f"%ok{key} = icmp eq i32 %r{key}, {code}",
                       f"%s{key} = select i1 %ok{key}, i32 {previous}, i32 {key}"]
            previous = f"%s{key}"
    module += ["%v = load i64, ptr %result", "%unchanged = icmp eq i64 %v, 73",
               f"%status = select i1 %unchanged, i32 {previous}, i32 200", "ret i32 %status", "}"]
    src = directory / "requests.ll"
    obj = directory / "requests.o"
    image = directory / ("requests.exe" if target == WINDOWS else "requests")
    src.write_text("\n".join(module) + "\n", encoding="ascii")
    subprocess.run([os.getenv("LLC", "llc"), "-mtriple=" + target, "-filetype=obj",
                    src, "-o", obj], check=True, timeout=120)
    return link_probe(target, image, runtime, obj)


def link_probe(target, image, runtime, *objects):
    if target == WINDOWS:
        flags = [os.getenv("LLD_LINK", "lld-link"), "/entry:eidos_start", "/subsystem:console",
                 "/nodefaultlib", "/out:" + str(image), "kernel32.lib", "shell32.lib",
                 "ws2_32.lib", "bcrypt.lib", "synchronization.lib"]
    else:
        flags = [os.getenv("LD_LLD", "ld.lld.exe" if os.name == "nt" else "ld.lld"), "-static", "-e", "_start", "-o", image]
    subprocess.run([*flags, *objects, runtime], check=True, timeout=120)
    return image


def entry(target):
    if target == WINDOWS:
        return WIN_ENTRY
    return UNIX_ENTRY.replace("EXIT_GROUP", "94" if target == ARM else "231")


def failure_runtime(target):
    stop = ("ExitProcess(87)" if target == WINDOWS else
            "_ := eidos_syscall(" + ("94" if target == ARM else "231") +
            ", 87, 0, 0, 0, 0, 0); ()")
    heap = ARENA.replace("allocate(units(bytes)) orelse 0", "0")
    heap = heap.replace("abort :: () ->{IO} () {\n        () => (),",
                        "abort :: () ->{FFI, IO} () {\n        () => unsafe { " + stop + " },")
    if stop not in heap:
        raise ValueError("arena changed")
    startup = entry(target).replace('extern "C"', '@platform\nextern "C"')
    if target == WINDOWS:
        startup = startup.replace("ExitProcess: i32", "ExitProcess: u32").replace(
            "ExitProcess(eidos_main(0,0))", "ExitProcess(Int.wrapCast(eidos_main(0,0)))")
    return heap + START + startup


class RuntimeOrder(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="runtime build ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.env = dict(os.environ, EIDOS_SYSROOT=str(ROOT),
                        EIDOS_RUNTIME_ROOT=str(self.root / "absent"))

    def invoke(self, *args, status=0):
        p = subprocess.run(args, env=self.env, cwd=self.root, capture_output=True, timeout=120)
        self.assertEqual(p.returncode, status, (args, p.stderr.decode(errors="replace")))
        self.assertEqual(list(self.root.glob(".eidos-*")), [])
        return p

    def build(self, text, target, name, emit="obj", *, extra=(), error=None):
        src = self.root / (name + ".eidos")
        src.write_text(text, encoding="utf-8")
        dest = self.root / name
        self.assertFalse(dest.exists())
        mode = "--standalone" if emit == "exe" else "--freestanding"
        p = self.invoke(self.compiler, "build", src, "--offline", "--no-cache", mode,
                        "--target", target, "--emit", emit, "-o", dest, *extra,
                        status=1 if error else 0)
        if error:
            self.assertIn(error, p.stderr.decode())
            self.assertFalse(dest.exists())
        else:
            self.assertTrue(dest.is_file())
        return dest

    def symbols(self, path, undefined):
        mode = "--undefined-only" if undefined else "--defined-only"
        out = self.invoke(os.getenv("LLVM_NM", "llvm-nm"), mode, "--extern-only",
                          "--just-symbol-name", path)
        return set(out.stdout.decode().splitlines())

    def test_allocator_and_consumer(self):
        for i, target in enumerate(BARE):
            with self.subTest(target=target):
                heap = self.build(ARENA, target, f"heap{i}.o")
                self.assertEqual(self.symbols(heap, False), SERVICES)
                self.assertFalse(self.symbols(heap, True))
                caller = self.build(MANAGED, target, f"consumer{i}.o")
                self.assertEqual(self.symbols(caller, True), SERVICES)
                combined = self.build(ARENA + "\n" + MANAGED, target, f"both{i}.o")
                self.assertFalse(self.symbols(combined, True))
                archive = self.build(ARENA, target, f"heap{i}.a", "lib")
                image = self.root / f"test{i}.elf"
                linker = os.getenv("LD_LLD", "ld.lld.exe" if os.name == "nt" else "ld.lld")
                self.invoke(linker, "--no-undefined", "-e", "ed_total", caller, archive, "-o", image)
                self.assertFalse(self.symbols(image, True))

    def test_entry_and_services(self):
        for target in (WINDOWS, LINUX, ARM):
            with self.subTest(target=target):
                rt = self.build(ARENA + START + entry(target), target, target + ".o", "runtime")
                expected = SERVICES | {"eidos_start", "eidos_host_putchar"}
                expected.update({"__chkstk", "_fltused"} if target == WINDOWS else {"_start"})
                self.assertEqual(self.symbols(rt, False), expected)
                imports = {"eidos_main", "ExitProcess"} if target == WINDOWS else {"eidos_main"}
                self.assertEqual(self.symbols(rt, True), imports)
                image = self.build(STATUS, target, target + ".exe", "exe",
                                   extra=["--runtime-object", rt])
                if target == HOST:
                    p = self.invoke(image, status=42)
                    self.assertEqual((p.stdout, p.stderr), (b"", b""))
                if target != WINDOWS:
                    self.assertFalse(self.symbols(image, True))
                else:
                    self.build(STATUS, ARM, "wrong", "exe", extra=["--runtime-object", rt],
                               error="architecture mismatch")

    def test_provider_failures(self):
        duplicate = "@host(abort) @noalloc stop :: () ->{IO} () { () => (), }"
        self.build(ARENA + "\n" + duplicate, BARE[1], "duplicate", error="duplicate host service")
        self.build(ARENA, WINDOWS, "missing", "runtime", error="missing runtime service")
        head = "@host(alloc) @noalloc reserve :: usize ->{IO} usize { (n) => "
        self.build(head + "Array.size([n]), }", BARE[0], "allocates", error="E601")
        self.build(head + "unsafe { reserve(n) }, }", BARE[0], "cycle", error="recursive host")
        self.build(head + "step(n), } step :: usize ->{IO} usize {"
                   " (n) => unsafe { reserve(n) }, }", BARE[0], "indirect", error="recursive host")

    def test_cross_module_host_cycle(self):
        source = """
A :: module {
    @host(alloc) @noalloc reserve :: usize ->{IO} usize { (n) => B.wrap(n) }
    pub inner :: usize ->{IO} usize { (n) => unsafe { reserve(n) } }
}
B :: module {
    pub wrap :: usize ->{IO} usize { (n) => A.inner(n) }
}
"""
        self.build(source, BARE[0], "module-cycle",
                   error="A.reserve -> B.wrap -> A.inner -> A.reserve")

    def test_failed_allocation_stops_before_use(self):
        # A returning abort would make this test undefined. Give it an
        # observable, non-crash exit distinct from the normal result (42).
        for target in (WINDOWS, LINUX, ARM):
            with self.subTest(target=target):
                rt = self.build(failure_runtime(target), target, target + "-oom.o", "runtime")
                image = self.build(STATUS, target, target + "-oom.exe", "exe",
                                   extra=["--runtime-object", rt])
                if target == HOST:
                    proc = self.invoke(image, status=87)
                    self.assertEqual((proc.stdout, proc.stderr), (b"", b""))

    def test_hidden_host_allocation(self):
        source = """@host(alloc) @noalloc reserve :: usize ->{IO} usize { (n) => wrap(n) }
wrap :: usize -> usize { (n) => inner(n) }
inner :: usize -> usize { (n) => Array.size([n]) }
"""
        self.build(source, BARE[0], "nested-allocation", error="reserve -> wrap -> inner")

    def test_runtime_only_annotations(self):
        allocation = ("@workspace(N) @export pub eidos_scratch :: usize -> usize ->{IO} usize "
                      "{ (n,_) => n, }")
        for n in ("0", "65537", "64, 64"):
            self.build(allocation.replace("(N)", f"({n})"), WINDOWS, "bad-size",
                       "runtime", error="workspace requires")
        self.build(allocation.replace("(N)", "(64)"), WINDOWS, "scratch",
                   error="workspace requires a runtime export")
        self.build(allocation.replace("(N)", "(64)").replace("usize ->{IO}", "u32 ->{IO}"),
                   WINDOWS, "bad-last", "runtime", error="workspace requires")
        for signature in ('extern "C" eidos_atomic_swap: usize ->{FFI} usize;',
                          'extern "C" other: usize ->{FFI} usize;',
                          'pub extern "C" eidos_atomic_load: usize ->{FFI} u32;'):
            self.build("@platform " + signature, WINDOWS, "invalid-platform", "runtime",
                       error="private runtime import")
        src = """@platform extern "C" GetStdHandle: u32 ->{FFI} usize;
@export pub eidos_probe :: u32 ->{FFI} usize { (n) => unsafe { GetStdHandle(n) } }
"""
        self.build(src, WINDOWS, "win-host", error="matching runtime target")
        self.build(ARENA + START + entry(LINUX) + src, LINUX, "wrong-platform", "runtime",
                   error="matching runtime target")

    def test_production_objects(self):
        modules = shutil.copytree(ROOT / "runtime/native", self.root / "sources")
        probe = (ROOT / "tests/fixtures/runtime_services.eidos").read_text(encoding="utf-8")
        for target, name in [(WINDOWS, "win64"), (LINUX, "linux-x64"), (ARM, "linux-arm64")]:
            with self.subTest(target=target):
                obj = self.root / (target + ".o")
                self.invoke(self.compiler, "build", modules / name, "--offline", "--locked",
                            "--target", target, "--freestanding", "--emit", "runtime", "-o", obj)
                exported = self.symbols(obj, False)
                self.assertEqual({s for s in exported if s.startswith("eidos_")}, REQUIRED)
                if target != WINDOWS:
                    self.assertEqual(self.symbols(obj, True), {"eidos_main"})
                requests = file_request_probe(self.root, target, obj)
                if target == HOST:
                    self.invoke(requests)
                program = self.build(probe, target, target + ".exe", "exe",
                                     extra=["--runtime-object", obj])
                options = ["--needed-libs"]
                if target != WINDOWS:
                    options.append("--program-headers")
                headers = self.invoke(os.getenv("LLVM_READOBJ", "llvm-readobj"), *options, program)
                libs = headers.stdout.decode().split("NeededLibraries [", 1)[1].split("]", 1)[0]
                if target == WINDOWS:
                    for dll in libs.lower().split():
                        self.assertTrue(dll in {"kernel32.dll", "shell32.dll", "bcrypt.dll", "ws2_32.dll"}
                                        or dll.startswith("api-ms-win-core-synch-"), dll)
                else:
                    self.assertFalse(libs.strip())
                    self.assertNotIn(b"PT_INTERP", headers.stdout)
                    self.assertNotIn(b"PT_DYNAMIC", headers.stdout)
                if target == HOST:
                    result = self.invoke(program)
                    self.assertEqual((result.stdout, result.stderr), (b"Some(true)\n", b""))
        # A valid hexadecimal payload under a stale name must fail before code generation.
        table = modules / "data/unicode.hex"
        table.write_text("ab" + table.read_text(encoding="ascii")[2:], encoding="ascii")
        dest = self.root / "corrupt.o"
        p = self.invoke(self.compiler, "build", modules / "win64", "--offline", "--locked",
                        "--target", WINDOWS, "--freestanding", "--emit", "runtime",
                        "-o", dest, status=1)
        self.assertIn(b"invalid runtime table", p.stderr)
        self.assertFalse(dest.exists())

    def test_static_literals_and_target_checks(self):
        src = """
@utf8z("😀") narrow :: () ->{IO} usize;
@utf16z("😀") wide :: () ->{IO} usize;
@export pub first :: () ->{IO} usize { () => unsafe { narrow() }, }
@export pub second :: () ->{IO} usize { () => unsafe { wide() }, }
"""
        ir = self.build(src, BARE[1], "literals.ll", "llvm").read_text(encoding="utf-8")
        self.assertIn("[5 x i8] [i8 240, i8 159, i8 152, i8 128, i8 0]", ir)
        self.assertIn("[3 x i16] [i16 55357, i16 56832, i16 0]", ir)
        self.build("@export pub id :: () ->{IO} u32 { () => Process.id(), }",
                   BARE[0], "pid", error="operating system target")
        self.build("@export pub wait :: () ->{IO} () { () => unsafe { Cpu.waitForInterrupt() }, }",
                   LINUX, "privileged", error="bare-metal target")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    args, rest = parser.parse_known_args()
    RuntimeOrder.compiler = args.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *rest])
