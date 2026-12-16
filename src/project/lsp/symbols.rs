use super::*;
mod rename;
mod signature;
mod tokens;
use crate::{
    ast::Body,
    numeric::Integer,
    parse::index::{Index, index},
    world::resolve_path,
};
pub(super) use signature::recover_signature;
pub(super) use tokens::TOKEN_TYPES;

fn integer_detail(name: &str) -> Option<String> {
    let int = Integer::named(name)?;
    let sign = if int.signed { "signed" } else { "unsigned" };
    Some(format!("Type ({}-bit {sign} integer)", int.bits))
}

struct Symbol {
    name: String,
    kind: u8,
    visible: bool,
    definition: Option<usize>,
    detail: Option<String>,
}
pub(super) struct Symbols<'a> {
    project: &'a Project,
    workspace: &'a Workspace,
    checked: Option<&'a CheckedProgram>,
    files: BTreeMap<usize, Index>,
    globals: BTreeMap<String, Symbol>,
    type_names: BTreeMap<String, Symbol>,
    bindings: bindings::Bindings,
}

impl<'a> Symbols<'a> {
    pub fn new(
        p: &'a Project,
        checked: Option<&'a CheckedProgram>,
        workspace: &'a Workspace,
    ) -> Self {
        let files = p
            .files
            .iter()
            .map(|f| (f.base, index(&f.text, &f.module, f.base)))
            .collect();
        Self::indexed(p, checked, workspace, files)
    }

