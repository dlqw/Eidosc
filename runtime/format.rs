//! Allocation-free formatting shared by stdout and the text builder.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
#[cfg(any(not(eidos_standalone), windows))]
mod clock;
#[cfg(eidos_standalone)]
mod standalone;
#[cfg(all(eidos_standalone, target_os = "linux"))]
use standalone::linux::clock;
mod deflate;
#[cfg(not(eidos_standalone))]
mod file;
mod integer;
mod locales_core;
mod net;

// The host can link an emitted .lib directly, without the Eidos driver.
// Carry the import library in the same COFF object as the socket references.
#[cfg(all(windows, target_env = "msvc"))]
#[used]
#[unsafe(link_section = ".drectve")]
static WINSOCK_IMPORT: [u8; b" /DEFAULTLIB:ws2_32.lib ".len()] = *b" /DEFAULTLIB:ws2_32.lib ";
#[cfg(not(eidos_standalone))]
mod random;
#[cfg(eidos_standalone)]
use standalone::os as random;
mod system;
mod text;
mod unicode_core;
mod zones_core;

// Atomic words have a distinct opaque public type. Only its private wrapper
// can pass an aligned 64-bit payload here. The caller retains the owner.
#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_atomic(
    word: &core::sync::atomic::AtomicU64,
    op: u32,
    x: u64,
    y: u64,
) -> u64 {
    use core::sync::atomic::Ordering::SeqCst;
    match op {
        0 => word.load(SeqCst),
        1 => word.swap(x, SeqCst),
        2 => word.fetch_add(x, SeqCst),
        3 => word
            .compare_exchange(x, y, SeqCst, SeqCst)
            .unwrap_or_else(|old| old),
        // The event counter uses a full 64-bit sequence. Linux compares
        // its low word when parking. A wake is only a hint to recheck.
        4 => {
            let old = word.fetch_add(1, SeqCst);
            #[cfg(eidos_standalone)]
            standalone::os::wake(word.as_ptr().cast(), true);
            old
        }
        _ => unreachable!(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_wait_word(word: &core::sync::atomic::AtomicU64, seen: u64, ms: u32) {
    if ms == 0 || word.load(core::sync::atomic::Ordering::SeqCst) != seen {
        return;
    }
    #[cfg(eidos_standalone)]
    standalone::os::wait(word.as_ptr().cast(), seen as u32, Some(ms));
    #[cfg(not(eidos_standalone))]
    eidos_rt_pause();
}

use core::{
    ffi::c_void,
    fmt::{self, Write},
};

fn width(bits: i32) -> integer::Width {
    integer::Width {
        bits: bits.unsigned_abs() as usize,
        signed: bits < 0,
    }
}

/// # Safety
/// The caller lends a unique writable copy of ceil(abs(bits)/8) bytes.
/// The buffer must remain valid through the last call to put.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_wide(sink: *mut c_void, put: Put, data: *mut u8, bits: i32) {
    let w = width(bits);
    let bytes = unsafe { core::slice::from_raw_parts_mut(data, w.bits.div_ceil(8)) };
    w.decimal(bytes, |b| put(sink, u32::from(b)));
}

/// # Safety
/// All buffers are disjoint, initialized and writable, each with
/// ceil(abs(bits)/8) bytes. Inputs are temporary copies. Division returns
/// both quotient and remainder. Flag 0x100 requests saturation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_fixed(
    bits: i32,
    op: u32,
    a: *mut u8,
    b: *mut u8,
    out: *mut u8,
    rem: *mut u8,
) -> u32 {
    let w = width(bits);
    let scratch = |p| unsafe { core::slice::from_raw_parts_mut(p, w.bits.div_ceil(8)) };
    let (x, y, z) = (scratch(a), scratch(b), scratch(out));
    if op == u32::from(b'/') {
        u32::from(!w.divide(x, y, z, scratch(rem)))
    } else {
        u32::from(w.arithmetic(op as u8, op & 256 != 0, x, y, z))
    }
}

/// # Safety
/// The caller supplies disjoint initialized buffers of ceil(abs(bits)/8)
/// bytes. The input is readable and the output is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_shift(
    bits: i32,
    right: u32,
    count: usize,
    input: *const u8,
    output: *mut u8,
) {
    let w = width(bits);
    let n = w.bits.div_ceil(8);
    let src = unsafe { core::slice::from_raw_parts(input, n) };
    let dst = unsafe { core::slice::from_raw_parts_mut(output, n) };
    w.shift(src, count, right != 0, dst);
}

