use super::*;
use crate::CheckedProgram;

fn rejected(source: &str, edit: impl FnOnce(&mut FunctionIr)) {
    let CheckedProgram(w, mut m) = CheckedProgram::analyze(source).unwrap();
    edit(m.bodies.get_mut("main").unwrap());
    assert_eq!(
        verify::verify(&m.bodies["main"], &w, &m).unwrap_err().code,
        "E610"
    );
}

#[test]
fn equality_rechecks_the_concrete_operand_after_specialization() {
    let CheckedProgram(w, m) = CheckedProgram::analyze("same :: (x,y) => x == y;").unwrap();
    let body = &m.bodies["same"];
    let param = &body.types[body.blocks[0].params[0]];
    for (concrete, valid) in [
        (Ty::name("i32"), true),
        (Ty::unit().arrow(Ty::pure(), Ty::unit()), false),
        (
            Ty::name("Simd").app(Ty::name("i32")).app(Ty::name("4")),
            false,
        ),
    ] {
        let mut solver = w.solver.isolated();
        solver.unify(param, &concrete, 0).unwrap();
        let checked = verify::verify_in(body, &w, &m, Some(&solver));
        assert_eq!(checked.is_ok(), valid, "{concrete}: {checked:?}");
    }
}

#[test]
fn transfer_proof_detects_double_moves_and_leaks() {
    let twice = "main :: () { x := Cons(1,Nil); (x,x) }";
    rejected(twice, |f| {
        let pair = f.blocks[0].code.last_mut().unwrap();
        assert!(matches!(pair.args[0], Operand::Dup(_)));
        pair.args[0] = Operand::Take(pair.args[0].reg());
    });
    rejected(twice, |f| {
        let pair = f.blocks[0].code.last_mut().unwrap();
        pair.args[1] = Operand::Dup(pair.args[1].reg());
    });
}

#[test]
fn joins_require_equal_ownership_and_typed_parameters() {
    let src = "main :: () { xs := [1]; (Some(2) orelse len(xs)) + 1 }";
    rejected(src, |f| {
        let End::Branch(_, _, yes, _) = &mut f.blocks[0].end else {
            panic!()
        };
        assert!(!yes.drops.is_empty());
        yes.drops.clear();
    });
    rejected(src, |f| {
        let p = f
            .blocks
            .iter()
            .skip(1)
            .find_map(|b| b.params.first())
            .unwrap();
        f.types[*p] = Ty::name("bool");
    });
    rejected(src, |f| {
        let End::Branch(_, _, yes, no) = &mut f.blocks[0].end else {
            panic!()
        };
        std::mem::swap(yes, no);
    });
}

#[test]
fn projection_requires_the_correct_variant() {
    rejected("main :: () => Some(42) orelse 0;", |f| {
        let End::Branch(Test::Tag(n), _, _, _) = &mut f.blocks[0].end else {
            panic!()
        };
        *n = "None".into();
    })
}

#[test]
fn method_evidence_must_match_the_selected_instance() {
    let source = "unrelated :: i32 -> i32 -> i32 { (x,y) => x+y }
                  main :: (f) => map(f, Some(1));";
    for wrong in [
        Evidence::Ordinary,
        Evidence::Static("#map_array".into()),
        Evidence::Static("unrelated".into()),
        Evidence::Dynamic("Functor".into()),
        Evidence::Parameter("Functor".into()),
    ] {
        rejected(source, |f| {
            let call = f
                .blocks
                .iter_mut()
                .flat_map(|b| &mut b.code)
                .find_map(|i| match &mut i.op {
                    Op::Direct(c) if c.name == "map" => Some(c),
                    _ => None,
                })
                .unwrap();
            call.evidence = wrong;
        });
    }
}

