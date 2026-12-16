use super::*;
impl Checker<'_> {
    pub(super) fn pattern(
        &mut self,
        p: &mut Pat,
        t: &Ty,
        scope: &mut Scope,
        at: usize,
        seen: &mut Set<String>,
    ) -> Result<()> {
        match p {
            Pat::Bind(n) if n != "_" => {
                if !seen.insert(n.clone()) {
                    return Err(Error::new("E103", at, format!("duplicate binding {n}")));
                }
                if let std::borrow::Cow::Owned(key) = self.local_key(n) {
                    *n = key
                }
                scope.locals.insert(n.clone(), Local::mono(t.clone()));
            }
            Pat::Bind(_) => {}
            Pat::Lit(x) => {
                let lit = self.literal(x, at);
                self.w.solver.unify(t, &lit, at)?
            }
            Pat::Tuple(xs) => {
                let fields = match self.w.solver.resolve(t) {
                    // A declared tuple may contain a universal component.
                    // No fresh monotype can stand for that component.
                    Ty::Tuple(fields) if fields.len() == xs.len() => fields,
                    _ => {
                        let fields = xs.iter().map(|_| self.w.solver.fresh()).collect::<Vec<_>>();
                        self.w.solver.unify(t, &Ty::Tuple(fields.clone()), at)?;
                        fields
                    }
                };
                for (p, ft) in xs.iter_mut().zip(&fields) {
                    self.pattern(p, ft, scope, at, seen)?
                }
            }
            Pat::Tag(tag, xs) => {
                let ctor = self.lookup(tag, &Scope::default(), at, None)?;
                if !matches!(self.w.names[tag].origin, Origin::Constructor(_))
                    || self.w.names[tag].arity != xs.len()
                {
                    return Err(Error::new(
                        "E101",
                        at,
                        format!("invalid constructor pattern {tag}"),
                    ));
                }
                let (fields, result) = ctor.split(xs.len());
                self.w.solver.unify(t, &result, at)?;
                for (p, ft) in xs.iter_mut().zip(&fields) {
                    self.pattern(p, ft, scope, at, seen)?
                }
            }
        }
        Ok(())
    }
    pub(super) fn coverage(&mut self, arms: &[Arm], params: &[Ty], at: usize) -> Result<()> {
        let types = params
            .iter()
            .map(|t| self.w.solver.resolve(t))
            .collect::<Vec<_>>();
        let mut matrix = vec![];
        for arm in arms {
            if self.w.uncovered(&matrix, &arm.args, &types).is_none() {
                self.w
                    .warnings
                    .push(Error::new("W103", arm.body.at, "unreachable branch"));
            } else if arm.guard.is_none() {
                matrix.push(arm.args.clone());
            }
        }
        let any = vec![wildcard(); types.len()];
        if let Some(mut witness) = self.w.uncovered(&matrix, &any, &types) {
            let pattern = if witness.len() == 1 {
                witness.remove(0)
            } else {
                Pat::Tuple(witness)
            };
            return Err(Error::new("E102", at, format!("missing pattern {pattern}")));
        }
        Ok(())
    }
}

fn wildcard() -> Pat {
    Pat::Bind("_".into())
}

struct Case {
    head: Pat,
    fields: Vec<Ty>,
}

impl Case {
    fn literal(s: &str) -> Self {
        Self {
            head: Pat::Lit(s.into()),
            fields: vec![],
        }
    }

    fn specialize(&self, row: &[Pat]) -> Option<Vec<Pat>> {
        let mut result = match (&row[0], &self.head) {
            (Pat::Bind(_), _) => vec![wildcard(); self.fields.len()],
            (Pat::Lit(x), Pat::Lit(y)) if x == y => vec![],
            (Pat::Tag(n, xs), Pat::Tag(tag, _)) if n == tag => xs.clone(),
            (Pat::Tuple(xs), Pat::Tuple(_)) => xs.clone(),
            _ => return None,
        };
        result.extend_from_slice(&row[1..]);
        Some(result)
    }

    fn rebuild(self, mut witness: Vec<Pat>) -> Vec<Pat> {
        let mut tail = witness.split_off(self.fields.len());
        let head = match self.head {
            Pat::Tag(n, _) => Pat::Tag(n, witness),
            Pat::Tuple(_) => Pat::Tuple(witness),
            p => p,
        };
        tail.insert(0, head);
        tail
    }
}

impl World {
    // Return a witness inside the query that the earlier unguarded rows
    // do not cover. An all-wildcard query checks totality with the same rule.
    fn uncovered(&self, rows: &[Vec<Pat>], query: &[Pat], types: &[Ty]) -> Option<Vec<Pat>> {
        if rows.is_empty() {
            return Some(query.to_vec());
        }
        if rows
            .iter()
            .any(|r| r.iter().all(|p| matches!(p, Pat::Bind(_))))
        {
            return None;
        }
        // Never expand a recursive type if no prior row examines it.
        let skip = (0..query.len())
            .take_while(|&i| rows.iter().all(|r| matches!(r[i], Pat::Bind(_))))
            .count();
        if skip > 0 {
            let tail = rows.iter().map(|r| r[skip..].to_vec()).collect::<Vec<_>>();
            let rest = crate::recurse(|| self.uncovered(&tail, &query[skip..], &types[skip..]))?;
            let mut result = query[..skip].to_vec();
            result.extend(rest);
            return Some(result);
        }
        for case in self.cases(&types[0], &query[0]) {
            let Some(candidate) = case.specialize(query) else {
                continue;
            };
            let matrix = rows
                .iter()
                .filter_map(|row| case.specialize(row))
                .collect::<Vec<_>>();
            let mut next = case.fields.clone();
            next.extend_from_slice(&types[1..]);
            if let Some(witness) = crate::recurse(|| self.uncovered(&matrix, &candidate, &next)) {
                return Some(case.rebuild(witness));
            }
        }
        None
    }

    fn cases(&self, t: &Ty, query: &Pat) -> Vec<Case> {
        if let Pat::Lit(s) = query {
            return vec![Case::literal(s)];
        }
        if let Some(data) = self.data.get(t.root()) {
            let params = data
                .params
                .iter()
                .map(Ty::name)
                .zip(t.parts().1.into_iter().cloned())
                .collect::<Subst>();
            data.variants
                .iter()
                .map(|(tag, ts)| Case {
                    head: Pat::Tag(format!("{}{tag}", data.head.module), vec![]),
                    fields: ts.iter().map(|x| x.substitute(&params)).collect(),
                })
                .collect()
        } else if let Ty::Tuple(fields) = t {
            vec![Case {
                head: Pat::Tuple(vec![]),
                fields: fields.clone(),
            }]
        } else if t.root() == "bool" {
            vec![Case::literal("true"), Case::literal("false")]
        } else {
            // Only a binding covers the complement of a finite literal set.
            vec![Case {
                head: wildcard(),
                fields: vec![],
            }]
        }
    }
}
