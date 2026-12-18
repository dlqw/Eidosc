//! Binary-mode streams keep UTF-8 data and line endings identical across
//! platforms. The caller owns a stream only for the duration of a callback.
use super::c_void;
#[cfg(not(windows))]
use core::ffi::c_char;
use core::ffi::c_int;
#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_stdio(id: u32) -> *mut c_void {
    #[cfg(windows)]
    unsafe {
        unsafe extern "C" {
            fn __acrt_iob_func(index: u32) -> *mut c_void;
        }
        __acrt_iob_func(id)
    }
    #[cfg(not(windows))]
    unsafe {
        unsafe extern "C" {
            #[cfg_attr(
                any(target_vendor = "apple", target_os = "freebsd"),
                link_name = "__stdinp"
            )]
            static stdin: *mut c_void;
            #[cfg_attr(
                any(target_vendor = "apple", target_os = "freebsd"),
                link_name = "__stdoutp"
            )]
            static stdout: *mut c_void;
            #[cfg_attr(
                any(target_vendor = "apple", target_os = "freebsd"),
                link_name = "__stderrp"
            )]
            static stderr: *mut c_void;
        }
        match id {
            0 => stdin,
            1 => stdout,
            _ => stderr,
        }
    }
}
unsafe extern "C" {
    fn malloc(bytes: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    #[cfg(windows)]
    fn _wfopen(path: *const u16, mode: *const u16) -> *mut c_void;
    #[cfg(not(windows))]
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fread(dst: *mut u8, size: usize, count: usize, file: *mut c_void) -> usize;
    fn fwrite(data: *const u8, size: usize, count: usize, file: *mut c_void) -> usize;
    fn ferror(file: *mut c_void) -> c_int;
    fn fflush(file: *mut c_void) -> c_int;
    fn fclose(file: *mut c_void) -> c_int;
}

#[cfg(windows)]
type Unit = u16;
#[cfg(not(windows))]
type Unit = c_char;

/// # Safety
/// The path is a readable UTF-8 byte slice. Each non-null result must be
/// closed exactly once after the last read or write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_open(data: *const u8, len: usize, mode: u32) -> *mut c_void {
    // SAFETY: same lifetime and representation as open_impl.
    unsafe { open_impl(data, len, mode, &mut 0) }
}

/// # Safety
/// The slice and ownership rules of eidos_rt_open apply. The caller
/// supplies an exclusive, aligned output slot for the failure code.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_try_open(
    data: *const u8,
    len: usize,
    mode: u32,
    error: *mut u32,
) -> *mut c_void {
    // SAFETY: the caller owns the output slot across the call.
    unsafe { open_impl(data, len, mode, &mut *error) }
}

fn open_failure() -> u32 {
    #[cfg(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "freebsd"
    ))]
    {
        unsafe extern "C" {
            #[cfg_attr(windows, link_name = "_errno")]
            #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
            #[cfg_attr(target_os = "android", link_name = "__errno")]
            #[cfg_attr(
                any(target_vendor = "apple", target_os = "freebsd"),
                link_name = "__error"
            )]
            fn errno_address() -> *mut c_int;
        }
        // SAFETY: the CRT supplies the current thread's errno slot.
        match unsafe { *errno_address() } {
            22 => 1,     // EINVAL
            2 => 2,      // ENOENT
            17 => 3,     // EEXIST
            1 | 13 => 4, // EPERM or EACCES
            _ => 5,
        }
    }
    #[cfg(not(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "freebsd"
    )))]
    {
        5
    }
}