#[test]
fn reuse_cannot_cross_a_call() {
    let src = "bump :: match { (Cons(x,xs)) => Cons(trace(x),xs), (Nil) => Nil }";
    let p = CheckedProgram::analyze(src).unwrap();
    let ops = p.1.bodies["bump"].blocks.iter().flat_map(|b| &b.code);
    assert!(
        ops.filter(|i| matches!(&i.op,Op::Construct{tag,..} if tag=="Cons"))
            .all(|i| matches!(i.op, Op::Construct { reuse: None, .. }))
    )
}

#[test]
fn malformed_constructor_reaches_verification_before_reuse() {
    let CheckedProgram(w, mut module) = CheckedProgram::analyze("main :: () => Some(1);").unwrap();
    let body = module.bodies.get_mut("main").unwrap();
    let reg = body.blocks[0]
        .code
        .iter()
        .find(|i| matches!(i.op, Op::Construct { .. }))
        .unwrap()
        .dst;
    body.types[reg] = Ty::name("i32");
    ownership::schedule(body, &w, true).unwrap();
    assert_eq!(
        verify::verify(&module.bodies["main"], &w, &module)
            .unwrap_err()
            .code,
        "E610"
    );
}

#[test]
fn packed_dictionary_requires_the_declared_receiver_order_effects_and_instances() {
    let src = r#"
        P :: protocol(a: Type) { first: a -> i32; second: a ->{IO} i32; }
        impl P(i32) { first :: (x)=>x; second :: (x)=>trace(x); }
        impl P(bool) { first :: (_)=>0; second :: (_)=>trace(1); }
        main :: () => @pack(P,7);
    "#;
    for change in 0..6 {
        rejected(src, |body| {
            let table = body
                .blocks
                .iter_mut()
                .flat_map(|b| &mut b.code)
                .find_map(|i| match &mut i.op {
                    Op::Pack(t) => Some(t),
                    _ => None,
                })
                .unwrap();
            match change {
                0 => table.class = "Other".into(),
                1 => {
                    table.slots.pop();
                }
                2 => table.slots.swap(0, 1),
                3 => table.slots[1].signature = table.slots[0].signature.clone(),
                4 => table.slots[0].evidence = Evidence::Parameter("P".into()),
                _ => table.slots[0].evidence = Evidence::Static("#1:first".into()),
            }
        });
    }
}

#[test]
fn empty_protocol_still_requires_instance_evidence_for_a_concrete_receiver() {
    let src = "Flag :: protocol(a:Type) {} impl Flag(i32) {} main :: () => @pack(Flag,1);";
    rejected(src, |body| {
        let input = body
            .blocks
            .iter()
            .flat_map(|b| &b.code)
            .find(|i| matches!(i.op, Op::Pack(_)))
            .unwrap()
            .args[0]
            .reg();
        let literal = body
            .blocks
            .iter_mut()
            .flat_map(|b| &mut b.code)
            .find(|i| i.dst == input)
            .unwrap();
        literal.op = Op::Literal("true".into());
        body.types[input] = Ty::name("bool");
    });
}

#[test]
fn effects_are_rechecked_after_call_elimination() {
    for src in [
        "main :: () => trace(1);",
        "main :: () { f := get([trace],0) orelse trace; f(42) }",
        "main :: () { xs:=[1,2]; f:=x=>trace(x+len(xs)); f(1) }",
    ] {
        rejected(src, |body| {
            body.signature = Ty::unit().arrow(Ty::pure(), Ty::name("i32"));
        });
    }
    rejected("main :: (x,y) => x+y;", |body| {
        let Ty::Fn(_, fx, _) = &mut body.signature else {
            panic!()
        };
        **fx = Ty::name("!IO");
    });
}

