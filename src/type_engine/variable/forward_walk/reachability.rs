//! Branches the source alone rules out.
//!
//! A guard whose value is decidable from the source decides its branches
//! too: `if (false) { … }` never runs, and neither does the negated arm of
//! a `method_exists()` check on a class and method both spelled out. Two
//! consumers care.
//!
//! The walker marks such a branch's scope unreachable so the join after
//! the `if` ignores whatever the branch would have established.
//!
//! Diagnostics care about a stronger thing: nothing inside a branch that
//! cannot run should be judged at all. Every collector walks spans of its
//! own and has no idea which of them the control flow can reach, so the
//! diagnostic pass's walk of the file collects the ranges in its
//! [`WalkFlow`], and they are applied once to the pass's output.

use std::sync::Arc;

use super::*;
use crate::atom::{Atom, bytes_to_str};
use crate::class_lookup::Fqn;
use crate::type_engine::type_ops::condition_facts::find_method_in_chain_where;
use crate::type_engine::type_ops::condition_facts::{argument_value, string_literal_value};
use crate::types::ClassInfo;

/// Record a byte range the walk proved cannot run.
///
/// A no-op when the walk is not collecting, so the walker can call it
/// unconditionally.  Also a no-op while a nested walk started by
/// [`suspend_snapshot_recording`](super::suspend_snapshot_recording) is in
/// progress: that walk can be a loop's discovery pass, whose types have not
/// settled yet, and a guard it finds decidable may not be once they have.
/// See [`snapshot_recording_suspended`](super::snapshot_recording_suspended).
pub(crate) fn record_unreachable_range(flow: &WalkFlow, range: (u32, u32)) {
    if snapshot_recording_suspended() {
        return;
    }
    if let Some(ranges) = &flow.unreachable {
        let mut ranges = ranges.borrow_mut();
        if !ranges.contains(&range) {
            ranges.push(range);
        }
    }
}

/// Record whether a class a `catch` clause names can be reached.
///
/// A `try` the walk visits more than once (in a loop body, or once per
/// path into a `finally` block) is reached if any visit found it so.
pub(crate) fn record_catch_type(flow: &WalkFlow, entry: CatchTypeReach) {
    if let Some(entries) = &flow.catch_types {
        merge_catch_type(&mut entries.borrow_mut(), entry);
    }
}

/// Add `entry` to `entries`, keeping one per written class name.
pub(crate) fn merge_catch_type(entries: &mut Vec<CatchTypeReach>, entry: CatchTypeReach) {
    match entries
        .iter_mut()
        .find(|known| known.start == entry.start && known.end == entry.end)
    {
        Some(known) => known.reached |= entry.reached,
        None => entries.push(entry),
    }
}

/// Record the span a sequence of statements covers as unreachable.
///
/// The alternative-syntax branch bodies (`if (…): … endif;`) are lists of
/// statements rather than one block, so their extent is the first
/// statement's start to the last one's end.
pub(crate) fn record_statements_unreachable<'b>(
    flow: &WalkFlow,
    mut statements: impl Iterator<Item = &'b Statement<'b>>,
) {
    let Some(first) = statements.next() else {
        return;
    };
    let start = first.span().start.offset;
    let end = statements
        .last()
        .map_or(first.span().end.offset, |last| last.span().end.offset);
    record_unreachable_range(flow, (start, end));
}

/// Which branches of an `if` chain a decidable guard rules out.
///
/// The flags in `else_if_clauses` are index-aligned with the chain's
/// `elseif` clauses.
pub(crate) struct DeadIfBranches {
    pub then_branch: bool,
    pub else_if_clauses: Vec<bool>,
    pub else_clause: bool,
}

impl DeadIfBranches {
    /// Whether any branch of the chain is ruled out.
    pub(crate) fn any(&self) -> bool {
        self.then_branch || self.else_clause || self.else_if_clauses.iter().any(|dead| *dead)
    }
}

/// Fold an `if` chain's conditions and report which of its branches
/// cannot run.
///
/// A condition that folds to `false` rules out its own branch; one that
/// folds to `true` rules out everything after it, because PHP takes the
/// first branch whose condition holds.
pub(crate) fn dead_if_branches<'b>(
    condition: &'b Expression<'b>,
    else_if_conditions: impl Iterator<Item = &'b Expression<'b>>,
    has_else_clause: bool,
    ctx: &ForwardWalkCtx<'_>,
) -> DeadIfBranches {
    let leading = constant_condition_value(condition, ctx);
    // Whether an earlier condition in the chain is known to hold, which
    // is what makes every later branch dead.
    let mut chain_taken = leading == Some(true);

    let mut else_if_clauses = Vec::new();
    for cond in else_if_conditions {
        let value = constant_condition_value(cond, ctx);
        else_if_clauses.push(chain_taken || value == Some(false));
        chain_taken |= value == Some(true);
    }

    DeadIfBranches {
        then_branch: leading == Some(false),
        else_if_clauses,
        else_clause: has_else_clause && chain_taken,
    }
}

