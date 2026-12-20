//! A slice retains the original byte offsets. Separators nested in another
//! group belong to that group, including groups inside a nested macro call.
use super::*;
use std::{collections::BTreeMap, ops::Range, sync::Arc};

#[derive(Clone, Debug, PartialEq)]
struct Lexeme {
    at: usize,
    text: String,
    level: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tokens {
    stream: Arc<[Lexeme]>,
    range: Range<usize>,
    end: usize,
    pub names: BTreeMap<String, String>,
    pub splices: BTreeMap<String, Expr>,
}

impl Parser<'_> {
    pub(super) fn group(&mut self) -> Result<Expr> {
        let at = self.at();
        self.expect("{")?;
        let mut expected = vec![];
        let mut stream = vec![];
        loop {
            let pos = self.at();
            let text = self.take();
            let level = expected.len();
            match text {
                "}" if level == 0 => break,
                "" => return self.err("E001", "unterminated macro argument"),
                "(" => expected.push(")"),
                "{" => expected.push("}"),
                "[" => expected.push("]"),
                ")" | "}" | "]" if expected.pop() != Some(text) => {
                    return Err(Error::new("E001", pos, "mismatched macro delimiter"));
                }
                _ => {}
            }
            stream.push(Lexeme {
                at: pos,
                text: text.into(),
                level,
            });
        }
        Ok(Expr::new(
            at,
            Node::Tokens(Box::new(Tokens {
                range: 0..stream.len(),
                stream: stream.into(),
                end: self.tokens[self.pos - 1].at,
                names: BTreeMap::new(),
                splices: BTreeMap::new(),
            })),
        ))
    }
}

impl Tokens {
    pub(super) fn relocate(&mut self, map: &impl Fn(usize) -> usize) {
        self.end = map(self.end);
        for token in Arc::make_mut(&mut self.stream) {
            token.at = map(token.at);
        }
    }
    pub fn at(&self) -> usize {
        self.items().first().map_or(self.end, |t| t.at)
    }
    fn items(&self) -> &[Lexeme] {
        &self.stream[self.range.clone()]
    }
    pub fn text(&self) -> String {
        self.items()
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn len(&self) -> usize {
        self.range.len()
    }
    pub fn splice_names(&self) -> impl Iterator<Item = (&String, usize)> {
        self.items()
            .windows(2)
            .filter(|pair| pair[0].text == "$")
            .map(|pair| (&pair[1].text, pair[0].at))
    }
    pub fn split(&self, separator: &str) -> Option<(Self, Self)> {
        let index = self.range.clone().find(|&i| {
            let t = &self.stream[i];
            t.level == 0 && t.text == separator && !matches!(separator, "(" | "{" | "[")
        })?;
        let mut left = self.clone();
        left.range.end = index;
        left.end = self.stream[index].at;
        let mut right = self.clone();
        right.range.start = index + 1;
        Some((left, right))
    }
    pub fn expression(&self) -> Result<Expr> {
        let mut tokens = self
            .items()
            .iter()
            .map(|t| Token {
                at: t.at,
                text: &t.text,
            })
            .collect::<Vec<_>>();
        tokens.push(Token {
            at: self.end,
            text: "",
        });
        let mut parser = Parser {
            index: None,
            tokens,
            pos: 0,
            depth: 0,
            project_io: false,
        };
        let e = parser.expr()?;
        if !parser.peek().is_empty() {
            return parser.err("E001", "unexpected token after expression");
        }
        Ok(e)
    }
}
