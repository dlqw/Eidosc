//! Scoped capabilities can be used only by their matching primitive. A
//! nested, statically scoped callback can borrow an outer capability, but
//! an ordinary closure cannot capture it or store it inside an existential.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capability {
    Builder,
    Reader,
    Writer,
    Callback,
}

impl Capability {
    fn open(name: &str) -> Option<Self> {
        match name {
            "Callback.withScoped" => Some(Self::Callback),
            "buildArray" => Some(Self::Builder),
            "File.withRead" => Some(Self::Reader),
            "File.withWrite" | "File.withCreate" => Some(Self::Writer),
            _ => None,
        }
    }
    fn action(name: &str) -> Option<(Self, usize)> {
        match name {
            "Callback.invokeScoped" => Some((Self::Callback, 1)),
            "push" => Some((Self::Builder, 1)),
            "File.readText" => Some((Self::Reader, 0)),
            "File.readBytes" => Some((Self::Reader, 1)),
            "File.foldBytes" => Some((Self::Reader, 3)),
            "File.writeText" | "File.writeBytes" => Some((Self::Writer, 1)),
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
struct Regions<'a>(Vec<(&'a str, Capability)>);
impl<'a> Regions<'a> {
    fn visit(&mut self, e: &'a Expr) -> Result<()> {
        crate::recurse(|| self.check(e))
    }
    fn check(&mut self, e: &'a Expr) -> Result<()> {
        if let Node::Call(f, args) = &e.node
            && let Node::Var(n) = &f.node
        {
            if let Some(cap) = Capability::open(n) {
                let (callback, init) = args.split_last().ok_or_else(|| invalid(e.at))?;
                if init.len() != usize::from(cap != Capability::Builder) {
                    return Err(invalid(e.at));
                }
                for arg in init {
                    self.visit(arg)?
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
                if n == "File.foldBytes" {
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
                        "Callback.Scoped" | "Builder" | "File.Reader" | "File.Writer"
                    ) =>
            {
                Err(invalid(e.at))
            }
            Node::Lambda(_) => e.children().iter().try_for_each(|v| verify(v)),
            _ => e.children().iter().try_for_each(|v| self.visit(v)),
        }
    }
}
pub(super) fn verify(e: &Expr) -> Result<()> {
    Regions::default().visit(e)
}
