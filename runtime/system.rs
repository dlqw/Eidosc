//! Hosted environment and directory services. The output callback receives
//! only well-formed UTF-8. Directory names are separated by a NUL byte.
#[cfg(not(all(eidos_standalone, target_os = "linux")))]
use core::ffi::c_void;

#[allow(dead_code)]
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Failure {
    InvalidName = 1,
    InvalidPath,
    NotFound,
    AlreadyExists,
    PermissionDenied,
    InvalidEncoding,
    NotDirectory,
    NotEmpty,
    Unavailable,
    Other,
    InvalidArgument,
}
use Failure::*;

#[allow(dead_code)]
pub const ERRORS: &[&str] = &[
    "InvalidName",
    "InvalidPath",
    "NotFound",
    "AlreadyExists",
    "PermissionDenied",
    "InvalidEncoding",
    "NotDirectory",
    "NotEmpty",
    "Unavailable",
    "Other",
    "InvalidArgument",
];

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub enum Action {
    Environment,
    Current,
    List,
    Create,
    RemoveEmpty,
    RemoveFile,
    Run,
    CanonicalPath,
    Identity,
    SyncFile,
    Replace,
    RunOutput,
    PrepareEdit,
    Publish,
    Metadata,
    SymlinkMetadata,
    RunTool,
    RunCapture,
}
use Action::*;

#[allow(dead_code)]
impl Action {
    pub fn by_code(code: u32) -> Option<Self> {
        [
            Environment,
            Current,
            List,
            Create,
            RemoveEmpty,
            RemoveFile,
            Run,
            CanonicalPath,
            Identity,
            SyncFile,
            Replace,
            RunOutput,
            PrepareEdit,
            Publish,
            Metadata,
            SymlinkMetadata,
            RunTool,
            RunCapture,
        ]
        .get(code as usize)
        .copied()
    }
    pub fn has_status(self) -> bool {
        matches!(self, Run | RunOutput | RunTool | RunCapture)
    }
    pub fn has_text(self) -> bool {
        matches!(
            self,
            Environment | Current | List | CanonicalPath | Identity | Metadata | SymlinkMetadata
        )
    }
    pub fn named(n: &str) -> Option<Self> {
        Some(match n {
            "Env.get" => Environment,
            "Directory.current" => Current,
            "Directory.readNames" => List,
            "Directory.create" => Create,
            "Directory.removeEmpty" => RemoveEmpty,
            "File.remove" => RemoveFile,
            "Process.invoke" => Run,
            "Process.invokeOutput" => RunOutput,
            "Process.invokeTool" => RunTool,
            "Process.invokeCapture" => RunCapture,
            "File.canonicalPath" => CanonicalPath,
            "File.identity" => Identity,
            "File.rawMetadata" => Metadata,
            "File.rawSymlinkMetadata" => SymlinkMetadata,
            "File.sync" => SyncFile,
            "File.rawReplace" => Replace,
            "File.rawPrepareEdit" => PrepareEdit,
            "File.rawPublish" => Publish,
            _ => return None,
        })
    }
}

pub fn request(action: Action, input: &str, emit: impl FnMut(&str)) -> Result<i64, Failure> {
    if action.has_status() {
        let (output, input) = if matches!(action, RunOutput | RunCapture) {
            let (path, command) = input.split_once('\0').ok_or(InvalidArgument)?;
            if path.is_empty() {
                return Err(InvalidArgument);
            }
            (Some(path), command)
        } else {
            (None, input)
        };
        if input.is_empty() || input.starts_with('\0') {
            return Err(InvalidArgument);
        }
        return platform::run(input, output, matches!(action, RunTool | RunCapture));
    }
    if action == Environment {
        if input.is_empty() || input.contains(['\0', '=']) {
            return Err(InvalidName);
        }
    } else if matches!(action, Replace | Publish | PrepareEdit) {
        let (src, dest) = input.split_once('\0').ok_or(InvalidPath)?;
        if src.is_empty() || dest.is_empty() || dest.contains('\0') {
            return Err(InvalidPath);
        }
    } else if action != Current && (input.is_empty() || input.contains('\0')) {
        return Err(InvalidPath);
    }
    platform::call(action, input, emit).map(|()| 0)
}

#[cfg(not(eidos_standalone))]
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(memory: *mut c_void);
}
#[cfg(eidos_standalone)]
use crate::standalone::{eidos_host_alloc as malloc, eidos_host_free as free};

