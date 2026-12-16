use std::fmt::{self, Display};
pub type BoxTy = Box<Ty>;
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Ty {
    Hole,
    Var(u32),
    Name(String),
    App(BoxTy, BoxTy),
    Tuple(Vec<Ty>),
    Fn(BoxTy, BoxTy, BoxTy),
    Forall(Vec<String>, BoxTy),
}
impl Ty {
    /// Bound expansion along a resolution path, independently of the
    /// number of unrelated declarations in a compilation unit.
    pub(crate) fn within_resolution_budget(&self) -> bool {
        let mut work = vec![(self, 0)];
        let mut count = 0;
        while let Some((t, depth)) = work.pop() {
            count += 1;
            if count > 4096 || depth > 128 {
                return false;
            }
            let next = depth + 1;
            match t {
                Self::App(f, x) => work.extend([(f.as_ref(), next), (x.as_ref(), next)]),
                Self::Fn(a, e, b) => {
                    work.extend([(a.as_ref(), next), (e.as_ref(), next), (b.as_ref(), next)])
                }
                Self::Tuple(xs) => work.extend(xs.iter().map(|x| (x, next))),
                Self::Forall(_, body) => work.push((body, next)),
                _ => (),
            }
        }
        true
    }

    /// A large set of independent monotypes is finite. Check expansion of
    /// each generated type instead of consuming one global job counter.
    pub(crate) fn check_instantiation(&self, name: &str, at: usize) -> crate::Result<()> {
        if self.within_resolution_budget() {
            return Ok(());
        }
        Err(crate::Error::new(
            "E600",
            at,
            format!("type expansion limit exceeded while specializing {name}"),
        ))
    }

    /// A compiler-private product of unary function entries. Keep its
    /// identity separate from a source tuple, including inside containers.
    pub(crate) fn adapter_table(entries: Vec<Self>) -> Self {
        Self::name("#adapters").app(Self::Tuple(entries))
    }
    pub(crate) fn adapter_fields(&self) -> Option<&[Ty]> {
        if let Self::App(head, fields) = self
            && matches!(&**head, Self::Name(n) if n == "#adapters")
            && let Self::Tuple(items) = &**fields
        {
            return Some(items);
        }
        None
    }

    pub fn vector_shape(&self) -> Option<(Self, usize)> {
        let (head, args) = self.parts();
        let (element, count) = match (head, args.as_slice()) {
            (Self::Name(n), [element, count]) if n == "Simd" => ((*element).clone(), *count),
            (Self::Name(n), [count]) if n == "Mask" => (Self::name("bool"), *count),
            _ => return None,
        };
        let width = count.root().parse().ok()?;
        (1..=1024).contains(&width).then_some((element, width))
    }
    pub fn name(s: impl Into<String>) -> Self {
        Self::Name(s.into())
    }
    pub fn pure() -> Self {
        Self::name("!")
    }
    pub fn unit() -> Self {
        Self::Tuple(vec![])
    }
    pub fn app(self, t: Self) -> Self {
        // Normalize after substitution as well as when parsing Int(7).
        if let (Self::Name(ctor), Self::Name(width)) = (&self, &t)
            && matches!(ctor.as_str(), "Int" | "UInt")
            && !width.is_empty()
            && width.bytes().all(|b| b.is_ascii_digit())
        {
            return Self::name(format!("{}{width}", if ctor == "Int" { 'i' } else { 'u' }));
        }
        Self::App(Box::new(self), Box::new(t))
    }
    pub fn applied(name: &str, args: impl IntoIterator<Item = Ty>) -> Self {
        args.into_iter().fold(Self::name(name), Ty::app)
    }
    pub(crate) fn dynamic_receiver(&self, class: &str) -> bool {
        matches!(self,Self::Fn(input,_,_) if matches!(&**input, Self::App(head,name)
            if matches!(&**head, Self::Name(n) if n=="dyn") && matches!(&**name,Self::Name(n) if n==class)))
    }
    pub fn arrow(self, eff: Ty, out: Ty) -> Self {
        Self::Fn(Box::new(self), Box::new(eff), Box::new(out))
    }
    pub fn fun(args: impl DoubleEndedIterator<Item = Ty>, result: Ty) -> Ty {
        args.rfold(result, |r, p| p.arrow(Self::pure(), r))
    }
    pub fn parts(&self) -> (&Self, Vec<&Self>) {
        let mut args = vec![];
        let mut t = self;
        while let Self::App(f, x) = t {
            args.push(x.as_ref());
            t = f
        }
        args.reverse();
        (t, args)
    }
    pub fn root(&self) -> &str {
        match self.parts().0 {
            Self::Name(s) => s,
            _ => "",
        }
    }
    pub fn split(&self, n: usize) -> (Vec<Ty>, Ty) {
        let mut args = vec![];
        let mut t = self;
        while let Self::Fn(x, _, r) = t {
            if args.len() >= n {
                break;
            }
            args.push((**x).clone());
            t = r
        }
        (args, t.clone())
    }
    pub fn transform(&self, f: &mut impl FnMut(&Ty) -> Option<Ty>) -> Ty {
        if let Some(t) = f(self) {
            return t;
        }
        match self {
            Self::Fn(a, e, b) => a.transform(f).arrow(e.transform(f), b.transform(f)),
            Self::Tuple(xs) => Self::Tuple(xs.iter().map(|x| x.transform(f)).collect()),
            Self::App(a, b) => a.transform(f).app(b.transform(f)),
            Self::Forall(v, x) => Self::Forall(v.clone(), Box::new(x.transform(f))),
            t => t.clone(),
        }
    }

    pub(crate) fn write_input(&self, out: &mut impl fmt::Write) -> fmt::Result {
        if matches!(self, Self::Fn(..) | Self::Forall(..)) {
            write!(out, "({self})")
        } else {
            write!(out, "{self}")
        }
    }
    pub(crate) fn write_arrow(&self, out: &mut impl fmt::Write) -> fmt::Result {
        out.write_str(" ->")?;
        if *self != Self::pure() {
            write!(out, "{{{}}}", self.to_string().trim_start_matches('!'))?;
        }
        out.write_str(" ")
    }
}
impl Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |xs: Vec<&Ty>| {
            xs.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        match self {
            Self::Hole => write!(f, "_"),
            Self::Var(v) => write!(f, "?{v}"),
            Self::Name(n) => f.write_str(n.strip_prefix("#reflection.").unwrap_or(n)),
            Self::Tuple(ts) => write!(f, "({})", list(ts.iter().collect())),
            Self::App(head, tail) if **head == Self::pure() => {
                write!(f, "!..{}", tail.to_string().trim_start_matches('!'))
            }
            Self::App(head, tail) if head.root().starts_with('!') => {
                write!(f, "{head}, ..{}", tail.to_string().trim_start_matches('!'))
            }
            Self::App(..) => {
                let (h, args) = self.parts();
                write!(f, "{h}({})", list(args))
            }
            Self::Fn(a, e, b) => {
                a.write_input(f)?;
                e.write_arrow(f)?;
                write!(f, "{b}")
            }
            Self::Forall(names, x) => write!(f, "forall {}. {x}", names.join(", ")),
        }
    }
}
