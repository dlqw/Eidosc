//! Linux process and directory operations. Environment entries are
//! immutable and remain on the initial stack for the process lifetime.
use super::*;
use crate::standalone::linux::{self, ENV, sys};
use core::{ffi::CStr, sync::atomic::Ordering};

fn failure(n: isize) -> Failure {
    match -n {
        1 | 13 => PermissionDenied,
        2 => NotFound,
        17 => AlreadyExists,
        20 => NotDirectory,
        22 | 36 => InvalidPath,
        39 => NotEmpty,
        _ => Other,
    }
}
fn env(key: &[u8]) -> Option<&'static [u8]> {
    let mut p = ENV.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    unsafe {
        while !(*p).is_null() {
            let entry = CStr::from_ptr((*p).cast()).to_bytes();
            if let Some(v) = entry.strip_prefix(key).and_then(|x| x.strip_prefix(b"=")) {
                return Some(v);
            }
            p = p.add(1);
        }
    }
    None
}
fn text(bytes: &[u8]) -> Result<&str, Failure> {
    core::str::from_utf8(bytes).map_err(|_| InvalidEncoding)
}
fn list(fd: usize, emit: &mut impl FnMut(&str)) -> Result<(), Failure> {
    let mut first = true;
    let mut buf = Buffer::<u8>::new(32768)?;
    loop {
        let n = unsafe { sys!(217, 61, fd, buf.0, 32768) };
        if n == -4 {
            continue;
        }
        if n < 0 {
            return Err(failure(n));
        }
        if n == 0 {
            return Ok(());
        }
        let mut bytes = &buf.slice()[..n as usize];
        while !bytes.is_empty() {
            // LP64 linux_dirent64 has a variable-sized, terminated name.
            if bytes.len() < 20 {
                return Err(Other);
            }
            let len = u16::from_ne_bytes([bytes[16], bytes[17]]) as usize;
            let field = bytes.get(19..len).ok_or(Other)?;
            let end = field.iter().position(|&c| c == 0).ok_or(Other)?;
            let name = text(&field[..end])?;
            bytes = &bytes[len..];
            if name == "." || name == ".." {
                continue;
            }
            if !first {
                emit("\0")
            }
            first = false;
            emit(name)
        }
    }
}
pub(super) fn call(action: Action, input: &str, mut emit: impl FnMut(&str)) -> Result<(), Failure> {
    if action == Environment {
        emit(text(env(input.as_bytes()).ok_or(NotFound)?)?);
        return Ok(());
    }
    if action == Current {
        let mut size = 256;
        loop {
            let mut buf = Buffer::<u8>::new(size)?;
            let n = unsafe { sys!(79, 17, buf.0, size) };
            if n == -34 {
                size = size.checked_mul(2).ok_or(Other)?;
                continue;
            }
            if n <= 0 {
                return Err(failure(n));
            }
            emit(text(&buf.slice()[..n as usize - 1])?);
            return Ok(());
        }
    }
    let mut path = Buffer::<u8>::new(input.len() + 1)?;
    path.slice()[..input.len()].copy_from_slice(input.as_bytes());
    let dir = -100isize;
    if action == PrepareEdit {
        let next = input.find('\0').ok_or(InvalidPath)? + 1;
        let mut bits = None;
        for p in [path.0, path.0.wrapping_add(next)] {
            let fd = unsafe { sys!(257, 56, dir, p, 0x80800, 0) };
            if fd < 0 {
                return Err(failure(fd));
            }
            let mut info = [0u64; 32];
            let rc = unsafe { sys!(5, 80, fd, info.as_mut_ptr()) };
            let result = if rc != 0 {
                Err(failure(rc))
            } else {
                edit_mode(&info).and_then(|mode| {
                    if let Some(old) = bits {
                        let rc = unsafe { sys!(91, 52, fd, old) };
                        if rc != 0 {
                            return Err(failure(rc));
                        }
                    }
                    Ok(mode)
                })
            };
            linux::close(fd as usize);
            bits = Some(result?);
        }
        return Ok(());
    }
    let r = unsafe {
        match action {
            List => {
                let directory = if cfg!(target_arch = "aarch64") {
                    0o40000
                } else {
                    0o200000
                };
                sys!(257, 56, dir, path.0, 0x80000 | directory, 0)
            }
            Create => sys!(258, 34, dir, path.0, 0o777),
            RemoveFile => sys!(263, 35, dir, path.0, 0),
            Publish => {
                let next = input.find('\0').ok_or(InvalidPath)? + 1;
                sys!(316, 276, dir, path.0, dir, path.0.add(next), 1)
            }
            Replace => {
                let next = input.find('\0').ok_or(InvalidPath)? + 1;
                sys!(264, 38, dir, path.0, dir, path.0.add(next))
            }
            SymlinkMetadata => sys!(257, 56, dir, path.0, 0x280000 | NOFOLLOW, 0),
            CanonicalPath | Identity | Metadata => sys!(257, 56, dir, path.0, 0x280000, 0),
            SyncFile => sys!(257, 56, dir, path.0, 0x80800, 0),
            RemoveEmpty => sys!(263, 35, dir, path.0, 0x200),
            _ => return Err(Unavailable),
        }
    };
    if r < 0 {
        return Err(failure(r));
    }
    if matches!(
        action,
        List | CanonicalPath | Identity | SyncFile | Metadata | SymlinkMetadata
    ) {
        let result = match action {
            List => list(r as usize, &mut emit),
            CanonicalPath => canonical(
                r as usize,
                |name, out, n| {
                    let count = unsafe { sys!(267, 78, dir, name, out, n) };
                    if count < 0 {
                        Err(failure(count))
                    } else {
                        Ok(count as usize)
                    }
                },
                &mut emit,
            ),
            Identity | Metadata | SymlinkMetadata => {
                let mut info = [0u64; 32];
                let code = unsafe { sys!(5, 80, r, info.as_mut_ptr()) };
                if code != 0 {
                    Err(failure(code))
                } else {
                    stat_result(action, &info, &mut emit);
                    Ok(())
                }
            }
            _ => {
                let code = unsafe { sys!(74, 82, r) };
                if code == 0 {
                    Ok(())
                } else {
                    Err(failure(code))
                }
            }
        };
        let ok = linux::close(r as usize);
        return result.and(if ok { Ok(()) } else { Err(Other) });
    }
    Ok(())
}

