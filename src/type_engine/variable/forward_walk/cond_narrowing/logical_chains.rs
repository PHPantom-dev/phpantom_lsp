use super::*;

/// The chain inside a `!` that negates a whole `&&` / `||` expression.
///
/// A negation over a chain says the opposite of everything the chain says,
/// so the pass that reads it is the *other* polarity's: the truthy branch
/// of `if (!(A || B))` is the inverse of `A || B`, and the fall-through of
/// `if (!(A || B)) { return; }` is its truthy narrowing.  Handing the
/// chain over is what lets each operand be examined at all — the negated
/// disjunction as a whole matches no extractor, so without this the
/// widest idiom for "one of these two types" narrows nothing.
///
/// Only chains, and the ternaries the condition splits like them,
/// delegate.  A `!` over a single check is a shape the extractors recognise
/// in place, and routing it through the opposite pass would change which
/// commit path it takes.
pub(crate) fn negated_logical_chain<'b>(expr: &'b Expression<'b>) -> Option<&'b Expression<'b>> {
    let (inner, negated) = condition_facts::unwrap_condition_negation(expr);
    let is_chain = matches!(
        inner,
        Expression::Binary(bin)
            if matches!(
                bin.operator,
                BinaryOperator::And(_)
                    | BinaryOperator::LowAnd(_)
                    | BinaryOperator::Or(_)
                    | BinaryOperator::LowOr(_)
            )
    ) || matches!(inner, Expression::Conditional(_));
    (negated && is_chain).then_some(inner)
}

/// Narrow `scope` to what holds once any one of `legs` was truthy: each leg
/// narrows its own copy of the scope, and the copies are joined.
///
/// This is what the body of a `match (true)` arm with the conditions `a, b`
/// sees.  Unlike the legs of `a || b`, each condition is tested against the
/// arm's own value with `===`, so a condition that did not match proves
/// nothing the next one can build on, and every leg starts from `scope`.
pub(super) fn apply_any_leg_narrowing<'b>(
    legs: &[&'b Expression<'b>],
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let leg_scopes: Vec<ScopeState> = legs
        .iter()
        .map(|leg| {
            let mut leg_scope = scope.clone();
            apply_condition_narrowing(leg, &mut leg_scope, ctx);
            drop_leg_answers_the_base_rules_out(&mut leg_scope, scope, &[]);
            leg_scope
        })
        .collect();
    // Join neighbouring legs pairwise, then the results pairwise, rather
    // than folding every leg into one accumulator: each join re-normalises
    // everything joined so far, so a `match` arm listing hundreds of enum
    // cases would otherwise redo that work over a union one case larger at
    // every leg, cubic in the number of legs.
    let mut layer: Vec<ScopeState> = leg_scopes
        .chunks(2)
        .map(|pair| {
            let mut joined = pair[0].clone();
            if let Some(right) = pair.get(1) {
                joined.merge_branch(right);
            }
            joined
        })
        .collect();
    while layer.len() > 1 {
        let mut legs = layer.into_iter();
        let mut next = Vec::with_capacity(legs.len().div_ceil(2));
        while let Some(mut joined) = legs.next() {
            if let Some(right) = legs.next() {
                joined.merge_branch(&right);
            }
            next.push(joined);
        }
        layer = next;
    }
    let Some(mut joined) = layer.pop() else {
        return;
    };
    // A path that could not read a member path at all did not narrow
    // it, and adopting the one leg that could would claim its answer
    // for the whole disjunction.
    let refs: Vec<&ScopeState> = leg_scopes.iter().collect();
    retain_synthetic_keys_common_to_all(&mut joined, &refs);
    *scope = joined;
}

