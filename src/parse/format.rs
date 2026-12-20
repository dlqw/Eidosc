//! Lossless token formatting. Keep comments as tokens, choose line breaks at
//! balanced groups, then verify the token stream before returning any edits.
use super::*;

const WIDTH: usize = 100;
const INDENT: usize = 4;

struct Piece<'a> {
    text: &'a str,
    newline: bool,
    space: bool,
    group: Option<Group>,
}
#[derive(Clone, Copy)]
struct Group {
    width: usize,
    force: bool,
    effect: bool,
    attribute: bool,
    arms: bool,
}
#[derive(Default)]
struct Layout {
    output: String,
    column: usize,
    indent: usize,
    breaks: usize,
}

pub fn format_source(source: &str) -> Result<String> {
    // The historical formatter can preserve the shared library syntax:
    // it discards the validation AST and renders the original tokens.
    // The projected rows never become checked user types.
    parse_library(source)?;
    let mut parts = pieces(source)?;
    measure(&mut parts);
    let mut layout = Layout::default();
    layout.render(&parts);
    let formatted = layout.output;
    let updated = pieces(&formatted)?;
    if !parts
        .iter()
        .map(|p| p.text)
        .eq(updated.iter().map(|p| p.text))
    {
        return Err(Error::new("E701", 0, "formatting changed source tokens"));
    }
    parse_library(&formatted)?;
    Ok(formatted)
}
fn pieces(source: &str) -> Result<Vec<Piece<'_>>> {
    let mut prev = "";
    let mut unary = false;
    let mut binding = false;
    let mut after_binder = false;
    let mut end = 0;
    let mut pieces = Vec::new();
    for (kind, span) in Lex::lexer(source).spanned() {
        kind.map_err(|_| Error::new("E001", span.start, "invalid source token"))?;
        let text = &source[span.clone()];
        let newline = source[end..span.start].contains('\n');
        end = span.end;
        pieces.push(Piece {
            text,
            newline,
            space: after_binder || (!unary && space(prev, text)),
            group: None,
        });
        if !text.starts_with("//") {
            unary = text == "-"
                && (prev.is_empty()
                    || matches!(
                        prev,
                        "(" | "["
                            | "{"
                            | ","
                            | ";"
                            | ":="
                            | "="
                            | "=>"
                            | "<-"
                            | "orelse"
                            | "+"
                            | "-"
                            | "*"
                            | "/"
                            | "%"
                            | "=="
                            | "!="
                            | ">"
                            | "<"
                            | ">="
                            | "<="
                    ));
            after_binder = binding && text == ".";
            binding = text == "forall" || (binding && !after_binder);
            prev = text;
        }
    }
    Ok(pieces)
}
fn space(prev: &str, text: &str) -> bool {
    if matches!(prev, "(" | "[" | "." | ".." | "@" | "$")
        || matches!(text, ")" | "]" | "," | ";" | ":" | "." | "?")
    {
        return false;
    }
    if text == "(" {
        return !(prev.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            && !matches!(prev, "if" | "orelse" | "forall")
            || matches!(prev, ")" | "]" | "}" | "?"));
    }
    !matches!((prev, text), ("->", "{") | ("{", "}"))
}

