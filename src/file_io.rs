//! Shared by the interpreter and the Rust comparison backend. Arguments
//! have been evaluated before the stream lock is taken.
use std::{
    fs::File,
    io::{Read, Write},
    sync::Mutex,
};

pub fn console_read(count: i32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    std::io::stdin()
        .lock()
        .take(u64::try_from(count).ok()?)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}
pub fn console_write(error: bool, data: &[u8]) -> bool {
    fn write(mut stream: impl Write, data: &[u8]) -> bool {
        stream.write_all(data).and_then(|()| stream.flush()).is_ok()
    }
    if error {
        write(std::io::stderr().lock(), data)
    } else {
        write(std::io::stdout().lock(), data)
    }
}
pub fn read_bytes(file: &Mutex<File>, count: i32) -> Option<Vec<u8>> {
    try_read_bytes(file, usize::try_from(count).ok()?).ok()
}

pub fn write_bytes(file: &Mutex<File>, data: &[u8]) -> bool {
    let mut out = file.lock().unwrap();
    out.write_all(data).and_then(|()| out.flush()).is_ok()
}

/// The step may itself use a scoped stream. Do not hold a lock over it.
pub fn fold_bytes<T, E>(
    file: &Mutex<File>,
    size: i32,
    mut step: impl FnMut(T, Vec<u8>) -> Result<T, E>,
    mut acc: T,
) -> Result<Option<T>, E> {
    if size <= 0 {
        return Ok(None);
    }
    loop {
        let Some(bytes) = read_bytes(file, size) else {
            return Ok(None);
        };
        if bytes.is_empty() {
            return Ok(Some(acc));
        }
        acc = step(acc, bytes)?;
    }
}

use std::sync::Arc;

pub enum Mode {
    Read,
    Write,
    Create,
    Lock,
}
pub enum Failure {
    InvalidPath,
    NotFound,
    AlreadyExists,
    PermissionDenied,
    OpenFailed,
    InvalidCount,
    ReadFailed,
    InvalidUtf8(usize),
    WriteFailed,
    CloseFailed,
}

pub fn open(path: &str, mode: Mode) -> Result<Arc<Mutex<File>>, Failure> {
    use std::io::ErrorKind;
    if path.is_empty() || path.as_bytes().contains(&0) {
        return Err(Failure::InvalidPath);
    }
    match mode {
        Mode::Read => File::open(path),
        Mode::Write => File::create(path),
        Mode::Create => File::create_new(path),
        Mode::Lock => File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .and_then(|file| {
                file.lock()?;
                Ok(file)
            }),
    }
    .map(|file| Arc::new(Mutex::new(file)))
    .map_err(|err| match err.kind() {
        ErrorKind::NotFound => Failure::NotFound,
        ErrorKind::AlreadyExists => Failure::AlreadyExists,
        ErrorKind::PermissionDenied => Failure::PermissionDenied,
        ErrorKind::InvalidInput => Failure::InvalidPath,
        _ => Failure::OpenFailed,
    })
}

// Scope checking prevents a second owner from surviving the callback.
// Take ownership of the OS handle because File::drop ignores close errors.
pub fn close(file: Arc<Mutex<File>>) -> Result<(), Failure> {
    let file = Arc::try_unwrap(file)
        .map_err(|_| Failure::CloseFailed)?
        .into_inner()
        .map_err(|_| Failure::CloseFailed)?;
    #[cfg(windows)]
    let closed = {
        use std::os::windows::io::IntoRawHandle;
        unsafe extern "system" {
            fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
        }
        // SAFETY: into_raw_handle transfers sole ownership to this call.
        unsafe { CloseHandle(file.into_raw_handle()) != 0 }
    };
    #[cfg(unix)]
    let closed = {
        use std::os::unix::io::IntoRawFd;
        unsafe extern "C" {
            #[link_name = "close"]
            fn close_fd(fd: i32) -> i32;
        }
        // SAFETY: into_raw_fd transfers sole ownership. Never retry close.
        unsafe { close_fd(file.into_raw_fd()) == 0 }
    };
    #[cfg(not(any(windows, unix)))]
    let closed = {
        drop(file);
        true
    };
    closed.then_some(()).ok_or(Failure::CloseFailed)
}

pub fn try_read_bytes(file: &Mutex<File>, count: usize) -> Result<Vec<u8>, Failure> {
    if count > isize::MAX as usize {
        return Err(Failure::InvalidCount);
    }
    let mut bytes = Vec::new();
    if count != 0 {
        let mut stream = file.lock().unwrap();
        Read::by_ref(&mut *stream)
            .take(count as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| Failure::ReadFailed)?;
    }
    Ok(bytes)
}
pub fn try_read_text(file: &Mutex<File>) -> Result<String, Failure> {
    String::from_utf8(try_read_bytes(file, isize::MAX as usize)?)
        .map_err(|err| Failure::InvalidUtf8(err.utf8_error().valid_up_to()))
}
pub fn try_write_bytes(file: &Mutex<File>, bytes: &[u8]) -> Result<(), Failure> {
    write_bytes(file, bytes)
        .then_some(())
        .ok_or(Failure::WriteFailed)
}

pub fn try_fold_bytes<T, E>(
    file: &Mutex<File>,
    size: usize,
    mut step: impl FnMut(T, Vec<u8>) -> Result<T, E>,
    mut acc: T,
    error: impl Fn(Failure) -> E,
) -> Result<T, E> {
    if size == 0 {
        return Err(error(Failure::InvalidCount));
    }
    loop {
        let bytes = try_read_bytes(file, size).map_err(&error)?;
        if bytes.is_empty() {
            return Ok(acc);
        }
        acc = step(acc, bytes)?;
    }
}
