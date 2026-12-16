//! Calls can be incomplete at the cursor. Use only real lexer tokens,
//! never the synthetic delimiters used to recover later declarations.
use super::*;
use crate::types::Ty;
use std::{fmt::Write, sync::OnceLock};

pub(super) struct Prelude {
    pub names: BTreeMap<String, crate::world::Symbol>,
    pub types: BTreeMap<String, String>,
}

pub(super) fn public_types(w: &crate::world::World) -> BTreeMap<String, String> {
    w.data
        .iter()
        .filter(|(_, d)| d.head.source.is_some() && d.head.public && !d.head.module.is_empty())
        .filter_map(|(path, _)| Some((path.clone(), w.kinds.get(path)?.to_string())))
        .collect()
}

pub(super) fn prelude() -> &'static Prelude {
    static ENTRIES: OnceLock<Prelude> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let world = CheckedProgram::analyze("")
            .expect("checked standard library")
            .0;
        Prelude {
            types: public_types(&world),
            names: world.names,
        }
    })
}

#[derive(Clone, Copy)]
struct Call {
    name: usize,
    parameter: usize,
    receiver: bool,
}

struct Group {
    close: &'static str,
    call: Option<Call>,
}

impl Call {
    fn start(index: &Index, open: usize) -> Option<Self> {
        let name = open.checked_sub(1)?;
        let (at, word) = &index.words[name];
        (word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && !matches!(word.as_str(), "fn" | "if" | "match" | "orelse")
            && !index.type_names.contains(at))
        .then(|| Self {
            name,
            parameter: 0,
            receiver: name >= 2
                && index.words[name - 1].1 == "."
                && !index.words[name - 2]
                    .1
                    .starts_with(|c: char| c.is_ascii_uppercase()),
        })
    }
    fn at(index: &Index, cursor: usize) -> Option<(Self, bool)> {
        let mut groups = Vec::<Group>::new();
        let mut completed = None;
        for (i, (at, token)) in index.words.iter().enumerate() {
            if *at >= cursor {
                break;
            }
            let previous = completed.take();
            match token.as_str() {
                "(" => groups.push(Group {
                    close: ")",
                    call: previous.or_else(|| Self::start(index, i)),
                }),
                "[" | "{" => groups.push(Group {
                    close: if token == "[" { "]" } else { "}" },
                    call: None,
                }),
                ")" | "]" | "}" => {
                    if let Some(g) = groups.pop() {
                        if g.close == token {
                            // A trailing comma does not add an argument.
                            // Method syntax appends the receiver, whereas
                            // ordinary f() supplies the unit value.
                            completed = g.call.map(|mut c| {
                                let last = &index.words[i - 1].1;
                                c.parameter +=
                                    usize::from(last != "," && !(c.receiver && last == "("));
                                c.parameter += usize::from(c.receiver);
                                c.receiver = false;
                                c
                            });
                        } else {
                            groups.clear();
                        }
                    }
                }
                "," => {
                    if let Some(c) = groups.last_mut().and_then(|g| g.call.as_mut()) {
                        c.parameter += 1;
                    }
                }
                _ => {}
            }
        }
        groups
            .into_iter()
            .rev()
            .enumerate()
            .find_map(|(depth, group)| group.call.map(|call| (call, depth == 0 && !call.receiver)))
    }
}

impl Symbols<'_> {
    pub(super) fn signature_help(&self, index: &Index, at: usize) -> Option<Value> {
        let (call, _) = Call::at(index, at)?;
        self.call_help(index, call)
    }
    fn call_help(&self, index: &Index, call: Call) -> Option<Value> {
        let def = self.symbol(index, call.name)?;
        let (ty, bounds) = if def.kind == 13 {
            let pos = index.words[call.name].0;
            (self.bindings.types.get(&pos)?.clone(), String::new())
        } else if let Some(symbol) = self.checked.and_then(|p| p.0.names.get(&def.name)) {
            symbol.signature_parts()
        } else if let Some(pos) = def.definition {
            let file = self.project.locate(pos);
            (
                self.files[&file.base].signatures.get(&pos)?.clone(),
                String::new(),
            )
        } else {
            prelude().names.get(&def.name)?.signature_parts()
        };
        render(
            &def.name,
            &ty,
            &bounds,
            call.parameter,
            self.workspace.label_offsets,
        )
    }
}

