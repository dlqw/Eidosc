//! Single-file browser entry points. The worker owns a fresh instance per request.
use crate::{CheckedProgram, format_source};
use serde_json::json;
use std::cell::RefCell;

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn input_bytes(len: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|b| {
        b.resize(len, 0);
        b.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn evaluate(mode: u32) -> usize {
    BUFFER.with_borrow_mut(|b| {
        let source = std::str::from_utf8(b).unwrap_or_default();
        let result = match mode {
            1 => format_source(source),
            _ => CheckedProgram::analyze(source).and_then(|p| {
                if mode == 2 {
                    p.signature("main")
                } else {
                    p.interpret("main")
                }
            }),
        };
        let response = match result {
            Ok(text) => json!({"ok":true, "text":text}),
            Err(err) => json!({"ok":false, "text":err.render("main.eidos", source)}),
        };
        *b = response.to_string().into_bytes();
        b.len()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn output_bytes() -> *const u8 {
    BUFFER.with_borrow(|b| b.as_ptr())
}
