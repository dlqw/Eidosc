//! Attach LLVM source locations to every instruction emitted for a typed
//! operation, including its reference-count operations and failure paths.
use super::*;
use std::path::Path;
mod types;
use types::Description;

use super::location::Files;
pub(super) struct Metadata {
    pub(super) optimized: bool,
    files: Files<usize>,
    nodes: Vec<String>,
    locations: Map<(usize, usize), usize>,
    types: Map<Ty, Description>,
    expanding: Vec<Ty>,
}

fn escaped(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if (32..=126).contains(&b) && !matches!(b, b'"' | b'\\') {
            out.push(b as char)
        } else {
            write!(out, "\\{b:02X}").unwrap()
        }
    }
    out
}
fn file_info(path: &Path) -> String {
    let directory = path.parent().unwrap_or(Path::new("")).to_string_lossy();
    let directory = directory.strip_prefix(r"\\?\").unwrap_or(&directory);
    let filename = path.file_name().unwrap_or_default().to_string_lossy();
    format!(
        r#"!DIFile(filename: "{}", directory: "{}")"#,
        escaped(&filename),
        escaped(directory)
    )
}
impl Metadata {
    pub fn new(sources: &crate::Project, codeview: bool, optimized: bool) -> Self {
        let emission = if optimized { "NoDebug" } else { "FullDebug" };
        let mut nodes = vec![
            format!(
                r#"distinct !DICompileUnit(language: 32768, file: !4, producer: "eidosc {}", isOptimized: {optimized}, runtimeVersion: 0, emissionKind: {emission})"#,
                env!("CARGO_PKG_VERSION")
            ),
            r#"!{i32 2, !"Debug Info Version", i32 3}"#.into(),
            if codeview {
                r#"!{i32 2, !"CodeView", i32 1}"#
            } else {
                r#"!{i32 7, !"Dwarf Version", i32 4}"#
            }
            .into(),
            "!DISubroutineType(types: !{null})".into(),
        ];
        let files = Files::new(sources, |path| {
            let node = nodes.len();
            nodes.push(file_info(path));
            node
        });
        Self {
            optimized,
            files,
            nodes,
            locations: Map::new(),
            types: Map::new(),
            expanding: vec![],
        }
    }
    fn node(&mut self, value: String) -> usize {
        let id = self.nodes.len();
        self.nodes.push(value);
        id
    }
    fn position(&self, at: usize) -> (usize, usize, usize) {
        let (&node, line, col) = self.files.position(at);
        (node, line, u16::try_from(col).unwrap_or_default() as usize)
    }
    pub fn function(&mut self, name: &str, symbol: &str, at: usize) -> usize {
        let (file, line, _) = self.position(at);
        self.subprogram(name, symbol, file, line)
    }
    fn subprogram(&mut self, name: &str, symbol: &str, file: usize, line: usize) -> usize {
        let flags = if self.optimized {
            "DISPFlagDefinition | DISPFlagOptimized"
        } else {
            "DISPFlagDefinition"
        };
        self.node(format!(r#"distinct !DISubprogram(name: "{}", linkageName: "{}", scope: !{file}, file: !{file}, line: {line}, type: !3, scopeLine: {line}, spFlags: {flags}, unit: !0)"#,escaped(name),escaped(symbol)))
    }
    fn location(&mut self, scope: usize, at: usize) -> usize {
        if let Some(&id) = self.locations.get(&(scope, at)) {
            return id;
        }
        let (_, line, col) = self.position(at);
        let id = self.node(format!(
            "!DILocation(line: {line}, column: {col}, scope: !{scope})"
        ));
        self.locations.insert((scope, at), id);
        id
    }
    fn scalar(&mut self, ty: &Ty) -> Option<Description> {
        let name = ty.root();
        let (width, encoding) = match name {
            "bool" => (8, "boolean"),
            "f32" => (32, "float"),
            "f64" => (64, "float"),
            "usize" | "Callback" => (64, "unsigned"),
            "isize" => (64, "signed"),
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" => (
                name[1..].parse().ok()?,
                if name.starts_with('i') {
                    "signed"
                } else {
                    "unsigned"
                },
            ),
            _ => return None,
        };
        let id = self.node(format!(
            r#"!DIBasicType(name: "{name}", size: {width}, encoding: DW_ATE_{encoding})"#
        ));
        Some(Description::natural(id, width))
    }
    pub fn annotate(&mut self, out: &mut String, scope: usize, f: &emit::Function<'_>) {
        let mut points = f.locations.iter().peekable();
        let mut offset = 0;
        let mut loc = self.location(scope, f.body.at);
        for line in f.code.lines() {
            while points.peek().is_some_and(|(pos, _)| *pos <= offset) {
                loc = self.location(scope, points.next().unwrap().1);
            }
            offset += line.len() + 1;
            out.push_str(line);
            if line.starts_with("  ")
                && !line.trim_start().starts_with(['#', ';'])
                && !line.ends_with(':')
            {
                write!(out, ", !dbg !{loc}").unwrap()
            }
            out.push('\n');
            if matches!(line, "bb0:" | "start:") && (line == "start:") == f.dictionary.is_some() {
                for &(id, r) in &f.debug_storage {
                    writeln!(out, "  %local.{id} = alloca {}, !dbg !{loc}", f.repr[r]).unwrap();
                }
            }
        }
    }
    pub fn finish(self) -> String {
        let mut out = "!llvm.dbg.cu = !{!0}\n!llvm.module.flags = !{!1, !2}\n".to_owned();
        for (id, node) in self.nodes.into_iter().enumerate() {
            writeln!(out, "!{id} = {node}").unwrap()
        }
        out
    }
}
pub(super) struct Variable {
    reg: Reg,
    local: usize,
    loc: usize,
}

impl emit::Function<'_> {
    // SSA registers have a last use on each outgoing path. End every
    // source alias before reclamation, including paths that only drop it.
    pub(super) fn debug_end(&mut self, reg: Reg) {
        if let Some(locals) = self.debug_values.get(&reg) {
            for &(local, loc) in locals {
                writeln!(
                    self.code,
                    "  #dbg_value({} poison, !{local}, !DIExpression(), !{loc})",
                    self.repr[reg]
                )
                .unwrap();
            }
        }
    }

    // Allocate IDs before emitting blocks. A join can precede either
    // predecessor in the printed module, even though it executes later.
    pub(super) fn prepare_debug(&mut self, b: &mut Backend<'_>) -> Result<()> {
        let Some(scope) = self.scope else {
            return Ok(());
        };
        let debug = b.debug.as_mut().unwrap();
        if debug.optimized {
            return Ok(());
        }
        for (&point, bindings) in &self.body.bindings {
            for DebugBinding { name, reg: r, at } in bindings {
                if self
                    .dictionary
                    .as_ref()
                    .is_some_and(|dict| dict.forwarded == Some(*r))
                    || self.callbacks.contains_key(r)
                    || self.adapters.slots.contains_key(r)
                {
                    continue;
                }
                let description = debug.describe(b.world, &self.types[*r], *at)?;
                if description.bits == 0 {
                    continue;
                }
                let ty = description.id;
                let (file, line, _) = debug.position(*at);
                let local=debug.node(format!(r#"distinct !DILocalVariable(name: "{}", scope: !{scope}, file: !{file}, line: {line}, type: !{ty})"#,escaped(name)));
                let loc = debug.location(scope, *at);
                self.debug_values.entry(*r).or_default().push((local, loc));
                self.debug_starts.entry(point).or_default().push(Variable {
                    reg: *r,
                    local,
                    loc,
                });
            }
        }
        Ok(())
    }

    pub(super) fn debug_bindings(&mut self, block: Label, pos: usize) {
        let Some(bindings) = self.debug_starts.get(&(block, pos)) else {
            return;
        };
        for Variable { reg: r, local, loc } in bindings {
            if self.repr[*r].starts_with(['{', '<']) {
                // Keep a non-owning debug copy in one fixed stack slot per
                // binding. Never allocate inside a recursive loop.
                self.debug_storage.push((*local, *r));
                writeln!(self.code, "  store {} %r{r}, ptr %local.{local}\n  #dbg_value(ptr %local.{local}, !{local}, !DIExpression(DW_OP_deref), !{loc})",self.repr[*r]).unwrap();
                continue;
            }
            writeln!(
                self.code,
                "  #dbg_value({} %r{r}, !{local}, !DIExpression(), !{loc})",
                self.repr[*r]
            )
            .unwrap();
        }
    }
}

impl Backend<'_> {
    /// Give each embedded runtime instruction its actual source location.
    /// Otherwise inlining attributes reclamation loops to the user's map.
    pub(super) fn runtime_ir(&mut self, name: &str, source: &str) {
        let Some(debug) = self.debug.as_mut().filter(|d| d.optimized) else {
            self.output.push_str(source);
            return;
        };
        let file = debug.node(format!(
            r#"!DIFile(filename: "src/llvm/{name}", directory: "")"#
        ));
        let mut scope = None;
        for (index, line) in source.lines().enumerate() {
            let number = index + 1;
            if line.starts_with("define ") {
                let header = line.strip_suffix(" {").expect("runtime function header");
                let symbol = header.split_once('@').unwrap().1.split_once('(').unwrap().0;
                let id = debug.subprogram(symbol, symbol, file, number);
                scope = Some(id);
                writeln!(self.output, "{header} !dbg !{id} {{").unwrap();
                continue;
            }
            if line == "}" {
                scope = None;
            }
            self.output.push_str(line);
            if let Some(id) = scope
                && line.starts_with("  ")
                && !line.trim_start().starts_with(';')
                && !line.trim().is_empty()
            {
                let loc = debug.node(format!(
                    "!DILocation(line: {number}, column: 3, scope: !{id})"
                ));
                write!(self.output, ", !dbg !{loc}").unwrap();
            }
            self.output.push('\n');
        }
    }
}
