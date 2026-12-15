use super::*;
mod rename;
mod signature;
use crate::{
    ast::Body,
    parse::index::{Index, index},
    world::resolve_path,
};
pub(super) use signature::recover_signature;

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
            None => signature::prelude(),
        };
        for (name, s) in names {
            if s.module.is_empty() && !name.contains('#') && !globals.contains_key(name) {
                globals.insert(
                    name.clone(),
                    Symbol {
                        name: name.clone(),
                        visible: true,
                        definition: None,
                        kind: 12,
                        detail: Some(s.signature()),
                    },
                );
            }
        }
        if let Some(CheckedProgram(world, _)) = checked {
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
        if !def.visible && key.contains('.') && !local_name(module, &key) {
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
            if !def.visible && !local_name(module, &def.name) && def.name.contains('.') {
                continue;
            }
            if let Some(rest) = relative.strip_prefix(qualifier) {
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
            for local in &self.files[&file.base].locals {
                if local.scope.contains(&at) {
                    add(&local.name, 6, None)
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
