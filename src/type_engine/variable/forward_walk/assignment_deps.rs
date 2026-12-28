//! Assignment-dependency analysis that sizes a loop's fixed point.
//!
//! A cheap AST walk (no type resolution) that records which variables each
//! assignment reads, so the loop walker knows how many passes it takes for
//! a type to propagate along the longest chain.

use super::*;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

use mago_syntax::cst::Node;
use mago_syntax::cst::string::StringPart;

use crate::atom::bytes_to_str;

/// What a loop's assignments say about how walks of its body settle.
pub(crate) struct LoopAssignments {
    /// How many walks it takes for a type to propagate along the longest
    /// assignment chain.
    ///
    /// In `$a = $input; $b = transform($a); $c = $b + 1;` the dependency
    /// map is {$a → {$input}, $b → {$a}, $c → {$b}} and the longest chain
    /// is 3 ($input → $a → $b → $c). Typically 1-3 for real PHP.
    pub(crate) depth: u32,
    /// The variables whose new value is computed from their own previous
    /// one, directly (`$i = $i + 1`) or through others (`$a = $b + 1; $b =
    /// $a;`).  Only these can keep changing from one pass to the next.
    pub(crate) self_dependent: HashSet<String>,
}

/// The [`LoopAssignments`] of a loop body, from a cheap AST walk (no type
/// resolution), plus a `for` loop's update clause: it reassigns variables
/// between two body executions, so its assignments belong in the same
/// dependency graph as the body's.  So do the array elements a `foreach`
/// (`header`) writes at the top of every pass.
///
/// Variables `entry` binds to each other by reference are one value, so a
/// write through one name computed from the other (`$r = &$a;` then
/// `$r = $a + 1` in the body) makes both self-dependent.
pub(crate) fn loop_assignments<'a>(
    statements: &[&Statement<'_>],
    updates: impl Iterator<Item = &'a Expression<'a>>,
    header: Option<&Foreach<'_>>,
    entry: &ScopeState,
) -> LoopAssignments {
    // Build dependency map: assigned_var → set of RHS variables
    let mut deps: HashMap<String, HashSet<String>> = HashMap::new();

    for stmt in statements {
        collect_assignment_deps(stmt, &mut deps);
    }
    for update in updates {
        collect_nested_expr_assignment_deps(update, &mut deps);
    }
    // A header that only binds variables gives them their value afresh on
    // every pass, so nothing in it can grow from one to the next.
    if let Some(foreach) = header
        && foreach_writes_elements(foreach)
    {
        collect_foreach_header_deps(foreach, &mut deps);
    }

    let groups = reference_groups(entry);
    if groups.is_empty() {
        let self_dependent = deps
            .keys()
            .filter(|var| reaches_itself(var, &deps))
            .cloned()
            .collect();
        return LoopAssignments {
            depth: dependency_depth(&deps),
            self_dependent,
        };
    }

    // Name every group by one of its members, work out which names reach
    // themselves, then hand the answer back to every member.
    let canonical = |name: &str| -> String {
        groups
            .iter()
            .find(|group| group.iter().any(|member| member == name))
            .map_or_else(|| name.to_string(), |group| group[0].clone())
    };
    let mut merged: HashMap<String, HashSet<String>> = HashMap::new();
    for (target, reads) in &deps {
        merged
            .entry(canonical(target))
            .or_default()
            .extend(reads.iter().map(|read| canonical(read)));
    }
    let mut self_dependent = HashSet::new();
    for name in merged.keys().filter(|var| reaches_itself(var, &merged)) {
        match groups.iter().find(|group| group[0] == *name) {
            Some(group) => self_dependent.extend(group.iter().cloned()),
            None => {
                self_dependent.insert(name.clone());
            }
        }
    }
    LoopAssignments {
        depth: dependency_depth(&merged),
        self_dependent,
    }
}

