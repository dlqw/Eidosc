//! A typed tree lets the shrinker replace any subexpression with another
//! integer expression. Recompute the value and effect oracle after each edit.
use super::Seed;

#[derive(Clone, PartialEq)]
pub(super) enum Expr {
    Int(i32),
    Trace(Box<Self>),
    Binary(usize, Box<Self>, Box<Self>),
}
pub(super) struct Sample {
    pub code: String,
    pub result: i32,
    pub events: Vec<i32>,
}
pub(super) fn expression(seed: &mut Seed, depth: usize) -> Expr {
    if depth == 0 || seed.next(7) == 0 {
        return Expr::Int(seed.next(65536) as i32 - 32768);
    }
    let left = Box::new(expression(seed, depth - 1));
    match seed.next(51) {
        0 => Expr::Trace(left),
        op => Expr::Binary(op, left, Box::new(expression(seed, depth - 1))),
    }
}

impl Expr {
    pub fn sample(&self) -> Sample {
        match self {
            Self::Int(result) => Sample {
                code: format!("({result})"),
                result: *result,
                events: vec![],
            },
            Self::Trace(child) => {
                let mut s = child.sample();
                s.code = format!("trace({})", s.code);
                s.events.push(s.result);
                s
            }
            Self::Binary(op, left, right) => combine(*op, left.sample(), right.sample()),
        }
    }

