//! Editor metadata is collected only when requested. Scope starts follow the
//! initializer, so a shadowing binding cannot capture its own right hand side.
use super::*;
use std::ops::Range;
#[derive(Default)]
pub(crate) struct Index {
    pub errors: Vec<Error>,
    pub type_names: std::collections::BTreeSet<usize>,
    pub words: Vec<(usize, String)>,
    pub declarations: Vec<Declaration>,
    pub signatures: std::collections::BTreeMap<usize, Ty>,
    pub locals: Vec<Local>,
    pub modules: Vec<(Range<usize>, String)>,
}
pub(crate) struct Declaration {
    pub at: usize,
    pub path: String,
    pub kind: u8,
    pub public: bool,
}
pub(crate) struct Local {
    pub at: usize,
    pub name: String,
    pub scope: Range<usize>,
}
pub(super) fn string_end(source: &str, start: usize) -> usize {
    let mut escaped = false;
    for (relative, ch) in source[start + 1..].char_indices() {
        let pos = start + 1 + relative;
        if matches!(ch, '\n' | '\r') {
            return pos;
        }
        if ch == '"' && !escaped {
            return pos + 1;
        }
        escaped = ch == '\\' && !escaped;
    }
    source.len()
}

mod recovery;

pub(crate) fn index(source: &str, module: &str, base: usize) -> Index {
    partial(source, module, base).0
}

/// Return the successfully parsed declarations for an isolated editor query.
/// A compilation must use parse_file and reject every syntax error instead.
pub(crate) fn partial(source: &str, module: &str, base: usize) -> (Index, Program) {
    let mut errors = vec![];
    let mut parser = scan(source, Some(&mut errors)).expect("editor lexer records all errors");
    let words = parser
        .tokens
        .iter()
        .filter(|t| !t.text.is_empty())
        .map(|t| (t.at + base, t.text.to_owned()))
        .collect();
    recovery::scopes(source, &mut parser.tokens, &mut errors);
    for error in &mut errors {
        error.at += base;
    }
    for token in &mut parser.tokens {
        token.at += base
    }
    parser.index = Some(Box::new(Index {
        words,
        errors,
        ..Index::default()
    }));
    let mut program = Program::default();
    let result = parser.declarations(&mut program, module);
    let mut index = *parser.index.unwrap();
    if let Err(error) = result {
        index.errors.push(error);
    }
    index.errors.sort_by_key(|e| e.at);
    index.errors.dedup_by_key(|e| e.at);
    (index, program)
}
impl Parser<'_> {
    // Discard the failed item without importing names from its body. A
    // closing brace at depth zero belongs to the enclosing module.
    pub(super) fn recover_declaration(&mut self, start: usize) {
        let mut braces = 0_usize;
        if self.peek() == "::" && self.pos > start + 1 {
            self.pos -= 1;
        }
        let resume = self.pos.max(start + 1);
        for i in start..self.tokens.len() - 1 {
            let text = self.tokens[i].text;
            if i >= resume
                && braces == 0
                && (matches!(text, "@" | "pub" | "extern" | "impl")
                    || self.tokens[i + 1].text == "::"
                    || text == "}" && self.depth != 0)
            {
                self.pos = i;
                return;
            }
            match text {
                "{" => braces += 1,
                "}" => braces = braces.saturating_sub(1),
                _ => {}
            }
        }
        self.pos = self.tokens.len() - 1;
    }
    pub(super) fn type_path(&mut self) -> Result<String> {
        let name = self.path()?;
        if let Some(index) = &mut self.index {
            index.type_names.insert(self.tokens[self.pos - 1].at);
        }
        Ok(name)
    }
    // Keep a complete header even if editing the body prevents checking.
    pub(super) fn signature_at(&mut self, at: usize) -> Result<Ty> {
        let signature = self.signature()?;
        if let Some(index) = &mut self.index {
            index.signatures.insert(at, signature.clone());
        }
        Ok(signature)
    }
    pub(super) fn declaration(
        &mut self,
        at: usize,
        module: &str,
        name: &str,
        kind: u8,
        public: bool,
    ) {
        if let Some(index) = &mut self.index {
            if matches!(kind, 10 | 11) {
                index.type_names.insert(at);
            }
            index.declarations.push(Declaration {
                at,
                path: format!("{module}{name}"),
                kind,
                public,
            });
        }
    }
    pub(super) fn scope(&mut self, start: usize, bindings: &[Pat], from: usize) {
        let end = self.at();
        let Some(index) = &mut self.index else { return };
        let mut names = vec![];
        for pat in bindings {
            pat.names(&mut names)
        }
        let mut ts = self.tokens[start..self.pos].iter();
        for name in names {
            if let Some(token) = ts.find(|t| t.text == name) {
                index.locals.push(Local {
                    at: token.at,
                    name,
                    scope: from..end,
                })
            }
        }
    }
}
