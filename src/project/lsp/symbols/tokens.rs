use super::*;
pub(in crate::project::lsp) const TOKEN_TYPES: [&str; 9] = [
    "namespace",
    "function",
    "method",
    "enum",
    "enumMember",
    "interface",
    "variable",
    "type",
    "macro",
];

impl Symbols<'_> {
    pub(super) fn tokens(&self, file: &Source, index: &Index) -> Value {
        let mut data = Vec::new();
        let (mut prev, mut line, mut col) = (0, 0, 0);
        for (i, (at, name)) in index.words.iter().enumerate() {
            if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
                continue;
            }
            let sym = self.symbol(index, i);
            let kind = if i > 0 && index.words[i - 1].1 == "@" {
                8
            } else if let Some(s) = &sym {
                match s.kind {
                    2 => 0,
                    6 => 2,
                    10 => 3,
                    22 => 4,
                    11 => 5,
                    13 => 6,
                    _ if name.starts_with(|c: char| c.is_ascii_uppercase()) => 4,
                    _ => 1,
                }
            } else if index.type_names.contains(at) {
                7
            } else {
                continue;
            };
            let start = at - file.base;
            let gap = &file.text[prev..start];
            let old = (line, col);
            for (j, c) in gap.char_indices() {
                match c {
                    '\r' if file.text.as_bytes().get(prev + j + 1) == Some(&b'\n') => (),
                    '\r' | '\n' => {
                        line += 1;
                        col = 0;
                    }
                    _ => col += c.len_utf16(),
                }
            }
            let decl = sym.is_some_and(|s| s.definition == Some(*at));
            data.extend([
                line - old.0,
                if line == old.0 { col - old.1 } else { col },
                name.len(),
                kind,
                usize::from(decl),
            ]);
            prev = start;
        }
        json!({"data":data})
    }

    pub(super) fn hints(&self, file: &Source, index: &Index, params: &Value) -> Load<Value> {
        let start = decode::<Position>(&params["range"]["start"])?.offset(&file.text)?;
        let end = decode::<Position>(&params["range"]["end"])?.offset(&file.text)?;
        let mut hints = vec![];
        for d in &index.declarations {
            if d.kind != 12 || index.signatures.contains_key(&d.at) {
                continue;
            }
            let pos = d.at - file.base + d.path.rsplit('.').next().unwrap().len();
            if (start..=end).contains(&pos)
                && let Some(sig) = self.globals.get(&d.path).and_then(|s| s.detail.as_ref())
            {
                hints.push(json!({"position":Position::at(&file.text,pos),"kind":1,"label":format!(": {sig}")}));
            }
        }
        Ok(Value::Array(hints))
    }
}
