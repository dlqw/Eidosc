//! Synchronous stdio language server. An edit is applied to a private buffer,
//! checked with every open sibling, and only then published as diagnostics.
use super::*;
use serde_json::{Value, json};
use text::{Position, path, range, uri};
pub use transport::serve;
mod actions;
mod bindings;
mod symbols;
mod text;
mod transport;
mod tree;

fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Load<T> {
    serde_json::from_value(value.clone()).map_err(|e| e.to_string())
}
fn capabilities() -> Value {
    json!({"serverInfo":{"name":"eidosc","version":env!("CARGO_PKG_VERSION")},
        "capabilities":{"positionEncoding":"utf-16","textDocumentSync":{"openClose":true,"change":2,"save":true},
        "hoverProvider":true,"definitionProvider":true,"referencesProvider":true,
        "signatureHelpProvider":{"triggerCharacters":["(",","],"retriggerCharacters":[")"]},
        "renameProvider":{"prepareProvider":true},
        "documentSymbolProvider":true,"completionProvider":{"triggerCharacters":["."]},
        "semanticTokensProvider":{"full":true,"legend":{"tokenTypes":symbols::TOKEN_TYPES,"tokenModifiers":["declaration"]}},
        "inlayHintProvider":true,
        "codeActionProvider":{"codeActionKinds":["quickfix","source.fixAll.eidos"]},
        "experimental":{"eidosSyntaxTree":true},
        "documentFormattingProvider":true}})
}
fn supports(method: &str) -> bool {
    matches!(
        method,
        "textDocument/hover"
            | "textDocument/signatureHelp"
            | "textDocument/definition"
            | "textDocument/references"
            | "textDocument/prepareRename"
            | "textDocument/rename"
            | "textDocument/documentSymbol"
            | "textDocument/completion"
            | "textDocument/formatting"
            | "textDocument/codeAction"
            | "textDocument/semanticTokens/full"
            | "textDocument/inlayHint"
            | "eidos/syntaxTree"
    )
}

#[derive(Default)]
struct Workspace {
    document_changes: bool,
    label_offsets: bool,
    overlays: Overlays,
    versions: BTreeMap<PathBuf, (String, i64)>,
    sessions: BTreeMap<PathBuf, Session>,
    published: BTreeMap<String, Value>,
}
fn root_for(path: &Path) -> PathBuf {
    path.ancestors()
        .skip(1)
        .map(|dir| dir.join("Eidos.toml"))
        .find(|f| f.is_file())
        .unwrap_or_else(|| path.to_owned())
}