    fn indexed(
        p: &'a Project,
        checked: Option<&'a CheckedProgram>,
        workspace: &'a Workspace,
        files: BTreeMap<usize, Index>,
    ) -> Self {
        let mut globals = BTreeMap::new();
        let mut type_names = BTreeMap::new();
        let mut bindings = bindings::Bindings::default();
        for entries in files.values() {
            for d in &entries.declarations {
                let is_type = matches!(d.kind, 10 | 11);
                let detail = if is_type {
                    checked.and_then(|c| c.0.kinds.get(&d.path).map(ToString::to_string))
                } else {
                    checked
                        .and_then(|c| c.signature(&d.path).ok())
                        .or_else(|| entries.signatures.get(&d.at).map(ToString::to_string))
                };
                let table = if is_type {
                    &mut type_names
                } else {
                    &mut globals
                };
                table.insert(
                    d.path.clone(),
                    Symbol {
                        name: d.path.clone(),
                        kind: d.kind,
                        visible: d.public,
                        definition: Some(d.at),
                        detail,
                    },
                );
            }
        }
        let names = match checked {
            Some(program) => &program.0.names,
            None => &signature::prelude().names,
        };
        if let Some(program) = checked {
            for (path, f) in &program.0.functions {
                if f.head.source.is_none() && f.head.name.contains('.') && !path.starts_with('#') {
                    globals.insert(
                        path.clone(),
                        Symbol {
                            name: path.clone(),
                            kind: 12,
                            visible: f.head.public,
                            definition: Some(f.head.at),
                            detail: program.signature(path).ok(),
                        },
                    );
                }
            }
        }
        let library_types = checked.map_or_else(
            || signature::prelude().types.clone(),
            |p| signature::public_types(&p.0),
        );
        for (name, detail) in library_types {
            type_names.entry(name.clone()).or_insert(Symbol {
                name,
                kind: 10,
                visible: true,
                definition: None,
                detail: Some(detail),
            });
        }
        for (name, s) in names {
            let library_member = s.public
                && !s.module.is_empty()
                && checked.is_none_or(|p| match &s.origin {
                    crate::world::Origin::Constructor(ty) => {
                        p.0.data.get(ty).is_some_and(|d| d.head.source.is_some())
                    }
                    _ => {
                        p.0.functions
                            .get(name)
                            .is_some_and(|f| f.head.source.is_some())
                    }
                });
            if (s.module.is_empty() || library_member)
                && !name.contains('#')
                && !globals.contains_key(name)
            {
                globals.insert(
                    name.clone(),
                    Symbol {
                        name: name.clone(),
                        visible: true,
                        definition: None,
                        kind: match s.origin {
                            crate::world::Origin::Constructor(_) => 22,
                            crate::world::Origin::Method => 6,
                            _ => 12,
                        },
                        detail: Some(s.signature()),
                    },
                );
            }
        }
        if let Some(CheckedProgram(world, _)) = checked {
            collect_bindings(p, world, &files, &mut bindings);
        }
        Self {
            project: p,
            workspace,
            checked,
            files,
            globals,
            type_names,
            bindings,
        }
    }
    fn span(&self, at: usize) -> Value {
        let f = self.project.locate(at);
        let offset = at - f.base;
        let len = f.text[offset..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        range(&f.text, offset, offset + len)
    }
    fn location(&self, at: usize) -> Value {
        json!({"uri":self.workspace.url(&self.project.locate(at).id),"range":self.span(at)})
    }
    fn module(&self, at: usize) -> &str {
        let f = self.project.locate(at);
        self.files[&f.base]
            .modules
            .iter()
            .find(|(scope, _)| scope.contains(&at))
            .map_or(&f.module, |(_, m)| m)
    }
    fn symbol(&self, file: &Index, i: usize) -> Option<Symbol> {
        let (at, name) = &file.words[i];
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return None;
        }
        if let Some(&definition) = self.bindings.definitions.get(at) {
            return Some(Symbol {
                name: name.clone(),
                kind: 13,
                visible: false,
                definition: Some(definition),
                detail: self.bindings.types.get(at).map(ToString::to_string),
            });
        }
        let module = self.module(*at);
        let mut j = i;
        while j >= 2
            && file.words[j - 1].1 == "."
            && file.words[j - 2]
                .1
                .starts_with(|c: char| c.is_ascii_uppercase())
        {
            j -= 2;
        }
        let is_type = file.type_names.contains(at);
        if is_type
            && j == i
            && let Some(detail) = integer_detail(name)
        {
            return Some(Symbol {
                name: name.clone(),
                kind: 10,
                visible: true,
                definition: None,
                detail: Some(detail),
            });
        }
        if !is_type
            && j == i
            && let Some(local) = file
                .locals
                .iter()
                .filter(|l| l.name == *name && (l.at == *at || l.scope.contains(at)))
                .max_by_key(|l| l.at)
        {
            return Some(Symbol {
                name: name.clone(),
                kind: 13,
                visible: false,
                definition: Some(local.at),
                detail: self.bindings.types.get(at).map(ToString::to_string),
            });
        }
        let path = file.words[j..=i]
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<String>();
        let table = if is_type {
            &self.type_names
        } else {
            &self.globals
        };
        let key = resolve_path(module, &path, |k| table.contains_key(k));
        let def = table.get(&key)?;
        if !self.reachable(module, def) {
            return None;
        }
        if !def.visible && key.contains('.') && !self.local(module, def) {
            return None;
        }
        Some(Symbol {
            name: def.name.clone(),
            kind: def.kind,
            visible: def.visible,
            definition: def.definition,
            detail: def.detail.clone(),
        })
    }
    fn occurrences(&self, def: &Symbol, include: bool) -> Vec<usize> {
        let mut out = vec![];
        let short = def.name.rsplit('.').next().unwrap();
        for file in self.files.values() {
            for (i, (at, name)) in file.words.iter().enumerate() {
                if name == short
                    && (Some(*at) != def.definition || include)
                    && self
                        .symbol(file, i)
                        .is_some_and(|s| s.definition == def.definition && s.name == def.name)
                {
                    out.push(*at);
                }
            }
        }
        out
    }
    fn local(&self, module: &str, def: &Symbol) -> bool {
        local_name(module, &def.name)
            || self
                .checked
                .and_then(|p| p.0.functions.get(&def.name))
                .is_some_and(|f| f.head.module == module && f.head.source.is_none())
    }
    fn reachable(&self, module: &str, def: &Symbol) -> bool {
        def.definition.is_none()
            || self.project.lock.packages.iter().all(|pkg| {
                let root = format!("{}.", pkg.module);
                !module.starts_with(&root) || def.name.starts_with(&root)
            })
    }
    fn completions(&self, file: &Source, at: usize) -> Value {
        let module = self.module(at);
        let word = file.text[..at - file.base]
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.')
            .next()
            .unwrap_or("");
        let (qualifier, prefix) = word
            .rsplit_once('.')
            .map_or(("", word), |(q, p)| (&word[..q.len() + 1], p));
        // A receiver is the final argument of an ordinary unqualified call.
        // After ')' and ']' the only remaining qualifier is the dot itself.
        let receiver =
            !qualifier.is_empty() && !qualifier.starts_with(|c: char| c.is_ascii_uppercase());
        let mut out = BTreeMap::new();
        let mut add = |label: &str, kind: u8, detail: Option<&str>| {
            if label.starts_with(prefix) && !label.starts_with('#') {
                let mut item = json!({"label":label,"kind":kind});
                if let Some(info) = detail {
                    item["detail"] = json!(info)
                }
                out.insert(label.to_owned(), item);
            }
        };
        for def in self.type_names.values().chain(self.globals.values()) {
            if !self.reachable(module, def) {
                continue;
            }
            let relative = def.name.strip_prefix(module).unwrap_or(&def.name);
            if !def.visible && !self.local(module, def) && def.name.contains('.') {
                continue;
            }
            if receiver {
                if matches!(def.kind, 6 | 12) && !relative.contains('.') {
                    add(relative, 2, def.detail.as_deref());
                }
            } else if let Some(rest) = relative.strip_prefix(qualifier) {
                if let Some((part, _)) = rest.split_once('.') {
                    add(part, 9, None)
                } else {
                    add(
                        rest,
                        match def.kind {
                            2 => 9,
                            6 => 2,
                            10 => 13,
                            11 => 8,
                            22 => 20,
                            _ => 3,
                        },
                        def.detail.as_deref(),
                    )
                }
            }
        }
        if qualifier.is_empty() {
            // Keep completion bounded even though each sign has 65535
            // widths. Offer the exact spelling and common storage widths.
            let file_index = &self.files[&file.base];
            if file_index.type_names.contains(&(at - prefix.len()))
                && prefix.starts_with(['i', 'u'])
            {
                if let Some(detail) = integer_detail(prefix) {
                    add(prefix, 13, Some(&detail));
                }
                for bits in ["8", "16", "32", "64", "128", "size"] {
                    let name = format!("{}{bits}", &prefix[..1]);
                    add(&name, 13, integer_detail(&name).as_deref());
                }
            }
            for local in &file_index.locals {
                if local.scope.contains(&at) {
                    add(&local.name, 6, None)
                }
            }
            let words = &self.files[&file.base].words;
            let i = words.partition_point(|(pos, _)| *pos <= at);
            if let Some((pos, word)) = words[..i].last()
                && at <= pos + word.len()
                && let Some(locals) = self.bindings.visible.get(pos)
            {
                for site in locals {
                    if let Ok(i) = words.binary_search_by_key(site, |w| w.0) {
                        let detail = self.bindings.types.get(site).map(ToString::to_string);
                        add(&words[i].1, 6, detail.as_deref());
                    }
                }
            }
        }
        Value::Array(out.into_values().collect())
    }
    pub fn query(&self, method: &str, params: &Value, id: &Path) -> Load<Value> {
        let file = self
            .project
            .files
            .iter()
            .find(|f| f.id == id)
            .ok_or("not in project")?;
        let index = &self.files[&file.base];
        if method == "textDocument/semanticTokens/full" {
            return Ok(self.tokens(file, index));
        }
        if method == "textDocument/inlayHint" {
            return self.hints(file, index, params);
        }
        if method == "textDocument/documentSymbol" {
            return Ok(Value::Array(
                index
                    .declarations
                    .iter()
                    .map(|d| json!({"name":d.path,"kind":d.kind,"location":self.location(d.at)}))
                    .collect(),
            ));
        }
        let at = file.base + decode::<Position>(&params["position"])?.offset(&file.text)?;
        if method == "textDocument/signatureHelp" {
            return Ok(self.signature_help(index, at).unwrap_or(Value::Null));
        }
        if method == "textDocument/completion" {
            return Ok(self.completions(file, at));
        }
        let i = index
            .words
            .partition_point(|(start, _)| *start <= at)
            .saturating_sub(1);
        let Some((i, def)) = [Some(i), i.checked_sub(1)]
            .into_iter()
            .flatten()
            .find_map(|n| {
                let (start, text) = index.words.get(n)?;
                if at < *start || at > *start + text.len() {
                    return None;
                }
                self.symbol(index, n).map(|s| (n, s))
            })
        else {
            return Ok(Value::Null);
        };
        Ok(match method {
            "textDocument/definition" => def.definition.map_or(Value::Null, |at| self.location(at)),
            "textDocument/references" => {
                let sites = self.occurrences(&def, params["context"]["includeDeclaration"] == true);
                let mut seen = std::collections::BTreeSet::new();
                Value::Array(
                    sites
                        .into_iter()
                        .filter(|&pos| {
                            let file = self.project.locate(pos);
                            seen.insert((&file.id, pos - file.base))
                        })
                        .map(|pos| self.location(pos))
                        .collect(),
                )
            }
            "textDocument/prepareRename" | "textDocument/rename" => {
                return self.rename(method, params, &def, &index.words[i]);
            }
            _ => {
                let label = def
                    .detail
                    .map_or_else(|| def.name.clone(), |t| format!("{} :: {t}", def.name));
                json!({"contents":{"kind":"plaintext","value":label},"range":self.span(index.words[i].0)})
            }
        })
    }
}
fn local_name(module: &str, key: &str) -> bool {
    key.strip_prefix(module)
        .is_some_and(|name| !name.contains('.'))
}

