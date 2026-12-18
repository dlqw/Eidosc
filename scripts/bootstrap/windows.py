"""Launch the compiler in a Windows AppContainer with no capabilities.

The test account keeps its normal privileges. Only newly created staging
directories receive an ACE for the per-run SID. Inspect process creation
events before letting a compiler or tool run its first instruction.
"""
import ctypes as c
from contextlib import contextmanager
from ctypes import wintypes as w
import os
from pathlib import Path
import subprocess
import time
import uuid

CONHOST = Path(os.environ["SystemRoot"]) / "System32/conhost.exe"
kernel = c.WinDLL("kernel32", use_last_error=True)
security = c.WinDLL("advapi32", use_last_error=True)
profiles = c.WinDLL("userenv", use_last_error=True)
P, D, H, S = c.c_void_p, w.DWORD, w.HANDLE, c.c_size_t


def function(lib, name, result, *args):
    fn = getattr(lib, name)
    fn.argtypes = args
    fn.restype = result
    return fn


def check(ok):
    if not ok:
        raise c.WinError(c.get_last_error())


class Capabilities(c.Structure):
    _fields_ = [("sid", P), ("capabilities", P), ("count", D), ("reserved", D)]


class Startup(c.Structure):
    _fields_ = [("cb", D), ("reserved", P), ("desktop", P), ("title", P),
                ("x", D), ("y", D), ("width", D), ("height", D),
                ("columns", D), ("rows", D), ("fill", D), ("flags", D),
                ("show", w.WORD), ("reserved_size", w.WORD), ("reserved_bytes", P),
                ("stdin", H), ("stdout", H), ("stderr", H), ("attributes", P)]


class Process(c.Structure):
    _fields_ = [("process", H), ("thread", H), ("pid", D), ("tid", D)]


class DebugEvent(c.Structure):
    # The CREATE_PROCESS, LOAD_DLL and EXIT_PROCESS records all start at
    # offset 16 on Windows x64. Reserve the complete aligned union.
    _fields_ = [("kind", D), ("pid", D), ("tid", D), ("data", c.c_uint64 * 24)]


initialise = function(kernel, "InitializeProcThreadAttributeList", w.BOOL, P, D, D, P)
update = function(kernel, "UpdateProcThreadAttribute", w.BOOL, P, D, S, P, S, P, P)
destroy = function(kernel, "DeleteProcThreadAttributeList", None, P)
create = function(kernel, "CreateProcessW", w.BOOL, w.LPCWSTR, w.LPWSTR, P, P, w.BOOL,
                  D, P, w.LPCWSTR, P, P)
wait = function(kernel, "WaitForDebugEvent", w.BOOL, P, D)
resume = function(kernel, "ContinueDebugEvent", w.BOOL, D, D, D)
close = function(kernel, "CloseHandle", w.BOOL, H)
query = function(kernel, "QueryFullProcessImageNameW", w.BOOL, H, D, w.LPWSTR, P)
create_profile = function(profiles, "CreateAppContainerProfile", c.c_long,
                          w.LPCWSTR, w.LPCWSTR, w.LPCWSTR, P, D, P)
delete_profile = function(profiles, "DeleteAppContainerProfile", c.c_long, w.LPCWSTR)
terminate = function(kernel, "TerminateProcess", w.BOOL, H, D)
sid_string = function(security, "ConvertSidToStringSidW", w.BOOL, P, P)
free_sid = function(security, "FreeSid", P, P)
free = function(kernel, "LocalFree", P, P)
open_token = function(security, "OpenProcessToken", w.BOOL, H, D, P)
get_token = function(security, "GetTokenInformation", w.BOOL, H, D, P, D, P)
drives = function(kernel, "GetLogicalDrives", D)
device = function(kernel, "DefineDosDeviceW", w.BOOL, D, w.LPCWSTR, w.LPCWSTR)


@contextmanager
def tool_path(directory):
    # LLVM calls GetLongPathNameW on its own image during startup. Give it
    # a path without inaccessible parent directories, never an ACE on them.
    used = drives()
    check(used)
    letter = next((n for n in range(25, 2, -1) if not used & (1 << n)), None)
    if letter is None:
        raise RuntimeError("need a free drive letter for the isolated LLVM tools")
    name = chr(65 + letter) + ":"
    path = "\\??\\" + str(directory.resolve(strict=True))
    # DDD_RAW_TARGET_PATH | DDD_NO_BROADCAST_SYSTEM
    check(device(9, name, path))
    try:
        yield Path(name + "\\")
    finally:
        # Remove only this exact mapping, including when a build fails.
        check(device(9 | 2 | 4, name, path))


def identity(handle):
    token = H()
    check(open_token(handle, 0x0008, c.byref(token)))
    try:
        got = D()
        app = D()
        check(get_token(token, 29, c.byref(app), c.sizeof(app), c.byref(got)))
        capabilities = c.create_string_buffer(4096)
        check(get_token(token, 30, capabilities, len(capabilities), c.byref(got)))
        if app.value != 1 or D.from_buffer(capabilities).value:
            raise RuntimeError("child process escaped the capability-free AppContainer")
        name = c.create_unicode_buffer(32768)
        n = D(len(name))
        check(query(handle, 0, name, c.byref(n)))
        return Path(name.value).resolve()
    finally:
        close(token)


