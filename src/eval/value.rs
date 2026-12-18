use super::*;
use crate::numeric::Integer;
use num_bigint::BigInt;
#[derive(Clone)]
pub(crate) enum Target {
    Code(Arc<execute::Closure>),
    #[cfg(test)]
    Global(String),
    #[cfg(test)]
    Anonymous(Arc<Vec<Arm>>, Arc<Env>),
}
#[derive(Clone)]
pub(crate) enum Value {
    Syntax(Arc<Expr>),
    Graph(crate::graph::Graph<Value>),
    Id(crate::graph::NodeId),
    Shared(Arc<(std::sync::Mutex<Value>, std::sync::Condvar)>),
    Builder(Arc<std::sync::Mutex<Vec<Value>>>),
    File(Arc<std::sync::Mutex<std::fs::File>>),
    Callback(u64),
    // Polymorphic closures may execute with an abstract operand type.
    // Retain the concrete arithmetic domain when a value crosses that boundary.
    Int(i128, Integer),
    Wide(BigInt, Integer),
    Single(f32),
    Real(f64),
    Bool(bool),
    Text(Arc<str>),
    Product(Vec<Value>),
    Array(Arc<Vec<Value>>),
    Tag(String, Arc<Fields>),
    Function(Target, Vec<Value>),
    Pack(Box<Value>, Arc<Ty>),
    Vector(Vec<Value>),
}
#[derive(Clone)]
pub(crate) struct Fields(pub(super) Vec<Value>);
impl std::ops::Deref for Fields {
    type Target = [Value];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl Drop for Fields {
    fn drop(&mut self) {
        while let Some(item) = self.0.pop() {
            match item {
                Value::Tag(_, node) => {
                    if let Some(mut child) = Arc::into_inner(node) {
                        self.0.append(&mut child.0)
                    }
                }
                Value::Array(items) => {
                    if let Some(mut xs) = Arc::into_inner(items) {
                        self.0.append(&mut xs);
                    }
                }
                Value::Product(mut fields) => self.0.append(&mut fields),
                Value::Pack(value, _) => self.0.push(*value),
                Value::Function(Target::Code(code), mut args) => {
                    self.0.append(&mut args);
                    if let Some(closure) = Arc::into_inner(code) {
                        self.0.extend(closure.captures);
                    }
                }
                _ => (),
            }
        }
    }
}
impl Value {
    pub(crate) fn tag(n: &str, fields: Vec<Value>) -> Self {
        Self::Tag(n.into(), Arc::new(Fields(fields)))
    }
    pub(super) fn lit(s: &str, ty: &Ty, at: usize) -> Flow<Self> {
        if s.starts_with('"') {
            return Ok(Self::Text(crate::parse::decode_text(s).into()));
        }
        match s {
            "true" | "false" => Ok(Self::Bool(s == "true")),
            _ if ty.root() == "f32" => s
                .parse()
                .map(Self::Single)
                .map_err(|_| fault(at, "invalid float")),
            _ if ty.root() == "f64" || s.contains(['.', 'e', 'E']) => s
                .parse()
                .map(|x| real(x, ty))
                .map_err(|_| fault(at, "invalid float")),
            _ => {
                let int = Integer::of(ty).ok_or_else(|| fault(at, "missing integer width"))?;
                if int.bits > 64 {
                    s.parse()
                        .map(|n| Self::Wide(n, int))
                        .map_err(|_| fault(at, "invalid integer"))
                } else {
                    s.parse()
                        .map(|n| Self::Int(n, int))
                        .map_err(|_| fault(at, "invalid integer"))
                }
            }
        }
    }
}
fn single(x: f32, _: &Ty) -> Value {
    Value::Single(x)
}
fn real(x: f64, _: &Ty) -> Value {
    Value::Real(x)
}
fn integer(n: i128, int: Integer) -> Value {
    let shift = 128 - int.bits;
    Value::Int(
        if int.signed {
            (n << shift) >> shift
        } else {
            n & ((1i128 << int.bits) - 1)
        },
        int,
    )
}

fn wide(n: BigInt, int: Integer) -> Value {
    Value::Wide(int.wrap(n), int)
}

// Borrow only logical entries. The work list in equal handles nested
// containers and floating-point leaves just like any other product.
fn entries<'a>(root: &'a Value, machine: &mut Machine<'_>, at: usize) -> Flow<Vec<&'a Value>> {
    use Value::Tag;
    let mut items = Vec::new();
    if let Tag(tag, parts) = root
        && tag == "Queue.Parts"
    {
        for (side, list) in parts[..2].iter().enumerate() {
            let start = items.len();
            let mut node = list;
            while let Tag(n, xs) = node
                && n == "Cons"
            {
                if machine.constant {
                    machine.step_budget(at, 1)?;
                }
                items.push(&xs[0]);
                node = &xs[1];
            }
            if side == 1 {
                items[start..].reverse();
            }
        }
    } else {
        let mut stack = Vec::new();
        let mut node = root;
        loop {
            while let Tag(n, xs) = node
                && n == "Dict.Node"
            {
                if machine.constant {
                    machine.step_budget(at, 1)?;
                }
                stack.push(xs);
                node = &xs[2];
            }
            let Some(xs) = stack.pop() else { break };
            items.extend([&xs[0], &xs[1]]);
            node = &xs[3];
        }
    }
    Ok(items)
}

fn equal(a: &Value, b: &Value, machine: &mut Machine<'_>, at: usize) -> Flow<bool> {
    use Value::*;
    // Store remaining siblings only. A long list spine uses constant space.
    let mut pending = vec![(a, b)];
    while let Some((a, b)) = pending.pop() {
        if machine.constant {
            machine.step_budget(at, 1)?;
            if let (Text(x), Text(y)) = (a, b) {
                machine.step_budget(at, x.len().min(y.len()))?;
            }
        }
        let (xs, ys): (&[Value], &[Value]) = match (a, b) {
            (Int(x, _), Int(y, _)) if x == y => continue,
            (Wide(x, _), Wide(y, _)) if x == y => continue,
            (Single(x), Single(y)) if x == y => continue,
            (Real(x), Real(y)) if x == y => continue,
            (Text(x), Text(y)) if x == y => continue,
            (Bool(x), Bool(y)) if x == y => continue,
            (Id(x), Id(y)) if x == y => continue,
            (Product(x), Product(y)) | (Vector(x), Vector(y)) => (x, y),
            (Array(x), Array(y)) => (x, y),
            (Tag(n, _), Tag(m, _))
                if n == m && matches!(n.as_str(), "Queue.Parts" | "Dict.Node") =>
            {
                let left = entries(a, machine, at)?;
                let right = entries(b, machine, at)?;
                if left.len() != right.len() {
                    return Ok(false);
                }
                pending.extend(left.into_iter().zip(right).rev());
                continue;
            }
            (Tag(n, x), Tag(m, y)) if n == m => (x, y),
            _ => return Ok(false),
        };
        if xs.len() != ys.len() {
            return Ok(false);
        }
        pending.extend(xs.iter().zip(ys).rev());
    }
    Ok(true)
}
pub(super) fn binary(
    op: &str,
    l: Value,
    r: Value,
    t: &Ty,
    at: usize,
    machine: &mut Machine<'_>,
) -> Flow<Value> {
    use Value::*;
    macro_rules! arithmetic {
        ($x:ident,$y:ident,$build:ident,$domain:ident) => {
            match op {
                "+" => $build($x + $y, $domain),
                "-" => $build($x - $y, $domain),
                "*" => $build($x * $y, $domain),
                "/" => $build($x / $y, $domain),
                "%" => $build($x % $y, $domain),
                "==" => Bool($x == $y),
                "!=" => Bool($x != $y),
                "<" => Bool($x < $y),
                ">" => Bool($x > $y),
                "<=" => Bool($x <= $y),
                ">=" => Bool($x >= $y),
                _ => return Err(fault(at, "invalid operator")),
            }
        };
    }
    Ok(match (l, r) {
        (Wide(x, int), Wide(y, _)) => {
            if matches!(op, "/" | "%") {
                if y == BigInt::from(0) {
                    return Err(fault(at, "division by zero"));
                }
                if y == BigInt::from(-1) && x == int.bounds().0 {
                    return Err(fault(at, "signed division overflow"));
                }
            }
            arithmetic!(x, y, wide, int)
        }
        (Int(..), Int(0, _)) if matches!(op, "/" | "%") => {
            return Err(fault(at, "division by zero"));
        }
        (Int(x, int), Int(-1, _))
            if matches!(op, "/" | "%") && x < 0 && x == int.small_bounds().0 =>
        {
            return Err(fault(at, "signed division overflow"));
        }
        (Int(x, int), Int(y, _)) if op == "*" => integer(x.wrapping_mul(y), int),
        (Int(x, int), Int(y, _)) => arithmetic!(x, y, integer, int),
        (Single(x), Single(y)) => arithmetic!(x, y, single, t),
        (Real(x), Real(y)) => arithmetic!(x, y, real, t),
        (Vector(x), Vector(y)) if t.root() == "Simd" => Vector(
            x.into_iter()
                .zip(y)
                .map(|(x, y)| binary(op, x, y, t.parts().1[0], at, machine))
                .collect::<Flow<_>>()?,
        ),
        (Bool(x), Bool(y)) if op == "&&" || op == "||" => {
            Bool(if op == "&&" { x && y } else { x || y })
        }
        (Bool(x), Bool(y)) => Bool(match op {
            "==" => x == y,
            "!=" => x != y,
            "<" => !x && y,
            "<=" => !x || y,
            ">" => x && !y,
            ">=" => x || !y,
            _ => return Err(fault(at, "incompatible boolean operands")),
        }),
        (Text(x), Text(y)) => {
            if machine.constant {
                machine.step_budget(at, x.len().min(y.len()))?;
            }
            Bool(match op {
                "==" => x == y,
                "!=" => x != y,
                "<" => x < y,
                "<=" => x <= y,
                ">" => x > y,
                ">=" => x >= y,
                _ => return Err(fault(at, "incompatible text operands")),
            })
        }
        (x, y) if op == "==" || op == "!=" => Bool(equal(&x, &y, machine, at)? == (op == "==")),
        _ => return Err(fault(at, "incompatible operands")),
    })
}
