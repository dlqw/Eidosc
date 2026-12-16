//! Drives the production core from a stream of binary requests.
#[path = "../../runtime/deflate.rs"]
mod deflate;
use std::io::{self, Read, Write};
fn main() -> io::Result<()> {
    let mut reader = io::stdin().lock();
    let mut writer = io::stdout().lock();
    let mut header = [0; 9];
    while let Ok(()) = reader.read_exact(&mut header) {
        let mode = header[0] as i32;
        let length = u32::from_le_bytes(header[1..5].try_into().unwrap()) as usize;
        let limit = u32::from_le_bytes(header[5..].try_into().unwrap()) as usize;
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes)?;
        let result = deflate::plan(mode, &bytes, limit).and_then(|n| {
            let mut out = vec![0; n];
            deflate::run(mode, &bytes, &mut out)?;
            Ok(out)
        });
        match result {
            Ok(out) => {
                writer.write_all(&[0])?;
                writer.write_all(&(out.len() as u32).to_le_bytes())?;
                writer.write_all(&out)?;
            }
            Err((code, at)) => {
                writer.write_all(&[code as u8])?;
                writer.write_all(&(at as u32).to_le_bytes())?;
            }
        }
        writer.flush()?;
    }
    Ok(())
}
