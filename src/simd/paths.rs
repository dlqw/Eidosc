//! Propagate instruction counts separately across each control-flow edge.
//! Counts saturate at the largest source demand so back edges converge.
use super::{Operation, Origin, World, address_suffix};
use crate::ir::{End, FunctionIr, Op};
use std::collections::{BTreeMap, BTreeSet};

type Profile = BTreeMap<Operation, usize>;
pub(super) type Profiles = BTreeSet<Profile>;
const MAX_STATES: usize = 131_072;

// SSA names are unique within a body. Keep the first result of each
// pure expression and forward its identity through block arguments. A
// sibling branch must never inherit a value computed on another path.
#[derive(Clone, Default, Eq, PartialEq, Ord, PartialOrd)]
struct SourcePath<'a> {
    profile: Profile,
    values: BTreeMap<usize, usize>,
    expressions: BTreeMap<(&'a str, &'a crate::types::Ty, Vec<usize>), usize>,
}
impl SourcePath<'_> {
    fn value(&self, reg: usize) -> usize {
        self.values.get(&reg).copied().unwrap_or(reg)
    }
    fn follow(mut self, f: &FunctionIr, edge: &crate::ir::Edge) -> (usize, Self) {
        for (&dst, arg) in f.blocks[edge.target].params.iter().zip(&edge.args) {
            self.values.insert(dst, self.value(arg.reg()));
        }
        (edge.target, self)
    }
}

pub(super) fn required(w: &World, f: &FunctionIr) -> Result<Profiles, String> {
    let mut work = vec![(0, SourcePath::default())];
    let mut seen = BTreeSet::new();
    let mut exits = Profiles::new();
    while let Some((index, mut path)) = work.pop() {
        if !seen.insert((index, path.clone())) {
            continue;
        }
        if seen.len() > MAX_STATES {
            return Err("SIMD source path limit exceeded".into());
        }
        let b = &f.blocks[index];
        for i in &b.code {
            let name = match &i.op {
                Op::Binary(op) => op,
                Op::Direct(c) if matches!(w.names[&c.name].origin, Origin::Builtin) => &c.name,
                _ => continue,
            };
            if let Some(op) = Operation::arithmetic(name, &f.types[i.dst]) {
                let args = i.args.iter().map(|a| path.value(a.reg())).collect();
                let first = *path
                    .expressions
                    .entry((name, &f.types[i.dst], args))
                    .or_insert(i.dst);
                if first == i.dst {
                    *path.profile.entry(op).or_default() += 1;
                } else {
                    path.values.insert(i.dst, first);
                }
            }
        }
        match &b.end {
            End::Fail => (),
            End::Return(_) => {
                exits.insert(path.profile);
            }
            End::Jump(to) => work.push(path.follow(f, to)),
            End::Branch(_, _, yes, no) => {
                work.push(path.clone().follow(f, yes));
                work.push(path.follow(f, no));
            }
            End::Unset => return Err("unterminated SIMD source block".into()),
        }
    }
    if exits.is_empty() || exits.iter().any(Profile::is_empty) {
        return Err("no vector arithmetic on a source return path".into());
    }
    Ok(exits)
}

fn covers(found: &Profile, wanted: &Profile) -> bool {
    wanted
        .iter()
        .all(|(op, n)| found.get(op).is_some_and(|m| m >= n))
}

fn missing(found: &Profile, wanted: &Profile) -> String {
    wanted
        .iter()
        .filter_map(|(op, n)| {
            let count = found.get(op).copied().unwrap_or(0);
            (count < *n).then(|| format!("{:?}({:?}) {count}/{n}", op.0, op.1))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn verify<'a>(
    required: &Profiles,
    lines: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let mut limits = Profile::new();
    for path in required {
        for (&op, &n) in path {
            let count = limits.entry(op).or_default();
            *count = (*count).max(n);
        }
    }
    let mut labels = BTreeMap::new();
    let mut addresses = BTreeMap::new();
    let mut code = vec![];
    for line in lines {
        // Objdump writes numeric addresses, the assembler uses local labels.
        // Strip comments after resolving the address, retaining ARM immediates.
        let line = line.split("//").next().unwrap().trim();
        let mut text = line;
        if let Some(body) = address_suffix(line) {
            let addr = line.split_once(':').unwrap().0;
            let addr = u64::from_str_radix(addr, 16).map_err(|_| "invalid instruction address")?;
            addresses.insert(addr, code.len());
            text = body;
        } else if let Some((label, rest)) = line.split_once(':')
            && !label.contains(char::is_whitespace)
        {
            labels.insert(label, code.len());
            text = rest.trim();
        }
        if !text.is_empty() && !text.starts_with(['.', '#', ';']) {
            code.push(text);
        }
    }
    let mut seen = BTreeSet::new();
    let mut work = vec![(0usize, Profile::new())];
    let mut proven = Profiles::new();
    while let Some((pc, mut counts)) = work.pop() {
        if !seen.insert((pc, counts.clone())) {
            continue;
        }
        if seen.len() > MAX_STATES {
            return Err("SIMD machine path limit exceeded".into());
        }
        let text = *code
            .get(pc)
            .ok_or("control flow leaves symbol without a return")?;
        if let Some(op) = Operation::instruction(text)
            && let Some(&limit) = limits.get(&op)
        {
            let count = counts.entry(op).or_default();
            *count = (*count + 1).min(limit);
        }
        let mnemonic = text.split_whitespace().next().unwrap();
        if matches!(mnemonic, "ret" | "retq" | "retl" | "retaa" | "retab") {
            let mut matched = false;
            for path in required {
                if covers(&counts, path) {
                    proven.insert(path.clone());
                    matched = true;
                }
            }
            if !matched {
                let details = required
                    .iter()
                    .map(|p| missing(&counts, p))
                    .collect::<Vec<_>>();
                return Err(format!(
                    "return at instruction {pc} missing {}",
                    details.join(" or ")
                ));
            }
            continue;
        }
        if matches!(mnemonic, "ud2" | "brk" | "hlt" | "udf") {
            continue;
        }
        let jump = matches!(mnemonic, "jmp" | "jmpq" | "b" | "br" | "braa" | "brab");
        let conditional = mnemonic.starts_with('j')
            || mnemonic.starts_with("b.")
            || mnemonic.starts_with("loop")
            || matches!(mnemonic, "cbz" | "cbnz" | "tbz" | "tbnz");
        if jump || conditional {
            let operand = text.rsplit(',').next().unwrap();
            let target = if operand == text {
                text.split_whitespace().nth(1)
            } else {
                operand.split_whitespace().next()
            }
            .ok_or("missing branch destination")?;
            let to = labels
                .get(target)
                .or_else(|| {
                    let addr = u64::from_str_radix(target.strip_prefix("0x")?, 16).ok()?;
                    addresses.get(&addr)
                })
                .ok_or_else(|| format!("unresolved branch destination {target}"))?;
            work.push((*to, counts.clone()));
        }
        if !jump {
            work.push((pc + 1, counts));
        }
    }
    if let Some(path) = required.difference(&proven).next() {
        return Err(format!(
            "no returning path contains {}",
            missing(&Profile::new(), path)
        ));
    }
    Ok(())
}