fn render(name: &str, mut ty: &Ty, bounds: &str, active: usize, offsets: bool) -> Option<Value> {
    let mut label = format!("{name} :: ");
    let mut parameters = vec![];
    loop {
        match ty {
            Ty::Forall(vars, body) => {
                write!(label, "forall {}. ", vars.join(", ")).unwrap();
                ty = body;
            }
            Ty::Fn(input, effect, result) => {
                let start = label.len();
                input.write_input(&mut label).unwrap();
                let text = if offsets {
                    json!([
                        label[..start].encode_utf16().count(),
                        label.encode_utf16().count()
                    ])
                } else {
                    json!(&label[start..])
                };
                parameters.push(json!({"label":text}));
                effect.write_arrow(&mut label).unwrap();
                ty = result;
            }
            _ => break,
        }
    }
    if active >= parameters.len() {
        return None;
    }
    write!(label, "{ty}").unwrap();
    if !bounds.is_empty() {
        write!(label, " where {bounds}").unwrap();
    }
    Some(
        json!({"signatures":[{"label":label,"parameters":parameters}],
        "activeSignature":0,"activeParameter":active}),
    )
}

// Keep the cursor and all real identifiers at their original byte offsets.
// "f(" queries f itself, and "f(x," queries the partial application f(x).
// This view exists only during this request. In particular no diagnostic,
// incremental cache or rename operation can consume its declarations.
fn argument_prefix(file: &Source, index: &Index, at: usize) -> Option<String> {
    let i = index.words.partition_point(|(start, _)| *start < at);
    let (start, last) = &index.words[i.checked_sub(1)?];
    if !matches!(last.as_str(), "(" | ",") {
        return None;
    }
    let next = index.words.get(i);
    let mut text = file.text.clone();
    let mut replace = |pos: usize, token: &str| {
        let offset = pos - file.base;
        text.replace_range(offset..offset + 1, token);
    };
    match next.map(|(_, token)| token.as_str()) {
        Some(")") if last == "(" => {
            replace(*start, " ");
            replace(index.words[i].0, " ");
        }
        None | Some("}" | ";") => {
            replace(*start, if last == "," { ")" } else { " " });
        }
        _ => return None,
    }
    if next.is_none() {
        let mut braces = 0usize;
        for (_, token) in &index.words[..i] {
            match token.as_str() {
                "{" => braces += 1,
                "}" => braces = braces.saturating_sub(1),
                _ => {}
            }
        }
        text.push('\n');
        if braces == 0 {
            text.push(';');
        } else {
            text.extend(std::iter::repeat_n('}', braces));
        }
    }
    Some(text)
}

pub(in crate::project::lsp) fn recover_signature(
    project: &Project,
    id: &Path,
    params: &Value,
    workspace: &Workspace,
) -> Load<Value> {
    let file = project
        .files
        .iter()
        .find(|f| f.id == id)
        .ok_or("not in project")?;
    let at = file.base + decode::<Position>(&params["position"])?.offset(&file.text)?;
    let partial = |f: &Source| crate::parse::index::partial(&f.text, &f.module, f.base);
    let (tokens, unit) = partial(file);
    let Some((call, direct)) = Call::at(&tokens, at) else {
        return Ok(Value::Null);
    };
    let mut active = Some(
        if let Some(prefix) = direct.then(|| argument_prefix(file, &tokens, at)).flatten() {
            let (mut names, unit) = crate::parse::index::partial(&prefix, &file.module, file.base);
            // Resolution uses the completed local scope, counting uses real tokens.
            names.words = tokens.words;
            (names, unit)
        } else {
            (tokens, unit)
        },
    );
    let mut files = BTreeMap::new();
    let program = project.parse_files(|f| {
        let (names, unit) = if f.base == file.base {
            active.take().expect("one index per source position")
        } else {
            partial(f)
        };
        files.insert(f.base, names);
        Ok(unit)
    });
    let checked = program.and_then(CheckedProgram::from_program).ok();
    let symbols = if files.len() == project.files.len() {
        Symbols::indexed(project, checked.as_ref(), workspace, files)
    } else {
        Symbols::new(project, None, workspace)
    };
    let index = &symbols.files[&file.base];
    Ok(symbols.call_help(index, call).unwrap_or(Value::Null))
}