/// The sets of variables `scope` binds to one value by reference
/// (`$r = &$a`), each with at least two members.
fn reference_groups(scope: &ScopeState) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = Vec::new();
    for (alias, target) in scope.variable_reference_pairs() {
        let alias = alias.to_string();
        let target = target.to_string();
        let found: Vec<usize> = groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.contains(&alias) || group.contains(&target))
            .map(|(index, _)| index)
            .collect();
        let mut group = vec![alias, target];
        for index in found.into_iter().rev() {
            group.extend(groups.swap_remove(index));
        }
        group.sort_unstable();
        group.dedup();
        groups.push(group);
    }
    groups
}

/// Whether `var`'s value depends, through the assignments in `deps`, on its
/// own previous value.
fn reaches_itself(var: &str, deps: &HashMap<String, HashSet<String>>) -> bool {
    let mut seen = HashSet::new();
    let mut stack: Vec<&str> = deps
        .get(var)
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
    while let Some(next) = stack.pop() {
        if next == var {
            return true;
        }
        if seen.insert(next)
            && let Some(more) = deps.get(next)
        {
            stack.extend(more.iter().map(String::as_str));
        }
    }
    false
}

/// The most walks of one loop body: enough for a value to pass down a chain
/// of five assignments (`$e = $d; $d = $c; …`) one link per pass.
pub(crate) const MAX_LOOP_WALKS: u32 = 6;

/// The number of walks the longest chain in `deps` takes to settle.
fn dependency_depth(deps: &HashMap<String, HashSet<String>>) -> u32 {
    if deps.is_empty() {
        return 1;
    }

    // Compute longest dependency chain via DFS with cycle detection.
    let mut cache: HashMap<String, u32> = HashMap::new();
    let mut max_depth: u32 = 1;
    for key in deps.keys() {
        let d = chain_depth(key, deps, &mut cache, &mut HashSet::new());
        max_depth = max_depth.max(d);
    }

    // The chain depth tells us how many levels of variable-to-variable
    // propagation exist.  But even a single assignment needs 2 iterations:
    // one to discover the assignment, one to re-walk with the discovered
    // type visible from the start.  So: iterations = depth + 1.  The walks
    // stop as soon as an entry holds nothing the one before it did, so the
    // bound only stops a value that keeps changing without growing past
    // what widening catches.
    (max_depth + 1).min(MAX_LOOP_WALKS)
}

/// Recursively compute the dependency chain depth for a variable.
pub(crate) fn chain_depth(
    var: &str,
    deps: &HashMap<String, HashSet<String>>,
    cache: &mut HashMap<String, u32>,
    visiting: &mut HashSet<String>,
) -> u32 {
    if let Some(&cached) = cache.get(var) {
        return cached;
    }
    if !visiting.insert(var.to_string()) {
        // Cycle detected — break it.
        return 1;
    }
    let depth = if let Some(rhs_vars) = deps.get(var) {
        let mut max_child: u32 = 0;
        for dep in rhs_vars {
            max_child = max_child.max(chain_depth(dep, deps, cache, visiting));
        }
        max_child + 1
    } else {
        1
    };
    visiting.remove(var);
    cache.insert(var.to_string(), depth);
    depth
}

/// Collect assignment dependencies from a statement (cheap AST walk).
pub(crate) fn collect_assignment_deps(
    stmt: &Statement<'_>,
    deps: &mut HashMap<String, HashSet<String>>,
) {
    if let Statement::Foreach(f) = stmt {
        // Nested loops: their headers assign too.
        collect_foreach_header_deps(f, deps);
    }
    collect_own_expression_deps(Node::Statement(stmt), deps);
    crate::parser::for_each_nested_statement_list(stmt, |nested| {
        for s in nested {
            collect_assignment_deps(s, deps);
        }
    });
}

/// Collect the assignment dependencies of every assignment and increment
/// anywhere in `expr`, not only at its top: `while ($i++ < 10)` and
/// `if (++$c >= 2)` step a counter as surely as `$i++;` does.
pub(crate) fn collect_nested_expr_assignment_deps(
    expr: &Expression<'_>,
    deps: &mut HashMap<String, HashSet<String>>,
) {
    collect_own_expression_deps(Node::Expression(expr), deps);
}

