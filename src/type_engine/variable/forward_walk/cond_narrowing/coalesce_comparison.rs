//! A comparison of `$x ?? <fallback>` whose outcome the fallback rules out.
//!
//! `($x ?? '') == ''` failing, or `($i ?? 0) > 0` holding, could not have
//! come out that way on the fallback, so the coalesce read `$x`: it is set,
//! not `null`, and passed the same comparison written against `$x` itself.

use super::*;

use mago_syntax::cst::keyword::Keyword;

use crate::type_engine::variable::rhs_resolution::fold_scalar_comparison;

/// Narrow `scope` to the branch of `condition` that `truthy` names, when
/// the condition compares `L ?? F` against a value and `F` cannot give the
/// outcome that branch needs.
///
/// Returns `None` for any other condition, which the caller narrows as
/// usual. Otherwise the branch is narrowed by `L !== null` and by the
/// comparison with `L` in place of the coalesce, and the subjects the
/// truthy narrowing pinned are returned (see [`narrow_leaf_truthy`]).
pub(super) fn narrow_coalesced_comparison<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
    conjoined: &[String],
) -> Option<Vec<String>> {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return None;
    };
    let coalesce_of = |operand: &'b Expression<'b>| match operand.unparenthesized() {
        Expression::Binary(coalesce) if coalesce.operator.is_null_coalesce() => Some(coalesce),
        _ => None,
    };
    let (coalesce, on_left) = match (coalesce_of(bin.lhs), coalesce_of(bin.rhs)) {
        (Some(coalesce), None) => (coalesce, true),
        (None, Some(coalesce)) => (coalesce, false),
        _ => return None,
    };
    let other = if on_left { bin.rhs } else { bin.lhs };
    let fallback = literal_comparand_type(coalesce.rhs)?;
    let other = literal_comparand_type(other)?;
    let fallback_holds = if on_left {
        fold_scalar_comparison(&bin.operator, &fallback, &other)
    } else {
        fold_scalar_comparison(&bin.operator, &other, &fallback)
    }?;
    // Whether the comparison as written held in the branch being narrowed.
    let holds = truthy != negated;
    if fallback_holds == holds {
        return None;
    }

    let null = Expression::Literal(Literal::Null(Keyword {
        span: coalesce.rhs.span(),
        value: b"null",
    }));
    let non_null = Expression::Binary(Binary {
        lhs: coalesce.lhs,
        operator: BinaryOperator::NotIdentical(bin.operator.span()),
        rhs: &null,
    });
    let (lhs, rhs) = if on_left {
        (coalesce.lhs, bin.rhs)
    } else {
        (bin.lhs, coalesce.lhs)
    };
    let rewritten = Expression::Binary(Binary {
        lhs,
        operator: bin.operator,
        rhs,
    });

    let mut pinned = narrow_leaf_truthy(&non_null, scope, ctx, conjoined);
    if holds {
        pinned.extend(narrow_leaf_truthy(&rewritten, scope, ctx, conjoined));
    } else {
        narrow_leaf_falsey(&rewritten, scope, ctx);
    }
    Some(pinned)
}