def trace(root, allow, deadline):
    events = []
    active = {}
    failure = None
    result = None
    while result is None or active:
        event = DebugEvent()
        if not wait(c.byref(event), max(1, int((deadline - time.monotonic()) * 1000))):
            if not active or failure:
                raise c.WinError(c.get_last_error())
            failure = TimeoutError("compiler exceeded the process deadline")
            for handle in active.values():
                terminate(handle, 1)
            deadline = time.monotonic() + 10
            continue
        status = 0x00010002  # DBG_CONTINUE
        if event.kind in (3, 6) and event.data[0]:
            close(event.data[0])
        if event.kind == 3:  # CREATE_PROCESS_DEBUG_EVENT
            active[event.pid] = event.data[1]
            try:
                image = identity(event.data[1])
                if image not in allow:
                    raise RuntimeError(f"unexpected executable {image}")
                events.append(image)
            except Exception as error:
                failure = error
            if failure:
                for handle in active.values():
                    terminate(handle, 1)
        elif event.kind == 5:
            del active[event.pid]
            if event.pid == root:
                result = event.data[0] & 0xffffffff
        elif event.kind == 1 and event.data[0] & 0xffffffff != 0x80000003:
            status = 0x80010001  # DBG_EXCEPTION_NOT_HANDLED
        check(resume(event.pid, event.tid, status))
    if failure:
        raise failure
    return result, events


class Sandbox:
    def __init__(self, root):
        self.root = root.resolve()
        self.sid = P()
        self.profile = "Eidos.Bootstrap." + uuid.uuid4().hex
        status = create_profile(self.profile, self.profile, self.profile, None, 0, c.byref(self.sid))
        if status:
            raise OSError(f"CreateAppContainerProfile failed ({status:#x})")
        text = w.LPWSTR()
        if not sid_string(self.sid, c.byref(text)):
            error = c.WinError(c.get_last_error())
            self.__exit__()
            raise error
        self.name = "*" + text.value
        free(text)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        free_sid(self.sid)
        status = delete_profile(self.profile)
        if status:
            raise OSError(f"DeleteAppContainerProfile failed ({status:#x})")

    def permissions(self, folder, write=False):
        folder = folder.resolve(strict=True)
        folder.relative_to(self.root)
        acl = Path(os.environ["SystemRoot"]) / "System32/icacls.exe"
        mode = "M" if write else "RX"
        subprocess.run([acl, folder, "/grant", self.name + ":(OI)(CI)" + mode],
                       check=True, stdout=subprocess.DEVNULL)
        if write:
            subprocess.run([acl, folder, "/setintegritylevel", "(OI)(CI)L"],
                           check=True, stdout=subprocess.DEVNULL)

    def run(self, args, cwd, env, allow, timeout=900):
        import msvcrt
        import tempfile

        startup = Startup()
        startup.cb = c.sizeof(startup)
        startup.flags = 0x100  # STARTF_USESTDHANDLES
        caps = Capabilities(self.sid, None, 0, 0)
        size = S()
        initialise(None, 2, 0, c.byref(size))
        buf = c.create_string_buffer(size.value)
        check(initialise(buf, 2, 0, c.byref(size)))
        try:
            check(update(buf, 0, 0x00020009, c.byref(caps), c.sizeof(caps), None, None))
            startup.attributes = c.addressof(buf)
            with (open(os.devnull, "rb") as stdin, tempfile.TemporaryFile(dir=cwd) as out,
                  tempfile.TemporaryFile(dir=cwd) as err):
                for name, file in (("stdin", stdin), ("stdout", out), ("stderr", err)):
                    setattr(startup, name, msvcrt.get_osfhandle(file.fileno()))
                    os.set_inheritable(file.fileno(), True)
                handles = (H * 3)(startup.stdin, startup.stdout, startup.stderr)
                check(update(buf, 0, 0x00020002, handles, c.sizeof(handles), None, None))
                proc = Process()
                line = c.create_unicode_buffer(subprocess.list2cmdline(args))
                envblock = c.create_unicode_buffer("".join(
                    f"{k}={v}\0" for k, v in sorted(env.items(), key=lambda p: p[0].upper())))
                flags = 0x00080000 | 0x400 | 0x08000000 | 1
                check(create(str(args[0]), line, None, None, True, flags, envblock, str(cwd),
                             c.byref(startup), c.byref(proc)))
                close(proc.thread)
                close(proc.process)
                status, events = trace(proc.pid, set(allow) | {CONHOST}, time.monotonic() + timeout)
                out.seek(0)
                err.seek(0)
                return subprocess.CompletedProcess(args, status, out.read(), err.read()), events
        finally:
            destroy(buf)