/// [`collect_expr_assignment_deps`] for every assignment and increment in
/// the expressions under `root`, leaving out the statements nested in it,
/// which [`collect_assignment_deps`] reaches on its own, and the closures,
/// functions and classes, whose writes are to variables of their own.
fn collect_own_expression_deps(root: Node<'_, '_>, deps: &mut HashMap<String, HashSet<String>>) {
    let mut at_root = true;
    crate::parser::walk_nodes(root, |node| match node {
        Node::Statement(_) => std::mem::take(&mut at_root),
        Node::Closure(_)
        | Node::ArrowFunction(_)
        | Node::Function(_)
        | Node::Class(_)
        | Node::AnonymousClass(_)
        | Node::Interface(_)
        | Node::Trait(_)
        | Node::Enum(_) => false,
        Node::Expression(expr) => {
            at_root = false;
            if matches!(expr, Expression::Assignment(_))
                || increment_decrement_operand(expr).is_some()
            {
                collect_expr_assignment_deps(expr, deps);
            } else {
                collect_array_call_deps(expr, deps);
            }
            true
        }
        _ => true,
    });
}

/// The dependencies of a call that adds entries to or removes them from
/// the array its first argument names (`array_push($arr, $i)`): the array
/// is rewritten from its own previous value and from the other arguments.
fn collect_array_call_deps(expr: &Expression<'_>, deps: &mut HashMap<String, HashSet<String>>) {
    let Expression::Call(Call::Function(call)) = expr else {
        return;
    };
    let Expression::Identifier(ident) = call.function else {
        return;
    };
    let name = crate::util::strip_fqn_prefix(bytes_to_str(ident.value()));
    if ![
        "array_push",
        "array_unshift",
        "array_splice",
        "array_pop",
        "array_shift",
    ]
    .iter()
    .any(|known| name.eq_ignore_ascii_case(known))
    {
        return;
    }
    let mut args = call.argument_list.arguments.iter();
    let Some(Argument::Positional(first)) = args.next() else {
        return;
    };
    let Expression::Variable(mago_syntax::cst::variable::Variable::Direct(target)) = first.value
    else {
        return;
    };
    let target = bytes_to_str(target.name).to_string();
    let mut reads = HashSet::new();
    for arg in args {
        let value = match arg {
            Argument::Positional(pos) => pos.value,
            Argument::Named(named) => named.value,
        };
        collect_rhs_variables(value, &mut reads);
    }
    let entry = deps.entry(target.clone()).or_default();
    entry.extend(reads);
    entry.insert(target);
}

/// Extract assignment dependencies from an expression.
pub(crate) fn collect_expr_assignment_deps(
    expr: &Expression<'_>,
    deps: &mut HashMap<String, HashSet<String>>,
) {
    // `$i++` / `--$i` rewrites the variable from its own previous value
    // (the literal `0` a counter starts at becomes `int`), so it is a
    // self-edge just like an indexed write.
    if let Some(operand) = increment_decrement_operand(expr) {
        let mut targets = HashSet::new();
        collect_assignment_target_vars(operand, &mut targets);
        for target in targets {
            deps.entry(target.clone()).or_default().insert(target);
        }
        note_self_dependent_member(operand, deps);
        return;
    }

    let Expression::Assignment(assign) = expr else {
        return;
    };

    let mut rhs_vars = HashSet::new();
    collect_rhs_variables(assign.rhs, &mut rhs_vars);
    // `$a += …` reads `$a` as well.
    if !matches!(
        assign.operator,
        mago_syntax::cst::assignment::AssignmentOperator::Assign(_)
    ) {
        collect_rhs_variables(assign.lhs, &mut rhs_vars);
        note_self_dependent_member(assign.lhs, deps);
    }

    collect_target_deps(assign.lhs, rhs_vars, deps);
}

