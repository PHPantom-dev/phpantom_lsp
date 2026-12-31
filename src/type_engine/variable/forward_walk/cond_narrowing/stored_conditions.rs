use super::*;

use mago_syntax::cst::Literal;

/// What a boolean assignment's value proves, so that testing the
/// variable later narrows the way testing the expression would have.
///
/// ```php
/// $show = $limit !== null && $count > $limit;
/// if ($show) { $limit; } // int
/// ```
///
/// The expression is narrowed once for each outcome, over a scope that
/// holds only the subjects it names, and every key that narrowed becomes a
/// proof held by the variable: [`ProofTrigger::Within`] `true` for what
/// the truthy outcome proved, `false` for the falsy one.  Writing a subject
/// afterwards drops the proofs about it, the same as for every other
/// proof.
///
/// Only a value typed `bool` qualifies, which keeps this off the ordinary
/// assignments that dominate a function body.  A ternary whose other arm
/// is a falsy literal (`$c instanceof S ? $c->ok() : false`) is truthy
/// only when its condition held and the arm it took was truthy, so that
/// outcome narrows by both.  Its falsy outcome is a disjunction of the two
/// ways the value can be falsy, so it is not recorded.
pub(crate) fn condition_implications<'b>(
    lhs_name: &str,
    rhs: &'b Expression<'b>,
    rhs_types: &[ResolvedType],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ImpliedNarrowing> {
    let is_boolean = !rhs_types.is_empty()
        && rhs_types.iter().all(|rt| {
            let ty = &rt.type_string;
            !matches!(ty.kind(), TypeKind::Nullable(_))
                && (ty.is_bool() || ty.is_true() || ty.is_false())
        });
    if !is_boolean || !is_condition_shaped(rhs) {
        return Vec::new();
    }

    let lhs = atom(lhs_name);
    let mut proofs: Vec<ImpliedNarrowing> = Vec::new();
    for truthy in [true, false] {
        let Some(parts) = truthiness_parts(rhs, truthy) else {
            continue;
        };
        let mut subjects: Vec<String> = Vec::new();
        for (part, _) in &parts {
            collect_condition_subject_vars(part, &mut subjects);
            for key in collect_condition_property_keys(part) {
                if !subjects.contains(&key) {
                    subjects.push(key);
                }
            }
        }
        let mut local = ScopeState::new();
        for subject in &subjects {
            if subject == lhs_name {
                continue;
            }
            let types = scope.get(subject);
            if !types.is_empty() {
                local.set(subject, types.to_vec());
            }
        }
        if local.locals.is_empty() {
            continue;
        }
        let mut before = local.clone();
        for (part, holds) in &parts {
            if *holds {
                apply_condition_narrowing(part, &mut local, ctx);
            } else {
                apply_condition_narrowing_inverse(part, &mut local, ctx);
            }
        }
        if local.unreachable {
            continue;
        }
        let trigger =
            ProofTrigger::Within(Arc::from([ResolvedType::from_type_string(if truthy {
                PhpType::true_()
            } else {
                PhpType::false_()
            })]));
        for (key, types) in local.locals {
            if types.is_empty() || key == lhs {
                continue;
            }
            // A property path the check names (`$this->cache !== null`)
            // is only seeded once narrowing reaches it, so its type before
            // the check is resolved here, against the un-narrowed scope.
            seed_synthetic_key_if_needed(&key, &mut before, ctx);
            let prior = before.get(&key);
            let changed = !prior.is_empty()
                && !same_types(prior, &types)
                && rules_out_something(prior, &types);
            if !changed {
                continue;
            }
            proofs.push(ImpliedNarrowing {
                trigger: trigger.clone(),
                key,
                types: types.into(),
            });
        }
    }
    proofs
}

/// What the length a `count()` or `strlen()` call returned proves about the
/// value it measured, so that testing the variable the length was stored in
/// narrows that value the way testing the call would have.
///
/// ```php
/// $count = count($list);
/// if ($count > 0) { $list; } // non-empty-list<int>
/// ```
///
/// A length of zero is the empty value and any other length is not, so the
/// variable holding a positive length proves the subject non-empty, and one
/// holding `0` proves it empty. Writing either one afterwards drops the
/// proofs, the same as for every other proof.
pub(crate) fn length_implications<'b>(
    lhs_name: &str,
    rhs: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ImpliedNarrowing> {
    let Some((subject, empty)) = count_call_subject(rhs) else {
        return Vec::new();
    };
    // `$list = count($list)` leaves the length where the subject was.
    if subject == lhs_name || condition_facts::key_reads_variable(&subject, lhs_name) {
        return Vec::new();
    }
    let Expression::Call(Call::Function(call)) = unwrap_parens(rhs) else {
        return Vec::new();
    };
    let Some(argument) = call.argument_list.arguments.first() else {
        return Vec::new();
    };
    let measured =
        super::super::resolve_rhs_with_scope(condition_facts::argument_value(argument), scope, ctx);
    if measured.is_empty() {
        return Vec::new();
    }
    let refined = |refine: fn(&PhpType, EmptyValue) -> Option<PhpType>| {
        let refined: Vec<ResolvedType> = measured
            .iter()
            .filter_map(|rt| {
                let mut rt = rt.clone();
                rt.type_string = refine(&rt.type_string, empty)?;
                Some(rt)
            })
            .collect();
        (!refined.is_empty() && !same_types(&refined, &measured)).then_some(refined)
    };
    [
        (
            PhpType::int_range("1", "max"),
            refined(refine_non_empty_type),
        ),
        (PhpType::literal_int("0"), refined(refine_empty_type)),
    ]
    .into_iter()
    .filter_map(|(length, types)| {
        Some(ImpliedNarrowing {
            trigger: ProofTrigger::Within(Arc::from([ResolvedType::from_type_string(length)])),
            key: atom(&subject),
            types: types?.into(),
        })
    })
    .collect()
}