impl Workspace {
    fn notify(&mut self, method: &str, params: &Value) -> Load<Vec<Value>> {
        if !matches!(
            method,
            "textDocument/didOpen"
                | "textDocument/didChange"
                | "textDocument/didSave"
                | "textDocument/didClose"
                | "workspace/didChangeWatchedFiles"
        ) {
            return Ok(vec![]);
        }
        if method != "workspace/didChangeWatchedFiles" {
            let doc = &params["textDocument"];
            let url: String = decode(&doc["uri"])?;
            let id = path(&url)?;
            match method {
                "textDocument/didOpen" => {
                    let text = decode(&doc["text"])?;
                    self.versions
                        .insert(id.clone(), (url, decode(&doc["version"])?));
                    self.overlays.insert(id, text);
                }
                "textDocument/didChange" => {
                    let version = decode(&doc["version"])?;
                    let (_, prev) = self.versions.get_mut(&id).ok_or("file not open")?;
                    if version <= *prev {
                        return Ok(vec![]);
                    }
                    let text = self.overlays.get_mut(&id).unwrap();
                    *text = text::update(text, &params["contentChanges"])?;
                    *prev = version;
                }
                "textDocument/didClose" => {
                    self.versions.remove(&id);
                    self.overlays.remove(&id);
                }
                _ => {}
            }
        }
        Ok(self.refresh())
    }
    fn url(&self, path: &Path) -> String {
        self.versions
            .get(path)
            .map_or_else(|| uri(path), |(url, _)| url.clone())
    }
    fn projects(&self) -> BTreeMap<PathBuf, Load<Project>> {
        let mut roots = BTreeMap::new();
        for id in self.overlays.keys() {
            let root = root_for(id);
            let project = roots
                .entry(root.clone())
                .or_insert_with(|| Project::open_with(&root, &self.overlays));
            if root != *id
                && project
                    .as_ref()
                    .is_ok_and(|p| !p.files.iter().any(|s| s.id == *id))
            {
                roots.insert(id.clone(), Project::open_with(id, &self.overlays));
            }
        }
        roots
    }
    fn refresh(&mut self) -> Vec<Value> {
        let mut reports: BTreeMap<String, Vec<Value>> = self
            .versions
            .values()
            .map(|(uri, _)| (uri.clone(), vec![]))
            .collect();
        let projects = self.projects();
        self.sessions.retain(|k, _| projects.contains_key(k));
        for (root, loaded) in projects {
            let p = match loaded {
                Ok(p) => p,
                Err(message) => {
                    for id in self.overlays.keys().filter(|p| root_for(p) == root) {
                        reports.entry(self.url(id)).or_default().push(json!({"range":range("",0,0),"severity":1,"source":"eidosc","message":message}));
                    }
                    continue;
                }
            };
            let diagnostics = self.sessions.entry(root).or_default().analyze(&p);
            let mut recovered = Vec::new();
            let errors = match &diagnostics {
                Ok(checked) => checked.warnings(),
                Err(error) if matches!(error.code, "E001" | "E002" | "E003" | "E004") => {
                    recovered.push(error.clone());
                    for file in &p.files {
                        recovered.extend(
                            crate::parse::index::index(&file.text, &file.module, file.base).errors,
                        );
                    }
                    recovered.sort_by_key(|e| e.at);
                    recovered.dedup_by_key(|e| e.at);
                    &recovered
                }
                Err(error) => std::slice::from_ref(error),
            };
            for error in errors {
                let file = p.locate(error.at);
                let items = reports.entry(self.url(&file.id)).or_default();
                let item = diagnostic(&p, file, error, diagnostics.is_err());
                if !items.contains(&item) {
                    items.push(item)
                }
            }
        }
        let mut previous = std::mem::take(&mut self.published);
        let mut notes = vec![];
        for (id, items) in reports {
            let mut params = json!({"uri":id,"diagnostics":items});
            if let Some((_, version)) = self.versions.values().find(|(u, _)| *u == id) {
                params["version"] = json!(version);
            }
            if previous.remove(&id).as_ref() != Some(&params) {
                notes.push(publish(&params))
            }
            self.published.insert(id, params);
        }
        for id in previous.keys() {
            notes.push(publish(&json!({"uri":id,"diagnostics":[]})))
        }
        notes
    }
    fn query(&mut self, method: &str, params: &Value) -> Load<Value> {
        let url: String = decode(&params["textDocument"]["uri"])?;
        let id = path(&url)?;
        if matches!(method, "eidos/syntaxTree" | "textDocument/codeAction") {
            let source = self.overlays.get(&id).ok_or("file not open")?;
            let (uri, version) = &self.versions[&id];
            if method == "eidos/syntaxTree" {
                return Ok(tree::inspect(source, *version));
            }
            return actions::provide(source, uri, *version, params, self.document_changes);
        }
        if method == "textDocument/formatting" {
            let text = self.overlays.get(&id).ok_or("file not open")?;
            return Ok(match crate::format_source(text) {
                Ok(formatted) if formatted != *text => {
                    json!([{"range":range(text,0,text.len()),"newText":formatted}])
                }
                _ => json!([]),
            });
        }
        let mut root = root_for(&id);
        let mut p = Project::open_with(&root, &self.overlays)?;
        if !p.files.iter().any(|f| f.id == id) {
            root = id.clone();
            p = Project::open_with(&id, &self.overlays)?;
        }
        let checked = self.sessions.entry(root).or_default().analyze(&p).ok();
        if checked.is_none() && method == "textDocument/signatureHelp" {
            return symbols::recover_signature(&p, &id, params, self);
        }
        if checked.is_none()
            && !matches!(method, "textDocument/rename" | "textDocument/prepareRename")
        {
            // The temporary program must never enter the session or authorize edits.
            return symbols::recovered_query(&p, self, method, params, &id);
        }
        symbols::Symbols::new(&p, checked.as_deref(), self).query(method, params, &id)
    }
}
fn publish(params: &Value) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":params})
}
fn diagnostic(p: &Project, file: &Source, error: &Error, fatal: bool) -> Value {
    let text = &file.text;
    let start = text.floor_char_boundary(error.at - file.base);
    let tail = &text[start..];
    let mut len = 0;
    for segment in tail.split('.') {
        let word = segment
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if word == 0 {
            break;
        }
        len += usize::from(len != 0) + word;
        if word < segment.len() || !segment.as_bytes()[0].is_ascii_uppercase() {
            break;
        }
    }
    let end = start + len.max(tail.chars().next().map_or(0, char::len_utf8));
    let message = if error.expansion.is_some() {
        p.render(error)
    } else {
        error.message.clone()
    };
    json!({"range":range(text,start,end),"severity":if fatal{1}else{2},"source":"eidosc","code":error.code,"message":message})
}
