//! The compiler passes only the data region, never the reference-counted header.
use core::ffi::c_void;

type Part = extern "C" fn(*mut c_void, *const u8, usize);

/// # Safety
/// The caller retains immutable UTF-8 storage for the entire borrow.
unsafe fn view<'a>(data: *const u8, len: usize) -> &'a str {
    // SAFETY: bytes enter Text only after UTF-8 validation. Updates of
    // shared byte arrays use copy-on-write, including across threads.
    unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(data, len)) }
}

/// # Safety
/// The source is a borrowed Eidos Text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_scalars(data: *const u8, len: usize) -> usize {
    unsafe { view(data, len) }.chars().count()
}

/// # Safety
/// Both inputs are borrowed Eidos Text values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_matches(
    pattern: *const u8,
    size: usize,
    data: *const u8,
    len: usize,
    kind: u32,
) -> u32 {
    let (s, p) = unsafe { (view(data, len), view(pattern, size)) };
    u32::from(match kind {
        0 => s.starts_with(p),
        1 => s.ends_with(p),
        2 => s.contains(p),
        _ => unreachable!(),
    })
}

/// # Safety
/// The source is a borrowed Eidos Text. The output slot is writable and disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_trim(data: *const u8, len: usize, size: *mut usize) -> *const u8 {
    let part = unsafe { view(data, len) }.trim();
    unsafe { size.write(part.len()) };
    part.as_ptr()
}

/// # Safety
/// The source and any non-null delimiter are borrowed Eidos Text values.
/// The sink copies each slice before the next call and cannot mutate the inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_split(
    pattern: *const u8,
    size: usize,
    data: *const u8,
    len: usize,
    sink: *mut c_void,
    put: Part,
) {
    let s = unsafe { view(data, len) };
    let emit = |part: &str| put(sink, part.as_ptr(), part.len());
    if pattern.is_null() {
        s.lines().for_each(emit);
    } else {
        s.split(unsafe { view(pattern, size) }).for_each(emit);
    }
}
