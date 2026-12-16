//! Obtain a seed independently of the wall clock.
#[cfg(windows)]
pub fn seed() -> Option<u64> {
    unsafe extern "C" {
        fn rand_s(out: *mut u32) -> i32;
    }
    let (mut lo, mut hi) = (0, 0);
    // SAFETY: each call receives one writable unsigned int.
    if unsafe { rand_s(&mut lo) } != 0 || unsafe { rand_s(&mut hi) } != 0 {
        return None;
    }
    Some((u64::from(hi) << 32) | u64::from(lo))
}

#[cfg(unix)]
pub fn seed() -> Option<u64> {
    use core::ffi::{c_char, c_void};
    unsafe extern "C" {
        fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
        fn fread(dst: *mut u8, size: usize, n: usize, file: *mut c_void) -> usize;
        fn fclose(file: *mut c_void) -> i32;
    }
    let mut bytes = [0_u8; 8];
    // SAFETY: the names are terminated, the buffer is writable, and the
    // non-null stream is locally owned until the single close below.
    unsafe {
        let f = fopen(c"/dev/urandom".as_ptr(), c"rb".as_ptr());
        if f.is_null() {
            return None;
        }
        let n = fread(bytes.as_mut_ptr(), 1, bytes.len(), f);
        let closed = fclose(f);
        (n == bytes.len() && closed == 0).then(|| u64::from_ne_bytes(bytes))
    }
}
#[cfg(not(any(windows, unix)))]
pub fn seed() -> Option<u64> {
    None
}
