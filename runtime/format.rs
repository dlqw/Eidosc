//! Allocation-free formatting shared by stdout and the text builder.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
mod file;
mod text;

use core::{
    ffi::c_void,
    fmt::{self, Write},
};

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

unsafe extern "C" {
    fn abort() -> !;
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: abort has no preconditions and never unwinds across the ABI.
    unsafe { abort() }
}
