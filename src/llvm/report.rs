//! Static ownership and storage choices for each emitted specialization.
//! A site can execute zero or many times. Runtime helpers and LLVM's
//! subsequent stack promotion or dead code elimination are outside this log.
use super::*;
use location::Files;

pub(super) struct Report {
    sources: Files<String>,
    output: String,
}

#[derive(Default)]
pub(super) struct Trace {
    pub block: Label,
    pub at: usize,
    events: Vec<Event>,
}

struct Event {
    block: Label,
    at: usize,
    reg: Reg,
    action: &'static str,
    detail: String,
}

impl Report {
    pub fn new(project: &crate::Project) -> Self {
        Self {
            sources: Files::new(project, |path| {
                let path = path.to_string_lossy();
                path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
            }),
            output: "memory report (static SSA sites before LLVM optimization)\n".into(),
        }
    }

    pub fn append(&mut self, world: &World, definition: &str, symbol: &str, trace: Trace) {
        let outer = definition.split('$').next().unwrap();
        let library = world.functions.get(outer).and_then(|f| f.head.source);
        writeln!(self.output, "  {definition} @{symbol}").unwrap();
        if trace.events.is_empty() {
            self.output.push_str("    no recorded sites\n");
        }
        for event in trace.events {
            let Event {
                block,
                at,
                reg,
                action,
                detail,
            } = event;
            let (file, line, column) = if let Some((path, src)) = library {
                let prefix = &src[..src.floor_char_boundary(at.min(src.len()))];
                let line = prefix.bytes().filter(|c| *c == b'\n').count() + 1;
                let column = prefix.rsplit('\n').next().unwrap().len() + 1;
                (path, line, column)
            } else {
                let (file, line, col) = self.sources.position(at);
                (file.as_str(), line, col)
            };
            writeln!(
                self.output,
                "    {file}:{line}:{column} bb{block} %r{reg} {action} {detail}"
            )
            .unwrap();
        }
    }

    pub fn finish(self) -> String {
        self.output
    }
}

impl Trace {
    pub fn record(&mut self, reg: Reg, action: &'static str, detail: impl std::fmt::Display) {
        self.events.push(Event {
            block: self.block,
            at: self.at,
            reg,
            action,
            detail: detail.to_string(),
        });
    }

    pub fn builtin(&mut self, n: &str, i: &Instruction) {
        match n {
            "#map.range" | "#filter.range" => {
                let action = if n == "#map.range" { "map" } else { "filter" };
                self.record(i.dst, "fused loop", format_args!("range + {action}"));
                self.record(i.dst, "heap array", action);
            }
            "#fold.range" => self.record(i.dst, "fused loop", "range + fold"),
            "Async.fork" => self.record(i.dst, "stack context", "Async.fork worker"),
            "Async.create" => self.record(i.dst, "heap cell", "Async.Shared"),
            "Parallel.join" => self.record(i.dst, "stack context", "Parallel.join worker"),
            "filter" | "Array.append" | "Array.replace" | "#graph.replace" | "#graph.append" => {
                let source = i.args[usize::from(n == "filter")].reg();
                self.record(
                    i.dst,
                    "array update",
                    format_args!("{n} %r{source} (copy if shared)"),
                );
            }
            "Int.toBytesLE" | "Int.toBytesBE" | "args" | "range" | "lanes"
            | "#graph.emptyArray" | "buildArray" => self.record(i.dst, "heap array", n),
            "Net.request" | "Compression.run" | "Locale.render" | "Unicode.transform"
            | "Unicode.graphemes" | "Text.join" | "Text.slice" | "Text.trim" | "Text.replace"
            | "Text.lines" | "Text.split" | "show" | "push" | "File.tryReadText"
            | "File.tryReadBytes" | "File.readText" | "File.readBytes" | "Callback.register" => {
                self.record(i.dst, "may allocate", n)
            }
            "File.withRead" | "File.withWrite" | "File.withCreate" | "File.tryWithRead"
            | "File.tryWithWrite" | "File.tryWithCreate" | "File.tryWithLock" => {
                self.record(i.dst, "may allocate", format_args!("{n} path and stream"))
            }
            _ => {}
        }
    }

    pub fn instruction(&mut self, fun: &emit::Function<'_>, module: &Module, i: &Instruction) {
        self.at = i.at;
        let dst = i.dst;
        let ty = &fun.types[dst];
        let count = i.args.len();
        match &i.op {
            op if op.reads_element() => {
                use access::Read;
                let action = match Read::select(fun, i) {
                    Read::Plain => return,
                    Read::Borrow if i.unused => "discard element",
                    Read::Borrow => "borrow element",
                    Read::Retain => "retain element",
                    Read::Transfer => "move element or retain if shared",
                };
                self.record(dst, action, format_args!("from %r{}", i.args[0].reg()));
            }
            Op::Direct(c) if matches!(c.name.as_str(), "File.foldBytes" | "File.tryFoldBytes") => {
                let borrowed = fun
                    .callbacks
                    .get(&i.args[2].reg())
                    .is_some_and(|cb| cb.borrows_item);
                self.record(
                    dst,
                    "file buffer",
                    format_args!(
                        "{} ({})",
                        c.name,
                        if borrowed {
                            "reuse after read-only step"
                        } else {
                            "transfer each chunk"
                        }
                    ),
                );
            }
            Op::Invoke(n) => {
                let held = count - module.bodies[n].arity;
                self.record(dst, "direct callback", format_args!("{n} captures={held}"));
            }
            Op::Apply => self.record(dst, "indirect call", "allocation depends on target"),
            Op::Closure(_) | Op::Partial(_) if fun.callbacks.contains_key(&dst) => {
                self.record(
                    dst,
                    "inline environment",
                    format_args!("array callback captures={count}"),
                );
            }
            Op::Closure(_) | Op::Partial(_) => {
                let entries = fun.adapters.slots.get(&dst).map_or(1, Vec::len);
                let action = if entries == 0 {
                    "unused environment"
                } else if count == 0 {
                    "empty environment"
                } else {
                    "heap environment"
                };
                self.record(
                    dst,
                    action,
                    format_args!("captures={count} entries={entries}"),
                );
            }
            Op::Array => self.record(dst, "heap array", ty),
            Op::Construct { reuse, .. } if fun.repr[dst] == "ptr" => {
                if count == 0 {
                    self.record(dst, "static node", ty);
                } else if let Some(Operand::Take(parent)) = reuse
                    && fun.types[*parent] == *ty
                {
                    self.record(
                        dst,
                        "reuse candidate",
                        format_args!("%r{parent} {ty} (allocate if shared)"),
                    );
                } else {
                    self.record(dst, "heap node", ty);
                }
            }
            Op::Pack(_) => {
                let action = if fun.types[i.args[0].reg()] == *ty {
                    "forward receiver"
                } else {
                    "heap receiver"
                };
                self.record(dst, action, ty);
            }
            Op::Project(_, field) if fun.repr[dst].contains("ptr") => {
                let parent = i.args[0].reg();
                let action = if fun.borrowed.contains(&dst) {
                    "borrow field"
                } else if fun.transfers.moves.contains(&dst) {
                    if fun.repr[parent] == "ptr" {
                        "move field or retain if shared"
                    } else {
                        "move field"
                    }
                } else {
                    return;
                };
                self.record(dst, action, format_args!("%r{parent}.{field}"));
            }
            _ => {}
        }
    }
}
