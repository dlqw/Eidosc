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
    unsafe { eidos_rt_split_until(pattern, size, data, len, sink, put, usize::MAX) };
}

/// # Safety
/// The same borrowing rules as eidos_rt_split apply. The last index is inclusive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_split_until(
    pattern: *const u8,
    size: usize,
    data: *const u8,
    len: usize,
    sink: *mut c_void,
    put: Part,
    last: usize,
) {
    let s = unsafe { view(data, len) };
    let count = last.saturating_add(1);
    let emit = |part: &str| put(sink, part.as_ptr(), part.len());
    if pattern.is_null() && size == 1 {
        crate::unicode_core::graphemes(s).take(count).for_each(emit);
    } else if pattern.is_null() {
        s.lines().take(count).for_each(emit);
    } else {
        s.split(unsafe { view(pattern, size) }).take(count).for_each(emit);
    }
}

/// # Safety
/// The source and any non-null delimiter are borrowed Eidos Text values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_part_count(
    pattern: *const u8,
    size: usize,
    data: *const u8,
    len: usize,
) -> usize {
    let s = unsafe { view(data, len) };
    if pattern.is_null() && size == 1 {
        crate::unicode_core::graphemes(s).count()
    } else if pattern.is_null() {
        s.lines().count()
    } else {
        s.split(unsafe { view(pattern, size) }).count()
    }
}

/// # Safety
/// All inputs borrow immutable, valid UTF-8. The copy pass must receive
/// the same inputs. Return -1 to share the source and -2 for overflow.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_replace_length(
    data: *const u8,
    len: usize,
    pattern: *const u8,
    size: usize,
    replacement: *const u8,
    width: usize,
) -> isize {
    let (s, p, r) = unsafe {
        (
            view(data, len),
            view(pattern, size),
            view(replacement, width),
        )
    };
    if p == r {
        return -1;
    }
    let count = match p.as_bytes() {
        [c] => s.as_bytes().iter().filter(|b| *b == c).count(),
        _ => s.matches(p).count(),
    };
    if count == 0 {
        return -1;
    }
    // Non-overlap guarantees that count * size cannot exceed len.
    width
        .checked_mul(count)
        .and_then(|n| n.checked_add(len - count * size))
        .and_then(|n| isize::try_from(n).ok())
        .unwrap_or(-2)
}

/// # Safety
/// Inputs are the immutable Text slices used in the length pass. The
/// output is disjoint, writable and has the exact computed capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_replace_copy(
    data: *const u8,
    len: usize,
    pattern: *const u8,
    size: usize,
    replacement: *const u8,
    width: usize,
    mut out: *mut u8,
) {
    let (s, p, r) = unsafe {
        (
            view(data, len),
            view(pattern, size),
            view(replacement, width),
        )
    };
    let mut append = |bytes: &[u8]| unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        out = out.add(bytes.len());
    };
    // A one-byte UTF-8 pattern is ASCII and cannot occur inside a
    // multibyte scalar. Avoid a general substring search for each hit.
    if let [c] = p.as_bytes() {
        for b in s.as_bytes() {
            if b == c {
                append(r.as_bytes());
            } else {
                append(core::slice::from_ref(b));
            }
        }
        return;
    }
    let mut begin = 0;
    for (at, part) in s.match_indices(p) {
        append(&s.as_bytes()[begin..at]);
        append(r.as_bytes());
        begin = at + part.len();
    }
    append(&s.as_bytes()[begin..]);
}

/// # Safety
/// The source is a borrowed Eidos Text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_unicode_size(mode: u32, data: *const u8, len: usize) -> usize {
    crate::unicode_core::workspace(mode, unsafe { view(data, len) })
}

/// # Safety
/// The source matches the previous size query. Work points to that many
/// aligned, writable u32 slots. The nonoverlapping size slot is writable.
/// The result borrows work until the caller has copied the bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_unicode(
    mode: u32,
    data: *const u8,
    len: usize,
    work: *mut u32,
    n: usize,
    size: *mut usize,
) -> *const u8 {
    unsafe { work.write_bytes(0, n) };
    let text = unsafe { view(data, len) };
    let scratch = unsafe { core::slice::from_raw_parts_mut(work, n) };
    let out = crate::unicode_core::convert(mode, text, scratch);
    unsafe { size.write(out.len()) };
    out.as_ptr()
}