fn measure(parts: &mut [Piece<'_>]) {
    let mut groups = Vec::<(usize, Group)>::new();
    let mut column = 0;
    for i in 0..parts.len() {
        let text = parts[i].text;
        let prev = if i == 0 { "" } else { parts[i - 1].text };
        if let Some((start, group)) = groups.last_mut() {
            if group.effect && (i == *start + 1 || text == "}") {
                parts[i].space = false
            }
            group.arms |= text == "=>";
            if text.starts_with("//")
                || text == ";"
                || (text == "," && parts[*start].text == "{" && !group.effect && group.arms)
            {
                group.force = true;
            }
        }
        column += usize::from(parts[i].space);
        if matches!(text, "(" | "[" | "{") {
            let macro_name = i >= 2 && parts[i - 2].text == "@";
            if text == "{" && macro_name {
                parts[i].space = false
            }
            groups.push((
                i,
                Group {
                    width: column,
                    force: prev == "module",
                    effect: text == "{" && prev == "->",
                    attribute: macro_name && text == "(",
                    arms: false,
                },
            ));
        }
        column += text.chars().count();
        if matches!(text, ")" | "]" | "}") {
            let (open, mut group) = groups.pop().expect("balanced delimiters");
            group.width = column - group.width;
            parts[open].group = Some(group);
            if group.effect
                && let Some(next) = parts.get_mut(i + 1)
                && next.text == "("
            {
                next.space = true;
            }
            if group.force
                && let Some((_, parent)) = groups.last_mut()
            {
                parent.force = true
            }
        }
    }
}

impl Layout {
    fn token(&mut self, text: &str, space: bool) {
        if self.breaks > 0 && !self.output.is_empty() {
            self.output.extend(std::iter::repeat_n('\n', self.breaks));
            self.column = self.indent * INDENT;
            self.output.extend(std::iter::repeat_n(' ', self.column));
        } else if space && self.column > 0 {
            self.output.push(' ');
            self.column += 1;
        }
        self.breaks = 0;
        self.output.push_str(text);
        self.column += text.chars().count();
    }

    fn render(&mut self, parts: &[Piece<'_>]) {
        let mut stack = Vec::<(Group, bool)>::new();
        for (i, p) in parts.iter().enumerate() {
            let text = p.text;
            let next = parts.get(i + 1).map_or("", |x| x.text);
            if text.starts_with("//") {
                let after = self.breaks;
                self.breaks = if p.newline { self.breaks.max(1) } else { 0 };
                self.token(text, true);
                self.breaks = if p.newline { 1 } else { after.max(1) };
                continue;
            }
            let closing = matches!(text, ")" | "]" | "}").then(|| stack.pop().unwrap());
            if let Some((_, true)) = closing {
                self.indent -= 1;
                self.breaks = 1;
            }
            self.token(text, p.space);
            if i > 0
                && parts[i - 1].text == "@"
                && (matches!(next, "pub" | "@" | "impl" | "extern")
                    || parts.get(i + 2).is_some_and(|p| p.text == "::"))
            {
                self.breaks = 1;
            }
            if let Some(g) = p.group {
                let broken = g.force
                    || !g.effect
                        && self.column + g.width - 1 > WIDTH
                        && !matches!(next, ")" | "]" | "}");
                stack.push((g, broken));
                if broken {
                    self.indent += 1;
                    self.breaks = 1;
                }
                continue;
            }
            let outer = stack.last().is_none_or(|(_, broken)| *broken);
            if outer && matches!(text, "," | ";") {
                self.breaks = 1
            }
            if let Some((g, _)) = closing
                && outer
                && g.attribute
                && (next == "pub"
                    || next == "@"
                    || parts.get(i + 2).is_some_and(|p| p.text == "::"))
            {
                self.breaks = 1;
            }
            let declaration_end = text == ";"
                || text == "}"
                    && closing.is_some_and(|(g, _)| !g.effect)
                    && !matches!(
                        next,
                        "(" | "."
                            | "?"
                            | ";"
                            | ","
                            | ")"
                            | "]"
                            | "+"
                            | "-"
                            | "*"
                            | "/"
                            | "%"
                            | "orelse"
                            | "=="
                            | "!="
                            | "&&"
                            | "||"
                    );
            if stack.is_empty() && declaration_end {
                self.breaks = 2
            } else if outer
                && declaration_end
                && (next == "pub"
                    || next == "impl"
                    || next == "extern"
                    || next == "@"
                    || parts.get(i + 2).is_some_and(|p| p.text == "::"))
            {
                self.breaks = 1
            }
        }
        if !self.output.is_empty() {
            self.output.push('\n')
        }
    }
}
