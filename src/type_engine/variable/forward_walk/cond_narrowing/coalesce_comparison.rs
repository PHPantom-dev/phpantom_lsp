//! A comparison or check of `$x ?? <fallback>` whose outcome the fallback
//! rules out.
//!
//! `($x ?? '') == ''` failing, `($i ?? 0) > 0` holding, or
//! `is_callable($x ?? 1)` passing could not have come out that way on the
//! fallback, so the coalesce read `$x`: it is set, not `null`, and passed the
//! same comparison or check written against `$x` itself.

use super::*;

use mago_syntax::cst::argument::{ArgumentList, NamedArgument, PositionalArgument};
use mago_syntax::cst::call::FunctionCall;
use mago_syntax::cst::keyword::Keyword;
use mago_syntax::cst::sequence::TokenSeparatedSequence;

use crate::type_engine::variable::rhs_resolution::fold_scalar_comparison;

/// Narrow `scope` to the branch of `condition` that `truthy` names, when
/// the condition compares `L ?? F` against a value, or checks it with a
/// type check or a strict `in_array()`, and `F` cannot give the outcome
/// that branch needs.
///
/// Returns `None` for any other condition, which the caller narrows as
/// usual. Otherwise the branch is narrowed by `L !== null` and by the
/// condition with `L` in place of the coalesce, and the subjects the
/// truthy narrowing pinned are returned (see [`narrow_leaf_truthy`]).
pub(super) fn narrow_coalesced_comparison<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
    conjoined: &[String],
) -> Option<Vec<String>> {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    // Whether the condition as written held in the branch being narrowed.
    let holds = truthy != negated;
    let bin = match inner {
        Expression::Binary(bin) => bin,
        Expression::Call(Call::Function(call)) => {
            return narrow_coalesced_check(call, holds, scope, ctx, conjoined);
        }
        _ => return None,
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
    if fallback_holds == holds {
        return None;
    }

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
    Some(narrow_by_left_side(
        coalesce, &rewritten, holds, true, scope, ctx, conjoined,
    ))
}

/// The coalesce `operand` is written as, if any.
fn coalesce_of<'b>(operand: &'b Expression<'b>) -> Option<&'b Binary<'b>> {
    match operand.unparenthesized() {
        Expression::Binary(coalesce) if coalesce.operator.is_null_coalesce() => Some(coalesce),
        _ => None,
    }
}

/// Narrow `scope` by a type check or strict `in_array()` whose first
/// argument is `L ?? F`, coming out as `holds` says.
///
/// When `F` cannot give that outcome, `L` was read, so the branch is
/// narrowed by `L !== null` and by the check written against `L`. When both
/// `F` and `null` give it, the check on `L` alone keeps the `null` that
/// stands for an unset `L`, so it narrows the same way without the `null`
/// check. Otherwise the outcome says nothing the check on `L` can express,
/// and `None` leaves the condition to the usual narrowing.
fn narrow_coalesced_check<'b>(
    call: &'b FunctionCall<'b>,
    holds: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    conjoined: &[String],
) -> Option<Vec<String>> {
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    let name = crate::util::strip_fqn_prefix(bytes_to_str(ident.value()));
    let args = call.argument_list.arguments.nodes;
    let (first, rest) = args.split_first()?;
    let coalesce = coalesce_of(argument_value(first))?;
    let fallback = literal_comparand_type(coalesce.rhs)?;

    let outcome = |value: &PhpType| -> Option<bool> {
        if name.eq_ignore_ascii_case("in_array") {
            let [haystack, strict] = rest else {
                return None;
            };
            if !argument_value(strict).is_true() {
                return None;
            }
            return strictly_in_written_array(value, argument_value(haystack));
        }
        if !rest.is_empty() {
            return None;
        }
        let (accepted, may_reject) =
            condition_facts::split_type_by_guard_name(name, value, Some(ctx.file.class_loader))?;
        match (accepted, may_reject) {
            (None, _) => Some(false),
            (Some(_), false) => Some(true),
            (Some(_), true) if name.eq_ignore_ascii_case("is_callable") => {
                names_global_function(value, ctx).then_some(true)
            }
            _ => None,
        }
    };
    let read_left = outcome(&fallback)? != holds;
    if !read_left && outcome(&PhpType::null())? != holds {
        return None;
    }

    let mut rewritten_args: Vec<Argument<'_>> = args.to_vec();
    rewritten_args[0] = match first {
        Argument::Positional(positional) => Argument::Positional(PositionalArgument {
            ellipsis: positional.ellipsis,
            value: coalesce.lhs,
        }),
        Argument::Named(named) => Argument::Named(NamedArgument {
            name: named.name,
            colon: named.colon,
            value: coalesce.lhs,
        }),
    };
    let rewritten = Expression::Call(Call::Function(FunctionCall {
        function: call.function,
        argument_list: ArgumentList {
            left_parenthesis: call.argument_list.left_parenthesis,
            arguments: TokenSeparatedSequence {
                nodes: &rewritten_args,
                tokens: call.argument_list.arguments.tokens,
            },
            right_parenthesis: call.argument_list.right_parenthesis,
        },
    }));
    Some(narrow_by_left_side(
        coalesce, &rewritten, holds, read_left, scope, ctx, conjoined,
    ))
}

