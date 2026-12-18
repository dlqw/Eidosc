//! Debugger views of the same products used in generated IR.
//! Sizes, alignment and member offsets in LLVM debug metadata are in bits.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Description {
    pub id: usize,
    pub bits: usize,
    align: usize,
}
impl Description {
    // Match i8/i16/i32/i64/i128 ABI alignments on the supported 64-bit
    // targets. DIBasicType retains the logical bit width, while enclosing
    // records use the allocation size, including tail padding.
    pub fn scalar(id: usize, width: usize) -> Self {
        let align = width.next_power_of_two().clamp(8, 128);
        Self {
            id,
            bits: width.next_multiple_of(align),
            align,
        }
    }

    pub fn natural(id: usize, bits: usize) -> Self {
        Self {
            id,
            bits,
            align: bits,
        }
    }
}

impl Metadata {
    pub(super) fn describe(
        &mut self,
        w: &LayoutContext<'_>,
        t: &Ty,
        at: usize,
    ) -> Result<Description> {
        if let Some(&desc) = self.types.get(t) {
            return Ok(desc);
        }
        let desc = if let Some(scalar) = self.scalar(t) {
            scalar
        } else if t.root() == "#empty" {
            self.product("uninhabited", vec![])
        } else if memory::managed(w, t) {
            self.managed(w, t, at)?
        } else if let Some((element, count)) = t.vector_shape() {
            let item = self.describe(w, &element, at)?;
            let width = if t.root() == "Mask" { 1 } else { item.bits };
            let bits = (count * width).max(8).next_power_of_two();
            // A mask packs i1 lanes into bits, not byte-sized booleans.
            if width == 1 {
                let id = self.node(format!(
                    r#"!DIBasicType(name: "{}", size: {bits}, encoding: DW_ATE_unsigned)"#,
                    escaped(&t.to_string())
                ));
                Description::natural(id, bits)
            } else {
                self.array(item, Some(count), bits)
            }
        } else if matches!(t, Ty::Fn(..)) || t.root() == "dyn" {
            let raw = self.pointer(None);
            let code = if t.root() == "dyn" { "table" } else { "entry" };
            self.product(
                &t.to_string(),
                vec![(code.into(), raw), ("environment".into(), raw)],
            )
        } else if matches!(t.root(), "Graph" | "NodeId") {
            let storage = layout::storage(w, t, at)?;
            self.describe(w, &storage, at)?
        } else if let Some(fields) = t.adapter_fields() {
            self.fields(w, "function", fields, at)?
        } else if let Ty::Tuple(fields) = t {
            self.fields(w, &t.to_string(), fields, at)?
        } else if let Some(fields) = layout::record(w, t) {
            self.named_fields(
                w,
                &t.to_string(),
                fields,
                at,
                &w.data[t.root()].field_names[0],
                false,
            )?
        } else if w.data.contains_key(t.root()) {
            self.variants(w, t, at)?
        } else {
            // Opaque capabilities have pointer representation.
            self.pointer(None)
        };
        self.types.insert(t.clone(), desc);
        Ok(desc)
    }

    fn pointer(&mut self, pointee: Option<usize>) -> Description {
        let base = pointee.map_or_else(|| "null".into(), |n| format!("!{n}"));
        let id = self.node(format!(
            "!DIDerivedType(tag: DW_TAG_pointer_type, baseType: {base}, size: 64, align: 64)"
        ));
        Description::natural(id, 64)
    }

    fn array(&mut self, item: Description, count: Option<usize>, bits: usize) -> Description {
        let n = count.map_or_else(|| "-1".into(), |n| n.to_string());
        let range = self.node(format!("!DISubrange(count: {n})"));
        let align = if count.is_some() { bits } else { 8 };
        let id = self.node(format!("!DICompositeType(tag: DW_TAG_array_type, baseType: !{}, size: {bits}, align: {align}, elements: !{{!{range}}})",item.id));
        Description { id, bits, align }
    }

    fn fields(
        &mut self,
        w: &LayoutContext<'_>,
        name: &str,
        fields: &[Ty],
        at: usize,
    ) -> Result<Description> {
        self.named_fields(w, name, fields, at, &[], false)
    }