// Initialized scratch storage remains owned until the host call and all
// conversions finish. No pointers escape through the UTF-8 sink.
struct Buffer<T>(*mut T, usize);
impl<T: Copy + Default> Buffer<T> {
    fn new(n: usize) -> Result<Self, Failure> {
        if align_of::<T>() > align_of::<u64>() {
            return Err(Other);
        }
        let size = n
            .checked_mul(size_of::<T>())
            .filter(|&n| n > 0 && n <= isize::MAX as usize)
            .ok_or(Other)?;
        // SAFETY: the buffer holds bytes or u16 units, both zero-initializable.
        let data = unsafe { malloc(size).cast::<T>() };
        if data.is_null() {
            return Err(Other);
        }
        for i in 0..n {
            // SAFETY: initialize each element once before exposing a slice.
            unsafe { data.add(i).write(T::default()) }
        }
        Ok(Self(data, n))
    }
    fn slice(&mut self) -> &mut [T] {
        // SAFETY: the allocation is initialized and exclusively borrowed.
        unsafe { core::slice::from_raw_parts_mut(self.0, self.1) }
    }
}
impl<T> Drop for Buffer<T> {
    fn drop(&mut self) {
        // SAFETY: the buffer owns the original malloc pointer.
        unsafe { free(self.0.cast()) }
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "android"))]
fn identity(volume: u64, file: u64, emit: &mut impl FnMut(&str)) {
    let mut key = [0; 32];
    for (pair, b) in key
        .chunks_exact_mut(2)
        .zip(volume.to_be_bytes().into_iter().chain(file.to_be_bytes()))
    {
        let hex = b"0123456789abcdef";
        pair[0] = hex[(b >> 4) as usize];
        pair[1] = hex[(b & 15) as usize];
    }
    emit(core::str::from_utf8(&key).unwrap());
}