/// Record what the variables the assignment target `target` writes depend
/// on, given the variables its value reads.  Each target of a destructuring
/// is a write of its own.
pub(crate) fn collect_target_deps(
    target: &Expression<'_>,
    mut rhs_vars: HashSet<String>,
    deps: &mut HashMap<String, HashSet<String>>,
) {
    if matches!(target, Expression::Array(_) | Expression::List(_)) {
        for element in destructuring_element_exprs(target) {
            collect_target_deps(element, rhs_vars.clone(), deps);
        }
        return;
    }

    // A write through an index or a property (`$a[$k] = …`, `$a->p = …`)
    // keeps everything the target already held, so the new type of the
    // base variable depends on its own previous type as well as on the
    // RHS.  Recording that self-edge is what makes a loop that both
    // reads and writes the same array iterate until the element type
    // settles, instead of stopping after the first walk.
    let mut written = HashSet::new();
    collect_assignment_target_vars(target, &mut written);
    let indexed_write = !matches!(
        target,
        Expression::Variable(mago_syntax::cst::variable::Variable::Direct(_))
    );
    if indexed_write {
        // The index/receiver sub-expressions are reads, not writes.
        collect_lhs_index_variables(target, &mut rhs_vars);
        // `$this->rows[$k] = …` keeps the rest of the property's array.
        if matches!(
            target,
            Expression::ArrayAccess(_) | Expression::ArrayAppend(_)
        ) {
            note_self_dependent_member(target, deps);
        }
        // A key can write too: `$arr[$i++] = …` steps `$i` every pass.
        let mut level = match target {
            Expression::ArrayAppend(append) => append.array,
            other => other,
        };
        while let Expression::ArrayAccess(ArrayAccess { array, index, .. }) = level {
            collect_expr_assignment_deps(index, deps);
            level = array;
        }
    }

    for name in written {
        let entry = deps.entry(name.clone()).or_default();
        entry.extend(rhs_vars.iter().cloned());
        if indexed_write {
            entry.insert(name);
        }
    }
}

/// `$this->count++` or `self::$total += $n` computes the property from its
/// own previous value, so the scope entry for its path is self-dependent
/// the way a counter variable is.  So does a write to an entry of one
/// (`$this->counts[$k]++`), which keeps the entries it does not write.
fn note_self_dependent_member(
    target: &Expression<'_>,
    deps: &mut HashMap<String, HashSet<String>>,
) {
    use mago_syntax::cst::access::Access;

    let mut target = target;
    while let Expression::ArrayAccess(ArrayAccess { array, .. })
    | Expression::ArrayAppend(ArrayAppend { array, .. }) = target
    {
        target = array;
    }
    if !matches!(
        target,
        Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_)
        )
    ) {
        return;
    }
    if let Some(key) = crate::type_engine::type_ops::condition_facts::expr_to_subject_key(target) {
        deps.entry(key.clone()).or_default().insert(key);
    }
}

pub(crate) fn increment_decrement_operand<'a>(
    expr: &'a Expression<'a>,
) -> Option<&'a Expression<'a>> {
    use mago_syntax::cst::unary::UnaryPrefixOperator;

    match expr {
        Expression::UnaryPostfix(postfix) => Some(postfix.operand),
        Expression::UnaryPrefix(prefix)
            if matches!(
                prefix.operator,
                UnaryPrefixOperator::PreIncrement(_) | UnaryPrefixOperator::PreDecrement(_)
            ) =>
        {
            Some(prefix.operand)
        }
        _ => None,
    }
}