/// Fold a condition to the value the source alone decides it has.
///
/// `None` for everything whose value depends on runtime state, which is
/// almost every real condition.  The decidable shapes are the boolean
/// literals, the logical operators over decidable operands, and
/// [`method_exists`](method_exists_value).
pub(crate) fn constant_condition_value(
    condition: &Expression<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<bool> {
    match condition {
        Expression::Parenthesized(inner) => constant_condition_value(inner.expression, ctx),
        Expression::Literal(Literal::True(_)) => Some(true),
        Expression::Literal(Literal::False(_)) => Some(false),
        // A bare `true`/`false` reaches the parser as a constant name
        // when written with a leading `\` or in unusual case.
        Expression::ConstantAccess(access) => {
            let name = crate::util::strip_fqn_prefix(bytes_to_str(access.name.value()));
            if name.eq_ignore_ascii_case("true") {
                Some(true)
            } else if name.eq_ignore_ascii_case("false") {
                Some(false)
            } else {
                None
            }
        }
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            constant_condition_value(prefix.operand, ctx).map(|value| !value)
        }
        // The operator is matched before either operand is folded: a
        // comparison is by far the most common condition shape and
        // nothing about it is decidable, so it must cost one match.
        Expression::Binary(binary) => match binary.operator {
            // A `false` operand decides the conjunction whichever side it
            // is on: an undecidable left operand either short-circuits
            // (false) or lets the `false` through.  Likewise `true` for a
            // disjunction.
            BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => {
                fold_logical_chain(binary, false, ctx)
            }
            BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => {
                fold_logical_chain(binary, true, ctx)
            }
            _ => None,
        },
        Expression::Call(Call::Function(_)) => method_exists_value(condition, ctx),
        _ => None,
    }
}

/// Fold a chain of `&&`/`and` (`deciding` is `false`) or `||`/`or`
/// (`deciding` is `true`) operators: `deciding` if any operand folds to it,
/// the other value if every operand folds to that, otherwise `None`.
///
/// The operators nest on their left, so the chain is folded by looping
/// down its left spine: generated code can chain tens of thousands of
/// them, and a stack frame per operator overflows.
fn fold_logical_chain(
    binary: &Binary<'_>,
    deciding: bool,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<bool> {
    let continues_chain = |operator: &BinaryOperator<'_>| {
        if deciding {
            matches!(operator, BinaryOperator::Or(_) | BinaryOperator::LowOr(_))
        } else {
            matches!(operator, BinaryOperator::And(_) | BinaryOperator::LowAnd(_))
        }
    };
    let mut all_decided = true;
    let mut fold = |operand: &Expression<'_>| match constant_condition_value(operand, ctx) {
        Some(value) => value == deciding,
        None => {
            all_decided = false;
            false
        }
    };
    let mut node = binary;
    loop {
        if fold(node.rhs) {
            return Some(deciding);
        }
        match node.lhs {
            Expression::Binary(inner) if continues_chain(&inner.operator) => node = inner,
            leftmost => {
                if fold(leftmost) {
                    return Some(deciding);
                }
                break;
            }
        }
    }
    all_decided.then_some(!deciding)
}

/// Fold `method_exists()` over arguments that name one class and one
/// method.
///
/// Answers `Some(true)` when the method is found on the named class or
/// anywhere in its chain.  Not finding it is not proof of absence — the
/// class may be one nothing has loaded, or carry the method through a
/// provider this lookup does not consult — so the absent case answers
/// `None` rather than `Some(false)`.
fn method_exists_value(expr: &Expression<'_>, ctx: &ForwardWalkCtx<'_>) -> Option<bool> {
    let Expression::Call(Call::Function(call)) = expr else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    if !bytes_to_str(ident.value())
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("method_exists")
    {
        return None;
    }
    let args: Vec<_> = call.argument_list.arguments.iter().collect();
    if args.len() != 2 {
        return None;
    }
    let subject = static_class_of(argument_value(args[0]), ctx)?;
    let method = string_literal_value(argument_value(args[1]))?;

    // The chain is walked with raw class loads rather than a full
    // resolve: this runs inside the forward walker, where the enclosing
    // class may itself be mid-resolution and a merge would write a
    // partial result into the shared resolved-class cache.
    let mut visited: Vec<Atom> = Vec::new();
    find_method_in_chain_where(
        &subject,
        &method,
        ctx.file.class_loader,
        &|_| true,
        &mut visited,
        0,
    )
    .map(|_| true)
}

/// The class an expression names, when the source pins it to exactly one.
///
/// Covers `Foo::class`, `self::class`, `static::class`, `parent::class`
/// and a class name written as a string literal.  `static::class` may
/// name a subclass at runtime, which only ever adds methods, so the
/// declaring class answers for it.
fn static_class_of(expr: &Expression<'_>, ctx: &ForwardWalkCtx<'_>) -> Option<Arc<ClassInfo>> {
    match expr {
        Expression::Parenthesized(inner) => static_class_of(inner.expression, ctx),
        Expression::Access(Access::ClassConstant(access)) => {
            if !crate::parser::is_class_fetch(access) {
                return None;
            }
            ctx.written_names().static_receiver_class(access.class)
        }
        _ => string_literal_value(expr).and_then(|name| (ctx.file.class_loader)(Fqn::new(&name))),
    }
}