fn collect_bindings(
    p: &Project,
    world: &crate::world::World,
    files: &BTreeMap<usize, Index>,
    bindings: &mut bindings::Bindings,
) {
    for f in world
        .functions
        .values()
        .chain(world.instances.iter().flat_map(|i| &i.methods))
    {
        if f.head.source.is_none()
            && let Body::Arms(arms) = &f.body
        {
            for arm in arms {
                for expr in arm.guard.iter().chain([&arm.body]) {
                    bindings.collect(expr, &files[&p.locate(f.head.at).base]);
                }
            }
        }
    }
}

pub(super) fn recovered_query(
    p: &Project,
    workspace: &Workspace,
    method: &str,
    params: &Value,
    id: &Path,
) -> Load<Value> {
    let mut fallback = Symbols::new(p, None, workspace);
    let parsed = p.parse_files(|f| Ok(crate::parse::index::partial(&f.text, &f.module, f.base).1));
    if let Ok((world, mut expander)) =
        parsed.and_then(|parsed| crate::expand::prepare(parsed, None))
    {
        collect_bindings(p, &world, &fallback.files, &mut fallback.bindings);
        if let Ok(world) = world.check_with(Some(&mut expander), None)
            && let Ok(ir) = crate::ir::Module::lower(&world)
        {
            let checked = CheckedProgram(world, ir);
            return Symbols::indexed(p, Some(&checked), workspace, fallback.files)
                .query(method, params, id);
        }
    }
    fallback.query(method, params, id)
}
