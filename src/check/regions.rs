//! Scoped capabilities can be used only by their matching primitive. A
//! nested, statically scoped callback can borrow an outer capability, but
//! an ordinary closure cannot capture it or store it inside an existential.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capability {
    Memory,
    Block,
    Builder,
    Reader,
    Writer,
    Callback,
    Stream,
    Listener,
    Socket,
}

impl Capability {
    fn open(name: &str) -> Option<Self> {
        match name {
            "Memory.withView" => Some(Self::Memory),
            "Memory.withBuffer" | "Memory.withPages" => Some(Self::Block),
            "Net.withTcp" | "Net.withAccepted" => Some(Self::Stream),
            "Net.withListener" => Some(Self::Listener),
            "Net.withUdp" => Some(Self::Socket),
            "Callback.withScoped" => Some(Self::Callback),
            "buildArray" => Some(Self::Builder),
            "File.withRead" | "File.tryWithRead" => Some(Self::Reader),
            "File.withWrite" | "File.tryWithWrite" | "File.withCreate" | "File.tryWithCreate"
            | "File.tryWithLock" => Some(Self::Writer),
            _ => None,
        }
    }
    fn action(name: &str) -> Option<(Self, usize)> {
        match name {
            "Memory.viewRead8" | "Memory.viewRead16" | "Memory.viewRead32"
            | "Memory.viewRead64" => Some((Self::Memory, 1)),
            "Memory.blockRead8" | "Memory.blockRead16" | "Memory.blockRead32"
            | "Memory.blockRead64" => Some((Self::Block, 1)),
            "Memory.blockWrite8"
            | "Memory.blockWrite16"
            | "Memory.blockWrite32"
            | "Memory.blockWrite64" => Some((Self::Block, 2)),
            "Net.port" => Some((Self::Listener, 0)),
            "Net.udpPort" => Some((Self::Socket, 0)),
            "Net.sendTo" => Some((Self::Socket, 4)),
            "Net.receiveFrom" => Some((Self::Socket, 1)),
            "Net.read" | "Net.writeAll" => Some((Self::Stream, 2)),
            "Callback.invokeScoped" => Some((Self::Callback, 1)),
            "push" => Some((Self::Builder, 1)),
            "File.readText" | "File.tryReadText" => Some((Self::Reader, 0)),
            "File.readBytes" | "File.tryReadBytes" => Some((Self::Reader, 1)),
            "File.foldBytes" | "File.tryFoldBytes" => Some((Self::Reader, 3)),
            "File.writeText" | "File.tryWriteText" | "File.writeBytes" | "File.tryWriteBytes" => {
                Some((Self::Writer, 1))
            }
            _ => None,
        }
    }
}
fn invalid(at: usize) -> Error {
    Error::new(
        "E402",
        at,
        "scoped handle must be used directly by its matching operation inside the defining callback",
    )
}
#[derive(Default)]
struct Regions<'a>(Vec<(&'a str, Capability)>, bool);
impl<'a> Regions<'a> {
    fn visit(&mut self, e: &'a Expr) -> Result<()> {
        crate::recurse(|| self.check(e))
    }
    fn check(&mut self, e: &'a Expr) -> Result<()> {
        if let Node::Call(f, args) = &e.node
            && let Node::Var(n) = &f.node
        {
            // The bundled file adapter revokes the operation and waits for
            // any active call before returning to the lexical file scope.
            // No other module or ordinary callback can capture a handle.
            if self.1
                && n == "File.protect"
                && let [operation, use_it] = args.as_slice()
                && let Node::Lambda(arms) = &operation.node
                && arms.iter().all(|a| a.args.len() == 1)
                && self
                    .0
                    .iter()
                    .all(|(_, cap)| matches!(cap, Capability::Reader | Capability::Writer))
            {
                self.visit(use_it)?;
                return operation.children().iter().try_for_each(|v| self.visit(v));
            }
            if let Some(cap) = Capability::open(n) {
                let (callback, init) = args.split_last().ok_or_else(|| invalid(e.at))?;
                let expected = match n.as_str() {
                    "buildArray" => 0,
                    "Net.withTcp" => 3,
                    "Net.withAccepted" | "Net.withListener" | "Net.withUdp" | "Memory.withView" => {
                        2
                    }
                    _ => 1,
                };
                if init.len() != expected {
                    return Err(invalid(e.at));
                }
                for (i, arg) in init.iter().enumerate() {
                    if n == "Net.withAccepted" && i == 0 {
                        let Node::Var(name) = &arg.node else {
                            return Err(invalid(arg.at));
                        };
                        if self
                            .0
                            .iter()
                            .rev()
                            .find(|(n, _)| *n == name)
                            .is_none_or(|(_, c)| *c != Capability::Listener)
                        {
                            return Err(invalid(arg.at));
                        }
                    } else {
                        self.visit(arg)?;
                    }
                }
                let Node::Lambda(arms) = &callback.node else {
                    return Err(invalid(callback.at));
                };
                let [
                    Arm {
                        args,
                        guard: None,
                        body,
                    },
                ] = arms.as_slice()
                else {
                    return Err(invalid(callback.at));
                };
                let [Pat::Bind(name)] = args.as_slice() else {
                    return Err(invalid(callback.at));
                };
                self.0.push((name, cap));
                let result = self.visit(body);
                self.0.pop();
                return result;
            }
            if let Some((cap, extra)) = Capability::action(n) {
                let Some((handle, rest)) = args.split_first() else {
                    return Err(invalid(e.at));
                };
                if rest.len() != extra {
                    return Err(invalid(e.at));
                }
                let Node::Var(name) = &handle.node else {
                    return Err(invalid(handle.at));
                };
                let found = self.0.iter().rev().find(|(n, _)| *n == name);
                if found.is_none_or(|(_, c)| *c != cap) {
                    return Err(invalid(handle.at));
                }
                if matches!(n.as_str(), "File.foldBytes" | "File.tryFoldBytes") {
                    self.visit(&rest[0])?;
                    self.visit(&rest[2])?;
                    // This exact lambda is invoked synchronously and never
                    // stored. An inner, ordinary closure still starts a new
                    // region, so it cannot carry a handle out in the state.
                    if let Node::Lambda(arms) = &rest[1].node
                        && arms.iter().all(|a| a.args.len() == 2)
                    {
                        return rest[1].children().iter().try_for_each(|v| self.visit(v));
                    }
                    return self.visit(&rest[1]);
                }
                return rest.iter().try_for_each(|v| self.visit(v));
            }
        }
        match &e.node {
            Node::Var(n)
                if Capability::action(n).is_some()
                    || Capability::open(n).is_some()
                    || matches!(
                        e.ty.root(),
                        "Memory.View"
                            | "Memory.Block"
                            | "Net.Stream"
                            | "Net.Listener"
                            | "Net.Socket"
                            | "Callback.Scoped"
                            | "Builder"
                            | "File.Reader"
                            | "File.Writer"
                    ) =>
            {
                Err(invalid(e.at))
            }
            Node::Lambda(_) => e.children().iter().try_for_each(|v| verify(v, self.1)),
            _ => e.children().iter().try_for_each(|v| self.visit(v)),
        }
    }
}
pub(super) fn verify(e: &Expr, file_library: bool) -> Result<()> {
    Regions(Vec::new(), file_library).visit(e)
}
