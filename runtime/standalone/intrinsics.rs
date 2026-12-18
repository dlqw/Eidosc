//! LLVM can lower aggregate moves and comparisons to external symbols.
//! Volatile byte operations prevent recursive lowering of these definitions.
//! Aggregate copies also move padding that may never have been initialized.
use core::mem::MaybeUninit;

type Byte = MaybeUninit<u8>;

#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(dst: *mut Byte, src: *const Byte, n: usize) -> *mut Byte {
    unsafe {
        for i in 0..n {
            dst.add(i).write_volatile(src.add(i).read_volatile())
        }
    }
    dst
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(dst: *mut Byte, src: *const Byte, n: usize) -> *mut Byte {
    if dst.addr() <= src.addr() {
        return unsafe { memcpy(dst, src, n) };
    }
    unsafe {
        for i in (0..n).rev() {
            dst.add(i).write_volatile(src.add(i).read_volatile())
        }
    }
    dst
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memset(dst: *mut u8, c: i32, n: usize) -> *mut u8 {
    unsafe {
        for i in 0..n {
            dst.add(i).write_volatile(c as u8)
        }
    }
    dst
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        let d = unsafe { a.add(i).read_volatile() as i32 - b.add(i).read_volatile() as i32 };
        if d != 0 {
            return d;
        }
    }
    0
}
#[unsafe(no_mangle)]
unsafe extern "C" fn bcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    unsafe { memcmp(a, b, n) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn strlen(p: *const u8) -> usize {
    let mut n = 0;
    while unsafe { p.add(n).read_volatile() } != 0 {
        n += 1
    }
    n
}
#[cfg(windows)]
#[unsafe(no_mangle)]
static _fltused: i32 = 39029;
