//! Executable reference for section 2 of language.md.
//! The input is one typed application spine. Type checking has already
//! matched the arguments. Only the pure / IO fragment is modeled here.
//! Run with rustc --edition 2024 --test design/application.rs.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Pure,
    Io,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidEntry,
    EarlyBodyEffect { arrow: usize },
    ExtraArgument { argument: usize },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    EvaluateCallee,
    EvaluateArgument(usize),
    EnterDirect { arity: usize },
    ApplyUnary,
    Capture { supplied: usize, missing: usize },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Plan<'a> {
    pub steps: Vec<Step>,
    pub effect: Effect,
    pub remaining_arrows: &'a [Effect],
    pub known_remaining_arity: Option<usize>,
}

/// Indices in steps and diagnostics are one-based source positions.
/// A known group ends at its body. A function returned from that body
/// is opaque unless later optimization discovers its implementation.
pub fn plan<'a>(
    arrows: &'a [Effect],
    known_arity: Option<usize>,
    callee_effect: Effect,
    arguments: &[Effect],
) -> Result<Plan<'a>, Error> {
    use Effect::*;
    use Step::*;

    if let Some(n) = known_arity {
        if n == 0 || n > arrows.len() {
            return Err(Error::InvalidEntry);
        }
        if let Some(i) = arrows[..n - 1].iter().position(|&e| e != Pure) {
            return Err(Error::EarlyBodyEffect { arrow: i + 1 });
        }
    }
    let count = arguments.len();
    if count > arrows.len() {
        return Err(Error::ExtraArgument {
            argument: arrows.len() + 1,
        });
    }

    let mut steps = vec![EvaluateCallee];
    let mut remaining = known_arity;
    for i in 1..=count {
        steps.push(EvaluateArgument(i));
        match remaining {
            Some(1) => {
                steps.push(EnterDirect { arity: i });
                remaining = None;
            }
            Some(n) => remaining = Some(n - 1),
            None => steps.push(ApplyUnary),
        }
    }
    if let Some(missing) = remaining.filter(|_| count != 0) {
        steps.push(Capture {
            supplied: count,
            missing,
        });
    }

    let effect = if callee_effect == Io || arguments.contains(&Io) || arrows[..count].contains(&Io)
    {
        Io
    } else {
        Pure
    };
    Ok(Plan {
        steps,
        effect,
        remaining_arrows: &arrows[count..],
        known_remaining_arity: remaining,
    })
}

#[cfg(test)]
mod tests {
    use super::{Effect::*, Error::*, Step::*, *};

    #[test]
    fn a_name_is_a_value() {
        let p = plan(&[Pure, Io], Some(2), Pure, &[]).unwrap();
        assert_eq!(p.steps, [EvaluateCallee]);
        assert_eq!(p.effect, Pure);
        assert_eq!(p.known_remaining_arity, Some(2));
        assert_eq!(p.remaining_arrows, [Pure, Io]);
    }

    #[test]
    fn partial_application_defers_matching_and_body_effects() {
        let p = plan(&[Pure, Io], Some(2), Pure, &[Pure]).unwrap();
        assert_eq!(
            p.steps,
            [
                EvaluateCallee,
                EvaluateArgument(1),
                Capture {
                    supplied: 1,
                    missing: 1
                },
            ]
        );
        assert_eq!(p.effect, Pure);
        assert_eq!(p.remaining_arrows, [Io]);
        assert_eq!(p.known_remaining_arity, Some(1));
        let q = plan(p.remaining_arrows, p.known_remaining_arity, Pure, &[Pure]).unwrap();
        assert_eq!(q.effect, Io);
        assert_eq!(
            q.steps,
            [
                EvaluateCallee,
                EvaluateArgument(1),
                EnterDirect { arity: 1 }
            ]
        );
    }

    #[test]
    fn callee_and_argument_effects_are_immediate() {
        for (callee, arg) in [(Io, Pure), (Pure, Io)] {
            let p = plan(&[Pure, Pure], Some(2), callee, &[arg]).unwrap();
            assert_eq!(p.effect, Io);
        }
    }

    #[test]
    fn saturation_uses_one_entry_without_capture() {
        let p = plan(&[Pure, Pure], Some(2), Pure, &[Pure, Pure]).unwrap();
        assert_eq!(
            p.steps,
            [
                EvaluateCallee,
                EvaluateArgument(1),
                EvaluateArgument(2),
                EnterDirect { arity: 2 },
            ]
        );
        assert!(p.remaining_arrows.is_empty());
    }

    #[test]
    fn identical_types_do_not_imply_identical_grouping() {
        let p = plan(&[Pure, Pure], Some(1), Pure, &[Pure, Pure]).unwrap();
        assert_eq!(
            p.steps,
            [
                EvaluateCallee,
                EvaluateArgument(1),
                EnterDirect { arity: 1 },
                EvaluateArgument(2),
                ApplyUnary,
            ]
        );
    }

