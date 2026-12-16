//! Plan edits against one checked snapshot. Recheck a private overlay,
//! then compare binding identities even at tokens that did not change.
//! Token ordinals survive changes in byte length, line width and file base.
use super::*;

#[derive(PartialEq)]
enum Target {
    Unresolved,
    Builtin(String),
    Declaration(u8, usize, usize),
}

impl Symbols<'_> {
    pub(super) fn rename(
        &self,
        method: &str,
        params: &Value,
        def: &Symbol,
        (at, word): &(usize, String),
    ) -> Load<Value> {
        let Some(site) = self.editable(def) else {
            return Ok(Value::Null);
        };
        if method == "textDocument/prepareRename" {
            return Ok(json!({"range":self.span(*at),"placeholder":word}));
        }
        let name: String = decode(&params["newName"])?;
        if !parse::identifier(&name) {
            return Err("expected a non-reserved Eidos identifier".into());
        }
        if &name == word {
            return Ok(Value::Null);
        }
        let sites = self.occurrences(def, true);
        if !sites.contains(&site) {
            return Err("cannot identify the declaration in the current buffer".into());
        }
        let mut edits = BTreeMap::new();
        for pos in sites {
            let file = self.project.locate(pos);
            edits.entry(file.base).or_insert_with(Vec::new).push(pos);
        }
        self.checked_edit(edits, word, &name)
    }

    fn editable(&self, def: &Symbol) -> Option<usize> {
        let site = def.definition?;
        let checked = self.checked?;
        let source = self.project.locate(site);
        let mut matches = self
            .project
            .files
            .iter()
            .filter(|file| file.id == source.id);
        if self.project.files.partition_point(|f| f.base < source.base) >= self.project.local_count
            || matches.nth(1).is_some()
        {
            return None;
        }
        if def.kind == 12
            && checked
                .0
                .functions
                .get(&def.name)
                .is_some_and(|f| f.head.has("export") || matches!(f.body, Body::Foreign))
        {
            return None;
        }
        Some(site)
    }

    fn checked_edit(
        &self,
        mut edits: BTreeMap<usize, Vec<usize>>,
        old: &str,
        name: &str,
    ) -> Load<Value> {
        let mut overlays = Overlays::new();
        for (index, file) in self.project.files.iter().enumerate() {
            let mut text = file.text.clone();
            if let Some(positions) = edits.get(&file.base) {
                if index >= self.project.local_count {
                    return Err("rename would change a dependency".into());
                }
                for &pos in positions.iter().rev() {
                    let start = pos - file.base;
                    text.replace_range(start..start + old.len(), name);
                }
            }
            // Two module paths may refer to the same document. Each must
            // independently produce the same text, even if one has no edits.
            if let Some(previous) = overlays.get(&file.id) {
                if previous != &text {
                    return Err("rename would give a shared source different meanings".into());
                }
                edits.remove(&file.base);
            } else {
                overlays.insert(file.id.clone(), text);
            }
        }
        let root = self
            .project
            .manifest
            .as_ref()
            .unwrap_or(&self.project.files[0].id);
        let next = Project::open_with(root, &overlays)?;
        let checked = next.analyze().map_err(|err| next.render(&err))?;
        let proposed = Symbols::new(&next, Some(&checked), self.workspace);
        self.check_bindings(&proposed)?;
        Ok(self.workspace_edit(edits, name))
    }

    fn check_bindings(&self, proposed: &Symbols<'_>) -> Load<()> {
        let files = &self.project.files;
        if files.len() != proposed.project.files.len() {
            return Err("project changed during rename".into());
        }
        for (a, b) in files.iter().zip(&proposed.project.files) {
            let left = &self.files[&a.base];
            let right = &proposed.files[&b.base];
            if a.id != b.id || a.module != b.module || left.words.len() != right.words.len() {
                return Err("rename would change source structure".into());
            }
            for (i, (at, word)) in left.words.iter().enumerate() {
                if self.target(left, i)? != proposed.target(right, i)? {
                    let pos = Position::at(&a.text, at - a.base);
                    return Err(format!(
                        "rename would change the binding of {word} at {}:{}:{}",
                        a.display,
                        pos.line + 1,
                        pos.character + 1
                    ));
                }
            }
        }
        Ok(())
    }

    fn target(&self, index: &Index, i: usize) -> Load<Target> {
        let Some(symbol) = self.symbol(index, i) else {
            return Ok(Target::Unresolved);
        };
        let Some(site) = symbol.definition else {
            return Ok(Target::Builtin(symbol.name));
        };
        let file = self.project.locate(site);
        let ordinal = self.files[&file.base]
            .words
            .binary_search_by_key(&site, |w| w.0)
            .map_err(|_| "cannot map declaration to a source token")?;
        let source = self.project.files.partition_point(|s| s.base < file.base);
        Ok(Target::Declaration(symbol.kind, source, ordinal))
    }

    fn workspace_edit(&self, edits: BTreeMap<usize, Vec<usize>>, name: &str) -> Value {
        let mut changes = BTreeMap::new();
        let mut documents = Vec::new();
        for (base, positions) in edits {
            let id = &self.project.locate(base).id;
            let url = self.workspace.url(id);
            let items = positions
                .into_iter()
                .map(|pos| json!({"range":self.span(pos),"newText":name}))
                .collect::<Vec<_>>();
            if self.workspace.document_changes {
                let version = self.workspace.versions.get(id).map(|(_, version)| *version);
                documents.push(json!({"textDocument":{"uri":url,"version":version},"edits":items}));
            } else {
                changes.insert(url, items);
            }
        }
        if self.workspace.document_changes {
            json!({"documentChanges":documents})
        } else {
            json!({"changes":changes})
        }
    }
}
