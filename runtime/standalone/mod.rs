//! Linked only by the standalone driver. All OS handles stay behind the
//! Eidos host ABI. The module never uses the standard library or a CRT.
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

mod file;
mod heap;
mod intrinsics;
#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use windows as os;
#[cfg(target_os = "linux")]
pub mod linux;
pub use heap::{eidos_host_alloc, eidos_host_free};
#[cfg(target_os = "linux")]
pub use linux as os;

unsafe extern "C" {
    fn eidos_main(argc: i32, argv: *const *const c_void) -> i32;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_host_abort() -> ! {
    os::exit(134)
}

#[unsafe(no_mangle)]
pub extern "C" fn eidos_host_putchar(byte: i32) -> i32 {
    if file::write_all(os::stdio(1), &[byte as u8]) {
        byte & 255
    } else {
        -1
    }
}

// A mutex uses 0 for unlocked, 1 for owned, 2 for possibly contended.
// Waiters compare again in the kernel so a release cannot be missed.
#[unsafe(no_mangle)]
pub extern "C" fn eidos_lock(word: &AtomicU32) {
    if word
        .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
    {
        return;
    }
    while word.swap(2, Ordering::Acquire) != 0 {
        os::wait(word.as_ptr(), 2, None);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn eidos_unlock(word: &AtomicU32) {
    if word.swap(0, Ordering::Release) == 2 {
        os::wake(word.as_ptr(), false)
    }
}