/// # Safety
/// The input is a borrowed, valid UTF-8 Eidos Text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_zone(data: *const u8, len: usize) -> usize {
    let name = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(data, len)) };
    zones_core::resolve(name)
}

#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_zone_offset(handle: usize, millis: i64) -> i32 {
    zones_core::offset(handle, millis)
}

// Parse at the requested precision. An intermediate f64 can round twice.
// The caller converts the NaN sentinel to None. JSON only admits finite values.
macro_rules! parse_float {
    ($symbol:ident, $ty:ty) => {
        /// # Safety
        /// The input points to len readable bytes.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $symbol(data: *const u8, len: usize) -> $ty {
            let bytes = unsafe { core::slice::from_raw_parts(data, len) };
            core::str::from_utf8(bytes)
                .ok()
                .and_then(|s| s.parse::<$ty>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(<$ty>::NAN)
        }
    };
}
parse_float!(eidos_rt_parse_f32, f32);
parse_float!(eidos_rt_parse_f64, f64);

/// # Safety
/// Text points to len readable bytes. Output points to ceil(abs(bits)/8)
/// writable, initialized bytes and index to an aligned writable usize.
/// These three regions must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_parse_integer(
    bits: i32,
    text: *const u8,
    len: usize,
    output: *mut u8,
    index: *mut usize,
) -> u32 {
    use integer::ParseError::*;
    let w = width(bits);
    let src = unsafe { core::slice::from_raw_parts(text, len) };
    let dst = unsafe { core::slice::from_raw_parts_mut(output, w.bits.div_ceil(8)) };
    let (code, offset) = match w.parse(src, dst) {
        Ok(()) => (0, 0),
        Err(EmptyInput) => (1, 0),
        Err(InvalidDigit(i)) => (2, i),
        Err(Overflow(i)) => (3, i),
        Err(NegativeUnsigned) => (4, 0),
    };
    unsafe { index.write(offset) };
    code
}

type Put = extern "C" fn(*mut c_void, u32);
struct Writer(*mut c_void, Put);
impl Write for Writer {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            (self.1)(self.0, u32::from(byte))
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_f32(sink: *mut c_void, put: Put, v: f32) {
    let _ = write!(Writer(sink, put), "{v:?}");
}
#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_f64(sink: *mut c_void, put: Put, v: f64) {
    let _ = write!(Writer(sink, put), "{v:?}");
}

/// # Safety
/// The caller lends a readable, immutable byte slice for this call.
/// The sink cannot alias the input and must remain live through each write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_text(sink: *mut c_void, put: Put, data: *const u8, len: usize) {
    // SAFETY: Eidos Text owns a length-delimited allocation, including for empty text.
    let bytes = unsafe { core::slice::from_raw_parts(data, len) };
    let text = core::str::from_utf8(bytes).expect("invalid Eidos Text");
    let _ = write!(Writer(sink, put), "{text:?}");
}

