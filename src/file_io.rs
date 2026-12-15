//! Shared by the interpreter and the Rust comparison backend. Arguments
//! have been evaluated before the stream lock is taken.
use std::{
    fs::File,
    io::{Read, Write},
    sync::Mutex,
};

pub fn read_bytes(file: &Mutex<File>, count: i32) -> Option<Vec<u8>> {
    let limit = u64::try_from(count).ok()?;
    let mut bytes = Vec::new();
    if limit != 0 {
        let mut stream = file.lock().unwrap();
        Read::by_ref(&mut *stream)
            .take(limit)
            .read_to_end(&mut bytes)
            .ok()?;
    }
    Some(bytes)
}

pub fn write_bytes(file: &Mutex<File>, data: &[u8]) -> bool {
    let mut out = file.lock().unwrap();
    out.write_all(data).and_then(|()| out.flush()).is_ok()
}

/// The step may itself use a scoped stream. Do not hold a lock over it.
pub fn fold_bytes<T, E>(
    file: &Mutex<File>,
    size: i32,
    mut step: impl FnMut(T, Vec<u8>) -> Result<T, E>,
    mut acc: T,
) -> Result<Option<T>, E> {
    if size <= 0 {
        return Ok(None);
    }
    loop {
        let Some(bytes) = read_bytes(file, size) else {
            return Ok(None);
        };
        if bytes.is_empty() {
            return Ok(Some(acc));
        }
        acc = step(acc, bytes)?;
    }
}
