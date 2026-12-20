mod decl;
mod expr;
mod format;
pub(crate) mod index;
mod lex;
mod relocate;
pub use format::format_source;
mod tokens;
use super::ast::*;
use super::types::Ty;
use logos::Logos;
use std::boxed::Box as B;
pub(crate) use tokens::Tokens;

use lex::Lex;
#[derive(Clone, Copy)]
struct Token<'a> {
    at: usize,
    text: &'a str,
}
struct Parser<'a> {
    index: Option<Box<index::Index>>,
    tokens: Vec<Token<'a>>,
    pos: usize,
    depth: u32,
    project_io: bool,
}
fn known_io_member(member: &str) -> bool {
    static MEMBERS: std::sync::LazyLock<std::collections::HashSet<&str>> =
        std::sync::LazyLock::new(|| {
            include_str!("../builtins.txt")
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
                .filter_map(|word| word.strip_prefix("IO."))
                .collect()
        });
    MEMBERS.contains(member)
}
pub fn parse(source: &str) -> Result<Program> {
    parse_file(source, "", 0)
}
pub(crate) fn parse_file(source: &str, module: &str, base: usize) -> Result<Program> {
    parse_unit(source, module, base, false)
}

// The historical compiler has only one IO label. Read the shared embedded
// declarations conservatively while keeping user programs on its own grammar.
pub(crate) fn parse_library(source: &str) -> Result<Program> {
    parse_unit(source, "", 0, true)
}
pub(crate) fn builtin_type(source: &str) -> Result<Ty> {
    let mut parser = lexer(source)?;
    parser.project_io = true;
    parser.signature()
}
fn parse_unit(source: &str, module: &str, base: usize, project_io: bool) -> Result<Program> {
    let mut p = lexer(source).map_err(|mut e| {
        e.at += base;
        e
    })?;
    p.project_io = project_io;
    for token in &mut p.tokens {
        token.at += base;
    }
    let mut program = Program::default();
    p.declarations(&mut program, module)?;
    if !p.peek().is_empty() {
        return p.err("E001", "unexpected closing delimiter");
    }
    Ok(program)
}
pub fn parse_type(source: &str) -> Result<Ty> {
    lexer(source)?.signature()
}
pub(crate) fn identifier(source: &str) -> bool {
    !matches!(source, "_" | "true" | "false")
        && lexer(source).is_ok_and(|mut parser| parser.id().is_ok_and(|id| id == source))
}
fn lexer(source: &str) -> Result<Parser<'_>> {
    scan(source, None)
}
fn scan<'a>(source: &'a str, mut errors: Option<&mut Vec<Error>>) -> Result<Parser<'a>> {
    let mut tokens = Vec::new();
    let mut lex = Lex::lexer(source);
    while let Some(kind) = lex.next() {
        let span = lex.span();
        let at = span.start;
        match kind {
            Ok(Lex::Comment) => continue,
            Ok(_) => {}
            Err(_) => {
                let error = Error::new("E001", at, "invalid character or string escape");
                let Some(errors) = errors.as_deref_mut() else {
                    return Err(error);
                };
                errors.push(error);
                if source[at..].starts_with('"') {
                    // Keep the contents of a malformed literal out of the
                    // declaration index, even if they resemble Eidos code.
                    let end = index::string_end(source, at);
                    lex.bump(end.saturating_sub(span.end));
                }
            }
        }
        tokens.push(Token {
            at,
            text: lex.slice(),
        });
    }
    tokens.push(Token {
        at: source.len(),
        text: "",
    });
    Ok(Parser {
        index: None,
        tokens,
        pos: 0,
        depth: 0,
        project_io: false,
    })
}
fn upper(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
}
pub(crate) fn valid_text_literal(s: &str) -> bool {
    let mut lex = Lex::lexer(s);
    lex.next() == Some(Ok(Lex::Text)) && lex.span() == (0..s.len())
}
fn literal(s: &str) -> bool {
    matches!(s, "true" | "false")
        || s.starts_with('"')
        || s.starts_with(|c: char| c.is_ascii_digit())
}
fn unit_if_empty(mut xs: Vec<Pat>) -> Vec<Pat> {
    if xs.is_empty() {
        xs.push(Pat::Tuple(vec![]))
    }
    xs
}
impl<'a> Parser<'a> {
    fn peek(&self) -> &'a str {
        self.tokens[self.pos].text
    }
    fn next(&self) -> &'a str {
        self.tokens.get(self.pos + 1).map_or("", |t| t.text)
    }
    fn at(&self) -> usize {
        self.tokens[self.pos].at
    }
    fn take(&mut self) -> &'a str {
        let s = self.peek();
        if !s.is_empty() {
            self.pos += 1
        }
        s
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.take();
            true
        } else {
            false
        }
    }
    fn err<T>(&self, code: &'static str, msg: impl Into<String>) -> Result<T> {
        Err(Error::new(code, self.at(), msg))
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            let found = self.peek();
            let hint = if self.peek() == "|" {
                "use (pattern) => value and separate branches with commas, without a leading bar"
            } else {
                "calls require parentheses, e.g. f(x, y)"
            };
            self.err(
                if found == "|" { "E002" } else { "E001" },
                format!("expected '{s}', found '{found}' ({hint})"),
            )
        }
    }
    fn id(&mut self) -> Result<String> {
        if !self
            .peek()
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            return self.err("E001", "expected identifier");
        }
        if matches!(
            self.peek(),
            "fn" | "match"
                | "union"
                | "module"
                | "pub"
                | "unsafe"
                | "extern"
                | "opaque"
                | "impl"
                | "protocol"
                | "forall"
                | "dyn"
                | "where"
                | "if"
                | "orelse"
                | "quote"
                | "macro"
        ) {
            return self.err("E001", "reserved word cannot be an identifier");
        }
        Ok(self.take().into())
    }
    fn path(&mut self) -> Result<String> {
        let mut n = self.id()?;
        if upper(&n) {
            while self.eat(".") {
                let x = self.id()?;
                n.push('.');
                n.push_str(&x);
                if !upper(&x) {
                    break;
                }
            }
        }
        Ok(n)
    }
    fn list<T>(
        &mut self,
        end: &str,
        mut parse: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let mut xs = vec![];
        while !self.eat(end) {
            xs.push(parse(self)?);
            if !self.eat(",") {
                self.expect(end)?;
                break;
            }
        }
        Ok(xs)
    }
    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth >= 128 {
            return self.err("E004", "nesting limit exceeded");
        }
        self.depth += 1;
        let r = crate::recurse(|| parse(self));
        self.depth -= 1;
        r
    }
    fn ty(&mut self) -> Result<Ty> {
        self.nested(Self::read_ty)
    }
    fn read_ty(&mut self) -> Result<Ty> {
        if self.eat("forall") {
            let names = self.list(".", Self::id)?;
            if names.is_empty()
                || names.iter().any(|n| !crate::solve::generic(n))
                || names
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != names.len()
            {
                return self.err("E301", "forall requires distinct lowercase type variables");
            }
            return Ok(Ty::Forall(names, B::new(self.ty()?)));
        }
        let mut t = if self.eat("(") {
            if self.next() == ":" {
                return self.err(
                    "E003",
                    "write A -> B -> C for two inputs, (A, B) -> C for a pair",
                );
            }
            let mut xs = self.list(")", Self::ty)?;
            if xs.len() == 1 {
                xs.remove(0)
            } else {
                Ty::Tuple(xs)
            }
        } else if self.peek() == "fn" {
            return self.err(
                "E003",
                "replace fn(...) with A -> B -> C for two inputs or (A, B) -> C for a pair",
            );
        } else if self.eat("dyn") {
            Ty::name("dyn").app(Ty::name(self.type_path()?))
        } else if self.peek().starts_with(|c: char| c.is_ascii_digit()) {
            Ty::name(self.take())
        } else {
            Ty::name(self.type_path()?)
        };
        while self.eat("(") {
            for arg in self.list(")", Self::ty)? {
                t = t.app(arg)
            }
        }
        if self.eat("->") {
            let eff = if self.eat("{") {
                self.effect_row()?
            } else {
                Ty::pure()
            };
            t = t.arrow(eff, self.ty()?);
        }
        Ok(t)
    }
    // Use the same set representation as inferred unions so that an
    // inferred signature with several independent tails can be reused.
    fn effect_row(&mut self) -> Result<Ty> {
        let mut row = crate::effects::Effects::default();
        loop {
            let open = self.eat("..");
            let name = self.id()?;
            if upper(&name) && !open && row.tails.is_empty() {
                if self.project_io && name == "IO" && self.eat(".") {
                    let member = self.id()?;
                    if !known_io_member(&member) {
                        return self.err("E304", "unknown IO member");
                    }
                }
                row.labels.insert(name);
            } else if crate::solve::generic(&name)
                && (open || row.labels.is_empty() && row.tails.is_empty())
            {
                row.tails.insert(Ty::name(format!("!{name}")));
                if !open {
                    self.expect("}")?;
                    break;
                }
            } else {
                return self.err("E304", "expected an open row tail such as ..e");
            }
            if self.eat("}") {
                break;
            }
            self.expect(",")?;
        }
        Ok(row.term())
    }
    fn signature(&mut self) -> Result<Ty> {
        let t = match self.ty()? {
            Ty::Forall(_, inner) => *inner,
            t => t,
        };
        if !matches!(t, Ty::Fn(..)) {
            return self.err("E003", "a function signature requires an arrow");
        }
        Ok(t)
    }
}

/// Decode a validated text token for both CTFE and native constant emission.
pub(crate) fn decode_text(s: &str) -> String {
    let mut chars = s[1..s.len() - 1].chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' {
            match chars.next().unwrap() {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                '0' => '\0',
                x => x,
            }
        } else {
            c
        })
    }
    out
}

pub(crate) fn encode_text(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            '\\' | '"' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[test]
fn qualified_io_projection_does_not_change_program_types() {
    let signature = "a ->{IO.Clock, IO.ConsoleWrite, ..e} a";
    assert!(parse_type(signature).is_err());
    let source = "f :: () ->{IO.Clock, IO.ConsoleWrite} () { () => () }";
    assert!(parse(source).is_err());
    assert!(
        format_source(source)
            .unwrap()
            .contains("IO.Clock, IO.ConsoleWrite")
    );
    assert!(format_source(&source.replace("Clock", "Clcok")).is_err());
    assert_eq!(
        builtin_type(signature).unwrap(),
        parse_type("a ->{IO, ..e} a").unwrap()
    );
}