/// # Safety
/// The platform CRT supplies a valid null-terminated argument. The writer
/// belongs to the caller and must not alias the argument.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_arg(sink: *mut c_void, put: Put, arg: *const c_void) {
    #[cfg(windows)]
    {
        let mut ptr = arg.cast::<u16>();
        let units = core::iter::from_fn(|| {
            // SAFETY: read through the first zero code unit, never past it.
            let unit = unsafe { ptr.read() };
            if unit == 0 {
                return None;
            }
            ptr = ptr.wrapping_add(1);
            Some(unit)
        });
        let mut writer = Writer(sink, put);
        for scalar in char::decode_utf16(units) {
            let _ = writer.write_char(scalar.expect("invalid UTF-16 argument"));
        }
    }
    #[cfg(not(windows))]
    {
        // SAFETY: argv strings remain valid for the duration of main.
        let s = unsafe { core::ffi::CStr::from_ptr(arg.cast()) };
        let _ = Writer(sink, put).write_str(s.to_str().expect("invalid UTF-8 argument"));
    }
}

#[cfg(not(eidos_standalone))]
unsafe extern "C" {
    fn abort() -> !;
}
#[cfg(eidos_standalone)]
use standalone::eidos_host_abort as abort;
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: abort has no preconditions and never unwinds across the ABI.
    unsafe { abort() }
}

/// # Safety
/// The output points at an exclusively writable aligned 64-bit word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_clock(monotonic: u32, output: *mut u64) -> u32 {
    let Some(ticks) = clock::read(monotonic != 0) else {
        return 0;
    };
    // SAFETY: the generated wrapper supplies a live stack slot.
    unsafe { output.write(ticks) };
    1
}

/// # Safety
/// The output points at an exclusively writable aligned 64-bit word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_seed(output: *mut u64) -> u32 {
    let Some(bits) = random::seed() else { return 0 };
    // SAFETY: the generated wrapper supplies a live stack slot.
    unsafe { output.write(bits) };
    1
}

/// # Safety
/// The byte slice is valid UTF-8. The caller owns the sink and keeps
/// both the slice and the append callback alive for this synchronous call.
/// The caller also supplies an exclusive, aligned i64 output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_system(
    code: u32,
    data: *const u8,
    len: usize,
    sink: *mut c_void,
    put: Put,
    result: *mut i64,
) -> u32 {
    let Some(action) = system::Action::by_code(code) else {
        return system::Failure::Unavailable as u32;
    };
    // SAFETY: even empty inputs use a non-null pointer from the caller.
    let bytes = unsafe { core::slice::from_raw_parts(data, len) };
    let Ok(input) = core::str::from_utf8(bytes) else {
        return system::Failure::InvalidEncoding as u32;
    };
    let mut writer = Writer(sink, put);
    match system::request(action, input, |part| {
        let _ = writer.write_str(part);
    }) {
        Ok(value) => {
            // SAFETY: the caller provided an exclusive stack slot.
            unsafe { result.write(value) };
            0
        }
        Err(err) => err as u32,
    }
}

/// # Safety
/// data lends len bytes. count points to a disjoint writable word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_codec_size(
    mode: i32,
    limit: usize,
    data: *const u8,
    len: usize,
    count: *mut usize,
) -> i32 {
    let input = unsafe { core::slice::from_raw_parts(data, len) };
    let (code, n) = match deflate::plan(mode, input, limit) {
        Ok(n) => (0, n),
        Err(e) => e,
    };
    unsafe { count.write(n) };
    code
}

/// # Safety
/// mode, data and len must match the sizing call. out lends exactly the
/// reported number of writable bytes. All three pointers are disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_codec(
    mode: i32,
    data: *const u8,
    len: usize,
    out: *mut u8,
    size: usize,
    offset: *mut usize,
) -> i32 {
    let input = unsafe { core::slice::from_raw_parts(data, len) };
    unsafe { out.write_bytes(0, size) };
    let bytes = unsafe { core::slice::from_raw_parts_mut(out, size) };
    let (code, pos) = deflate::run(mode, input, bytes).err().unwrap_or_default();
    unsafe { offset.write(pos) };
    code
}

/// # Safety
/// The input points to len bytes of valid UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_locale(data: *const u8, len: usize) -> usize {
    let tag = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(data, len)) };
    locales_core::resolve(tag)
}

