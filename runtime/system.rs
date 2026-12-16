//! Hosted environment and directory services. The output callback receives
//! only well-formed UTF-8. Directory names are separated by a NUL byte.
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
        ]
        .get(code as usize)
        .copied()
    }
    pub fn has_text(self) -> bool {
        matches!(self, Environment | Current | List)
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
            _ => return None,
        })
    }
}

pub fn request(action: Action, input: &str, emit: impl FnMut(&str)) -> Result<i64, Failure> {
    if action == Run {
        if input.is_empty() || input.starts_with('\0') {
            return Err(InvalidArgument);
        }
        return platform::run(input);
    }
    if action == Environment {
        if input.is_empty() || input.contains(['\0', '=']) {
            return Err(InvalidName);
        }
    } else if action != Current && (input.is_empty() || input.contains('\0')) {
        return Err(InvalidPath);
    }
    platform::call(action, input, emit).map(|()| 0)
}

unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(memory: *mut c_void);
}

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

    pub(super) fn run(input: &str) -> Result<i64, Failure> {
        use core::ptr::null;
        let command = command_line(input)?;
        // SAFETY: both Win32 records consist solely of integers and raw pointers.
        let mut start: StartupInfo = unsafe { core::mem::zeroed() };
        start.size = size_of::<StartupInfo>() as u32;
        let mut info: ProcessInfo = unsafe { core::mem::zeroed() };
        // SAFETY: the command is writable and terminated. No shell, custom
        // security attributes, environment or working directory are supplied.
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
                &mut start,
                &mut info,
            )
        };
        if started == 0 {
            return Err(failure(unsafe { GetLastError() }));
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

#[cfg(any(target_os = "linux", target_os = "android"))]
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
    pub(super) fn run(input: &str) -> Result<i64, Failure> {
        unsafe extern "C" {
            static mut environ: *mut *mut c_char;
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
        // SAFETY: argv is terminated and all argument storage lives through
        // spawn. The Eidos API offers no concurrent environment mutation.
        let err = unsafe {
            posix_spawnp(
                &mut pid,
                strings.0.cast(),
                core::ptr::null(),
                core::ptr::null(),
                argv.0,
                environ,
            )
        };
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
    pub(super) fn run(_: &str) -> Result<i64, Failure> {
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
            _ => {
                // SAFETY: path is terminated, and mkdir respects the process umask.
                let status = unsafe {
                    match action {
                        Create => mkdir(path, 0o777),
                        RemoveEmpty => rmdir(path),
                        RemoveFile => unlink(path),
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
    pub(super) fn run(_: &str) -> Result<i64, Failure> {
        Err(Unavailable)
    }
    pub(super) fn call(_: Action, _: &str, _: impl FnMut(&str)) -> Result<(), Failure> {
        Err(Unavailable)
    }
}
