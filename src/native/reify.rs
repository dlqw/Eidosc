//! The Rust reference backend uses typed stacks for postorder conversion.
//! Jobs borrow the source until all children of the destination are ready.
//! This also handles recursion through tuples, arrays and other declarations.
use super::*;

pub(super) struct Job {
    from: Ty,
    to: Ty,
    name: String,
    at: usize,
    layouts: Map<Ty, Vec<Ty>>,
}

#[derive(Default)]
struct Plan {
    ids: Map<(Ty, Ty), usize>,
    jobs: Vec<(Ty, Ty, usize)>,
}

#[derive(Default)]
struct Branch {
    enter: String,
    exit: String,
}

impl Native<'_> {
    pub(super) fn conversion(&mut self, from: &Ty, to: &Ty, at: usize) -> Result<String> {
        // Lambdas are emitted inline here. A generalized alias created
        // inside one has no separate emission job to install its tables.
        // Carry the source table through a renaming unless demand analysis
        // already supplied a narrower set of entries for this local.
        // An arrow at the root is itself a callable projection. It can
        // return a table after a prefix and is handled by function_entry.
        if !matches!(from, Ty::Fn(..) | Ty::Forall(..)) && !to.vars().is_empty() {
            for (a, z) in self.ir.instance_shape(self.w, from, to, at)?.arrows {
                if !z.vars().is_empty()
                    && !self.layouts.contains_key(&z)
                    && let Some(slots) = self.layouts.get(&a).cloned()
                {
                    self.layouts.insert(z, slots);
                }
            }
        }
        let pair = (
            crate::representation::physical(self.w, from, &self.layouts),
            crate::representation::physical(self.w, to, &self.layouts),
        );
        if let Some(key) = self.conversions.get(&pair) {
            return Ok(key.name.clone());
        }
        let name = format!("convert_{}", self.conversions.len());
        let vars = Ty::Tuple(vec![from.clone(), to.clone()]).vars();
        let layouts = self
            .layouts
            .iter()
            .filter(|(f, _)| !vars.is_disjoint(&f.vars()))
            .map(|(f, slots)| (f.clone(), slots.clone()))
            .collect();
        self.conversions.insert(
            pair,
            Job {
                from: from.clone(),
                to: to.clone(),
                at,
                name: name.clone(),
                layouts,
            },
        );
        Ok(name)
    }

    pub(super) fn emit_conversions(&mut self) -> Result<()> {
        let jobs = std::mem::take(&mut self.conversions);
        self.node_tags.propagate(
            self.w,
            jobs.iter()
                .map(|((a, z), job)| (a.clone(), z.clone(), job.at)),
        )?;
        for Job {
            from,
            to,
            at,
            name,
            layouts,
        } in jobs.into_values()
        {
            self.layouts = layouts;
            self.emit_conversion(&from, &to, &name, at)?;
        }
        Ok(())
    }

    fn emit_conversion(&mut self, from: &Ty, to: &Ty, name: &str, at: usize) -> Result<()> {
        let mut plan = Plan::default();
        plan.schedule(from, to);
        let mut cases = String::new();
        let mut kinds = String::new();
        let mut stacks = String::new();
        while let Some((a, z, id)) = plan.jobs.pop() {
            a.check_instantiation("value conversion", at)?;
            z.check_instantiation("value conversion", at)?;
            let src = self.rust_ty(&a);
            let dest = self.rust_ty(&z);
            let Branch { enter, exit } = plan.step(self, &a, &z, at)?;
            write!(kinds, "Start{id}(&'a {src}),End{id}(&'a {src}),").unwrap();
            write!(stacks, "let mut s{id}:Vec<{dest}>=Vec::new();").unwrap();
            write!(
                cases,
                "Step::Start{id}(x)=>{{work.push(Step::End{id}(x));{enter}}},\
                Step::End{id}(x)=>{{let result={exit};s{id}.push(result);}},"
            )
            .unwrap();
        }
        let src = self.rust_ty(from);
        let dest = self.rust_ty(to);
        writeln!(
            self.out,
            "fn {name}(input:&{src})->{dest}{{enum Step<'a>{{{kinds}}}
            {stacks}let mut work=vec![Step::Start0(input)];
            while let Some(job)=work.pop(){{match job{{{cases}}}}}
            s0.pop().unwrap()}}"
        )
        .unwrap();
        Ok(())
    }
}