/// Collect the variables an assignment target writes to.
///
/// A direct variable writes itself, a destructuring pattern writes each
/// variable it binds, and an indexed or property write is attributed to
/// the variable at the base of the chain (`$a[$k][0] = …` writes `$a`).
pub(crate) fn collect_assignment_target_vars(target: &Expression<'_>, out: &mut HashSet<String>) {
    use mago_syntax::cst::access::Access;
    use mago_syntax::cst::variable::Variable;

    match target {
        Expression::Variable(Variable::Direct(dv)) => {
            out.insert(bytes_to_str(dv.name).to_string());
        }
        Expression::Array(_) | Expression::List(_) => {
            for value_expr in destructuring_element_exprs(target) {
                collect_assignment_target_vars(value_expr, out);
            }
        }
        Expression::ArrayAccess(aa) => collect_assignment_target_vars(aa.array, out),
        Expression::ArrayAppend(aa) => collect_assignment_target_vars(aa.array, out),
        Expression::Access(access) => match access {
            Access::Property(pa) => collect_assignment_target_vars(pa.object, out),
            Access::NullSafeProperty(pa) => collect_assignment_target_vars(pa.object, out),
            _ => {}
        },
        Expression::Parenthesized(p) => collect_assignment_target_vars(p.expression, out),
        _ => {}
    }
}

/// Collect the variables read by the index expressions of a write target.
///
/// `$a[$k] = …` reads `$k` to decide where to write, so `$k` belongs in
/// the dependency set even though `$a` is what gets assigned.
fn collect_lhs_index_variables(target: &Expression<'_>, vars: &mut HashSet<String>) {
    use mago_syntax::cst::access::Access;

    match target {
        Expression::ArrayAccess(aa) => {
            collect_rhs_variables(aa.index, vars);
            collect_lhs_index_variables(aa.array, vars);
        }
        Expression::ArrayAppend(aa) => collect_lhs_index_variables(aa.array, vars),
        Expression::Access(access) => match access {
            Access::Property(pa) => collect_lhs_index_variables(pa.object, vars),
            Access::NullSafeProperty(pa) => collect_lhs_index_variables(pa.object, vars),
            _ => {}
        },
        Expression::Parenthesized(p) => collect_lhs_index_variables(p.expression, vars),
        _ => {}
    }
}

/// The value expressions of a destructuring pattern's elements.
pub(crate) fn destructuring_element_exprs<'b>(
    pattern: &'b Expression<'b>,
) -> Vec<&'b Expression<'b>> {
    let elements: Vec<&ArrayElement<'b>> = match pattern {
        Expression::Array(arr) => arr.elements.iter().collect(),
        Expression::List(list) => list.elements.iter().collect(),
        _ => return Vec::new(),
    };
    elements
        .into_iter()
        .filter_map(|elem| match elem {
            ArrayElement::KeyValue(kv) => Some(kv.value),
            ArrayElement::Value(val) => Some(val.value),
            _ => None,
        })
        .collect()
}

