use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Position {
    pub(super) line: usize,
    pub(super) character: usize,
}

/// LSP positions count UTF-16 code units. Treat CRLF as one line ending.
impl Position {
    pub fn at(text: &str, offset: usize) -> Self {
        let offset = text.floor_char_boundary(offset);
        let (mut start, mut line) = (0, 0);
        for (i, byte) in text.bytes().take(offset).enumerate() {
            if byte == b'\n' || (byte == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n')) {
                start = i + 1;
                line += 1;
            }
        }
        Self {
            line,
            character: text[start..offset]
                .trim_end_matches('\r')
                .encode_utf16()
                .count(),
        }
    }
    pub fn offset(self, text: &str) -> Load<usize> {
        let mut line = 0;
        let mut units = 0;
        for (i, c) in text.char_indices() {
            if line == self.line {
                if units == self.character || matches!(c, '\r' | '\n') {
                    return Ok(i);
                }
                units += c.len_utf16();
                if units > self.character {
                    return Err("position splits a surrogate pair".into());
                }
            } else if c == '\n' || c == '\r' && text.as_bytes().get(i + 1) != Some(&b'\n') {
                line += 1;
            }
        }
        if line == self.line {
            Ok(text.len())
        } else {
            Err("line outside document".into())
        }
    }
}
pub(super) fn range(text: &str, start: usize, end: usize) -> Value {
    json!({"start":Position::at(text,start),"end":Position::at(text,end)})
}

#[derive(Deserialize)]
struct Change {
    range: Option<Span>,
    text: String,
}
#[derive(Deserialize)]
struct Span {
    start: Position,
    end: Position,
}

pub(super) fn update(text: &str, changes: &Value) -> Load<String> {
    let changes: Vec<Change> = decode(changes)?;
    let mut text = text.to_owned();
    for change in changes {
        if let Some(Span { start, end }) = change.range {
            let a = start.offset(&text)?;
            let b = end.offset(&text)?;
            if a > b {
                return Err("reversed edit".into());
            }
            text.replace_range(a..b, &change.text);
        } else {
            text = change.text;
        }
    }
    Ok(text)
}

pub(super) fn path(uri: &str) -> Load<PathBuf> {
    let url = url::Url::parse(uri).map_err(|e| e.to_string())?;
    if url.scheme() != "file" {
        return Err("expected a file URI".into());
    }
    let path = url.to_file_path().map_err(|()| "invalid file URI")?;
    Ok(canonical(&path).unwrap_or(path))
}
pub(super) fn uri(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map(|url| url.to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions_preserve_line_endings_and_surrogates() {
        let s = "🌙一\r\nabc\r42\n";
        for i in [0, 4, 7, 9, 10, 11, 12, 13, 14, 15, 16] {
            let p = Position::at(s, i);
            assert_eq!(p.offset(s).unwrap(), i);
        }
        assert!(
            Position {
                line: 0,
                character: 1
            }
            .offset(s)
            .is_err()
        );
    }
}