    #[test]
    fn indirect_call_consumes_one_arrow_at_a_time() {
        let p = plan(&[Pure, Io], None, Pure, &[Pure, Pure]).unwrap();
        assert_eq!(
            p.steps,
            [
                EvaluateCallee,
                EvaluateArgument(1),
                ApplyUnary,
                EvaluateArgument(2),
                ApplyUnary,
            ]
        );
        assert_eq!(p.effect, Io);
    }

    #[test]
    fn invalid_calls_produce_no_plan() {
        assert_eq!(plan(&[Pure], Some(0), Pure, &[]), Err(InvalidEntry));
        assert_eq!(plan(&[Pure], Some(2), Pure, &[]), Err(InvalidEntry));
        assert_eq!(
            plan(&[Io, Pure], Some(2), Pure, &[]),
            Err(EarlyBodyEffect { arrow: 1 })
        );
        assert_eq!(
            plan(&[Pure, Pure], Some(2), Pure, &[Io; 4]),
            Err(ExtraArgument { argument: 3 })
        );
    }

    // Execute only the trace operations from the pairSum and stage examples.
    // Both take two numbers and return their sum. The logged value depends
    // on which arguments are present at the direct entry.
    fn trace_sum(p: Plan<'_>) -> (i32, Vec<i32>) {
        let mut log = vec![];
        let mut values = vec![];
        for step in p.steps {
            match step {
                EvaluateCallee => {}
                EvaluateArgument(i) => {
                    let v = [2, 3][i - 1];
                    values.push(v);
                    log.push(v);
                }
                EnterDirect { arity } => {
                    assert_eq!(values.len(), arity);
                    log.push(values.iter().sum());
                }
                ApplyUnary => assert_eq!(values.len(), 2),
                Capture { .. } => panic!("unexpected closure"),
            }
        }
        (values.iter().sum(), log)
    }

    #[test]
    fn pair_sum_and_stage_observe_different_traces() {
        let pair_sum = plan(&[Pure, Io], Some(2), Pure, &[Io, Io]).unwrap();
        let stage = plan(&[Io, Pure], Some(1), Pure, &[Io, Io]).unwrap();
        assert_eq!(trace_sum(pair_sum), (5, vec![2, 3, 5]));
        assert_eq!(trace_sum(stage), (5, vec![2, 2, 3]));
    }

    #[test]
    fn reuse_does_not_recompute_a_captured_argument() {
        let p = plan(&[Pure, Io], Some(2), Pure, &[Io]).unwrap();
        let mut log = vec![];
        let mut captured = None;
        for step in p.steps {
            match step {
                EvaluateCallee => {}
                EvaluateArgument(1) => {
                    log.push(2);
                    captured = Some(2);
                }
                Capture {
                    supplied: 1,
                    missing: 1,
                } => assert_eq!(captured, Some(2)),
                _ => panic!("body ran before saturation"),
            }
        }
        let sums = [3, 4].map(|arg| {
            let q = plan(p.remaining_arrows, p.known_remaining_arity, Pure, &[Pure]).unwrap();
            assert_eq!(q.steps.last(), Some(&EnterDirect { arity: 1 }));
            let sum = captured.unwrap() + arg;
            log.push(sum);
            sum
        });
        assert_eq!(sums, [5, 6]);
        assert_eq!(log, [2, 5, 6]);
    }

    #[test]
    fn all_small_groups_agree_with_the_unary_effect_rule() {
        for len in 1..=6 {
            for n in 1..=len {
                for bits in 0..(1 << len) {
                    let arrows: Vec<_> = (0..len)
                        .map(|i| if bits & (1 << i) == 0 { Pure } else { Io })
                        .collect();
                    if arrows[..n - 1].contains(&Io) {
                        continue;
                    }
                    for k in 0..=len {
                        let args = vec![Pure; k];
                        let direct = plan(&arrows, Some(n), Pure, &args).unwrap();
                        let unary = plan(&arrows, None, Pure, &args).unwrap();
                        assert_eq!(direct.effect, unary.effect);
                        assert_eq!(direct.remaining_arrows, unary.remaining_arrows);
                        let first_io = arrows.iter().position(|&e| e == Io);
                        let did_io = first_io.is_some_and(|index| index < k);
                        assert_eq!(direct.effect == Io, did_io);
                        assert_eq!(direct.remaining_arrows.len(), len - k);
                        assert_eq!(
                            direct.known_remaining_arity,
                            n.checked_sub(k).filter(|&left| left > 0)
                        );
                        assert_eq!(direct.steps.contains(&EnterDirect { arity: n }), k >= n);
                        assert_eq!(
                            direct.steps.iter().any(|s| matches!(s, Capture { .. })),
                            k > 0 && k < n
                        );
                        let evals: Vec<_> = direct
                            .steps
                            .iter()
                            .filter_map(|s| match s {
                                EvaluateArgument(i) => Some(*i),
                                _ => None,
                            })
                            .collect();
                        assert_eq!(evals, (1..=k).collect::<Vec<_>>());
                        assert_eq!(
                            direct
                                .steps
                                .iter()
                                .filter(|s| matches!(s, ApplyUnary))
                                .count(),
                            k.saturating_sub(n)
                        );
                    }
                }
            }
        }
    }
}