#[cfg(any(windows, target_os = "linux", target_os = "android"))]
fn metadata(size: u64, seconds: u64, nanos: u64, kind: u64, emit: &mut impl FnMut(&str)) {
    for (i, mut value) in [size, seconds, nanos, kind].into_iter().enumerate() {
        if i != 0 {
            emit(":");
        }
        let mut buf = [0u8; 20];
        let mut pos = buf.len();
        loop {
            pos -= 1;
            buf[pos] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        emit(core::str::from_utf8(&buf[pos..]).unwrap());
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    #[repr(C)]
    struct FindData {
        metadata: [u32; 11],
        name: [u16; 260],
        alternate: [u16; 14],
    }
    unsafe extern "system" {
        fn GetLastError() -> u32;
        fn SetLastError(error: u32);
        fn GetEnvironmentVariableW(name: *const u16, dst: *mut u16, n: u32) -> u32;
        fn GetCurrentDirectoryW(n: u32, dst: *mut u16) -> u32;
        fn GetFileAttributesW(path: *const u16) -> u32;
        fn CreateDirectoryW(path: *const u16, attributes: *const c_void) -> i32;
        fn RemoveDirectoryW(path: *const u16) -> i32;
        fn DeleteFileW(path: *const u16) -> i32;
        fn MoveFileExW(src: *const u16, dest: *const u16, flags: u32) -> i32;
        fn CreateFileW(
            path: *const u16,
            access: u32,
            share: u32,
            security: *const u8,
            creation: u32,
            flags: u32,
            template: usize,
        ) -> usize;
        fn GetFileInformationByHandle(h: usize, info: *mut u32) -> i32;
        fn GetFileInformationByHandleEx(h: usize, class: u32, info: *mut u32, n: u32) -> i32;
        fn GetFinalPathNameByHandleW(h: usize, buf: *mut u16, n: u32, flags: u32) -> u32;
        fn FlushFileBuffers(h: usize) -> i32;
        fn FindFirstFileW(path: *const u16, data: *mut FindData) -> *mut c_void;
        fn FindNextFileW(handle: *mut c_void, data: *mut FindData) -> i32;
        fn FindClose(handle: *mut c_void) -> i32;
    }

    #[repr(C)]
    struct StartupInfo {
        size: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        columns: u32,
        rows: u32,
        attributes: u32,
        flags: u32,
        show: u16,
        reserved_count: u16,
        extra: *mut u8,
        stdin: *mut c_void,
        stdout: *mut c_void,
        stderr: *mut c_void,
    }
    #[repr(C)]
    struct ProcessInfo {
        process: *mut c_void,
        thread: *mut c_void,
        pid: u32,
        tid: u32,
    }
    unsafe extern "system" {
        fn CreateProcessW(
            app: *const u16,
            command: *mut u16,
            process_security: *const c_void,
            thread_security: *const c_void,
            inherit: i32,
            flags: u32,
            environment: *const c_void,
            cwd: *const u16,
            start: *mut StartupInfo,
            info: *mut ProcessInfo,
        ) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, timeout: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetStdHandle(id: u32) -> usize;
        fn DuplicateHandle(
            src: usize,
            handle: usize,
            dest: usize,
            new: *mut usize,
            access: u32,
            inherit: i32,
            options: u32,
        ) -> i32;
        fn InitializeProcThreadAttributeList(
            list: *mut c_void,
            count: u32,
            flags: u32,
            bytes: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(list: *mut c_void);
        fn UpdateProcThreadAttribute(
            list: *mut c_void,
            flags: u32,
            attribute: usize,
            value: *const usize,
            len: usize,
            previous: *mut c_void,
            size: *mut usize,
        ) -> i32;
    }

    #[repr(C)]
    struct StartupEx {
        base: StartupInfo,
        list: *mut c_void,
    }

    fn redirect(
        output: Option<&str>,
        isolated: bool,
        command: *mut u16,
        start: &mut StartupEx,
        info: &mut ProcessInfo,
    ) -> Result<(), Failure> {
        use core::ptr::{null, null_mut};
        let path = output.unwrap_or_default();
        let mut name = Buffer::<u16>::new(path.len() + 1)?;
        for (dst, c) in name.slice().iter_mut().zip(path.encode_utf16()) {
            *dst = c;
        }
        // SAFETY: Windows reports the size for one attribute. The initialized
        // list and the explicit handle array stay live through CreateProcessW.
        unsafe {
            let mut bytes = 0;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
            let data = Buffer::<u8>::new(bytes)?;
            start.list = data.0.cast();
            if InitializeProcThreadAttributeList(start.list, 1, 0, &mut bytes) == 0 {
                return Err(failure(GetLastError()));
            }
            let empty = if isolated {
                let nul = [78u16, 85, 76, 0];
                let h = CreateFileW(nul.as_ptr(), 0xc0000000, 7, null(), 3, 128, 0);
                if h == usize::MAX {
                    let e = failure(GetLastError());
                    DeleteProcThreadAttributeList(start.list);
                    return Err(e);
                }
                h
            } else {
                0
            };
            let stderr = match GetStdHandle(-12i32 as u32) {
                0 | usize::MAX if isolated => empty,
                h => h,
            };
            let target = if output.is_some() {
                let file = CreateFileW(name.0, 1 << 30, 7, null(), 1, 128, 0);
                if file == usize::MAX {
                    let err = failure(GetLastError());
                    if isolated {
                        CloseHandle(empty as *mut c_void);
                    }
                    DeleteProcThreadAttributeList(start.list);
                    return Err(err);
                }
                file
            } else {
                stderr
            };
            let stdin = if isolated {
                empty
            } else {
                GetStdHandle(-10i32 as u32)
            };
            let mut handles = [0; 3];
            let mut n = 0;
            start.base.size = size_of::<StartupEx>() as u32;
            start.base.flags = 0x100;
            for (handle, slot) in [
                (target, &mut start.base.stdout),
                (stdin, &mut start.base.stdin),
                (stderr, &mut start.base.stderr),
            ] {
                if handle != 0
                    && handle != usize::MAX
                    && DuplicateHandle(usize::MAX, handle, usize::MAX, &mut handles[n], 0, 1, 2)
                        != 0
                {
                    *slot = handles[n] as *mut c_void;
                    n += 1;
                }
            }
            if output.is_some() {
                CloseHandle(target as *mut c_void);
            }
            if isolated {
                CloseHandle(empty as *mut c_void);
            }
            let ok = !start.base.stdout.is_null()
                && (!isolated || !start.base.stdin.is_null())
                && UpdateProcThreadAttribute(
                    start.list,
                    0,
                    0x20002,
                    handles.as_ptr(),
                    n * size_of::<usize>(),
                    null_mut(),
                    null_mut(),
                ) != 0
                && CreateProcessW(
                    null(),
                    command,
                    null(),
                    null(),
                    1,
                    0x80000,
                    null(),
                    null(),
                    &mut start.base,
                    info,
                ) != 0;
            let code = GetLastError();
            DeleteProcThreadAttributeList(start.list);
            for &handle in &handles[..n] {
                CloseHandle(handle as *mut c_void);
            }
            if ok { Ok(()) } else { Err(failure(code)) }
        }
    }

    // Encode every argument separately using the Windows CRT quoting rules.
    fn command_line(input: &str) -> Result<Buffer<u16>, Failure> {
        let program = input.split('\0').next().ok_or(InvalidArgument)?;
        if program.contains('"') {
            return Err(InvalidArgument);
        }
        let mut data = Buffer::<u16>::new((input.len().saturating_mul(3) + 4).min(32767))?;
        let mut dst = data.slice().iter_mut();
        let mut push = |unit| {
            *dst.next().ok_or(InvalidArgument)? = unit;
            Ok::<(), Failure>(())
        };
        for (i, arg) in input.split('\0').enumerate() {
            if i != 0 {
                push(32)?
            }
            push(34)?;
            let mut slashes = 0;
            for unit in arg.encode_utf16() {
                if unit == 92 {
                    slashes += 1;
                    continue;
                }
                let repeat = if unit == 34 { slashes * 2 + 1 } else { slashes };
                for _ in 0..repeat {
                    push(92)?
                }
                slashes = 0;
                push(unit)?;
            }
            for _ in 0..(if i == 0 { slashes } else { slashes * 2 }) {
                push(92)?
            }
            push(34)?;
        }
        push(0)?;
        Ok(data)
    }

    pub(super) fn run(input: &str, output: Option<&str>, isolated: bool) -> Result<i64, Failure> {
        use core::ptr::null;
        let command = command_line(input)?;
        // SAFETY: both Win32 records consist solely of integers and raw pointers.
        let mut start: StartupEx = unsafe { core::mem::zeroed() };
        start.base.size = size_of::<StartupInfo>() as u32;
        let mut info: ProcessInfo = unsafe { core::mem::zeroed() };
        // SAFETY: the command is writable and terminated. No shell, custom
        // security attributes, environment or working directory are supplied.
        if output.is_some() || isolated {
            redirect(output, isolated, command.0, &mut start, &mut info)?;
        } else {
            let started = unsafe {
                CreateProcessW(
                    null(),
                    command.0,
                    null(),
                    null(),
                    0,
                    0,
                    null(),
                    null(),
                    &mut start.base,
                    &mut info,
                )
            };
            if started == 0 {
                return Err(failure(unsafe { GetLastError() }));
            }
        }
        let mut code = 0;
        // SAFETY: close both handles even if waiting or querying fails.
        unsafe {
            CloseHandle(info.thread);
            let ok = WaitForSingleObject(info.process, u32::MAX) == 0
                && GetExitCodeProcess(info.process, &mut code) != 0;
            let result = if ok {
                Ok(i64::from(code))
            } else {
                Err(failure(GetLastError()))
            };
            CloseHandle(info.process);
            result
        }
    }

    fn failure(code: u32) -> Failure {
        match code {
            2 | 3 | 203 => NotFound,
            5 | 32 => PermissionDenied,
            80 | 183 => AlreadyExists,
            123 | 161 | 206 => InvalidPath,
            145 => NotEmpty,
            267 => NotDirectory,
            _ => Other,
        }
    }

    fn write(units: &[u16], emit: &mut impl FnMut(&str)) -> Result<(), Failure> {
        for scalar in char::decode_utf16(units.iter().copied()) {
            emit(
                scalar
                    .map_err(|_| InvalidEncoding)?
                    .encode_utf8(&mut [0; 4]),
            );
        }
        Ok(())
    }

    fn inspect(h: usize, action: Action, emit: &mut impl FnMut(&str)) -> Result<(), Failure> {
        // SAFETY: the handle is borrowed until the caller closes it. Both
        // buffers have the layout and size passed to the corresponding API.
        unsafe {
            if action == SyncFile {
                return if FlushFileBuffers(h) == 0 {
                    Err(failure(GetLastError()))
                } else {
                    Ok(())
                };
            }
            if matches!(action, Identity | Metadata | SymlinkMetadata) {
                let mut info = [0u32; 13];
                if GetFileInformationByHandle(h, info.as_mut_ptr()) == 0 {
                    return Err(failure(GetLastError()));
                }
                if action != Identity {
                    let ticks = (u64::from(info[6]) << 32) | u64::from(info[5]);
                    let size = (u64::from(info[8]) << 32) | u64::from(info[9]);
                    let mut tag = [0u32; 2];
                    if info[0] & 1024 != 0
                        && GetFileInformationByHandleEx(h, 9, tag.as_mut_ptr(), 8) == 0
                    {
                        return Err(failure(GetLastError()));
                    }
                    let kind = if tag[1] == 0xa000000c {
                        3
                    } else if info[0] & 16 != 0 {
                        2
                    } else {
                        1
                    };
                    metadata(
                        size,
                        (ticks / 10000000).wrapping_sub(11644473600),
                        ticks % 10000000 * 100,
                        kind,
                        emit,
                    );
                    return Ok(());
                }
                identity(
                    info[7].into(),
                    (u64::from(info[11]) << 32) | u64::from(info[12]),
                    emit,
                );
                return Ok(());
            }
            let mut cap = 256;
            loop {
                let mut buf = Buffer::<u16>::new(cap as usize)?;
                let n = GetFinalPathNameByHandleW(h, buf.0, cap, 0);
                if n == 0 {
                    return Err(failure(GetLastError()));
                }
                if n >= cap {
                    cap = n.checked_add(1).ok_or(Other)?;
                    continue;
                }
                let path = &mut buf.slice()[..n as usize];
                let start = if path.starts_with(&[92, 92, 63, 92, 85, 78, 67, 92]) {
                    path[6] = 92;
                    6
                } else if matches!(path, [92, 92, 63, 92, _, 58, 92, ..]) {
                    4
                } else {
                    0
                };
                return write(&path[start..], emit);
            }
        }
    }

    fn list(path: &mut Buffer<u16>, n: usize, emit: &mut impl FnMut(&str)) -> Result<(), Failure> {
        // SAFETY: the path is terminated and has two spare units for the suffix.
        let attr = unsafe { GetFileAttributesW(path.0) };
        if attr == u32::MAX {
            return Err(failure(unsafe { GetLastError() }));
        }
        if attr & 16 == 0 {
            return Err(NotDirectory);
        }
        let p = path.slice();
        let mut i = n;
        if !matches!(p[n - 1], 47 | 92 | 58) {
            p[i] = 92;
            i += 1
        }
        p[i] = 42;
        let mut data = FindData {
            metadata: [0; 11],
            name: [0; 260],
            alternate: [0; 14],
        };
        // SAFETY: FindData matches the Windows wide directory record layout.
        let handle = unsafe { FindFirstFileW(path.0, &mut data) };
        if handle as isize == -1 {
            let code = unsafe { GetLastError() };
            return if code == 2 {
                Ok(())
            } else {
                Err(failure(code))
            };
        }
        let mut first = true;
        let result = loop {
            let end = data
                .name
                .iter()
                .position(|&u| u == 0)
                .unwrap_or(data.name.len());
            let units = &data.name[..end];
            if units != [46] && units != [46, 46] {
                if !first {
                    emit("\0")
                }
                first = false;
                if let Err(e) = write(units, emit) {
                    break Err(e);
                }
            }
            // SAFETY: this loop has sole ownership of the enumeration handle.
            if unsafe { FindNextFileW(handle, &mut data) } == 0 {
                let code = unsafe { GetLastError() };
                break if code == 18 {
                    Ok(())
                } else {
                    Err(failure(code))
                };
            }
        };
        let closed = unsafe { FindClose(handle) } != 0;
        result.and(if closed { Ok(()) } else { Err(Other) })
    }

    pub(super) fn call(
        action: Action,
        input: &str,
        mut emit: impl FnMut(&str),
    ) -> Result<(), Failure> {
        let mut path = Buffer::<u16>::new(input.len().checked_add(3).ok_or(Other)?)?;
        let mut n = 0;
        for (dst, unit) in path.slice().iter_mut().zip(input.encode_utf16()) {
            *dst = unit;
            n += 1
        }
        if action == List {
            return list(&mut path, n, &mut emit);
        }
        if matches!(
            action,
            Identity | CanonicalPath | SyncFile | Metadata | SymlinkMetadata
        ) {
            let access = if action == SyncFile { 1 << 30 } else { 0 };
            // SAFETY: the wide name is terminated. OPEN_EXISTING cannot
            // create or truncate a file. BACKUP_SEMANTICS permits directories.
            let flags = if action == SymlinkMetadata {
                0x02200000
            } else {
                0x02000000
            };
            let h = unsafe { CreateFileW(path.0, access, 7, core::ptr::null(), 3, flags, 0) };
            if h == usize::MAX {
                return Err(failure(unsafe { GetLastError() }));
            }
            let result = inspect(h, action, &mut emit);
            let closed = unsafe { CloseHandle(h as *mut c_void) } != 0;
            return result.and(if closed { Ok(()) } else { Err(Other) });
        }
        if matches!(action, Environment | Current) {
            let mut capacity = 256_u32;
            loop {
                let mut buf = Buffer::<u16>::new(capacity as usize)?;
                // SAFETY: both APIs receive the actual capacity in UTF-16 units.
                let count = unsafe {
                    SetLastError(0);
                    if action == Environment {
                        GetEnvironmentVariableW(path.0, buf.0, capacity)
                    } else {
                        GetCurrentDirectoryW(capacity, buf.0)
                    }
                };
                if count == 0 {
                    let code = unsafe { GetLastError() };
                    return if action == Environment && code == 0 {
                        Ok(())
                    } else {
                        Err(failure(code))
                    };
                }
                if count < capacity {
                    return write(&buf.slice()[..count as usize], &mut emit);
                }
                capacity = count.checked_add(1).ok_or(Other)?;
            }
        }
        // SAFETY: path is a terminated buffer kept alive through the call.
        let ok = unsafe {
            match action {
                Create => CreateDirectoryW(path.0, core::ptr::null()),
                RemoveEmpty => RemoveDirectoryW(path.0),
                RemoveFile => DeleteFileW(path.0),
                Replace | Publish | PrepareEdit => {
                    let offset = path.slice()[..n]
                        .iter()
                        .position(|&v| v == 0)
                        .ok_or(InvalidPath)?
                        + 1;
                    if action == PrepareEdit {
                        for p in [path.0, path.0.add(offset)] {
                            let flags = GetFileAttributesW(p);
                            if flags == u32::MAX {
                                return Err(failure(GetLastError()));
                            }
                            if flags & 17 != 0 {
                                return Err(PermissionDenied);
                            }
                        }
                        return Ok(());
                    }
                    MoveFileExW(
                        path.0,
                        path.0.add(offset),
                        if action == Publish { 8 } else { 9 },
                    )
                }
                _ => return Err(Unavailable),
            }
        };
        if ok == 0 {
            Err(failure(unsafe { GetLastError() }))
        } else {
            Ok(())
        }
    }
}

#[cfg(all(eidos_standalone, target_os = "linux"))]
#[path = "standalone/system.rs"]
mod platform;

#[cfg(any(target_os = "linux", target_os = "android"))]
const NOFOLLOW: i32 = if cfg!(any(target_arch = "aarch64", target_arch = "arm")) {
    1 << 15
} else {
    1 << 17
};

#[cfg(any(target_os = "linux", target_os = "android"))]
fn stat_result(action: Action, info: &[u64; 32], emit: &mut impl FnMut(&str)) {
    if action == Identity {
        identity(info[0], info[1], emit);
        return;
    }
    let mode = info[if cfg!(target_arch = "aarch64") { 2 } else { 3 }] as u32;
    let kind = match mode & 0o170000 {
        0o100000 => 1,
        0o040000 => 2,
        0o120000 => 3,
        _ => 0,
    };
    metadata(info[6], info[11], info[12], kind, emit);
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn edit_mode(info: &[u64; 32]) -> Result<u32, Failure> {
    let mode = info[if cfg!(target_arch = "aarch64") { 2 } else { 3 }] as u32;
    if mode & 0o170000 != 0o100000 || mode & 0o222 == 0 {
        return Err(PermissionDenied);
    }
    Ok(mode & 0o777)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn canonical(
    fd: usize,
    mut read: impl FnMut(*const u8, *mut u8, usize) -> Result<usize, Failure>,
    emit: &mut impl FnMut(&str),
) -> Result<(), Failure> {
    let mut name = [0u8; 35];
    let mut start = name.len() - 1;
    let mut value = fd;
    loop {
        start -= 1;
        name[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let prefix = b"/proc/self/fd/";
    name[start - prefix.len()..start].copy_from_slice(prefix);
    let path = name[start - prefix.len()..].as_ptr();
    let mut cap = 256;
    loop {
        let mut out = Buffer::<u8>::new(cap)?;
        let n = read(path, out.0, cap)?;
        if n < cap {
            emit(core::str::from_utf8(&out.slice()[..n]).map_err(|_| InvalidEncoding)?);
            return Ok(());
        }
        cap = cap.checked_mul(2).ok_or(Other)?;
    }
}

#[cfg(all(not(eidos_standalone), any(target_os = "linux", target_os = "android")))]
mod platform {
    use super::*;
    use core::ffi::{CStr, c_char};
    unsafe extern "C" {
        #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
        #[cfg_attr(target_os = "android", link_name = "__errno")]
        fn errno_slot() -> *mut i32;
        fn getenv(name: *const c_char) -> *const c_char;
        fn getcwd(dst: *mut c_char, n: usize) -> *mut c_char;
        fn mkdir(path: *const c_char, mode: u32) -> i32;
        fn rmdir(path: *const c_char) -> i32;
        fn unlink(path: *const c_char) -> i32;
        fn renameat2(a: i32, src: *const c_char, b: i32, dest: *const c_char, flags: u32) -> i32;
        fn rename(src: *const c_char, dest: *const c_char) -> i32;
        fn open(path: *const c_char, flags: i32, ...) -> i32;
        fn fstat(fd: i32, buf: *mut u64) -> i32;
        fn fchmod(fd: i32, mode: u32) -> i32;
        fn fsync(fd: i32) -> i32;
        fn close(fd: i32) -> i32;
        fn readlink(path: *const c_char, buf: *mut c_char, n: usize) -> isize;
        fn opendir(path: *const c_char) -> *mut c_void;
        fn readdir(dir: *mut c_void) -> *const u8;
        fn closedir(dir: *mut c_void) -> i32;
    }
    fn failure(n: i32) -> Failure {
        match n {
            1 | 13 => PermissionDenied,
            2 => NotFound,
            17 => AlreadyExists,
            20 => NotDirectory,
            22 | 36 => InvalidPath,
            39 => NotEmpty,
            _ => Other,
        }
    }
    #[cfg(target_os = "linux")]
    pub(super) fn run(input: &str, output: Option<&str>, isolated: bool) -> Result<i64, Failure> {
        unsafe extern "C" {
            static mut environ: *mut *mut c_char;
            fn posix_spawn_file_actions_init(actions: *mut c_void) -> i32;
            fn posix_spawn_file_actions_addopen(
                actions: *mut c_void,
                fd: i32,
                path: *const c_char,
                flags: i32,
                mode: u32,
            ) -> i32;
            fn fcntl(fd: i32, cmd: i32, ...) -> i32;
            fn posix_spawn_file_actions_adddup2(actions: *mut c_void, fd: i32, target: i32) -> i32;
            fn posix_spawn_file_actions_destroy(actions: *mut c_void) -> i32;
            fn posix_spawnp(
                pid: *mut i32,
                program: *const c_char,
                actions: *const c_void,
                attrs: *const c_void,
                argv: *const *mut c_char,
                envp: *const *mut c_char,
            ) -> i32;
            fn waitpid(pid: i32, status: *mut i32, flags: i32) -> i32;
        }
        let mut strings = Buffer::<u8>::new(input.len() + 1)?;
        strings.slice()[..input.len()].copy_from_slice(input.as_bytes());
        let mut argv = Buffer::<*mut c_char>::new(input.split('\0').count() + 1)?;
        let mut offset = 0;
        for (slot, arg) in argv.slice().iter_mut().zip(input.split('\0')) {
            *slot = strings.0.wrapping_add(offset).cast();
            offset += arg.len() + 1;
        }
        let mut pid = 0;
        // glibc and musl both fit in this suitably aligned scratch record.
        // Only the posix_spawn_file_actions functions access its fields.
        let mut scratch = [0u64; 32];
        let mut actions = core::ptr::null_mut();
        let mut name = Buffer::<u8>::new(output.map_or(1, |p| p.len() + 1))?;
        if let Some(path) = output {
            name.slice()[..path.len()].copy_from_slice(path.as_bytes());
        }
        if output.is_some() || isolated {
            actions = scratch.as_mut_ptr().cast();
            unsafe {
                let err = posix_spawn_file_actions_init(actions);
                if err != 0 {
                    return Err(failure(err));
                }
                let mut err = if output.is_some() {
                    posix_spawn_file_actions_addopen(actions, 1, name.0.cast(), 0xc1, 0o666)
                } else if fcntl(2, 1) < 0 && errno() == 9 {
                    // F_GETFD reports a closed stderr. Keep the parent's
                    // stdout private to the compiler service.
                    posix_spawn_file_actions_addopen(actions, 1, c"/dev/null".as_ptr(), 1, 0)
                } else {
                    posix_spawn_file_actions_adddup2(actions, 2, 1)
                };
                if isolated && err == 0 {
                    err = posix_spawn_file_actions_addopen(actions, 0, c"/dev/null".as_ptr(), 0, 0);
                }
                if err != 0 {
                    posix_spawn_file_actions_destroy(actions);
                    return Err(failure(err));
                }
            }
        }
        // SAFETY: argv is terminated and all argument storage lives through
        // spawn. The Eidos API offers no concurrent environment mutation.
        let err = unsafe {
            posix_spawnp(
                &mut pid,
                strings.0.cast(),
                actions,
                core::ptr::null(),
                argv.0,
                environ,
            )
        };
        if !actions.is_null() {
            unsafe {
                posix_spawn_file_actions_destroy(actions);
            }
        }
        if err != 0 {
            return Err(failure(err));
        }
        let mut status = 0;
        loop {
            // SAFETY: pid was returned by spawn and status is a writable int.
            let waited = unsafe { waitpid(pid, &mut status, 0) };
            if waited < 0 {
                let e = errno();
                if e == 4 {
                    continue;
                }
                return Err(failure(e));
            }
            let signal = status & 127;
            if signal == 127 {
                continue;
            }
            return Ok(if signal == 0 {
                i64::from((status >> 8) & 255)
            } else {
                -i64::from(signal)
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    pub(super) fn run(_: &str, _: Option<&str>, _: bool) -> Result<i64, Failure> {
        Err(Unavailable)
    }

    fn errno() -> i32 {
        // SAFETY: errno_slot returns the current thread's error number.
        unsafe { *errno_slot() }
    }
    fn list(path: *const c_char, emit: &mut impl FnMut(&str)) -> Result<(), Failure> {
        // SAFETY: the caller keeps a terminated path alive for this operation.
        let stream = unsafe { opendir(path) };
        if stream.is_null() {
            return Err(failure(errno()));
        }
        let mut first = true;
        let result = loop {
            // SAFETY: the stream is local. Read this entry before advancing.
            let entry = unsafe {
                *errno_slot() = 0;
                readdir(stream)
            };
            if entry.is_null() {
                let code = errno();
                break if code == 0 {
                    Ok(())
                } else {
                    Err(failure(code))
                };
            }
            // Linux LP64 dirent starts with ino64, off64, reclen and type.
            // The variable-sized d_name ends at the first NUL.
            let name = unsafe { CStr::from_ptr(entry.add(19).cast()) };
            let Ok(name) = name.to_str() else {
                break Err(InvalidEncoding);
            };
            if name == "." || name == ".." {
                continue;
            }
            if !first {
                emit("\0")
            }
            first = false;
            emit(name);
        };
        // SAFETY: every exit path closes the stream exactly once.
        let closed = unsafe { closedir(stream) } == 0;
        result.and(if closed { Ok(()) } else { Err(Other) })
    }
    pub(super) fn call(
        action: Action,
        input: &str,
        mut emit: impl FnMut(&str),
    ) -> Result<(), Failure> {
        let mut buf = Buffer::<u8>::new(input.len() + 1)?;
        buf.slice()[..input.len()].copy_from_slice(input.as_bytes());
        let path = buf.0.cast();
        match action {
            Environment => {
                // SAFETY: the runtime never mutates the environment. Copy the
                // result synchronously while the process environment is stable.
                let value = unsafe { getenv(path) };
                if value.is_null() {
                    return Err(NotFound);
                }
                emit(
                    unsafe { CStr::from_ptr(value) }
                        .to_str()
                        .map_err(|_| InvalidEncoding)?,
                );
                Ok(())
            }
            Current => {
                let mut n = 256;
                loop {
                    let out = Buffer::<u8>::new(n)?;
                    // SAFETY: getcwd writes a terminated string on success.
                    if !unsafe { getcwd(out.0.cast(), n) }.is_null() {
                        emit(
                            unsafe { CStr::from_ptr(out.0.cast()) }
                                .to_str()
                                .map_err(|_| InvalidEncoding)?,
                        );
                        return Ok(());
                    }
                    let code = errno();
                    if code != 34 {
                        return Err(failure(code));
                    }
                    n = n.checked_mul(2).ok_or(Other)?;
                }
            }
            List => list(path, &mut emit),
            PrepareEdit => {
                let next = input.find('\0').ok_or(InvalidPath)? + 1;
                let mut bits = None;
                for p in [path, path.wrapping_add(next)] {
                    // SAFETY: the request has two terminated paths, and
                    // both descriptors are closed before returning.
                    let fd = unsafe { open(p, 0x80800) };
                    if fd < 0 {
                        return Err(failure(errno()));
                    }
                    let mut info = [0u64; 32];
                    let result = if unsafe { fstat(fd, info.as_mut_ptr()) } != 0 {
                        Err(failure(errno()))
                    } else {
                        edit_mode(&info).and_then(|mode| {
                            if let Some(old) = bits
                                && unsafe { fchmod(fd, old) } != 0
                            {
                                return Err(failure(errno()));
                            }
                            Ok(mode)
                        })
                    };
                    unsafe {
                        close(fd);
                    }
                    bits = Some(result?);
                }
                Ok(())
            }
            CanonicalPath | Identity | SyncFile | Metadata | SymlinkMetadata => {
                let flags = if action == SyncFile {
                    0x80800
                } else if action == SymlinkMetadata {
                    0x280000 | NOFOLLOW
                } else {
                    0x280000
                };
                // SAFETY: no creation flag, and the terminated name lives
                // until open returns. The descriptor does not escape.
                let fd = unsafe { open(path, flags) };
                if fd < 0 {
                    return Err(failure(errno()));
                }
                let result = match action {
                    CanonicalPath => canonical(
                        fd as usize,
                        |name, out, n| {
                            let count = unsafe { readlink(name.cast(), out.cast(), n) };
                            if count < 0 {
                                Err(failure(errno()))
                            } else {
                                Ok(count as usize)
                            }
                        },
                        &mut emit,
                    ),
                    Identity | Metadata | SymlinkMetadata => {
                        // The two supported Linux LP64 layouts have these
                        // two 64-bit fields at the start of struct stat.
                        let mut info = [0u64; 32];
                        if unsafe { fstat(fd, info.as_mut_ptr()) } != 0 {
                            Err(failure(errno()))
                        } else {
                            stat_result(action, &info, &mut emit);
                            Ok(())
                        }
                    }
                    _ if unsafe { fsync(fd) } != 0 => Err(failure(errno())),
                    _ => Ok(()),
                };
                let closed = unsafe { close(fd) } == 0;
                result.and(if closed { Ok(()) } else { Err(Other) })
            }
            _ => {
                // SAFETY: path is terminated, and mkdir respects the process umask.
                let status = unsafe {
                    match action {
                        Create => mkdir(path, 0o777),
                        RemoveEmpty => rmdir(path),
                        RemoveFile => unlink(path),
                        Publish => renameat2(
                            -100,
                            path,
                            -100,
                            path.add(input.find('\0').ok_or(InvalidPath)? + 1),
                            1,
                        ),
                        Replace => rename(path, path.add(input.find('\0').ok_or(InvalidPath)? + 1)),
                        _ => return Err(Unavailable),
                    }
                };
                if status == 0 {
                    Ok(())
                } else {
                    Err(failure(errno()))
                }
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
mod platform {
    use super::*;
    pub(super) fn run(_: &str, _: Option<&str>, _: bool) -> Result<i64, Failure> {
        Err(Unavailable)
    }
    pub(super) fn call(_: Action, _: &str, _: impl FnMut(&str)) -> Result<(), Failure> {
        Err(Unavailable)
    }
}