/// Narrow `scope` by `rewritten`, the condition written against the left
/// side of `coalesce`, coming out as `holds` says, and by that left side
/// not being `null` when `read_left` says the fallback was not taken.
fn narrow_by_left_side<'b>(
    coalesce: &'b Binary<'b>,
    rewritten: &'b Expression<'b>,
    holds: bool,
    read_left: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    conjoined: &[String],
) -> Vec<String> {
    let mut pinned = Vec::new();
    if read_left {
        let null = Expression::Literal(Literal::Null(Keyword {
            span: coalesce.rhs.span(),
            value: b"null",
        }));
        let non_null = Expression::Binary(Binary {
            lhs: coalesce.lhs,
            operator: BinaryOperator::NotIdentical(coalesce.operator.span()),
            rhs: &null,
        });
        pinned = narrow_leaf_truthy(&non_null, scope, ctx, conjoined);
    }
    if holds {
        pinned.extend(narrow_leaf_truthy(rewritten, scope, ctx, conjoined));
    } else {
        narrow_leaf_falsey(rewritten, scope, ctx);
    }
    pinned
}

fn argument_value<'b>(argument: &Argument<'b>) -> &'b Expression<'b> {
    match argument {
        Argument::Positional(positional) => positional.value,
        Argument::Named(named) => named.value,
    }
}

/// Whether `in_array($value, <haystack>, true)` holds, when `haystack` is
/// an array literal and `value` one exact value. `None` when an element
/// that is not written out as a value could still match.
fn strictly_in_written_array(value: &PhpType, haystack: &Expression<'_>) -> Option<bool> {
    if !is_single_value(value) {
        return None;
    }
    let haystack = literal_comparand_type(haystack)?;
    let TypeKind::ArrayShape(entries, _) = haystack.kind() else {
        return None;
    };
    let mut decided = true;
    for entry in entries.iter() {
        if entry.value_type == *value {
            return Some(true);
        }
        decided &= !entry.optional && is_single_value(&entry.value_type);
    }
    decided.then_some(false)
}

/// Whether `value` is a string literal naming a global function, which
/// `is_callable()` accepts.
fn names_global_function(value: &PhpType, ctx: &ForwardWalkCtx<'_>) -> bool {
    let Some(name) = value.as_literal().and_then(LiteralValue::string_content) else {
        return false;
    };
    let name: &str = &name;
    if name.is_empty() || name.contains(['\\', ':']) {
        return false;
    }
    let Some(load) = ctx.loaders.function_loader else {
        return false;
    };
    // A callable string is looked up from the global namespace, never from
    // the caller's.
    load(&format!("\\{name}"), 0).is_some_and(|function| {
        function.namespace.is_none() && function.name.eq_ignore_ascii_case(name)
    })
}
