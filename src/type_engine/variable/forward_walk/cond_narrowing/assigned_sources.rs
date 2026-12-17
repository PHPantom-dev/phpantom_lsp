//! A check on an assignment tests the value both of its sides hold:
//! `($foo = $val) === null` is as much a check on `$val` as on `$foo`.

use super::*;

/// Hand what the passes before proved about the target of each assignment
/// `condition` tests on to the variable or member path the assignment
/// copied.
///
/// `entry` holds the locals as they were before the condition narrowed
/// anything, so a target the condition said nothing about hands nothing on.
pub(super) fn apply_assigned_source_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    entry: &Locals,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut copies = Vec::new();
    collect_tested_assignments(condition, &mut copies);
    for (target, source) in copies {
        let narrowed = scope.get(&target);
        if narrowed.is_empty()
            || entry
                .get(&atom(&target))
                .is_some_and(|before| same_types(before, narrowed))
        {
            continue;
        }
        let narrowed = narrowed.to_vec();
        seed_synthetic_key_if_needed(&source, scope, ctx);
        if !scope.contains(&source) {
            continue;
        }
        scope.set(&source, narrowed);
        write_offset_into_enclosing_shapes(&source, scope, ctx);
    }
}

/// The assignments `expr` tests, as the scope keys of their target and
/// their source: the assignment that is the whole check
/// (`if ($row = $next)`), or one that is an operand of a comparison, an
/// `instanceof`, a `!`, or the argument of a check (`is_int($n = $raw)`).
/// A chain (`$a = $b = $c`) gives a pair for each link, outermost first,
/// so what reaches `$b` reaches `$c` in turn.
///
/// A call is never a source: a later call need not return what this one
/// did.  Nor is a path through the target (`$node = $node->parent`): once
/// the assignment ran, it names a different value.
fn collect_tested_assignments(expr: &Expression<'_>, out: &mut Vec<(String, String)>) {
    match expr {
        Expression::Parenthesized(inner) => collect_tested_assignments(inner.expression, out),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            collect_tested_assignments(prefix.operand, out);
        }
        Expression::Binary(bin) if bin.operator.is_comparison() || bin.operator.is_instanceof() => {
            collect_tested_assignments(bin.lhs, out);
            collect_tested_assignments(bin.rhs, out);
        }
        Expression::Call(Call::Function(call)) => {
            for argument in call.argument_list.arguments.iter() {
                collect_tested_assignments(condition_facts::argument_value(argument), out);
            }
        }
        Expression::Assignment(assignment) if assignment.operator.is_assign() => {
            let Expression::Variable(Variable::Direct(target)) = unwrap_parens(assignment.lhs)
            else {
                return;
            };
            let target = bytes_to_str(target.name);
            let source = unwrap_parens(assignment.rhs);
            if let Some(key) = condition_facts::expr_to_subject_key(source)
                && key != target
                && !condition_facts::is_call_key(&key)
                && !condition_facts::key_reads_variable(&key, target)
            {
                out.push((target.to_string(), key));
            }
            if matches!(source, Expression::Assignment(_)) {
                collect_tested_assignments(source, out);
            }
        }
        _ => {}
    }
}
