use super::*;

pub(super) struct ResultLayout {
    pub(super) repr: String,
    pub(super) payload: String,
    pub(super) error: String,
    pub(super) ok: usize,
    pub(super) err: usize,
}
impl ResultLayout {
    pub(super) fn new(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Self> {
        Ok(Self {
            repr: ty(w, t, at)?,
            payload: ty(w, t.parts().1[1], at)?,
            error: ty(w, t.parts().1[0], at)?,
            ok: tag_index(w, t, "Ok", at)?,
            err: tag_index(w, t, "Err", at)?,
        })
    }
    pub(super) fn wrap(&self, success: bool, value: &str, name: &str) -> String {
        let (tag, field) = if success {
            (self.ok, &self.payload)
        } else {
            (self.err, &self.error)
        };
        let repr = &self.repr;
        format!(
            "  %{name}.tag = insertvalue {repr} zeroinitializer, i32 {tag}, 0\n  %{name} = insertvalue {repr} %{name}.tag, {field} {value}, {}, 0",
            tag + 1
        )
    }
}

pub(super) struct OptionLayout {
    pub(super) repr: String,
    pub(super) payload: String,
    some: usize,
    none: usize,
}
impl OptionLayout {
    pub(super) fn new(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Self> {
        Ok(Self {
            repr: layout::ty(w, t, at)?,
            payload: layout::ty(w, t.parts().1[0], at)?,
            some: layout::tag_index(w, t, "Some", at)?,
            none: layout::tag_index(w, t, "None", at)?,
        })
    }
    pub(super) fn success(&self) -> String {
        self.success_with("%value")
    }
    pub(super) fn success_with(&self, value: &str) -> String {
        let Self {
            repr,
            payload,
            some,
            ..
        } = self;
        format!(
            "  %tag = insertvalue {repr} zeroinitializer, i32 {some}, 0\n  %some = insertvalue {repr} %tag, {payload} {value}, {}, 0\n  ret {repr} %some",
            some + 1
        )
    }
    pub(super) fn failure(&self) -> String {
        format!(
            "  %none = insertvalue {0} zeroinitializer, i32 {1}, 0\n  ret {0} %none",
            self.repr, self.none
        )
    }
}

use crate::representation::Layout;
pub(super) use crate::representation::{record, storage, variants};

impl std::fmt::Display for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Integer(bits) => write!(f, "i{bits}"),
            Self::F32 => f.write_str("float"),
            Self::F64 => f.write_str("double"),
            Self::Pointer => f.write_str("ptr"),
            Self::Vector(element, width) => write!(f, "<{width} x {element}>"),
            Self::Product(fields) => {
                f.write_str("{")?;
                for (i, field) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{field}")?;
                }
                f.write_str("}")
            }
        }
    }
}
pub(super) fn ty(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<String> {
    Ok(Layout::of(w, t, at)?.to_string())
}
/// The tag occupies four bytes after the 24-byte header. For a four-byte
/// scalar, placing Cons immediately after it aligns both the head and the
/// tail naturally (offsets 28 and 32). Packing is local to the Cons slot:
/// a standalone tuple, even with the same fields, keeps its ordinary ABI.
pub(super) fn compact_cons(t: &Ty) -> bool {
    t.root() == "List"
        && t.parts().1.first().is_some_and(|item| {
            item.root() == "f32"
                || crate::numeric::Integer::of(item)
                    .is_some_and(|int| (17..=32).contains(&int.bits))
        })
}

pub(super) fn slot(w: &LayoutContext<'_>, owner: &Ty, field: &Ty, at: usize) -> Result<String> {
    let repr = ty(w, field, at)?;
    if compact_cons(owner) && matches!(field, Ty::Tuple(fields) if fields.len() == 2) {
        Ok(format!("<{repr}>"))
    } else {
        Ok(repr)
    }
}

/// Physical storage for the tag and each distinct constructor slot.
pub(super) fn payload(w: &LayoutContext<'_>, owner: &Ty, at: usize) -> Result<String> {
    let data = memory::payload(w, owner, at)?;
    if !compact_cons(owner) {
        return ty(w, &data, at);
    }
    let Ty::Tuple(fields) = data else {
        unreachable!()
    };
    let parts = fields
        .iter()
        .map(|f| slot(w, owner, f, at))
        .collect::<Result<Vec<_>>>()?;
    Ok(format!("{{{}}}", parts.join(", ")))
}

pub(super) fn tag_index(w: &LayoutContext<'_>, t: &Ty, n: &str, at: usize) -> Result<usize> {
    variants(w, t, at)?
        .iter()
        .position(|(tag, _)| tag == n)
        .ok_or_else(|| unsupported(at, format!("unknown variant {n}")))
}
pub(super) fn literal(s: &str, t: &Ty, at: usize) -> Result<String> {
    match t.root() {
        "f32" | "f64" => {
            let v = if t.root() == "f32" {
                s.parse::<f32>().map(f64::from)
            } else {
                s.parse::<f64>()
            }
            .map_err(|_| unsupported(at, "invalid float"))?;
            Ok(format!("0x{:016X}", v.to_bits()))
        }
        "bool" => Ok(s.into()),
        _ if crate::numeric::valid_literal(s, t) => Ok(s.into()),
        _ => Err(unsupported(at, format!("literal of type {t}"))),
    }
}

/// Compute the physical signature after collecting adapter demands. A
/// generalized result must have the same table at every return site.
pub(super) struct Frame {
    pub types: Vec<Ty>,
    pub repr: Vec<String>,
    pub params: String,
    pub result: String,
    pub adapters: Adapters,
}
impl Frame {
    pub fn resolve(
        b: &mut Backend<'_>,
        body: &FunctionIr,
        solver: &Solver,
        outputs: Option<Vec<Ty>>,
        tables: &mut poly::Tables,
    ) -> Result<Option<Self>> {
        let result_ty = solver.resolve(&body.result);
        let outputs = outputs
            .as_deref()
            .or_else(|| tables.result(&result_ty))
            .map(<[Ty]>::to_vec)
            .or_else(|| {
                matches!(result_ty, Ty::Forall(..)).then(|| b.rank.indirect.slots(&result_ty))
            });
        let adapters = Adapters::infer(
            b.world,
            b.module,
            body,
            solver,
            outputs.as_deref(),
            &tables.0,
            &b.rank.indirect,
        )?;
        let mut types = body
            .types
            .iter()
            .map(|x| solver.resolve(x))
            .collect::<Vec<_>>();
        if !b
            .rank
            .fields_ready(b.world, b.module, body, &types, &adapters)?
        {
            return Ok(None);
        }
        tables.bind(&types, &adapters, body)?;
        for (reg, t) in types.iter_mut().enumerate() {
            *t = adapters
                .slots
                .get(&reg)
                .cloned()
                .map(Ty::adapter_table)
                .unwrap_or_else(|| tables.physical(b.world, t));
        }
        let repr = types
            .iter()
            .map(|x| ty(b.world, x, body.at))
            .collect::<Result<Vec<_>>>()?;
        let params = body.blocks[0]
            .params
            .iter()
            .map(|&r| format!("{} %r{r}", repr[r]))
            .collect::<Vec<_>>()
            .join(", ");
        let result_ty = outputs
            .map(Ty::adapter_table)
            .unwrap_or_else(|| tables.physical(b.world, &result_ty));
        let result = ty(b.world, &result_ty, body.at)?;
        for block in &body.blocks {
            if let End::Return(v) = block.end
                && repr[v.reg()] != result
            {
                return Err(unsupported(body.at, "incompatible return adapter layouts"));
            }
        }
        Ok(Some(Self {
            types,
            repr,
            params,
            result,
            adapters,
        }))
    }
}

/// Opaque LLVM pointers erase the callee type. Check both ends as jobs
/// are discovered, irrespective of whether the definition or a call was
/// emitted first. Shared workers are checked at their entry adapter ABI.
#[derive(Default)]
pub(super) struct Calls(Map<String, (Vec<String>, String)>);
impl Calls {
    pub fn check(
        &mut self,
        symbol: &str,
        arguments: Vec<String>,
        output: &str,
        at: usize,
    ) -> Result<()> {
        if let Some((inputs, result)) = self.0.get(symbol) {
            if *inputs != arguments || result != output {
                return Err(unsupported(
                    at,
                    format!(
                        "inconsistent call layout for {symbol}: ({}) -> {result} vs ({}) -> {output}",
                        inputs.join(", "),
                        arguments.join(", ")
                    ),
                ));
            }
        } else {
            self.0.insert(symbol.into(), (arguments, output.into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opaque_entry_layout_checks_every_argument_and_the_result() {
        let mut calls = Calls::default();
        let pair = "{ptr, ptr}";
        for _ in 0..2 {
            calls
                .check("f", vec![pair.into(), "i32".into()], pair, 0)
                .unwrap();
        }
        for (args, ret) in [
            (vec!["{}".into(), "i32".into()], pair),
            (vec![pair.into()], pair),
            (vec![pair.into(), "i32".into()], "{}"),
        ] {
            let err = calls.check("f", args, ret, 17).unwrap_err();
            assert_eq!((err.code, err.at), ("E620", 17));
        }
    }
}