unsafe fn open_impl(data: *const u8, len: usize, mode: u32, error: &mut u32) -> *mut c_void {
    *error = 1;
    let null = core::ptr::null_mut();
    // SAFETY: the compiler lends the path until this function returns.
    let bytes = unsafe { core::slice::from_raw_parts(data, len) };
    if mode > 3 || bytes.is_empty() || bytes.contains(&0) {
        return null;
    }
    let Ok(text) = core::str::from_utf8(bytes) else {
        return null;
    };
    *error = 5;
    // A UTF-8 string never requires more UTF-16 units than its byte length.
    let Some(size) = len
        .checked_add(1)
        .and_then(|n| n.checked_mul(size_of::<Unit>()))
        .filter(|&n| n <= isize::MAX as usize)
    else {
        return null;
    };
    // SAFETY: the allocation includes space for a trailing zero. Both CRT
    // variants finish using the path and mode before returning.
    unsafe {
        let path = malloc(size).cast::<Unit>();
        if path.is_null() {
            return null;
        }
        #[cfg(windows)]
        let result = {
            let mut dest = path;
            for unit in text.encode_utf16() {
                dest.write(unit);
                dest = dest.add(1);
            }
            dest.write(0);
            let mode = [
                match mode {0=>b'r' as u16,3=>b'a' as u16,_=>b'w' as u16},
                b'b' as u16,
                match mode {2=>b'x' as u16,3=>b'N' as u16,_=>0},
                0,
            ];
            _wfopen(path, mode.as_ptr())
        };
        #[cfg(not(windows))]
        let result = {
            path.copy_from_nonoverlapping(text.as_ptr().cast(), len);
            path.add(len).write(0);
            // Linux child processes must not inherit a stream outside its scope.
            #[cfg(target_os = "linux")]
            let flags = match mode {
                0 => c"rbe",
                1 => c"wbe",
                3 => c"abe",
                _ => c"wbxe",
            };
            #[cfg(not(target_os = "linux"))]
            let flags = match mode {
                0 => c"rb",
                1 => c"wb",
                3 => c"ab",
                _ => c"wbx",
            };
            fopen(path, flags.as_ptr())
        };
        *error = if result.is_null() { open_failure() } else { 0 };
        free(path.cast());
        if mode == 3 && !result.is_null() && !lock_file(result) {
            *error=5;
            fclose(result);
            return null;
        }
        result
    }
}
/// # Safety
/// The caller lends a live readable stream and a writable destination
/// of at least count bytes. The returned prefix is initialized on success.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_read_block(
    file: *mut c_void,
    dst: *mut u8,
    count: usize,
) -> isize {
    // SAFETY: the caller retains exclusive access to both stream and buffer.
    let n = unsafe { fread(dst, 1, count, file) };
    if n < count && unsafe { ferror(file) } != 0 {
        -1
    } else {
        n as isize
    }
}
/// # Safety
/// The entire byte slice must be initialized and readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_utf8(data: *const u8, len: usize) -> u32 {
    // SAFETY: the unpublished buffer is held until validation finishes.
    u32::from(core::str::from_utf8(unsafe { core::slice::from_raw_parts(data, len) }).is_ok())
}
/// # Safety
/// The caller lends a writable stream and a readable byte slice.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_write(file: *mut c_void, data: *const u8, len: usize) -> u32 {
    // SAFETY: the stream and input remain valid across both CRT calls.
    unsafe { u32::from(fwrite(data, 1, len, file) == len && fflush(file) == 0) }
}
/// # Safety
/// The handle is non-null, open, and no longer borrowed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_close(file: *mut c_void) {
    // SAFETY: scoped calls transfer the handle here exactly once.
    unsafe {
        fclose(file);
    }
}

/// # Safety
/// The handle is open and exclusively transferred to this function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_try_close(file: *mut c_void) -> u32 {
    // SAFETY: the scope consumes the handle once even on error.
    u32::from(unsafe { fclose(file) } == 0)
}

/// # Safety
/// The byte slice must be initialized and readable for the entire call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_valid_prefix(data: *const u8, len: usize) -> usize {
    // SAFETY: the generated code retains the buffer until validation returns.
    match core::str::from_utf8(unsafe { core::slice::from_raw_parts(data, len) }) {
        Ok(_) => len,
        Err(err) => err.valid_up_to(),
    }
}

// SAFETY: only a live stream owned by the caller reaches this function.
// Its scoped close releases the lock even when the callback returns Err.
unsafe fn lock_file(file: *mut c_void) -> bool {
    #[cfg(windows)]
    unsafe {
        unsafe extern "C" {
            fn _fileno(file:*mut c_void)->i32;
            fn _get_osfhandle(fd:i32)->isize;
        }
        unsafe extern "system" {
            fn LockFileEx(file:isize,flags:u32,reserved:u32,lo:u32,hi:u32,overlap:*mut usize)->i32;
        }
        let handle=_get_osfhandle(_fileno(file));
        handle!=-1 && LockFileEx(handle,2,0,u32::MAX,u32::MAX,[0usize;4].as_mut_ptr())!=0
    }
    #[cfg(unix)]
    unsafe {
        unsafe extern "C" {
            fn fileno(file:*mut c_void)->i32;
            fn flock(fd:i32,operation:i32)->i32;
        }
        flock(fileno(file),2)==0
    }
    #[cfg(not(any(windows,unix)))]
    { let _=file; false }
}