/// # Safety
/// The input points to len bytes of valid UTF-8. The caller provides a
/// resolved locale and the canonical representation of a Decimal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_category(
    mode: u32,
    id: usize,
    data: *const u8,
    len: usize,
) -> u32 {
    let s = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(data, len)) };
    locales_core::category(mode, id, s)
}

/// # Safety
/// The input points to len bytes of valid UTF-8 from the Locale wrappers.
/// If non-null, out points to a disjoint buffer of the size returned by
/// the first call with identical parameters.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_render(
    mode: u32,
    id: usize,
    data: *const u8,
    len: usize,
    out: *mut u8,
) -> usize {
    let s = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(data, len)) };
    let mut n = 0usize;
    locales_core::render(mode, id, s, |part| {
        if !out.is_null() {
            unsafe { core::ptr::copy_nonoverlapping(part.as_ptr(), out.add(n), part.len()) };
        }
        n = n.checked_add(part.len()).unwrap();
    });
    n
}

#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_pause() {
    eidos_rt_sleep(1);
}

#[cfg(all(not(eidos_standalone), any(windows, unix)))]
#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_process_id() -> u32 {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetCurrentProcessId() -> u32;
        }
        unsafe { GetCurrentProcessId() }
    }
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn getpid() -> i32;
        }
        unsafe { getpid() as u32 }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_sleep(ms: u32) {
    #[cfg(all(eidos_standalone, target_os = "linux"))]
    standalone::linux::sleep(ms);
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn Sleep(milliseconds: u32);
        }
        // Windows reserves DWORD_MAX for an infinite wait.
        if ms == u32::MAX {
            unsafe {
                Sleep(ms - 1);
                Sleep(1)
            };
        } else {
            unsafe { Sleep(ms) };
        }
    }
    #[cfg(all(unix, not(eidos_standalone)))]
    {
        #[repr(C)]
        struct Timespec {
            sec: core::ffi::c_long,
            nsec: core::ffi::c_long,
        }
        unsafe extern "C" {
            fn nanosleep(request: *const Timespec, remaining: *mut Timespec) -> i32;
        }
        let mut interval = Timespec {
            sec: (ms / 1000) as _,
            nsec: ((ms % 1000) * 1_000_000) as _,
        };
        loop {
            // A signal can interrupt nanosleep. Only retry if the host
            // actually returned a remaining interval.
            let mut remaining = Timespec { sec: 0, nsec: 0 };
            if unsafe { nanosleep(&interval, &mut remaining) } == 0
                || (remaining.sec == 0 && remaining.nsec == 0)
            {
                break;
            }
            interval = remaining;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn eidos_rt_net_capacity(mode: i32, limit: usize) -> usize {
    net::capacity(mode, limit)
}

/// # Safety
/// The borrowed host and input buffers are valid UTF-8 and binary data,
/// respectively. out has capacity(mode,limit) bytes, peer has 48 bytes and
/// info holds three words. The output buffers do not overlap other arguments.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_rt_net(
    mode: i32,
    handle: usize,
    host: *const u8,
    host_len: usize,
    port: u16,
    ms: u32,
    limit: usize,
    input: *const u8,
    len: usize,
    out: *mut u8,
    peer: *mut u8,
    info: *mut usize,
) -> i32 {
    let host =
        unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(host, host_len)) };
    let data = unsafe { core::slice::from_raw_parts(input, len) };
    let capacity = net::capacity(mode, limit);
    unsafe { out.write_bytes(0, capacity) };
    let bytes = unsafe { core::slice::from_raw_parts_mut(out, capacity) };
    let result = net::Request {
        mode,
        handle,
        host,
        port,
        ms,
        limit,
        data,
    }
    .run(bytes);
    let text = result.peer.text();
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), peer, text.len());
        info.write(result.number);
        info.add(1).write(result.used);
        info.add(2).write(text.len());
    }
    result.code
}