/// Undo what a leg concluded about a subject the branch already knew
/// something else about.
///
/// A leg starts from what everything evaluated before it proved, and can
/// only refine that. When a leg lands on
/// a type the base rules out, the leg describes a run that cannot happen:
/// the `is_null($price)` half of `is_null($price) || $price->isZero()` on
/// a `$price` a guard already proved non-null. Joining the `null` it
/// wrote back in would hand the branch body the very type the guard
/// removed, so the base's answer stands for that subject instead.
///
/// A base type only a docblock declares rules out no class: the leg's check
/// is how the code finds the docblock wrong, so `$id instanceof Expr` on a
/// `@param string $id` is an `Expr` in the leg.
///
/// Only the entries the leg rewrote can disagree with the base, so only
/// those are compared.  An entry in `written` is one the leg assigned after
/// the base was taken, so its value is the leg's to say:
/// `$flag && ($value = 'default')` on a `$value` that was `null`.
pub(crate) fn drop_leg_answers_the_base_rules_out(
    leg: &mut ScopeState,
    base: &ScopeState,
    written: &[Atom],
) {
    let mut ruled_out: Vec<(Atom, Vec<ResolvedType>)> = Vec::new();
    let _ = leg
        .locals
        .diff::<()>(&base.locals, |name, leg_types, base_types| {
            if let (Some(leg_types), Some(base_types)) = (leg_types, base_types)
                && !written.contains(name)
                && types_are_disjoint(leg_types, base_types)
                && !(leg_types.iter().all(|rt| rt.class_info.is_some())
                    && base
                        .native_bounds
                        .get(name)
                        .is_some_and(|native| native_admits(native, leg_types)))
            {
                ruled_out.push((*name, base_types.clone()));
            }
            std::ops::ControlFlow::Continue(())
        });
    for (name, base_types) in ruled_out {
        leg.locals.insert(name, base_types);
        leg.replace_native_bound(&name, base.native_bound(&name).cloned());
    }
}

/// Whether a value PHP guarantees only `native` about could be one of
/// `types`.
fn native_admits(native: &PhpType, types: &[ResolvedType]) -> bool {
    !types_are_disjoint(types, &[ResolvedType::from_type_string(native.clone())])
}

/// Collect operands of a `&&` chain into a left-to-right list.
///
/// `a && b && c` is parsed as `(a && b) && c`.  This function flattens
/// it into `[a, b, c]`.  Non-`&&` expressions return a single-element
/// list.
pub(crate) fn collect_and_chain_operands<'b>(expr: &'b Expression<'b>) -> Vec<&'b Expression<'b>> {
    collect_chain_operands(expr, |op| {
        matches!(op, BinaryOperator::And(_) | BinaryOperator::LowAnd(_))
    })
}

/// Collect operands of a `||` chain into a left-to-right list, the way
/// [`collect_and_chain_operands`] does for `&&`.
pub(crate) fn collect_or_chain_operands<'b>(expr: &'b Expression<'b>) -> Vec<&'b Expression<'b>> {
    collect_chain_operands(expr, |op| {
        matches!(op, BinaryOperator::Or(_) | BinaryOperator::LowOr(_))
    })
}

/// The operands of a chain of the operator `joins` accepts, left to right,
/// with parenthesised sub-chains of the same operator flattened in.
fn collect_chain_operands<'b>(
    expr: &'b Expression<'b>,
    joins: fn(&BinaryOperator<'_>) -> bool,
) -> Vec<&'b Expression<'b>> {
    let mut operands = Vec::new();
    collect_chain_operands_inner(expr, joins, &mut operands);
    operands
}

fn collect_chain_operands_inner<'b>(
    expr: &'b Expression<'b>,
    joins: fn(&BinaryOperator<'_>) -> bool,
    out: &mut Vec<&'b Expression<'b>>,
) {
    // The chain nests on the left and can be thousands of operators long,
    // so walk its left spine in a loop rather than a frame per operator.
    let mut right_operands = Vec::new();
    let mut leftmost = expr;
    while let Expression::Binary(bin) = leftmost
        && joins(&bin.operator)
    {
        right_operands.push(bin.rhs);
        leftmost = bin.lhs;
    }
    push_chain_operand(leftmost, joins, out);
    for rhs in right_operands.into_iter().rev() {
        collect_chain_operands_inner(rhs, joins, out);
    }
}

/// One operand of a chain that is not itself joined by the chain's operator.
fn push_chain_operand<'b>(
    expr: &'b Expression<'b>,
    joins: fn(&BinaryOperator<'_>) -> bool,
    out: &mut Vec<&'b Expression<'b>>,
) {
    if let Expression::Parenthesized(inner) = expr {
        let inner_ops = collect_chain_operands(inner.expression, joins);
        if inner_ops.len() > 1 {
            out.extend(inner_ops);
            return;
        }
    }
    out.push(condition_facts::fold_negation_pairs(expr));
}
