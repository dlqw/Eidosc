//! Host clock access shared by all execution modes. No allocations.
#[cfg(windows)]
pub fn read(monotonic: bool) -> Option<u64> {
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    unsafe extern "system" {
        fn GetSystemTimeAsFileTime(out: *mut FileTime);
        fn QueryPerformanceFrequency(out: *mut i64) -> i32;
        fn QueryPerformanceCounter(out: *mut i64) -> i32;
    }
    if monotonic {
        let (mut ticks, mut frequency) = (0, 0);
        // SAFETY: each call writes a single LARGE_INTEGER to aligned storage.
        if unsafe { QueryPerformanceFrequency(&mut frequency) } == 0
            || frequency <= 0
            || unsafe { QueryPerformanceCounter(&mut ticks) } == 0
            || ticks < 0
        {
            return None;
        }
        let ticks = ticks as u64;
        let frequency = frequency as u64;
        let seconds = ticks / frequency;
        let nanos = (ticks % frequency).checked_mul(1_000_000_000)? / frequency;
        seconds.checked_mul(1_000_000_000)?.checked_add(nanos)
    } else {
        let mut time = FileTime { low: 0, high: 0 };
        // SAFETY: the repr(C) structure matches the two DWORD fields of FILETIME.
        unsafe { GetSystemTimeAsFileTime(&mut time) };
        let ticks = (u64::from(time.high) << 32) | u64::from(time.low);
        Some((ticks / 10_000).wrapping_sub(11_644_473_600_000))
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd"
))]
pub fn read(monotonic: bool) -> Option<u64> {
    #[repr(C)]
    struct Timespec {
        sec: core::ffi::c_long,
        nsec: core::ffi::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(id: i32, out: *mut Timespec) -> i32;
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const MONOTONIC: i32 = 1;
    #[cfg(target_vendor = "apple")]
    const MONOTONIC: i32 = 6;
    #[cfg(target_os = "freebsd")]
    const MONOTONIC: i32 = 4;
    let mut time = Timespec { sec: 0, nsec: 0 };
    let id = if monotonic { MONOTONIC } else { 0 };
    // SAFETY: the runtime targets 64-bit POSIX ABIs with two long fields.
    if unsafe { clock_gettime(id, &mut time) } != 0 || !(0..1_000_000_000).contains(&time.nsec) {
        return None;
    }
    let nanos = time.nsec as u64;
    if monotonic {
        u64::try_from(time.sec)
            .ok()?
            .checked_mul(1_000_000_000)?
            .checked_add(nanos)
    } else {
        let millis = (time.sec as i64)
            .checked_mul(1000)?
            .checked_add((nanos / 1_000_000) as i64)?;
        Some(millis as u64)
    }
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd"
)))]
pub fn read(_: bool) -> Option<u64> {
    None
}