    // Each edit strictly reduces either the number of nodes or a literal's
    // magnitude. Stop at a local minimum for this failure class.
    pub fn shrink(&mut self, accepts: &mut dyn FnMut(&Self) -> bool) {
        loop {
            let candidates = match self {
                Self::Int(0) => return,
                Self::Int(v) => vec![Self::Int(0), Self::Int(*v / 2)],
                Self::Trace(x) => vec![Self::Int(0), *x.clone()],
                Self::Binary(_, x, y) => vec![Self::Int(0), *x.clone(), *y.clone()],
            };
            if let Some(smaller) = candidates.into_iter().find(|x| accepts(x)) {
                *self = smaller;
                continue;
            }
            let before = self.clone();
            match self {
                Self::Int(_) => return,
                Self::Trace(x) => x.shrink(&mut |v| accepts(&Self::Trace(Box::new(v.clone())))),
                Self::Binary(op, x, y) => {
                    x.shrink(&mut |v| accepts(&Self::Binary(*op, Box::new(v.clone()), y.clone())));
                    y.shrink(&mut |v| accepts(&Self::Binary(*op, x.clone(), Box::new(v.clone()))));
                }
            }
            if *self == before {
                return;
            }
        }
    }
}
fn combine(op: usize, left: Sample, right: Sample) -> Sample {
    let Sample {
        code: a,
        result: x,
        mut events,
    } = left;
    let Sample {
        code: b,
        result: y,
        events: right,
    } = right;
    let mut after = Vec::new();
    let (code, result, eager) = match op {
        1 => (format!("({a}+{b})"), x.wrapping_add(y), true),
        2 => (format!("({a}-{b})"), x.wrapping_sub(y), true),
        3 => (format!("({a}*{b})"), x.wrapping_mul(y), true),
        4 => (format!("add({a})({b})"), x.wrapping_add(y), true),
        5 => (format!("(Some({a}) orelse {b})"), x, false),
        6 => (format!("(get([{a}],1) orelse {b})"), y, true),
        7 => (format!("(get([{a}],0) orelse {b})"), x, false),
        8 => (format!("fold(add,{a},[{b}])"), x.wrapping_add(y), true),
        9 => (format!("choose(id,{a},{b})"), x.min(y), true),
        10 => (
            format!("total(Branch(Leaf({a}),Leaf({b})))"),
            x.wrapping_add(y),
            true,
        ),
        11 => (format!("keep({a},fn() {{ {b} }})"), x, false),
        12 => (
            format!("same(Cons({a},Nil),Cons({b},Nil))"),
            i32::from(x == y),
            true,
        ),
        13 => (format!("local({a},{b})"), x.max(y), true),
        14 => (format!("unpack([None],{a},{b})"), x.wrapping_sub(y), true),
        15 => (format!("applyChoice(Some(id),{a},{b})"), x.max(y), true),
        16 => (format!("values({a},{b})"), x.wrapping_add(y), true),
        17 => (format!("through({a},{b})"), x.max(y), true),
        18 => {
            let sum = x.wrapping_add(y);
            after.extend([sum, y]);
            (format!("logged({a},{b})"), sum.wrapping_add(y), true)
        }
        19 => {
            after.push(y);
            (
                format!("reuse({a},{b})"),
                x.wrapping_add(y).wrapping_mul(3),
                true,
            )
        }
        20 => (
            format!("sums({a},{b})"),
            x.wrapping_add(y.wrapping_mul(2)).wrapping_add(2),
            true,
        ),
        21 => {
            let diff = x.wrapping_sub(y);
            if x < y {
                after.push(diff);
            }
            (format!("when({a},{b})"), diff, true)
        }
        22 => (format!("rank(call,{a},{b})"), x.min(y), true),
        23 => {
            after.push(y);
            let result = if x < y {
                let v = y.wrapping_sub(x);
                after.push(v);
                v
            } else {
                x
            };
            (format!("guarded({a},{b})"), result, true)
        }
        24 => (
            format!("@pipe{{ {a} | add({b}) }}"),
            x.wrapping_add(y),
            true,
        ),
        25 => (
            format!("@when({a}<0,{b},0)"),
            if x < 0 { y } else { 0 },
            x < 0,
        ),
        26 => {
            after.extend([x, y].into_iter().filter(|v| *v >= 0));
            (
                format!("fold(add,0,@collect{{ item <- [{a},{b}]; if item>=0; trace(item) }})"),
                x.max(0).wrapping_add(y.max(0)),
                true,
            )
        }
        27 => (
            format!("fold(add,0,Array.append([{a}],{b}))"),
            x.wrapping_add(y),
            true,
        ),
        28 => {
            after.extend([x, y]);
            (
                format!("len(filter(fn(v){{trace(v)<0}},[{a},{b}]))"),
                i32::from(x < 0) + i32::from(y < 0),
                true,
            )
        }
        29 => (
            format!("@blend({a},{b})"),
            y.wrapping_mul(3).wrapping_add(x.wrapping_mul(2)),
            true,
        ),
        30 => (
            format!("@selectPositive({a},{b})"),
            if x > 0 { y } else { x },
            x > 0,
        ),
        31 => {
            after.push(x);
            if x <= 0 {
                after.push(y);
            }
            (
                format!("(List.find(item=>trace(item)>0,List.fromArray([{a},{b}])) orelse 0)"),
                if x > 0 { x } else { y.max(0) },
                true,
            )
        }
        32 => {
            after.extend([x, y]);
            (
                format!("List.foldLeft(fn(s,item){{s-trace(item)}},0,Cons({a},Cons({b},Nil)))"),
                0i32.wrapping_sub(x).wrapping_sub(y),
                true,
            )
        }
        33 => (
            format!("(get(List.toArray(List.reverse(List.fromArray([{a},{b}]))),0) orelse 0)"),
            y,
            true,
        ),
        34 => (
            format!("(match {{ (true) => {b}, (false) => 0 }}({a}==0))"),
            if x == 0 { y } else { 0 },
            x == 0,
        ),
        35 => (format!("fields({a},{b})"), x.min(y).wrapping_mul(2), true),
        36 => (format!("decodeSum({a},{b})"), x.wrapping_add(y), true),
        37 => (
            format!("prefixCount({a},{b})"),
            i32::from(x < 0) + i32::from(y < 0),
            true,
        ),
        38 => (
            format!("appendPair({a},{b})"),
            x.wrapping_mul(3).wrapping_add(y),
            true,
        ),
        39 => (
            format!("fold(saturatingAdd,0,[{a},{b}])"),
            x.saturating_add(y),
            true,
        ),
        40 => (
            format!("viaPrefix({a},{b})"),
            y.wrapping_add(x.wrapping_mul(2)),
            true,
        ),
        41 => (
            format!("viaCapture({a},{b})"),
            y.wrapping_sub(x.wrapping_mul(2)),
            true,
        ),
        42 => {
            let first = x.wrapping_add(y);
            let last = x.wrapping_add(first);
            after.extend([first, last]);
            (format!("twice(logSum({a}),{b})"), last, true)
        }
        43 => (
            format!("branchPair({a},{b})"),
            if x < 0 { y } else { x.max(y) },
            true,
        ),
        44 => (
            format!("viaNested({a},{b})"),
            y.wrapping_add(x.wrapping_mul(2)),
            true,
        ),
        45 => {
            let first = x.wrapping_add(x);
            let last = first.wrapping_add(y).wrapping_add(x);
            after.extend([first, last]);
            (format!("viaFold({a},{b})"), last, true)
        }
        46 => (format!("viaReturn({a},{b})"), y.wrapping_sub(x), true),
        47 => (format!("viaPack({a},{b})"), x.wrapping_sub(y), true),
        48 => {
            let mut value = x;
            for i in -2..(y % 4) {
                value = value.wrapping_add(i);
                after.push(value);
            }
            (
                format!("fold(fn(s,i){{trace(s+i)}},{a},range(-2,({b})%4))"),
                value,
                true,
            )
        }
        49 => {
            let count = ((y % 5) + 2).max(0);
            after.extend(-2..(y % 5));
            (
                format!("fold(add,{a},filter(i=>trace(i)<0,range(-2,({b})%5)))"),
                x.wrapping_add(match count {
                    0 => 0,
                    1 => -2,
                    _ => -3,
                }),
                true,
            )
        }
        50 => {
            let delta = (-2..(y % 5)).map(|i| i * i).sum::<i32>();
            (
                format!("fold(add,{a},map(i=>i*i,range(-2,({b})%5)))"),
                x.wrapping_add(delta),
                true,
            )
        }
        _ => unreachable!(),
    };
    if eager {
        events.extend(right);
        events.extend(after);
    }
    Sample {
        code,
        result,
        events,
    }
}

#[test]
fn reduction_recomputes_branch_effects() {
    let trace = |x| Expr::Trace(Box::new(Expr::Int(x)));
    let mut tree = Expr::Binary(5, Box::new(trace(21)), Box::new(trace(42)));
    assert_eq!(tree.sample().events, vec![21]);
    tree.shrink(&mut |candidate| !candidate.sample().events.is_empty());
    let s = tree.sample();
    assert_eq!(
        (s.code.as_str(), s.result, s.events),
        ("trace((0))", 0, vec![0])
    );
}
