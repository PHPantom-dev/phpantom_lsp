//! Subjects a condition reads and then writes before it finishes.
//!
//! A comparison proves something about the values its operands held when
//! they were read.  When the comparison itself writes one of those
//! subjects afterwards, the proof is about a value the subject no longer
//! holds: `$y < ($y = 10)` compares the old `$y`, and leaves `$y` holding
//! `10` whatever the outcome.  Neither branch may narrow such a subject.

use super::*;

use mago_syntax::cst::unary::UnaryPrefixOperator;

/// A subject an expression may write, with the call and argument it is
/// passed as when the write depends on the parameter taking it by
/// reference.
type Write<'b> = (String, Option<(&'b Expression<'b>, &'b Expression<'b>)>);

/// The scope keys `condition` reads and then writes again.
///
/// Two shapes are recognised, both by PHP's left-to-right evaluation: a
/// binary operator whose right operand writes what its left operand read,
/// and a method call whose arguments write the receiver it was called on
/// (`$item?->drop($item)` with a by-reference parameter).
pub(super) fn overwritten_subjects<'b>(
    condition: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<String> {
    let mut out = Vec::new();
    collect_overwritten(condition, scope, ctx, &mut out);
    out
}

fn collect_overwritten<'b>(
    expr: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Vec<String>,
) {
    match expr {
        Expression::Parenthesized(inner) => collect_overwritten(inner.expression, scope, ctx, out),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            collect_overwritten(prefix.operand, scope, ctx, out);
        }
        Expression::Binary(bin) => {
            // A logical operator's right operand runs only once the left
            // one has settled, and each leg narrows on its own.
            let logical = matches!(
                bin.operator,
                BinaryOperator::And(_)
                    | BinaryOperator::LowAnd(_)
                    | BinaryOperator::Or(_)
                    | BinaryOperator::LowOr(_)
                    | BinaryOperator::LowXor(_)
            );
            if !logical {
                let mut read = Vec::new();
                collect_reads(bin.lhs, &mut read);
                if !read.is_empty() {
                    let mut written = Vec::new();
                    collect_writes(bin.rhs, &mut written);
                    keep_overwritten(read, &written, scope, ctx, out);
                }
            }
            collect_overwritten(bin.lhs, scope, ctx, out);
            collect_overwritten(bin.rhs, scope, ctx, out);
        }
        Expression::Call(Call::Method(MethodCall {
            object,
            argument_list,
            ..
        }))
        | Expression::Call(Call::NullSafeMethod(NullSafeMethodCall {
            object,
            argument_list,
            ..
        })) => {
            let mut read = Vec::new();
            collect_reads(object, &mut read);
            if !read.is_empty() {
                let mut written = Vec::new();
                collect_argument_writes(expr, argument_list, &mut written);
                keep_overwritten(read, &written, scope, ctx, out);
            }
            collect_overwritten(object, scope, ctx, out);
        }
        _ => {}
    }
}

/// Add to `out` each key of `read` that `written` writes.
fn keep_overwritten(
    read: Vec<String>,
    written: &[Write<'_>],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Vec<String>,
) {
    for key in read {
        if out.contains(&key) {
            continue;
        }
        let writes = written.iter().any(|(written, passed)| {
            *written == key
                && passed.is_none_or(|(call, arg)| passes_by_reference(call, arg, scope, ctx))
        });
        if writes {
            out.push(key);
        }
    }
}

/// Whether `call` may write `arg` through a by-reference parameter.
///
/// A callee that cannot be resolved may take anything by reference.  The
/// scope is the one the condition left, which is where a receiver the call
/// itself overwrote stops naming a class: that is the case this has to
/// catch, so it answers yes.
fn passes_by_reference(
    call: &Expression<'_>,
    arg: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let Some(resolved) = by_ref_call(call, scope, ctx) else {
        return true;
    };
    let bound = crate::call_args::bind_args_to_params(&resolved.parameters, resolved.arguments);
    match bound
        .iter()
        .position(|bound| bound.is_some_and(|bound| std::ptr::eq(bound, arg)))
    {
        Some(index) => resolved.parameters[index].is_reference,
        None => resolved
            .parameters
            .last()
            .is_some_and(|param| param.is_variadic && param.is_reference),
    }
}

/// The subjects `expr` reads: itself, and every receiver along a member
/// chain.
fn collect_reads(expr: &Expression<'_>, out: &mut Vec<String>) {
    let mut node = unwrap_parens(expr);
    loop {
        if let Some(key) = expr_to_subject(node) {
            out.push(key);
        }
        match chain_receiver(node) {
            Some((receiver, _)) => node = unwrap_parens(receiver),
            None => break,
        }
    }
}

/// The subjects `expr` may write: an assignment's target, an incremented
/// or decremented operand, and a variable passed to a call.
///
/// Closures and arrow functions are not entered: what their bodies write
/// happens when they are called, not where they are written.
fn collect_writes<'b>(expr: &'b Expression<'b>, out: &mut Vec<Write<'b>>) {
    match expr {
        Expression::Parenthesized(inner) => collect_writes(inner.expression, out),
        Expression::Assignment(assignment) => {
            if let Some(key) = expr_to_subject(assignment.lhs) {
                out.push((key, None));
            }
            collect_writes(assignment.rhs, out);
        }
        Expression::UnaryPrefix(prefix) => {
            if matches!(
                prefix.operator,
                UnaryPrefixOperator::PreIncrement(_) | UnaryPrefixOperator::PreDecrement(_)
            ) && let Some(key) = expr_to_subject(prefix.operand)
            {
                out.push((key, None));
            }
            collect_writes(prefix.operand, out);
        }
        Expression::UnaryPostfix(postfix) => {
            if let Some(key) = expr_to_subject(postfix.operand) {
                out.push((key, None));
            }
        }
        Expression::Binary(bin) => {
            collect_writes(bin.lhs, out);
            collect_writes(bin.rhs, out);
        }
        Expression::Conditional(cond) => {
            collect_writes(cond.condition, out);
            if let Some(then) = cond.then {
                collect_writes(then, out);
            }
            collect_writes(cond.r#else, out);
        }
        Expression::Call(call) => {
            let (object, arguments) = match call {
                Call::Function(c) => (None, &c.argument_list),
                Call::Method(c) => (Some(c.object), &c.argument_list),
                Call::NullSafeMethod(c) => (Some(c.object), &c.argument_list),
                Call::StaticMethod(c) => (None, &c.argument_list),
            };
            if let Some(object) = object {
                collect_writes(object, out);
            }
            collect_argument_writes(expr, arguments, out);
        }
        _ => {}
    }
}

/// The subjects the arguments of `call` may write, a variable passed
/// straight to a parameter that may take it by reference among them.
fn collect_argument_writes<'b>(
    call: &'b Expression<'b>,
    arguments: &'b ArgumentList<'b>,
    out: &mut Vec<Write<'b>>,
) {
    for arg in arguments.arguments.iter() {
        let value = arg.value();
        if let Some(key) = expr_to_subject(value) {
            out.push((key, Some((call, value))));
        }
        collect_writes(value, out);
    }
}

/// Put every key in `keys` back the way `entry` held it, along with the
/// branch's reachability: a narrowing that exhausted one of them proved
/// nothing.
pub(super) fn restore_overwritten(keys: &[String], entry: &ScopeState, scope: &mut ScopeState) {
    for key in keys {
        let key = atom(key);
        match entry.locals.get(&key) {
            Some(types) => scope.locals.insert(key, types.clone()),
            None => scope.locals.remove(&key),
        }
    }
    scope.unreachable = entry.unreachable;
}