impl Plan {
    fn schedule(&mut self, a: &Ty, z: &Ty) -> usize {
        let next = self.ids.len();
        *self.ids.entry((a.clone(), z.clone())).or_insert_with(|| {
            self.jobs.push((a.clone(), z.clone(), next));
            next
        })
    }
    fn field(&mut self, enter: &mut String, a: &Ty, z: &Ty, value: &str) -> String {
        if a == z {
            return format!("(*({value})).clone()");
        }
        let id = self.schedule(a, z);
        write!(enter, "work.push(Step::Start{id}({value}));").unwrap();
        format!("s{id}.pop().unwrap()")
    }
    fn step(&mut self, n: &mut Native<'_>, a: &Ty, z: &Ty, at: usize) -> Result<Branch> {
        let mut enter = String::new();
        let exit = if a == z {
            "(*x).clone()".into()
        } else if matches!(a, Ty::Var(_)) {
            "match *x {}".into()
        } else if matches!((a, z), (Ty::Forall(..), Ty::Forall(..))) {
            let slots = n.rank.slots(z).to_vec();
            n.rank.require(a, &slots, at)?;
            let source = n.rank.slots(a);
            tuple(slots.iter().map(|ty| {
                let index = source.binary_search(ty).expect("required slot");
                format!("x.{index}.clone()")
            }))
        } else if let Some(available) = n.layouts.get(a) {
            let item = |ty: &Ty| {
                available
                    .iter()
                    .position(|t| t == ty)
                    .map(|k| format!("x.{k}.clone()"))
                    .ok_or_else(|| Error::new("E600", at, format!("missing local entry {ty}")))
            };
            if let Some(slots) = z
                .adapter_fields()
                .or_else(|| n.layouts.get(z).map(Vec::as_slice))
            {
                tuple(slots.iter().map(item).collect::<Result<Vec<_>>>()?)
            } else {
                item(&crate::representation::entry(n.w, z, &n.layouts))?
            }
        } else if let (Ty::Tuple(xs), Ty::Tuple(ys)) = (a, z) {
            let mut fields = Vec::with_capacity(xs.len());
            for (k, (x, y)) in xs.iter().zip(ys).enumerate() {
                let input = if matches!(x, Ty::Forall(..)) {
                    format!("&x.{k}.0")
                } else {
                    format!("&x.{k}")
                };
                let value = self.field(&mut enter, x, y, &input);
                fields.push(n.tuple_field(y, value, at)?);
            }
            n.tuple_value(fields)
        } else if a.root() == "Array" && z.root() == "Array" {
            enter.push_str("for v in x.iter(){");
            let push = self.field(&mut enter, a.parts().1[0], z.parts().1[0], "v");
            enter.push('}');
            format!("Arc::new((0..x.len()).map(|_|{push}).collect())")
        } else if n.w.data.contains_key(a.root()) && a.root() == z.root() {
            return self.variants(n, a, z);
        } else {
            return Err(Error::new(
                "E600",
                at,
                format!("cannot instantiate {a} as {z}"),
            ));
        };
        Ok(Branch { enter, exit })
    }
    fn variants(&mut self, n: &mut Native<'_>, a: &Ty, z: &Ty) -> Result<Branch> {
        let d = &n.w.data[a.root()];
        let place = if d.recursive { "&**x" } else { "x" };
        let mut enter = format!("match {place}{{");
        let mut exit = enter.clone();
        let from = FieldLayout::new(d, a);
        let to = FieldLayout::new(d, z);
        let key = crate::representation::physical(n.w, a, &n.layouts);
        let mut any = false;
        for (index, (tag, fields)) in d.variants.iter().enumerate() {
            if d.recursive && !fields.is_empty() && !n.node_tags.contains(&key, index) {
                continue;
            }
            any = true;
            let source = from.fields(n.w, fields);
            let target = to.fields(n.w, fields);
            let names = (0..fields.len())
                .map(|k| format!("field{k}"))
                .collect::<Vec<_>>();
            let pattern = variant(n.variant(a, tag).0, &names);
            write!(enter, "{pattern}=>{{").unwrap();
            let values = source
                .iter()
                .zip(&target)
                .zip(names)
                .map(|((x, y), v)| self.field(&mut enter, x, y, &v))
                .collect::<Vec<_>>();
            enter.push_str("},");
            let mut result = variant(n.variant(z, tag).0, &values);
            if d.recursive {
                result = format!("Shared::new({result})");
            }
            write!(exit, "{pattern}=>{result},").unwrap();
        }
        if !any {
            enter.push_str("_=>match **x {},");
            exit.push_str("_=>match **x {},");
        }
        enter.push('}');
        exit.push('}');
        Ok(Branch { enter, exit })
    }
}
fn variant(tag: String, values: &[String]) -> String {
    if tag == "None" {
        tag
    } else {
        format!("{tag}({})", values.join(","))
    }
}