    fn named_fields(
        &mut self,
        w: &LayoutContext<'_>,
        name: &str,
        fields: &[Ty],
        at: usize,
        names: &[Option<String>],
        packed: bool,
    ) -> Result<Description> {
        let fields = fields
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut desc = self.describe(w, t, at)?;
                if packed {
                    desc.align = 8;
                }
                Ok((
                    names
                        .get(i)
                        .and_then(Clone::clone)
                        .unwrap_or_else(|| format!("_{i}")),
                    desc,
                ))
            })
            .collect::<Result<_>>()?;
        Ok(self.product(name, fields))
    }

    fn variants(&mut self, w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Description> {
        let mut fields = vec![("tag".into(), self.describe(w, &Ty::name("i32"), at)?)];
        for ((name, types), names) in layout::variants(w, t, at)?
            .into_iter()
            .zip(&w.data[t.root()].field_names)
        {
            let payload = self.named_fields(
                w,
                &format!("{t}.{name}"),
                &types,
                at,
                names,
                layout::compact_cons(t) && name == "Cons",
            )?;
            if payload.bits != 0 {
                fields.push((name, payload));
            }
        }
        Ok(self.product(&t.to_string(), fields))
    }

    fn managed(&mut self, w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Description> {
        // Register the pointer before descending into recursive payloads.
        let name = escaped(&format!("{t}.storage"));
        let storage = self.node(format!(
            r#"!DICompositeType(tag: DW_TAG_structure_type, name: "{name}", flags: DIFlagFwdDecl)"#
        ));
        let ptr = self.pointer(Some(storage));
        self.types.insert(t.clone(), ptr);
        // Non-regular recursion can generate an unbounded sequence of
        // distinct pointees. Keep a named forward declaration at such an
        // edge. Regular cycles already resolve to the registered pointer.
        if self
            .expanding
            .iter()
            .any(|outer| outer.root() == t.root() && !outer.contains(t))
        {
            return Ok(ptr);
        }
        self.expanding.push(t.clone());
        let word = self.describe(w, &Ty::name("u64"), at)?;
        let mut fields = vec![
            ("count".into(), word),
            ("capacityOrLink".into(), word),
            ("visit".into(), self.pointer(None)),
        ];
        if matches!(t.root(), "Array" | "Text") {
            let byte = Ty::name("u8");
            let elem = if t.root() == "Text" {
                &byte
            } else {
                array::element(t, at)?
            };
            let item = self.describe(w, elem, at)?;
            fields.push(("length".into(), word));
            if item.bits > 0 {
                fields.push(("data".into(), self.array(item, None, 0)));
            }
        } else {
            // The payload is stored directly after the three header words,
            // with unaligned accesses even when it contains a wide vector.
            let mut payload = if t.root() == "Async.Shared" {
                // Async.create stores a lock word followed by the state,
                // with the tuple's internal padding and no union tag.
                let value = self.describe(w, t.parts().1[0], at)?;
                self.product(
                    &format!("{t}.state"),
                    vec![("lock".into(), word), ("value".into(), value)],
                )
            } else {
                self.variants(w, t, at)?
            };
            payload.align = 8;
            fields.push(("payload".into(), payload));
        }
        self.expanding.pop();
        self.complete(storage, &name, fields);
        Ok(ptr)
    }

    fn product(&mut self, name: &str, fields: Vec<(String, Description)>) -> Description {
        let name = escaped(name);
        let id = self.nodes.len();
        self.complete(id, &name, fields)
    }

    fn complete(
        &mut self,
        id: usize,
        name: &str,
        fields: Vec<(String, Description)>,
    ) -> Description {
        if id == self.nodes.len() {
            self.node(format!(r#"!DICompositeType(tag: DW_TAG_structure_type, name: "{name}", flags: DIFlagFwdDecl)"#));
        }
        let mut bits = 0usize;
        let mut align = 8;
        let mut members = vec![];
        for (field, ty) in fields {
            let offset = bits.next_multiple_of(ty.align);
            let member = self.node(format!(r#"!DIDerivedType(tag: DW_TAG_member, name: "{}", scope: !{id}, baseType: !{}, size: {}, align: {}, offset: {offset})"#,
                escaped(&field),ty.id,ty.bits,ty.align));
            members.push(format!("!{member}"));
            align = align.max(ty.align);
            bits = offset + ty.bits;
        }
        bits = bits.next_multiple_of(align);
        self.nodes[id] = format!(
            r#"distinct !DICompositeType(tag: DW_TAG_structure_type, name: "{name}", size: {bits}, align: {align}, elements: !{{{}}})"#,
            members.join(", ")
        );
        Description { id, bits, align }
    }
}
