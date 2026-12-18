//! Handle zero is reserved for open failure. Native file descriptors
//! (including descriptor 0) are encoded as handle + 1 at this boundary.
use super::*;

#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_stdio(index: u32) -> usize {
    os::stdio(index).wrapping_add(1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_try_open(
    data: *const u8,
    len: usize,
    mode: u32,
    error: *mut u32,
) -> usize {
    let bytes = unsafe { core::slice::from_raw_parts(data, len) };
    let result = match core::str::from_utf8(bytes) {
        Ok(path) if !path.is_empty() && !path.contains('\0') && mode <= 3 => os::open(path, mode),
        _ => Err(1),
    };
    unsafe { error.write(result.err().unwrap_or(0)) }
    result.map_or(0, |fd| fd + 1)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_open(data: *const u8, len: usize, mode: u32) -> usize {
    unsafe { eidos_rt_try_open(data, len, mode, &mut 0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_read_block(file: usize, dst: *mut u8, count: usize) -> isize {
    let mut used = 0;
    while used < count {
        let n = unsafe { os::read(file - 1, dst.add(used), count - used) };
        if n < 0 {
            return -1;
        }
        if n == 0 {
            break;
        }
        used += n as usize;
    }
    used as isize
}
pub fn write_all(fd: usize, mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        let n = os::write(fd, bytes);
        if n <= 0 {
            return false;
        }
        bytes = &bytes[n as usize..];
    }
    true
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_write(file: usize, src: *const u8, len: usize) -> u32 {
    write_all(file - 1, unsafe { core::slice::from_raw_parts(src, len) }) as u32
}
#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_close(file: usize) {
    os::close(file - 1);
}
#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_try_close(file: usize) -> u32 {
    os::close(file - 1) as u32
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_utf8(data: *const u8, len: usize) -> u32 {
    (unsafe { eidos_rt_valid_prefix(data, len) } == len) as u32
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_valid_prefix(data: *const u8, len: usize) -> usize {
    core::str::from_utf8(unsafe { core::slice::from_raw_parts(data, len) })
        .map_or_else(|e| e.valid_up_to(), |_| len)
}
