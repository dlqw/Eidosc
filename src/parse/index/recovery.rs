//! Only the editor uses synthetic delimiters. Balanced input retains its
//! original tokens even when an embedded macro language uses indentation.
use super::*;
use std::collections::BTreeMap;

fn closing(text: &str) -> Option<&'static str> {
    match text {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" => Some("}"),
        _ => None,
    }
}

struct Open {
    index: usize,
    column: usize,
    close: &'static str,
}

#[derive(Default)]
struct Recovery<'a> {
    stack: Vec<Open>,
    counts: BTreeMap<&'static str, usize>,
    output: Vec<Token<'a>>,
    errors: Vec<Error>,
}

impl Recovery<'_> {
    fn pop(&mut self) -> Open {
        let frame = self.stack.pop().unwrap();
        *self.counts.get_mut(frame.close).unwrap() -= 1;
        frame
    }
    fn insert(&mut self, at: usize, before: &str) {
        let text = self.pop().close;
        self.errors.push(Error::new(
            "E001",
            at,
            format!("missing '{text}' before {before}"),
        ));
        self.output.push(Token { at, text });
    }
    fn close(&mut self, token: Token<'_>) -> bool {
        if self.counts.get(token.text).copied().unwrap_or(0) == 0 {
            self.errors.push(Error::new(
                "E001",
                token.at,
                format!("unexpected '{}'", token.text),
            ));
            return false;
        }
        while self.stack.last().unwrap().close != token.text {
            self.insert(token.at, token.text);
        }
        self.pop();
        true
    }
}

// Match each kind independently first. A missing brace may belong to an
// inner block even when the last real brace paired with it by position.
fn missing(tokens: &[Token<'_>]) -> BTreeMap<&'static str, Vec<usize>> {
    let mut starts = BTreeMap::<_, Vec<usize>>::new();
    for (i, t) in tokens.iter().enumerate() {
        if let Some(close) = closing(t.text) {
            starts.entry(close).or_default().push(i);
        } else if let Some(open) = starts.get_mut(t.text) {
            open.pop();
        }
    }
    starts
}

pub(super) fn scopes<'a>(source: &str, tokens: &mut Vec<Token<'a>>, errors: &mut Vec<Error>) {
    let mut unmatched = missing(tokens);
    let mut state = Recovery::default();
    let mut previous_end = 0;
    let mut column = 0;
    for (i, &token) in tokens.iter().enumerate() {
        let gap = &source[previous_end..token.at];
        previous_end = token.at + token.text.len();
        let first = i == 0 || gap.contains(['\r', '\n']);
        if first {
            column = gap.rsplit(['\r', '\n']).next().unwrap().len();
        }
        // Attributes begin at the same indentation as the declaration.
        // Waiting until its name would discard the attribute and can leave
        // the next function inside the preceding incomplete body.
        let header = matches!(token.text, "pub" | "extern" | "impl")
            || token.text == "@"
                && tokens.get(i + 1).is_some_and(|t| {
                    matches!(
                        t.text,
                        "derive"
                            | "repr"
                            | "export"
                            | "tailrec"
                            | "noalloc"
                            | "requireSimd"
                            | "storage"
                            | "workspace"
                            | "platform"
                            | "linkAddress"
                            | "utf8z"
                            | "utf16z"
                            | "vtable"
                            | "indirect"
                            | "byRef"
                            | "host"
                    )
                })
            || tokens.get(i + 1).is_some_and(|next| next.text == "::");
        if token.text.is_empty() {
            while !state.stack.is_empty() {
                state.insert(token.at, "end of file");
            }
        }
        if first && header {
            while let Some(top) = state.stack.last() {
                let starts = unmatched.get_mut(top.close).unwrap();
                if column > top.column || starts.last().is_none_or(|&j| j > top.index) {
                    break;
                }
                starts.pop();
                state.insert(token.at, "declaration");
            }
        }
        if let Some(close) = closing(token.text) {
            state.stack.push(Open {
                index: i,
                column,
                close,
            });
            *state.counts.entry(close).or_default() += 1;
        } else if matches!(token.text, ")" | "]" | "}") && !state.close(token) {
            continue;
        }
        state.output.push(token);
    }
    errors.extend(state.errors);
    *tokens = state.output;
}