/// Collect all variable references from an expression (cheap, no type resolution).
pub(crate) fn collect_rhs_variables(expr: &Expression<'_>, vars: &mut HashSet<String>) {
    use mago_syntax::cst::variable::Variable;

    match expr {
        Expression::Variable(Variable::Direct(dv)) => {
            vars.insert(bytes_to_str(dv.name).to_string());
        }
        Expression::Binary(binary) => {
            collect_rhs_variables(binary.lhs, vars);
            collect_rhs_variables(binary.rhs, vars);
        }
        Expression::UnaryPrefix(unary) => {
            collect_rhs_variables(unary.operand, vars);
        }
        Expression::UnaryPostfix(unary) => {
            collect_rhs_variables(unary.operand, vars);
        }
        Expression::Parenthesized(p) => {
            collect_rhs_variables(p.expression, vars);
        }
        Expression::Call(call) => {
            // Collect variables from call arguments.
            match call {
                Call::Function(fc) => {
                    collect_rhs_variables(fc.function, vars);
                    collect_arglist_variables(&fc.argument_list, vars);
                }
                Call::Method(mc) => {
                    collect_rhs_variables(mc.object, vars);
                    collect_arglist_variables(&mc.argument_list, vars);
                }
                Call::NullSafeMethod(mc) => {
                    collect_rhs_variables(mc.object, vars);
                    collect_arglist_variables(&mc.argument_list, vars);
                }
                Call::StaticMethod(sc) => {
                    collect_rhs_variables(sc.class, vars);
                    collect_arglist_variables(&sc.argument_list, vars);
                }
            }
        }
        Expression::Access(access) => match access {
            mago_syntax::cst::access::Access::Property(pa) => {
                collect_rhs_variables(pa.object, vars);
            }
            mago_syntax::cst::access::Access::NullSafeProperty(pa) => {
                collect_rhs_variables(pa.object, vars);
            }
            mago_syntax::cst::access::Access::StaticProperty(sp) => {
                collect_rhs_variables(sp.class, vars);
            }
            mago_syntax::cst::access::Access::ClassConstant(cc) => {
                collect_rhs_variables(cc.class, vars);
            }
        },
        Expression::ArrayAccess(aa) => {
            collect_rhs_variables(aa.array, vars);
        }
        Expression::Conditional(cond) => {
            collect_rhs_variables(cond.condition, vars);
            if let Some(then_expr) = cond.then {
                collect_rhs_variables(then_expr, vars);
            }
            collect_rhs_variables(cond.r#else, vars);
        }

        Expression::Instantiation(inst) => {
            collect_rhs_variables(inst.class, vars);
            if let Some(ref args) = inst.argument_list {
                collect_arglist_variables(args, vars);
            }
        }
        Expression::Assignment(assign) => {
            // Nested assignments like `$a = $b = expr`.
            collect_rhs_variables(assign.rhs, vars);
        }
        Expression::Array(array) => collect_element_variables(array.elements.iter(), vars),
        Expression::LegacyArray(array) => collect_element_variables(array.elements.iter(), vars),
        Expression::CompositeString(string) => {
            for part in string.parts().iter() {
                match part {
                    StringPart::Literal(_) => {}
                    StringPart::Expression(expression) => collect_rhs_variables(expression, vars),
                    StringPart::BracedExpression(braced) => {
                        collect_rhs_variables(braced.expression, vars);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Collect the variables the keys and values of an array literal read.
fn collect_element_variables<'b>(
    elements: impl Iterator<Item = &'b ArrayElement<'b>>,
    vars: &mut HashSet<String>,
) {
    for element in elements {
        match element {
            ArrayElement::KeyValue(kv) => {
                collect_rhs_variables(kv.key, vars);
                collect_rhs_variables(kv.value, vars);
            }
            ArrayElement::Value(value) => collect_rhs_variables(value.value, vars),
            ArrayElement::Variadic(spread) => collect_rhs_variables(spread.value, vars),
            ArrayElement::Missing(_) => {}
        }
    }
}

/// Collect variable references from an argument list.
pub(crate) fn collect_arglist_variables(
    args: &mago_syntax::cst::argument::ArgumentList<'_>,
    vars: &mut HashSet<String>,
) {
    for arg in args.arguments.iter() {
        let expr = match arg {
            Argument::Positional(a) => a.value,
            Argument::Named(a) => a.value,
        };
        collect_rhs_variables(expr, vars);
    }
}

/// Check whether the post-walk scope has any NEW or CHANGED variable
/// types compared to the pre-loop scope.  This is the Mago-style
/// fixed-point check that runs BEFORE a re-walk: if nothing changed,
/// there's no point walking the body again.
///
/// This is asymmetric: new variables in `after` that weren't in
/// `before` count as changes, but variables in `before` that aren't
/// in `after` do not (they were just not assigned in the loop body).
pub(crate) fn scope_has_changes(before: &ScopeState, after: &ScopeState) -> bool {
    let changed = after
        .locals
        .diff(&before.locals, |_, after_types, before_types| {
            let changed = match (after_types, before_types) {
                // Only in `before`: not assigned in the loop body.
                (None, _) => false,
                // New variable assigned in the loop body.
                (Some(after_types), None) => !after_types.is_empty(),
                (Some(after_types), Some(before_types)) => {
                    after_types.len() != before_types.len()
                        || after_types
                            .iter()
                            .zip(before_types.iter())
                            .any(|(at, bt)| at.type_string != bt.type_string)
                }
            };
            if changed {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
    changed.is_break()
}
