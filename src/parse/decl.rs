use super::*;
impl Parser<'_> {
    pub(super) fn declarations(&mut self, program: &mut Program, module: &str) -> Result<()> {
        while !self.peek().is_empty()
            && (self.peek() != "}" || module.is_empty() || self.index.is_some() && self.depth == 0)
        {
            let start = self.pos;
            if let Err(error) = self.item(program, module) {
                let Some(index) = &mut self.index else {
                    return Err(error);
                };
                index.errors.push(error);
                self.recover_declaration(start);
            }
        }
        Ok(())
    }
    fn item(&mut self, program: &mut Program, module: &str) -> Result<()> {
        let mut attrs = Attrs::new();
        while self.eat("@") {
            let name = self.id()?;
            let params = if self.eat("(") {
                if matches!(name.as_str(), "utf8z" | "utf16z") {
                    if !valid_text_literal(self.peek()) {
                        return self.err("E001", "expected a string literal");
                    }
                    let literal = self.take().to_owned();
                    self.expect(")")?;
                    vec![literal]
                } else if matches!(name.as_str(), "storage" | "vtable" | "workspace") {
                    self.list(")", |p| {
                        if !p.peek().starts_with(|c: char| c.is_ascii_digit()) {
                            return p.err("E001", "expected a decimal attribute argument");
                        }
                        Ok(p.take().to_owned())
                    })?
                } else {
                    self.list(")", Self::path)?
                }
            } else {
                vec![]
            };
            if attrs.insert(name, params).is_some() {
                return self.err("E001", "duplicate attribute");
            }
        }
        let public = self.eat("pub");
        let at = self.at();
        let address = ["storage", "linkAddress", "utf8z", "utf16z"]
            .iter()
            .any(|key| attrs.contains_key(*key));
        if (attrs.contains_key("vtable")
            || attrs.contains_key("byRef")
            || attrs.contains_key("indirect"))
            && (public || self.peek() != "extern")
        {
            return self.err(
                "E401",
                "vtable, indirect and byRef require a private extern declaration",
            );
        }
        if (address || attrs.contains_key("host")) && matches!(self.peek(), "impl" | "extern") {
            return self.err(
                "E401",
                "a native storage or host declaration cannot be extern or impl",
            );
        }
        if self.eat("impl") {
            return self.implementation(program, module, at);
        }
        let foreign = self.eat("extern");
        if foreign {
            self.expect("\"C\"")?
        }
        let name_at = self.at();
        let head = Header {
            source: None,
            at,
            name: self.id()?,
            module: module.into(),
            public,
            attrs,
        };
        let kind = match (self.next(), self.tokens.get(self.pos + 2).map(|t| t.text)) {
            ("module", _) => 2,
            ("protocol", _) => 11,
            ("union", _) | ("opaque", Some("union")) => 10,
            _ => 12,
        };
        if foreign || address {
            self.expect(if address { "::" } else { ":" })?;
            self.declaration(head.at, module, &head.name, kind, public);
            let sig = Some(self.signature_at(head.at)?);
            self.expect(";")?;
            program.functions.push(Function {
                head,
                sig,
                requires: vec![],
                body: Body::Foreign,
            });
            return Ok(());
        }
        self.expect("::")?;
        if head.has("host")
            && matches!(
                self.peek(),
                "macro" | "module" | "union" | "opaque" | "protocol"
            )
        {
            return self.err("E401", "host requires a function");
        }
        self.declaration(head.at, module, &head.name, kind, public);
        let opaque = self.eat("opaque");
        if opaque && self.peek() != "union" {
            return self.err("E001", "opaque requires a union declaration");
        }
        if matches!(self.peek(), "module" | "union" | "protocol") && !upper(&head.name) {
            return Err(Error::new(
                "E001",
                head.at,
                format!("{} names must start with an uppercase letter", self.peek()),
            ));
        }
        if self.eat("module") {
            self.module_item(program, head)?;
        } else if self.eat("union") {
            self.union_item(program, head, opaque)?;
        } else if self.eat("protocol") {
            self.protocol_item(program, head)?;
        } else {
            program.functions.push(self.function(head, name_at)?)
        }
        Ok(())
    }
    fn implementation(&mut self, program: &mut Program, module: &str, at: usize) -> Result<()> {
        let (class, target) = self.constraint()?;
        let requires = self.requires()?;
        self.expect("{")?;
        let mut methods = vec![];
        while !self.eat("}") {
            let name_at = self.at();
            let head = Header {
                at: name_at,
                name: self.id()?,
                module: module.into(),
                ..Header::default()
            };
            self.expect("::")?;
            if self.peek() == "macro" {
                return self.err("E001", "an instance method must be a function");
            }
            methods.push(self.function(head, name_at)?)
        }
        program.instances.push(Instance {
            module: module.into(),
            at,
            class,
            target,
            requires,
            methods,
        });
        Ok(())
    }

    fn module_item(&mut self, program: &mut Program, head: Header) -> Result<()> {
        self.expect("{")?;
        let inner = format!("{}.", head.path());
        if program.modules.insert(inner.clone(), head.at).is_some() {
            return Err(Error::new(
                "E302",
                head.at,
                format!("duplicate module {}", head.path()),
            ));
        }
        let from = self.at();
        let result = self.nested(|p| p.declarations(program, &inner));
        let end = self.at();
        if let Some(index) = &mut self.index {
            index.modules.push((from..end, inner))
        }
        result?;
        self.expect("}")
    }

    fn union_item(&mut self, program: &mut Program, head: Header, opaque: bool) -> Result<()> {
        let params = if self.eat("(") {
            self.list(")", Self::id)?
        } else {
            vec![]
        };
        self.expect("{")?;
        let mut field_positions = vec![];
        let mut field_names = vec![];
        let variants = self.list("}", |p| {
            let at = p.at();
            let n = p.id()?;
            p.declaration(at, &head.module, &n, 22, head.public && !opaque);
            if !upper(&n) {
                return p.err("E001", "constructors start with uppercase letters");
            }
            let mut positions = vec![];
            let mut names = vec![];
            let mut seen = std::collections::BTreeSet::new();
            let fields = if p.eat("(") {
                p.list(")", |p| {
                    positions.push(p.at());
                    let name = if p.next() == ":" {
                        let name = p.id()?;
                        if upper(&name) || !identifier(&name) {
                            return Err(Error::new(
                                "E001",
                                *positions.last().unwrap(),
                                "invalid or duplicate field name",
                            ));
                        }
                        p.expect(":")?;
                        Some(name)
                    } else {
                        None
                    };
                    if !seen.insert(
                        name.clone()
                            .unwrap_or_else(|| format!("field{}", names.len())),
                    ) {
                        return Err(Error::new(
                            "E001",
                            *positions.last().unwrap(),
                            "duplicate field name",
                        ));
                    }
                    names.push(name);
                    p.ty()
                })?
            } else {
                vec![]
            };
            field_positions.push(positions);
            field_names.push(names);
            Ok((n, fields))
        })?;
        if variants.is_empty() {
            return self.err("E001", "empty union");
        }
        program.data.push(Data {
            head,
            recursive: false,
            opaque,
            params,
            variants,
            field_names,
            field_positions,
        });
        Ok(())
    }

    fn protocol_item(&mut self, program: &mut Program, head: Header) -> Result<()> {
        self.expect("(")?;
        let param = self.id()?;
        self.expect(":")?;
        let kind = self.kind()?;
        self.expect(")")?;
        self.expect("{")?;
        let mut methods = std::collections::BTreeMap::new();
        while !self.eat("}") {
            let at = self.at();
            let n = self.id()?;
            self.declaration(at, &head.module, &n, 6, head.public);
            self.expect(":")?;
            let method = Method {
                signature: self.signature_at(at)?,
                requires: self.requires()?,
            };
            if methods.insert(n, method).is_some() {
                return self.err("E302", "duplicate method");
            }
            self.expect(";")?
        }
        program.protocols.push(Protocol {
            head,
            param,
            kind,
            methods,
        });
        Ok(())
    }
    fn kind(&mut self) -> Result<crate::kind::Kind> {
        use crate::kind::Kind;
        let left = if self.eat("(") {
            let inner = self.nested(Self::kind)?;
            self.expect(")")?;
            inner
        } else if self.eat("Row") {
            Kind::Row
        } else if self.eat("Nat") {
            Kind::Nat
        } else {
            self.expect("Type")?;
            Kind::Type
        };
        if self.eat("->") {
            Ok(left.arrow(self.nested(Self::kind)?))
        } else {
            Ok(left)
        }
    }
    fn constraint(&mut self) -> Result<Bound> {
        let class = self.type_path()?;
        self.expect("(")?;
        let t = self.ty()?;
        self.expect(")")?;
        Ok((class, t))
    }
    fn requires(&mut self) -> Result<Vec<Bound>> {
        let mut bounds = vec![];
        if self.eat("where") {
            loop {
                bounds.push(self.constraint()?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        Ok(bounds)
    }
    fn function(&mut self, head: Header, name_at: usize) -> Result<Function> {
        let is_macro = self.eat("macro");
        let ordinary = self.peek() == "(" && {
            let mut i = self.pos + 1;
            while self.tokens.get(i).is_some_and(|t| {
                t.text == ","
                    || t.text
                        .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            }) {
                i += 1
            }
            self.tokens.get(i).is_some_and(|t| t.text == ")")
                && self
                    .tokens
                    .get(i + 1)
                    .is_some_and(|t| matches!(t.text, "{" | "=>"))
        };
        let (sig, requires, arms) = if ordinary {
            let start = self.pos;
            let args = self.formals()?;
            let from = self.at();
            let body = if self.eat("=>") {
                let x = self.expr()?;
                self.expect(";")?;
                x
            } else {
                self.block()?
            };
            self.scope(start, &args, from);
            (
                None,
                vec![],
                vec![Arm {
                    args,
                    guard: None,
                    body,
                }],
            )
        } else if self.eat("match") {
            (None, vec![], self.arms()?)
        } else {
            let sig = self.signature_at(head.at)?;
            let requires = self.requires()?;
            (Some(sig), requires, self.arms()?)
        };
        if head.public && sig.is_none() {
            return Err(Error::new(
                "E003",
                name_at,
                "public functions require arrow signatures",
            ));
        }
        let body = if is_macro {
            Body::Macro(arms)
        } else {
            Body::Arms(arms)
        };
        Ok(Function {
            head,
            sig,
            requires,
            body,
        })
    }
}