#[test]
fn malformed_literals_patterns_and_operations_are_rejected_before_emission() {
    for bad in ["--1", "-+1", "+-1", "++1", "--0", "+1", "-"] {
        rejected("main :: () -> i257 { () => 1 }", |body| {
            body.blocks[0].code[0].op = Op::Literal(bad.into());
        });
    }
    for bad in ["2147483648", "false", "2.0", "1 2", "NaN", "+1"] {
        rejected("main :: () => 1;", |body| {
            body.blocks[0].code[0].op = Op::Literal(bad.into());
        });
    }
    rejected(r#"main :: () => "abc";"#, |body| {
        body.blocks[0].code[0].op = Op::Literal(r#""unclosed"#.into());
    });
    rejected("main :: () => (match { (1)=>42, (_)=>0 }(2));", |body| {
        let End::Branch(test, ..) = &mut body.blocks[0].end else {
            panic!()
        };
        *test = Test::Literal("true".into());
    });
    rejected("main :: () => 1+2;", |body| {
        body.blocks[0].code.last_mut().unwrap().op = Op::Binary("unsupported".into());
    });
    rejected("main :: () => true==false;", |body| {
        body.blocks[0].code.last_mut().unwrap().op = Op::Binary("+".into());
    });
}

#[test]
fn fail_requires_an_exhaustive_decision_tree() {
    for source in [
        "main :: () => match { (true) => 1, (false) => 2 }(true);",
        "main :: () => match { (Some(true)) => 1, (None) => 0, (Some(false)) => 2 }(Some(true));",
        "main :: () => match { (Some(x)) if (x) => 3, (Some(true)) => 1, (None) => 0, (Some(false)) => 2 }(Some(true));",
        "main :: () => match { (true, _) => 1, (_, true) => 2, (false, false) => 0 }(true, false);",
    ] {
        rejected(source, |f| {
            let literal = f
                .blocks
                .iter_mut()
                .find_map(|b| match &mut b.end {
                    End::Branch(Test::Literal(s), ..) if s == "false" => Some(s),
                    _ => None,
                })
                .unwrap();
            *literal = "true".into();
        });
    }
}

#[test]
fn different_fields_cannot_share_exhaustiveness_evidence() {
    let src = "main :: () => match { ((true, _)) => 1, ((false, _)) => 0 }((true, false));";
    rejected(src, |f| {
        let mut projections = f
            .blocks
            .iter_mut()
            .flat_map(|b| &mut b.code)
            .filter_map(|i| match &mut i.op {
                Op::Project(None, field) => Some(field),
                _ => None,
            });
        *projections.nth(1).unwrap() = 1;
    });
}

#[test]
fn a_call_invalidates_a_pending_cell_even_if_its_tag_is_known() {
    let src =
        "main :: List(i32) ->{IO} List(i32) { (Cons(x,xs)) => Cons(trace(x),xs), (Nil) => Nil }";
    rejected(src, |f| {
        let parent = f.blocks[0].params[0];
        let mut changed = false;
        for inst in f.blocks.iter_mut().flat_map(|b| &mut b.code) {
            match &mut inst.op {
                Op::Project(..) => inst.args[0] = Operand::Dup(parent),
                Op::Construct { tag, reuse } if tag == "Cons" => {
                    assert!(reuse.is_none());
                    *reuse = Some(Operand::Take(parent));
                    changed = true;
                }
                _ => {}
            }
        }
        assert!(changed);
    });
}

#[test]
fn method_constraints_are_revalidated_on_calls_and_dictionary_construction() {
    let declarations = r#"
        Metric :: protocol(t:Type) { measure:t->i32; }
        Value :: protocol(t:Type) { value:t->i32 where Metric(t); }
        impl Value(i32) { value :: (x) => x; }
        impl Metric(i32) { measure :: (x) => x; }
    "#;
    for expr in ["value(41)", "@pack(Value,41)"] {
        let src = format!("{declarations} main :: () => {expr};");
        let CheckedProgram(mut w, m) = CheckedProgram::analyze(&src).unwrap();
        w.instances.retain(|instance| instance.class != "Metric");
        let err = verify::verify(&m.bodies["main"], &w, &m).unwrap_err();
        assert_eq!(err.code, "E610");
        assert!(err.message.contains("Metric(i32)"), "{err:?}");
    }
}