/// What a value coalesced onto a literal proves about the coalesced
/// subject, so that ruling the fallback out of the variable the value was
/// stored in narrows the subject the way checking the coalesce would have.
///
/// ```php
/// $name = $input ?? '';
/// if ($name !== '') { $input; } // non-empty-string
/// ```
///
/// The variable holds the fallback wherever the subject is unset or
/// `null`, so once it is shown to be some other value the subject was set,
/// not `null`, and held that same value, which is not the fallback either.
/// Writing either one afterwards drops the proof, the same as for every
/// other proof.
pub(crate) fn coalesce_fallback_implications<'b>(
    lhs_name: &str,
    rhs: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ImpliedNarrowing> {
    let Expression::Binary(coalesce) = unwrap_parens(rhs) else {
        return Vec::new();
    };
    if !coalesce.operator.is_null_coalesce() {
        return Vec::new();
    }
    let Some(fallback) = literal_comparand_type(coalesce.rhs).filter(is_single_value) else {
        return Vec::new();
    };
    let Some(subject) = condition_facts::expr_to_subject_key(coalesce.lhs) else {
        return Vec::new();
    };
    // `$x = $x ?? ''` leaves the value where the subject was.
    if subject == lhs_name
        || condition_facts::is_call_key(&subject)
        || condition_facts::key_reads_variable(&subject, lhs_name)
    {
        return Vec::new();
    }
    let read = super::super::resolve_rhs_with_scope(coalesce.lhs, scope, ctx);
    // Entries the read kept apart (`?string` beside `non-empty-string`)
    // can come out the same, and a repeat would read as a different list.
    let mut types: Vec<ResolvedType> = Vec::new();
    for rt in read.iter().filter(|rt| !rt.type_string.is_null()) {
        let set = rt
            .type_string
            .non_null_type()
            .unwrap_or_else(|| rt.type_string.clone());
        let Some(left) = strip_literal_from_type(&set, &fallback) else {
            continue;
        };
        let mut rt = rt.clone();
        rt.type_string = left;
        ResolvedType::push_unique(&mut types, rt);
    }
    if types.is_empty() || same_types(&types, &read) {
        return Vec::new();
    }
    vec![ImpliedNarrowing {
        trigger: ProofTrigger::Outside(Arc::from([ResolvedType::from_type_string(fallback)])),
        key: atom(&subject),
        types: types.into(),
    }]
}

/// Whether narrowing `before` to `after` ruled out an alternative.
///
/// Joining the legs of an `||` hands back every leg's answer, and a leg
/// that proved nothing about a subject hands back its type unchanged, so
/// `$raw instanceof Html || $other instanceof Html` leaves `$raw` as
/// `Html|Renderable`: a different list, but no narrower than `Renderable`.
fn rules_out_something(before: &[ResolvedType], after: &[ResolvedType]) -> bool {
    !before.iter().all(|b| {
        after
            .iter()
            .any(|a| a.type_string == b.type_string || b.type_string.is_subtype_of(&a.type_string))
    })
}

/// Whether `expr` is the kind of expression a condition is written as,
/// rather than a value that merely happens to be a boolean.
fn is_condition_shaped(expr: &Expression<'_>) -> bool {
    match unwrap_parens(expr) {
        Expression::Binary(bin) => matches!(
            bin.operator,
            BinaryOperator::And(_)
                | BinaryOperator::LowAnd(_)
                | BinaryOperator::Or(_)
                | BinaryOperator::LowOr(_)
                | BinaryOperator::Identical(_)
                | BinaryOperator::NotIdentical(_)
                | BinaryOperator::Equal(_)
                | BinaryOperator::NotEqual(_)
                | BinaryOperator::LessThan(_)
                | BinaryOperator::LessThanOrEqual(_)
                | BinaryOperator::GreaterThan(_)
                | BinaryOperator::GreaterThanOrEqual(_)
                | BinaryOperator::Instanceof(_)
        ),
        Expression::UnaryPrefix(prefix) => prefix.operator.is_not(),
        Expression::Construct(Construct::Isset(_) | Construct::Empty(_)) => true,
        Expression::Call(Call::Function(_) | Call::Method(_) | Call::StaticMethod(_)) => true,
        Expression::Conditional(conditional) => {
            conditional.then.is_some()
                && (is_falsy_literal(conditional.r#else)
                    || conditional.then.is_some_and(is_falsy_literal))
        }
        _ => false,
    }
}

/// The conditions whose outcomes make `expr` evaluate to a value of the
/// given truthiness, each paired with the outcome it must have had, or
/// `None` when that is not a single conjunction.
fn truthiness_parts<'b>(
    expr: &'b Expression<'b>,
    truthy: bool,
) -> Option<Vec<(&'b Expression<'b>, bool)>> {
    let Expression::Conditional(conditional) = unwrap_parens(expr) else {
        return Some(vec![(expr, truthy)]);
    };
    if !truthy {
        return None;
    }
    let then = conditional.then?;
    if is_falsy_literal(conditional.r#else) {
        Some(vec![(conditional.condition, true), (then, true)])
    } else if is_falsy_literal(then) {
        Some(vec![
            (conditional.condition, false),
            (conditional.r#else, true),
        ])
    } else {
        None
    }
}

/// Whether `expr` is a literal that is always falsy.
fn is_falsy_literal(expr: &Expression<'_>) -> bool {
    matches!(
        unwrap_parens(expr),
        Expression::Literal(Literal::False(_) | Literal::Null(_))
    )
}