// In a child of a multithreaded process the allocator may be locked.
// Prepare all storage before clone, then use only raw syscalls and the
// child's private copies. A CLOEXEC pipe distinguishes an exec failure
// from a successful program returning exit code 127.
pub(super) fn run(input: &str, output: Option<&str>, isolated: bool) -> Result<i64, Failure> {
    let mut strings = Buffer::<u8>::new(input.len() + 1)?;
    strings.slice()[..input.len()].copy_from_slice(input.as_bytes());
    let mut argv = Buffer::<*mut u8>::new(input.split('\0').count() + 1)?;
    let mut offset = 0;
    for (p, arg) in argv.slice().iter_mut().zip(input.split('\0')) {
        *p = strings.0.wrapping_add(offset);
        offset += arg.len() + 1;
    }
    let name = input.split('\0').next().unwrap().as_bytes();
    let search = if name.contains(&b'/') {
        &b""[..]
    } else {
        env(b"PATH").unwrap_or(b"/bin:/usr/bin")
    };
    let mut scratch = Buffer::<u8>::new(search.len().checked_add(name.len() + 2).ok_or(Other)?)?;
    let dst = output
        .map(|path| linux::open(path, 2))
        .transpose()
        .map_err(|code| match code {
            1 => InvalidPath,
            2 => NotFound,
            3 => AlreadyExists,
            4 => PermissionDenied,
            _ => Other,
        })?;
    let mut pipe = [0i32; 2];
    let rc = unsafe { sys!(293, 59, pipe.as_mut_ptr(), 0x80000) };
    if rc < 0 {
        if let Some(fd) = dst {
            linux::close(fd);
        }
        return Err(failure(rc));
    }
    // Move an error writer allocated in a missing standard slot before
    // redirecting stdin or stdout. It must remain close-on-exec.
    if pipe[1] <= 2 {
        let fd = unsafe { sys!(72, 25, pipe[1], 1030, 3) }; // F_DUPFD_CLOEXEC
        linux::close(pipe[1] as usize);
        if fd < 0 {
            linux::close(pipe[0] as usize);
            if let Some(dest) = dst {
                linux::close(dest);
            }
            return Err(failure(fd));
        }
        pipe[1] = fd as i32;
    }
    let pid = unsafe { sys!(56, 220, 17, 0, 0, 0, 0) };
    if pid == 0 {
        linux::close(pipe[0] as usize);
        if let Some(fd) = dst.or_else(|| isolated.then_some(2)) {
            let rc = unsafe {
                if fd == 1 {
                    sys!(72, 25, 1, 2, 0)
                } else {
                    sys!(292, 24, fd, 1, 0)
                }
            };
            if rc == -9 && dst.is_none() {
                // No stderr. Never send tool output to the protocol.
                linux::close(1);
            } else if rc < 0 {
                linux::write(pipe[1] as usize, &rc.to_ne_bytes());
                linux::exit(127)
            }
        }
        if isolated {
            let mut empty = [0i32; 2];
            let mut rc = unsafe { sys!(293, 59, empty.as_mut_ptr(), 0) };
            if rc == 0 {
                linux::close(empty[1] as usize);
                if empty[0] != 0 {
                    rc = unsafe { sys!(292, 24, empty[0], 0, 0) };
                    linux::close(empty[0] as usize);
                }
            }
            if rc < 0 {
                linux::write(pipe[1] as usize, &rc.to_ne_bytes());
                linux::exit(127)
            }
        }
        let mut error = -2isize;
        for dir in search.split(|&c| c == b':') {
            let p = scratch.slice();
            let base = if dir.is_empty() {
                0
            } else {
                p[..dir.len()].copy_from_slice(dir);
                p[dir.len()] = b'/';
                dir.len() + 1
            };
            p[base..base + name.len()].copy_from_slice(name);
            p[base + name.len()] = 0;
            let e = unsafe { sys!(59, 221, p.as_ptr(), argv.0, ENV.load(Ordering::Acquire)) };
            if e == -13 {
                error = e
            } else if e != -2 && e != -20 {
                error = e;
                break;
            } else if error != -13 {
                error = e
            }
        }
        linux::write(pipe[1] as usize, &error.to_ne_bytes());
        linux::exit(127)
    }
    if let Some(fd) = dst {
        linux::close(fd);
    }
    linux::close(pipe[1] as usize);
    if pid < 0 {
        linux::close(pipe[0] as usize);
        return Err(failure(pid));
    }
    let mut error = 0isize;
    let bytes = unsafe {
        linux::read(
            pipe[0] as usize,
            (&raw mut error).cast(),
            size_of::<isize>(),
        )
    };
    linux::close(pipe[0] as usize);
    let mut status = 0i32;
    loop {
        let rc = unsafe { sys!(61, 260, pid, &raw mut status, 0, 0) };
        if rc == -4 {
            continue;
        }
        if rc < 0 {
            return Err(failure(rc));
        }
        if bytes != 0 {
            return Err(failure(error));
        }
        let signal = status & 127;
        if signal == 127 {
            continue;
        }
        return Ok(if signal == 0 {
            ((status >> 8) & 255) as i64
        } else {
            -(signal as i64)
        });
    }
}
