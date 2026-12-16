//! Compute the predicate "execution can reach Fail" backwards over the CFG.
//! Repeated projections of an immutable value denote the same subject. Guards
//! and open-domain literal tests get fresh, unconstrained choices each time.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Predicate {
    Never,
    Always,
    Node(usize),
}
use Predicate::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Choice {
    subject: usize,
    case: usize,
}

#[derive(Default)]
struct Decisions {
    widths: Vec<usize>,
    nodes: Vec<(usize, Vec<Predicate>)>,
    unique: Map<(usize, Vec<Predicate>), Predicate>,
    cache: Map<(Choice, Predicate, Predicate), Predicate>,
}

impl Decisions {
    fn subject(&mut self, width: usize) -> usize {
        self.widths.push(width);
        self.widths.len() - 1
    }

    fn first(&self, p: Predicate) -> usize {
        match p {
            Node(id) => self.nodes[id].0,
            _ => usize::MAX,
        }
    }

    fn restrict(&self, p: Predicate, subject: usize, case: usize) -> Predicate {
        match p {
            Node(id) if self.nodes[id].0 == subject => self.nodes[id].1[case],
            _ => p,
        }
    }

    fn intern(&mut self, subject: usize, edges: Vec<Predicate>) -> Predicate {
        if edges.iter().all(|p| *p == edges[0]) {
            return edges[0];
        }
        let key = (subject, edges);
        *self.unique.entry(key.clone()).or_insert_with(|| {
            self.nodes.push(key);
            Node(self.nodes.len() - 1)
        })
    }

    // Maintain increasing subject order on every path. A repeated test
    // must restrict its own successors, even across an intervening guard.
    fn select(&mut self, test: Choice, yes: Predicate, no: Predicate) -> Predicate {
        if yes == no {
            return yes;
        }
        let key = (test, yes, no);
        if let Some(&p) = self.cache.get(&key) {
            return p;
        }
        let first = test.subject.min(self.first(yes)).min(self.first(no));
        let edges = (0..self.widths[first])
            .map(|case| {
                let a = self.restrict(yes, first, case);
                let b = self.restrict(no, first, case);
                if first == test.subject {
                    if case == test.case { a } else { b }
                } else {
                    crate::recurse(|| self.select(test, a, b))
                }
            })
            .collect();
        let result = self.intern(first, edges);
        self.cache.insert(key, result);
        result
    }
}

fn choices(
    f: &FunctionIr,
    w: &World,
    order: &[Label],
    dag: &mut Decisions,
) -> Result<Map<Label, Choice>> {
    let mut paths: Vec<_> = (0..f.types.len()).collect();
    let mut projections = Map::new();
    let mut subjects = Map::new();
    let mut tests = Map::new();
    for &id in order {
        let block = &f.blocks[id];
        for i in &block.code {
            if let Op::Project(tag, index) = &i.op {
                let field = (paths[i.args[0].reg()], tag, index);
                paths[i.dst] = *projections.entry(field).or_insert(i.dst);
            }
        }
        let End::Branch(test, value, ..) = &block.end else {
            continue;
        };
        let ty = &f.types[value.reg()];
        let (width, case) = match test {
            Test::Tag(tag) => {
                let data = w
                    .data
                    .get(ty.root())
                    .ok_or_else(|| invalid(f.at, "unknown variant domain"))?;
                let case = tag
                    .strip_prefix(&data.head.module)
                    .and_then(|name| data.variants.iter().position(|(n, _)| n == name))
                    .ok_or_else(|| invalid(f.at, "unknown variant in branch"))?;
                (data.variants.len(), case)
            }
            Test::Literal(s) if ty.root() == "bool" => (2, usize::from(s == "true")),
            _ => {
                tests.insert(
                    id,
                    Choice {
                        subject: dag.subject(2),
                        case: 1,
                    },
                );
                continue;
            }
        };
        let subject = *subjects
            .entry(paths[value.reg()])
            .or_insert_with(|| dag.subject(width));
        tests.insert(id, Choice { subject, case });
    }
    Ok(tests)
}

pub(super) fn verify(f: &FunctionIr, w: &World, order: &[Label]) -> Result<()> {
    if !f.blocks.iter().any(|b| {
        b.end
            .successors()
            .any(|e| matches!(f.blocks[e.target].end, End::Fail))
    }) && !matches!(f.blocks[0].end, End::Fail)
    {
        return Ok(());
    }
    let mut dag = Decisions::default();
    let tests = choices(f, w, order, &mut dag)?;
    let mut fails = vec![Never; f.blocks.len()];
    for &id in order.iter().rev() {
        fails[id] = match &f.blocks[id].end {
            End::Fail => Always,
            End::Return(_) => Never,
            End::Jump(e) => fails[e.target],
            End::Branch(_, _, yes, no) => {
                dag.select(tests[&id], fails[yes.target], fails[no.target])
            }
            End::Unset => return Err(invalid(f.at, "missing terminator")),
        };
    }
    if fails[0] == Never {
        Ok(())
    } else {
        Err(invalid(f.at, "pattern failure is reachable"))
    }
}
