//! The `foreach` machinery: walking the statement, what the iterated
//! expression yields, how the key and value targets are bound from it, and
//! what the walker has to forget about the target variables on re-entry.

use super::*;
use std::collections::{HashMap, HashSet};

use mago_span::HasSpan;

use crate::atom::{atom, bytes_to_str};
use crate::php_type::{LiteralValue, PhpType, TypeKind};
use crate::type_engine::type_ops::condition_facts;
use crate::type_engine::variable::iterable_elements::{
    is_unsubstituted_template_param, resolve_iterable_element_via_class,
};
use crate::types::ResolvedType;

/// Record the dependency a `foreach` header creates: every variable the
/// target binds takes its type from the iterated expression.
///
/// Without this edge a loop that destructures an array it also writes to
/// looks dependency-free, so the fixed-point walk stops before the
/// element type it wrote has been read back.  A target that is an element
/// (`foreach ($rows as [, $names[]])`) also keeps what its array held.
pub(crate) fn collect_foreach_header_deps(
    foreach: &Foreach<'_>,
    deps: &mut HashMap<String, HashSet<String>>,
) {
    let mut iter_vars = HashSet::new();
    collect_rhs_variables(foreach.expression, &mut iter_vars);
    let mut bind = |target| {
        collect_target_deps(unwrap_reference(target), iter_vars.clone(), deps);
    };
    match &foreach.target {
        ForeachTarget::Value(val) => bind(val.value),
        ForeachTarget::KeyValue(kv) => {
            bind(kv.key);
            bind(kv.value);
        }
    }
}

/// Whether the header of `foreach` writes an array element
/// (`foreach ($rows as [, $names[]])`), which keeps what the passes before
/// left in the array.
pub(crate) fn foreach_writes_elements(foreach: &Foreach<'_>) -> bool {
    fn writes_element(target: &Expression<'_>) -> bool {
        let target = unwrap_reference(target);
        is_element_target(target)
            || destructuring_element_exprs(target)
                .into_iter()
                .any(writes_element)
    }
    match &foreach.target {
        ForeachTarget::Value(val) => writes_element(val.value),
        ForeachTarget::KeyValue(kv) => writes_element(kv.key) || writes_element(kv.value),
    }
}

/// Whether `target` is an array element (`$a['k']`, `$a[]`).
fn is_element_target(target: &Expression<'_>) -> bool {
    matches!(
        target,
        Expression::ArrayAccess(_) | Expression::ArrayAppend(_)
    )
}

/// The variable a by-reference target (`&$v`) binds, or `target` itself.
fn unwrap_reference<'b>(target: &'b Expression<'b>) -> &'b Expression<'b> {
    match target {
        Expression::UnaryPrefix(up) if matches!(up.operator, UnaryPrefixOperator::Reference(_)) => {
            up.operand
        }
        _ => target,
    }
}

/// Narrow the collection a loop iterated to what the loop proved about
/// every one of its entries.
///
/// `foreach ($conds as $cond) { if (!$cond instanceof C) { break 2; } … }`
/// only falls out of its own bottom once every entry has passed the guard,
/// so the code after it may treat the whole collection as `C[]` — which is
/// what a second loop over the same expression, the idiom this exists for,
/// then reads its own variable from.  An empty collection makes the claim
/// vacuously true, so whether the body ran does not matter.
///
/// A `break` or `continue` naming only this loop proves nothing: the first
/// jumps straight to the code being narrowed, and the second skips the
/// entry rather than the rest of the program.
pub(crate) fn narrow_iterated_collection<'b>(
    foreach: &'b Foreach<'b>,
    body_stmts: &[&'b Statement<'b>],
    iter_type: Option<&PhpType>,
    entry_value_types: Option<&[ResolvedType]>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Some((collection_key, collection_type)) =
        guarded_collection_type(foreach, body_stmts, iter_type, entry_value_types, ctx)
    else {
        return;
    };
    // Keep whatever class backs the container itself (a `Collection` object
    // rather than a plain array); only its element type changed.
    let mut entry = scope
        .get(&collection_key)
        .first()
        .cloned()
        .unwrap_or_else(|| ResolvedType::from_type_string(collection_type.clone()));
    entry.type_string = collection_type;
    scope.set(&collection_key, vec![entry]);
}

/// Narrow the collection a `foreach` iterates to what it has to be for the
/// body to run: anything but the empty array (PHPStan enters the body with
/// `$collection !== []`).  Returns whether there was anything to narrow.
///
/// Only a collection the scope stores is narrowed (a variable, a property,
/// an offset of one): a call answers afresh each time.  One that cannot be
/// the empty array, such as an object or an array that promises an entry,
/// has nothing to narrow.
fn enter_non_empty_collection(
    foreach: &Foreach<'_>,
    iter_type: Option<&PhpType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    if !iter_type.is_some_and(may_be_empty_array) || !is_stored_value(foreach.expression) {
        return false;
    }
    let Some(collection) = condition_facts::expr_to_subject_key(foreach.expression) else {
        return false;
    };
    seed_synthetic_key_if_needed(&collection, scope, ctx);
    refine_non_empty_in_scope(&collection, EmptyValue::Array, scope, ctx);
    true
}

/// Whether some alternative of `ty` is an array that may be empty, the empty
/// array itself aside.
fn may_be_empty_array(ty: &PhpType) -> bool {
    ty.union_members().into_iter().any(|member| {
        member.is_array_like() && !member.is_provably_non_empty() && !member.is_empty_array_shape()
    })
}

/// Whether `expr` reads a value the scope stores under its subject key: a
/// variable, a property or static property, or an offset of one.
fn is_stored_value(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Variable(Variable::Direct(_))
        | Expression::Access(Access::StaticProperty(_)) => true,
        Expression::Access(Access::Property(access)) => is_stored_value(access.object),
        Expression::Access(Access::NullSafeProperty(access)) => is_stored_value(access.object),
        Expression::ArrayAccess(access) => is_stored_value(access.array),
        _ => false,
    }
}

/// The subject key of the collection [`narrow_iterated_collection`]
/// narrows and the type the loop's leading guards proved it has, or `None`
/// when the loop proves nothing about its entries.
fn guarded_collection_type<'b>(
    foreach: &'b Foreach<'b>,
    body_stmts: &[&'b Statement<'b>],
    iter_type: Option<&PhpType>,
    entry_value_types: Option<&[ResolvedType]>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<(String, PhpType)> {
    // A braced body arrives as a single `Block` statement, and the guards
    // are its children rather than the body's.  Checked before anything is
    // allocated: a loop that does not open with a guard is the common case
    // and there is nothing here for it.
    let leading = match body_stmts {
        [Statement::Block(block)] => block.statements.first(),
        _ => body_stmts.first().copied(),
    };
    guard_past_loop_condition(leading?)?;

    let entry_value_types = entry_value_types.filter(|types| !types.is_empty())?;
    let iter_type = iter_type?;
    let value_expr = match &foreach.target {
        ForeachTarget::Value(val) => val.value,
        ForeachTarget::KeyValue(kv) => kv.value,
    };
    // A by-reference loop writes through the entries it visits, so what a
    // guard proved about one need not still hold afterwards.
    if let Expression::UnaryPrefix(up) = value_expr
        && matches!(up.operator, UnaryPrefixOperator::Reference(_))
    {
        return None;
    }
    let Expression::Variable(Variable::Direct(dv)) = value_expr else {
        return None;
    };
    let var_name = bytes_to_str(dv.name).to_string();
    let collection_key = condition_facts::expr_to_subject_key(foreach.expression)?;

    // Replay the leading guards against the entry binding alone: what
    // survives all of them is what every entry had to be to get here.
    let mut guard_scope = ScopeState::new();
    guard_scope.set(&var_name, entry_value_types.to_vec());
    let unwrapped: Vec<&Statement<'_>> = match body_stmts {
        [Statement::Block(block)] => block.statements.iter().collect(),
        _ => body_stmts.to_vec(),
    };
    for stmt in &unwrapped {
        let Some(condition) = guard_past_loop_condition(stmt) else {
            break;
        };
        apply_condition_narrowing_inverse(condition, &mut guard_scope, ctx);
        if guard_scope.unreachable {
            return None;
        }
    }

    let narrowed = guard_scope.get(&var_name);
    if narrowed.is_empty() || same_types(entry_value_types, narrowed) {
        return None;
    }
    let element = ResolvedType::types_joined(narrowed);
    let collection_type =
        crate::type_engine::variable::array_func_rules::with_element_type(iter_type, element)?;
    Some((collection_key, collection_type))
}

/// The unexpanded iterable type, tried source by source.
pub(crate) fn resolve_foreach_iterable_type_raw<'b>(
    foreach: &'b Foreach<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    // Try direct scope lookup for bare variable iterators.
    if let Expression::Variable(Variable::Direct(dv)) = foreach.expression {
        let var_name = bytes_to_str(dv.name).to_string();
        let from_scope = scope.get(&var_name);
        if !from_scope.is_empty() {
            return Some(ResolvedType::types_joined(from_scope));
        }
    }

    let resolved = resolve_rhs_with_scope(foreach.expression, scope, ctx);
    (!resolved.is_empty()).then(|| ResolvedType::types_joined(&resolved))
}

/// The pieces of a forward-walk context the shared iterable element/key
/// derivation reads.
pub(crate) fn iterable_ctx<'a>(
    ctx: &'a ForwardWalkCtx<'_>,
) -> crate::type_engine::variable::iterable_elements::IterableCtx<'a> {
    crate::type_engine::variable::iterable_elements::IterableCtx {
        current_class: ctx.current_class,
        all_classes: ctx.file.all_classes,
        class_loader: ctx.file.class_loader,
        resolved_class_cache: ctx.resolved_class_cache,
    }
}

/// Undo what the previous iteration wrote to a `foreach` target
/// variable, ahead of re-binding it for the next one.
///
/// The loop hands the target a fresh element at the top of every
/// iteration, so a write in the body — `$step = …`, and just as much
/// `$step['fo'] = …` — describes the element that iteration was given,
/// not the next one.  Merging it back over the loop's back edge leaves
/// the rebound variable carrying a type it cannot have, which then
/// defeats the guards in the body that would have narrowed it.
///
/// What the variable held *before* the loop is put back rather than
/// dropped, for a target the binding then does not reach (a variable
/// nested inside a destructuring pattern).  Every target it does reach,
/// it rebinds, to `mixed` when nothing settles the element type.
/// Clearing the entry first also drops the synthetic `$step['fo']` keys
/// and the proofs recorded against them, which the rebinding invalidates
/// whether or not a type replaces them.
///
/// Without a `pre_loop_scope` the target is left unbound, which is what a
/// loop over an array known to be empty gives it: no entry ever reaches it.
pub(crate) fn reset_foreach_target(
    expr: &Expression<'_>,
    scope: &mut ScopeState,
    pre_loop_scope: Option<&ScopeState>,
) {
    let inner = if let Expression::UnaryPrefix(up) = expr
        && matches!(up.operator, UnaryPrefixOperator::Reference(_))
    {
        up.operand
    } else {
        expr
    };
    match inner {
        Expression::Variable(Variable::Direct(dv)) => {
            let var_name = bytes_to_str(dv.name);
            scope.remove(var_name);
            scope.invalidate_dependent_keys(var_name);
            if let Some(pre_loop_scope) = pre_loop_scope
                && pre_loop_scope.contains(var_name)
            {
                let before = pre_loop_scope.get(var_name);
                if before.is_empty() {
                    scope.set_empty(var_name);
                } else {
                    scope.set(var_name, before.to_vec());
                }
            }
        }
        // Destructuring targets: `foreach ($rows as [$a, $b])` binds
        // every variable in the pattern, each one just as fresh.
        Expression::Array(arr) => {
            for elem in arr.elements.iter() {
                reset_foreach_destructured_element(elem, scope, pre_loop_scope);
            }
        }
        Expression::List(list) => {
            for elem in list.elements.iter() {
                reset_foreach_destructured_element(elem, scope, pre_loop_scope);
            }
        }
        _ => {}
    }
}

/// Whether the destructuring pattern `expr` binds the variable `name`,
/// at any depth.
fn destructures_variable(expr: &Expression<'_>, name: &str) -> bool {
    let mut elements = match expr {
        Expression::Array(arr) => arr.elements.iter(),
        Expression::List(list) => list.elements.iter(),
        _ => return false,
    };
    elements.any(|elem| {
        let target = match elem {
            ArrayElement::KeyValue(kv) => kv.value,
            ArrayElement::Value(val) => val.value,
            _ => return false,
        };
        match target {
            Expression::Variable(Variable::Direct(dv)) => bytes_to_str(dv.name) == name,
            _ => destructures_variable(target, name),
        }
    })
}

fn reset_foreach_destructured_element(
    elem: &ArrayElement<'_>,
    scope: &mut ScopeState,
    pre_loop_scope: Option<&ScopeState>,
) {
    match elem {
        ArrayElement::KeyValue(kv) => reset_foreach_target(kv.value, scope, pre_loop_scope),
        ArrayElement::Value(val) => reset_foreach_target(val.value, scope, pre_loop_scope),
        _ => {}
    }
}

/// What a `foreach` binds its targets to at the top of every iteration:
/// the iterable's key and element types, overridden by the inline
/// `/** @var Type $var */` docblocks above the loop.
struct ForeachBinding<'b> {
    foreach: &'b Foreach<'b>,
    /// The iterable expression's type.
    iter_type: Option<PhpType>,
    value_var_name: Option<String>,
    key_var_name: Option<String>,
    value_docblock_override: Option<Vec<ResolvedType>>,
    key_docblock_override: Option<Vec<ResolvedType>>,
    /// Inline `@var` docblocks naming variables of a destructuring value
    /// target (`foreach ($rows as [$id, $name])`).
    destructured_docblock_overrides: Vec<(String, Vec<ResolvedType>)>,
}

impl<'b> ForeachBinding<'b> {
    fn new(foreach: &'b Foreach<'b>, iter_type: Option<PhpType>, ctx: &ForwardWalkCtx<'_>) -> Self {
        let value_var_name = match &foreach.target {
            ForeachTarget::Value(val) => extract_foreach_var_name(val.value),
            ForeachTarget::KeyValue(kv) => extract_foreach_var_name(kv.value),
        };
        let key_var_name = match &foreach.target {
            ForeachTarget::Value(_) => None,
            ForeachTarget::KeyValue(kv) => extract_foreach_var_name(kv.key),
        };

        // Docblock fallback: when `bind_foreach_value`/`bind_foreach_key`
        // could not determine the element type from the iterable (e.g. the
        // iterable is `mixed` or a bare `array`), check for inline
        // `/** @var Type $var */` docblock(s) preceding the foreach keyword
        // and use them to seed the key and/or value variables.  @var
        // annotations are explicit developer overrides that take priority
        // over types inferred from the iterable.
        let mut value_docblock_override: Option<Vec<ResolvedType>> = None;
        let mut key_docblock_override: Option<Vec<ResolvedType>> = None;
        let mut destructured_docblock_overrides: Vec<(String, Vec<ResolvedType>)> = Vec::new();
        let foreach_offset = foreach.foreach.span().start.offset as usize;
        if let Some(doc_text) = var_docblock_above(ctx.file.content, foreach_offset) {
            for (doc_var, php_type) in &parse_var_docblock_pairs(&doc_text) {
                if value_var_name.as_ref() == Some(doc_var) {
                    value_docblock_override = Some(resolve_type_to_resolved_types(php_type, ctx));
                }
                if key_var_name.as_ref() == Some(doc_var) {
                    key_docblock_override = Some(resolve_type_to_resolved_types(php_type, ctx));
                }
                let value_target = match &foreach.target {
                    ForeachTarget::Value(val) => val.value,
                    ForeachTarget::KeyValue(kv) => kv.value,
                };
                if value_var_name.is_none() && destructures_variable(value_target, doc_var) {
                    destructured_docblock_overrides.push((
                        doc_var.clone(),
                        resolve_type_to_resolved_types(php_type, ctx),
                    ));
                }
            }
        }

        Self {
            foreach,
            iter_type,
            value_var_name,
            key_var_name,
            value_docblock_override,
            key_docblock_override,
            destructured_docblock_overrides,
        }
    }

    /// Bind the value variable (and optionally the key variable) for one
    /// iteration.
    fn bind(&self, scope: &mut ScopeState, ctx: &ForwardWalkCtx<'_>) {
        match &self.foreach.target {
            ForeachTarget::Value(val) => {
                bind_foreach_value(val.value, &self.iter_type, scope, ctx);
            }
            ForeachTarget::KeyValue(kv) => {
                bind_foreach_key(kv.key, &self.iter_type, scope, ctx);
                bind_foreach_value(kv.value, &self.iter_type, scope, ctx);
            }
        }
        // Apply docblock overrides (overwrites bind_foreach_key/value results).
        if let Some(ref resolved) = self.value_docblock_override
            && let Some(ref vn) = self.value_var_name
        {
            scope.set(vn, resolved.clone());
        }
        if let Some(ref resolved) = self.key_docblock_override
            && let Some(ref kn) = self.key_var_name
        {
            scope.set(kn, resolved.clone());
        }
        for (name, resolved) in &self.destructured_docblock_overrides {
            scope.set(name, resolved.clone());
        }
        if self.value_docblock_override.is_none() {
            record_key_value_pairing(self.foreach, self.iter_type.as_ref(), scope, ctx);
        }
        record_existing_keys(self.foreach, scope);
        bind_reference_to_visited_entry(self.foreach, self.iter_type.as_ref(), scope);
    }

    /// Undo what the previous iteration wrote to the targets (see
    /// [`reset_foreach_target`]).
    fn reset(&self, scope: &mut ScopeState, pre_loop_scope: Option<&ScopeState>) {
        match &self.foreach.target {
            ForeachTarget::Value(val) => reset_foreach_target(val.value, scope, pre_loop_scope),
            ForeachTarget::KeyValue(kv) => {
                reset_foreach_target(kv.key, scope, pre_loop_scope);
                reset_foreach_target(kv.value, scope, pre_loop_scope);
            }
        }
    }
}

/// Process a `foreach` statement.
pub(crate) fn process_foreach<'b>(
    foreach: &'b Foreach<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // The iterable expression is an expression position like any other,
    // so the writes it makes and the narrowing its own short-circuit
    // chains, ternary branches and `match (true)` arms prove have to reach
    // the code inside them.
    // `foreach ($t instanceof UnionType ? $t->getTypes() : [$t] as $inner)`
    // reads `getTypes()` off the narrowed subject, not the declared one.
    process_expr(foreach.expression, scope, ctx);

    let binding = ForeachBinding::new(
        foreach,
        resolve_foreach_iterable_type(foreach, scope, ctx),
        ctx,
    );
    let iter_type = &binding.iter_type;

    let pre_loop_scope = scope.clone();

    // ── Assignment-depth-bounded loop iteration ─────────────────
    //
    // Walk the body once (always needed).  Then check whether any
    // variable types changed compared to the pre-loop scope.  Only
    // re-walk if there are actual changes AND the assignment depth
    // requires further propagation.  This matches Mago's approach:
    // the fixed-point check happens BEFORE the expensive re-walk,
    // not after.
    let body_stmts: Vec<&Statement<'b>> = match &foreach.body {
        ForeachBody::Statement(inner) => vec![*inner],
        ForeachBody::ColonDelimited(body) => body.statements.iter().collect(),
    };
    let assignments = known_loop_assignments(ctx, foreach.span(), scope, || {
        loop_assignments(&body_stmts, std::iter::empty(), Some(foreach), scope)
    });

    let loop_ctxs = LoopBodyCtxs::new(
        ctx,
        foreach.span(),
        match &foreach.body {
            ForeachBody::Statement(inner) => inner.span(),
            ForeachBody::ColonDelimited(body) => body.span(),
        },
    );
    let cursor_in_body = loop_ctxs.cursor_in_body;

    // The targets take a new value on the first pass as on every later one,
    // so what was recorded against their old value (a check on `$map[$key]`
    // made before the loop) goes before they are bound.
    binding.reset(scope, Some(&pre_loop_scope));
    // The body only runs for an entry, so the collection is not empty when
    // the loop is entered.  Each later pass also starts from where the one
    // before it left the collection, which may have removed every entry, so
    // the entry is what joins it rather than what it is narrowed to.  The
    // narrowing comes ahead of the binding, which a target reusing the
    // collection's name (`foreach ($rows as $rows)`) overrides.
    let narrowed_entry =
        enter_non_empty_collection(foreach, iter_type.as_ref(), scope, ctx).then(|| {
            let mut entry = pre_loop_scope.clone();
            enter_non_empty_collection(foreach, iter_type.as_ref(), &mut entry, ctx);
            entry
        });
    let loop_entry_scope = narrowed_entry.as_ref().unwrap_or(&pre_loop_scope);
    // A target can write an array the passes before wrote too.
    let bind_ctx = &loop_ctxs.body_ctx;
    binding.bind(scope, bind_ctx);

    // What one entry looks like before the body has said anything about
    // it, which is the baseline the loop's own guards narrow.
    let entry_value_types: Option<Vec<ResolvedType>> = binding
        .value_var_name
        .as_ref()
        .map(|vn| scope.get(vn).to_vec());

    // A loop that walks an array's own keys and unconditionally writes the
    // entry at each key it visits (`foreach ($pairs as $cn => $_)` /
    // `foreach (array_keys($pairs) as $cn)` with `$pairs[$cn][...] = …` in
    // the body) rewrites every entry the array has, whether it has one or
    // a thousand.  An empty array has no entries to leave behind, so the
    // claim holds vacuously when the loop does not run at all — see
    // `own_key_write_element` below for where this is applied.
    let own_key_write_target = foreach_own_keys(foreach)
        .filter(|(array_var, key_var)| body_writes_own_key(&body_stmts, array_var, key_var));

    let carried_key_writes = carried_key_writes(foreach, &body_stmts);

    // A `foreach` over an array the engine watched being built and knows
    // is still empty runs zero times, so it cannot change any type.  The
    // body is still walked so that a cursor or diagnostic inside it is
    // answered, but its writes are dropped afterwards.
    //
    // Keeping them would poison an enclosing loop's fixed point: the
    // first walk of an outer loop reaches an inner `foreach` over the
    // accumulator before anything has been written to it, and the
    // unresolved element types that walk produces would be unioned into
    // the accumulator for good, so the element type never converges.
    //
    // No entry is ever bound to the targets either, so the body does not
    // see whatever an outer variable of the same name held before the loop.
    if iter_type
        .as_ref()
        .is_some_and(|it| it.is_empty_array_shape())
    {
        binding.reset(scope, None);
        let exit_frame = ExitFrameGuard::push(ctx.flow);
        walk_body_forward(body_stmts.iter().copied(), scope, &loop_ctxs.body_ctx);
        exit_frame.pop();
        // A cursor inside the body is answered by the walk that stopped at
        // it, as for any other loop below.
        if !loop_ctxs.answers_cursor() {
            *scope = pre_loop_scope;
        }
        return;
    }

    // What the body left in the carried keys, taken before the join with
    // the pre-loop scope, which reads a key only the body holds afresh.
    let mut carried: Vec<(&str, Vec<ResolvedType>)> = Vec::new();
    let exit_frame = ExitFrameGuard::push(ctx.flow);
    if let (Some((array, key_var)), Some(value_var)) = (
        own_key_write_target.as_ref(),
        binding.value_var_name.as_ref(),
    ) {
        set_visited_entry(
            ctx.flow,
            VisitedEntry {
                element: format!("{array}[{key_var}]"),
                array: array.clone(),
                key_var: key_var.clone(),
                value_var: value_var.clone(),
            },
        );
    }
    walk_loop_body_to_fixed_point(
        &body_stmts,
        scope,
        LoopWalk {
            max_passes: max_passes(foreach, iter_type.as_ref()),
            ..loop_ctxs.walk(loop_entry_scope, &assignments)
        },
        |next_scope, point| match point {
            LoopSeedPoint::AfterBody => {
                carried = carried_key_writes
                    .iter()
                    .filter_map(|key| {
                        let types = next_scope.get(key);
                        (!types.is_empty()).then(|| (key.as_str(), types.to_vec()))
                    })
                    .collect();
            }
            LoopSeedPoint::Entry => {
                // A key both sides of the join held keeps the joined value.
                for (key, types) in carried.iter_mut() {
                    let joined = next_scope.get(key);
                    if !joined.is_empty() {
                        *types = joined.to_vec();
                    }
                }
                // Re-bind the foreach variables for the next iteration,
                // discarding what the previous one wrote to them.
                binding.reset(next_scope, Some(&pre_loop_scope));
                binding.bind(next_scope, bind_ctx);
                for (key, types) in carried.drain(..) {
                    if !next_scope.contains(key) {
                        next_scope.set(key, types);
                    }
                }
            }
        },
    );

    let exits = exit_frame.pop();

    // A cursor inside the body is answered by the walk that stopped at it.
    // Everything below describes the state after the loop, and merging in
    // the pre-loop scope (the loop might not run) would bring back what an
    // enclosing loop's earlier pass left in a variable the body has since
    // reassigned above the cursor.
    if loop_ctxs.answers_cursor() {
        return;
    }

    if !pre_loop_scope.unreachable
        && let Some(unrolled) =
            unrolled_literal_foreach(&binding, &body_stmts, &pre_loop_scope, ctx)
    {
        *scope = unrolled;
        return;
    }

    // An iterable that proves it has entries — a non-empty array literal,
    // or a type refined to `non-empty-array`/`non-empty-list`/a required
    // shape entry — runs the body at least once, so what was known before
    // the loop is not an alternative to what the body left behind.  The
    // pre-loop sentinel (`$max = null` ahead of a loop that always
    // assigns) would otherwise survive the whole loop.  A body that never
    // falls out of its own bottom leaves only its `break` edges.
    let body_always_runs = is_non_empty_array_literal(foreach.expression)
        || iter_type
            .as_ref()
            .is_some_and(PhpType::is_provably_non_empty);

    // Snapshot the array's freshly-written type here, while `scope` still
    // holds the raw post-body state: it is what every entry looks like
    // after the write the loop applies to the key it is visiting. A
    // `break` leaves some entries unvisited (and so unwritten), so the
    // rewrite-every-entry claim only holds when the loop always runs to
    // its own end, and while the key the body wrote through is still the
    // one the loop bound: a body that reassigned it wrote somewhere else.
    let own_key_write_element = own_key_write_target
        .as_ref()
        .filter(|(array_var, key_var)| {
            exits.breaks.is_empty()
                && !scope.unreachable
                && scope.is_existing_key(array_var, key_var)
        })
        .and_then(|(array_var, key_var)| {
            let written = scope.get(array_var);
            if written.is_empty() {
                return None;
            }
            // The write joined the new entry with the entries not visited
            // yet, but by the end of the loop every entry was visited, so
            // each holds what the body left at the key it was visiting.
            // The writes made the array non-empty, which only holds after
            // the loop when the loop is known to run.
            let element = format!("{array_var}[{key_var}]");
            let visited = scope.get(&element);
            let rewritten = (!visited.is_empty())
                .then(|| {
                    with_element_type(
                        &ResolvedType::types_joined(written),
                        &ResolvedType::types_joined(visited),
                    )
                })
                .flatten();
            let rewritten = match rewritten {
                Some(array) if body_always_runs => vec![ResolvedType::from_type_string(array)],
                Some(array) => vec![ResolvedType::from_type_string(possibly_empty_form(&array))],
                None if body_always_runs => written.to_vec(),
                None => written
                    .iter()
                    .map(|resolved| {
                        let mut resolved = resolved.clone();
                        resolved.type_string = possibly_empty_form(&resolved.type_string);
                        resolved
                    })
                    .collect(),
            };
            Some((array_var.clone(), rewritten))
        });

    let written_element = if cursor_in_body {
        None
    } else {
        by_ref_written_element(foreach, entry_value_types.as_deref(), scope, &exits.breaks)
    };
    let iterated_before = written_element
        .as_ref()
        .map(|(name, _)| pre_loop_scope.get(name).to_vec());

    // A loop that started out unreachable (the branch it lives in was
    // already proven impossible) has no live "might not run" alternative
    // to protect: `pre_loop_scope` is exactly as dead as what the body
    // produced, so merging the two is not a real join, just
    // `merge_branch`'s "an unreachable side contributes nothing" rule
    // discarding whatever the body actually assigned.  Keeping the walked
    // state instead matches how a plain assignment in the same dead
    // branch already behaves — it is not reverted just because it went
    // through a loop.
    if !body_always_runs && !pre_loop_scope.unreachable {
        // The iterable might be empty, so the loop body might not execute
        // at all.  Merge with the pre-loop scope.  As at the end of an
        // `if`, a member or offset key only one path holds says nothing
        // about the other: `$a['k']` written in the body may still hold
        // what it held before the loop.
        let post_loop = std::mem::replace(scope, pre_loop_scope);
        scope.merge_branch_rereading_one_sided_keys(&post_loop);
    }

    // A path that broke out never reached the end of the body, so the
    // fall-through alone does not describe it.
    if !cursor_in_body {
        merge_exit_edges(scope, &exits.breaks);
        if let (Some((name, element)), Some(before)) = (written_element, iterated_before) {
            write_back_by_ref_element(&name, element, &before, scope);
        }
        if let Some((array_var, types)) = own_key_write_element {
            scope.set(&array_var, types);
        }
        if body_always_runs && exits.breaks.is_empty() {
            mark_visited_keys_written(foreach, &body_stmts, iter_type.as_ref(), scope);
        }
        narrow_iterated_collection(
            foreach,
            &body_stmts,
            iter_type.as_ref(),
            entry_value_types.as_deref(),
            scope,
            ctx,
        );
    }
}

/// How many entries a `foreach` over literals may have to be walked once
/// per entry.
const MAX_UNROLLED_ENTRIES: usize = 8;

/// How many such loops may be unrolled inside one another, so that the
/// walks of nested ones do not multiply without bound.
const MAX_UNROLL_NESTING: u32 = 2;

thread_local! {
    /// How many [`unrolled_literal_foreach`] walks are in progress on this
    /// thread. Set and cleared within one synchronous walk.
    static UNROLL_NESTING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The scope after a `foreach` over a short list of literals, walked once
/// per entry in order with the targets bound to that entry.
///
/// The fixed-point walk binds the value variable to every entry at once, so
/// a body that writes what each entry names under that same name
/// (`$sub[$name] = $node->$name`) gives every key every value. Walking the
/// entries one by one keeps each write with its own entry, and each pass
/// starts where the one before it ended, which is what running the loop
/// does. The fixed-point walk still answers a cursor inside the body and
/// records the diagnostic snapshots there, since those describe every
/// entry; these walks record nothing.
///
/// `None` unless the iterable is a sealed shape of at most
/// [`MAX_UNROLLED_ENTRIES`] required entries, each holding a scalar
/// literal, bound to plain variables with no `@var` override.
fn unrolled_literal_foreach<'b>(
    binding: &ForeachBinding<'b>,
    body_stmts: &[&'b Statement<'b>],
    pre_loop_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ScopeState> {
    if binding.value_docblock_override.is_some()
        || binding.key_docblock_override.is_some()
        || !binding.destructured_docblock_overrides.is_empty()
    {
        return None;
    }
    let plain_variable =
        |expr: &Expression<'_>| matches!(expr, Expression::Variable(Variable::Direct(_)));
    let targets_plain = match &binding.foreach.target {
        ForeachTarget::Value(val) => plain_variable(val.value),
        ForeachTarget::KeyValue(kv) => plain_variable(kv.key) && plain_variable(kv.value),
    };
    if !targets_plain {
        return None;
    }
    let iter_type = binding.iter_type.as_ref()?;
    if iter_type.as_unsealed_shape().is_some() {
        return None;
    }
    let TypeKind::ArrayShape(entries, _) = iter_type.kind() else {
        return None;
    };
    if entries.is_empty()
        || entries.len() > MAX_UNROLLED_ENTRIES
        || entries
            .iter()
            .any(|entry| entry.optional || entry.value_type.as_literal().is_none())
    {
        return None;
    }
    let keys = crate::php_type::runtime_shape_keys(entries)?;
    if UNROLL_NESTING.with(|nesting| nesting.get()) >= MAX_UNROLL_NESTING {
        return None;
    }
    UNROLL_NESTING.with(|nesting| nesting.set(nesting.get() + 1));
    struct NestingGuard;
    impl Drop for NestingGuard {
        fn drop(&mut self) {
            UNROLL_NESTING.with(|nesting| nesting.set(nesting.get().saturating_sub(1)));
        }
    }
    let _nesting = NestingGuard;
    let _suspended = suspend_snapshot_recording();

    // Each pass walks the body as the code the unrolled loop is, in the
    // context around the loop, with no cursor to stop at.
    let walk_ctx = ctx.with_cursor_offset(u32::MAX);
    let mut scope = pre_loop_scope.clone();
    let exit_frame = ExitFrameGuard::push(ctx.flow);
    let mut breaks: Vec<ScopeState> = Vec::new();
    for (index, (entry, key)) in entries.iter().zip(keys).enumerate() {
        if scope.unreachable {
            break;
        }
        let one = ForeachBinding {
            foreach: binding.foreach,
            iter_type: Some(PhpType::array_shape(vec![crate::php_type::ShapeEntry {
                key: Some(key),
                value_type: entry.value_type.clone(),
                optional: false,
            }])),
            value_var_name: binding.value_var_name.clone(),
            key_var_name: binding.key_var_name.clone(),
            value_docblock_override: None,
            key_docblock_override: None,
            destructured_docblock_overrides: Vec::new(),
        };
        if index > 0 {
            one.reset(&mut scope, Some(pre_loop_scope));
        }
        one.bind(&mut scope, &walk_ctx);
        clear_exit_frame(ctx.flow);
        walk_body_forward(body_stmts.iter().copied(), &mut scope, &walk_ctx);
        if !scope.unreachable && super::loops::body_always_leaves(body_stmts, &scope, &walk_ctx) {
            scope.unreachable = true;
        }
        drain_continue_edges(ctx.flow, &mut scope);
        breaks.extend(
            ctx.flow
                .exit_edges
                .borrow_mut()
                .last_mut()
                .map(|frame| std::mem::take(&mut frame.breaks))
                .unwrap_or_default(),
        );
    }
    exit_frame.pop();
    merge_exit_edges(&mut scope, &breaks);
    Some(scope)
}

/// `array` with every entry's value replaced by `element`, keeping its key
/// type and list-ness. `None` unless every alternative of `array` is a
/// generic array or list.
fn with_element_type(array: &PhpType, element: &PhpType) -> Option<PhpType> {
    let members = array
        .union_members()
        .into_iter()
        .map(|member| {
            if member.as_unsealed_shape().is_some() {
                return None;
            }
            // An array that says nothing about its entries holds `element`
            // in each, under the keys it had.
            if let TypeKind::Named(name) = member.kind()
                && matches!(
                    name.as_str(),
                    "array" | "non-empty-array" | "list" | "non-empty-list"
                )
            {
                return Some(PhpType::generic_atom(*name, vec![element.clone()]));
            }
            let TypeKind::Generic(generic) = member.kind() else {
                return None;
            };
            let name = generic.name.as_str();
            let args = match (name, generic.args.as_slice()) {
                ("array" | "non-empty-array", [key, _]) => vec![key.clone(), element.clone()],
                ("array" | "non-empty-array" | "list" | "non-empty-list", [_]) => {
                    vec![element.clone()]
                }
                _ => return None,
            };
            Some(PhpType::generic_atom(generic.name, args))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(PhpType::union(members))
}

/// `array` with a `non-empty-array<…>` or `non-empty-list<…>` alternative
/// widened to the array it is when it may be empty.
fn possibly_empty_form(array: &PhpType) -> PhpType {
    PhpType::union(
        array
            .union_members()
            .into_iter()
            .map(|member| match member.kind() {
                TypeKind::Generic(generic) if member.as_unsealed_shape().is_none() => {
                    let name = match generic.name.as_str() {
                        "non-empty-array" => atom("array"),
                        "non-empty-list" => atom("list"),
                        _ => return member.clone(),
                    };
                    PhpType::generic_atom(name, generic.args.clone())
                }
                _ => member.clone(),
            })
            .collect(),
    )
}

/// The synthetic keys of the arrays a keyed `foreach` writes at the key
/// it is visiting on every path through its body, which the next
/// iteration's rebind must carry over.
///
/// A dynamic-key write onto some *other* array (`$out[$k] = …`, unlike an
/// own-key write's self-mutating `$pairs[$cn] = …`) that runs on every
/// path through the body describes that array's element at whatever key
/// the loop is currently visiting — a fact that stays true regardless of
/// which concrete key that is, and so survives the key variable's rebind
/// between fixed-point passes. Without this, the rebind's blanket
/// invalidation of synthetic keys reading the old key
/// (`reset_foreach_target`) drops it, and the next pass falls back to the
/// array's own general element type, which a loop write always widens
/// scalar literals in (see
/// `array_shape_writes::merge_nested_array_write_inner`).
fn carried_key_writes(foreach: &Foreach<'_>, body_stmts: &[&Statement<'_>]) -> Vec<String> {
    let ForeachTarget::KeyValue(kv) = &foreach.target else {
        return Vec::new();
    };
    let Expression::Variable(Variable::Direct(dv)) = kv.key else {
        return Vec::new();
    };
    let key_var = bytes_to_str(dv.name);
    always_written_array_vars(body_stmts, key_var, KeyWrite::Direct)
        .into_iter()
        .filter_map(|array_var| array_write_synthetic_key(&array_var, &[kv.key]))
        .collect()
}

/// Make the entries a loop wrote at every key it visited required.
///
/// ```php
/// $result = [];
/// foreach (['a', 'b'] as $k) {
///     $result[$k] = true;
/// }
/// // array{a: true, b: true}
/// ```
///
/// Each write lands on one of the keys the loop variable can hold, which
/// only makes each of them a possible entry (`array{a?: true, b?: true}`).
/// A loop over a shape visits every entry the shape requires, though, so
/// when the body writes through the loop variable on every path, never
/// skips ahead with `continue`, and never reassigns the variable, every
/// entry a required key (or a required entry's literal value) names was
/// written by the time the loop ends. An entry the iterated shape leaves
/// optional stays optional.
///
/// When the loop visits no entry it can name (a `non-empty-array<K, V>`,
/// or a shape whose values are not literals), the written array still
/// gained at least one entry, so it becomes non-empty instead: an
/// all-optional shape generalizes to `non-empty-array<K, V>`, the way
/// PHPStan widens it, so reading a key neither adds `null` nor claims an
/// entry that may be missing. The caller has already checked that the
/// body runs and that nothing broke out of it.
fn mark_visited_keys_written(
    foreach: &Foreach<'_>,
    body_stmts: &[&Statement<'_>],
    iter_type: Option<&PhpType>,
    scope: &mut ScopeState,
) {
    let Some(iter_type) = iter_type else {
        return;
    };
    if body_stmts.iter().any(|stmt| statement_may_continue(stmt)) {
        return;
    }
    let (keys_visited, values_visited) = match iter_type.kind() {
        TypeKind::ArrayShape(entries, _) => {
            let Some(runtime_keys) = crate::php_type::runtime_shape_keys(entries) else {
                return;
            };
            let keys: Vec<String> = entries
                .iter()
                .zip(runtime_keys)
                .filter(|(entry, key)| !entry.optional && !key.contains("::"))
                .map(|(_, key)| key)
                .collect();
            let values: Vec<String> = entries
                .iter()
                .filter(|entry| !entry.optional)
                .filter_map(|entry| {
                    if let Some(class) = entry.value_type.as_class_name_literal() {
                        return Some(crate::php_type::class_name_shape_key(class));
                    }
                    let literal = entry.value_type.as_literal()?;
                    match literal {
                        LiteralValue::Int(raw) => Some(raw.to_string()),
                        LiteralValue::String(_) => {
                            literal.string_content().map(std::borrow::Cow::into_owned)
                        }
                        LiteralValue::Float(_) => None,
                    }
                })
                .collect();
            (keys, values)
        }
        _ => (Vec::new(), Vec::new()),
    };
    let candidates: Vec<(&Expression<'_>, Vec<String>)> = match &foreach.target {
        ForeachTarget::KeyValue(kv) => vec![(kv.key, keys_visited), (kv.value, values_visited)],
        ForeachTarget::Value(val) => vec![(val.value, values_visited)],
    };
    let mut assigned = HashMap::new();
    for stmt in body_stmts {
        collect_assignment_deps(stmt, &mut assigned);
    }
    for (loop_var, visited) in candidates {
        let Expression::Variable(Variable::Direct(dv)) = loop_var else {
            continue;
        };
        let loop_var = bytes_to_str(dv.name);
        if !assigned.contains_key(loop_var) {
            mark_keys_written(body_stmts, loop_var, &visited, scope);
        }
    }
}

/// Make the entries under `visited` required in every array the body
/// writes through `loop_var` on every path, or, with nothing in `visited`,
/// mark those arrays non-empty.
fn mark_keys_written(
    body_stmts: &[&Statement<'_>],
    loop_var: &str,
    visited: &[String],
    scope: &mut ScopeState,
) {
    for array_var in always_written_array_vars(body_stmts, loop_var, KeyWrite::AnyDepth) {
        let Some(current) = scope.get(&array_var).last().map(|rt| &rt.type_string) else {
            continue;
        };
        let Some(written) = current.shape_entries() else {
            if visited.is_empty() && scope.get(&array_var).len() == 1 {
                let non_empty = current.non_empty_array_form();
                if &non_empty != current {
                    scope.set(&array_var, vec![ResolvedType::from_type_string(non_empty)]);
                }
            }
            continue;
        };
        if visited.is_empty() {
            if written.iter().all(|entry| entry.optional)
                && let Some(general) = non_empty_generalized_shape(written)
            {
                scope.set(&array_var, vec![ResolvedType::from_type_string(general)]);
            }
            continue;
        }
        let Some(written_keys) = crate::php_type::runtime_shape_keys(written) else {
            continue;
        };
        if !visited.iter().all(|key| written_keys.contains(key)) {
            continue;
        }
        let promoted: Vec<crate::php_type::ShapeEntry> = written
            .iter()
            .zip(&written_keys)
            .map(|(entry, key)| crate::php_type::ShapeEntry {
                optional: entry.optional && !visited.contains(key),
                ..entry.clone()
            })
            .collect();
        scope.set(
            &array_var,
            vec![ResolvedType::from_type_string(PhpType::array_shape(
                promoted,
            ))],
        );
    }
}

/// `non-empty-array<K, V>` for a shape known to hold at least one of its
/// entries, keeping the literal keys it names (`array{dk?: T, en?: T}` →
/// `non-empty-array<'dk'|'en', T>`).
///
/// Returns `None` for an empty shape, or one keyed by a constant known only
/// by its spelling.
fn non_empty_generalized_shape(entries: &[crate::php_type::ShapeEntry]) -> Option<PhpType> {
    let runtime_keys = crate::php_type::runtime_shape_keys(entries)?;
    if runtime_keys.is_empty() {
        return None;
    }
    let mut keys = Vec::with_capacity(runtime_keys.len());
    for key in &runtime_keys {
        keys.push(crate::php_type::shape_key_literal(key)?);
    }
    let mut values: Vec<PhpType> = Vec::new();
    for entry in entries {
        if !values.contains(&entry.value_type) {
            values.push(entry.value_type.clone());
        }
    }
    Some(PhpType::generic_atom(
        atom("non-empty-array"),
        vec![PhpType::union(keys), PhpType::union(values)],
    ))
}

/// Whether a statement in a loop body may skip ahead to the next iteration,
/// or a `continue` inside a nested structure may do so on its behalf.
fn statement_may_continue(stmt: &Statement<'_>) -> bool {
    continue_reaches_loop(stmt, 0)
}

/// [`statement_may_continue`] for a statement nested `depth` loops or
/// `switch`es inside the loop body.
///
/// PHP counts a `switch` as a loop for `continue`, so a bare `continue`
/// inside either only reaches the inner structure; it takes
/// `continue N` with `N` above `depth` to skip the rest of this loop's
/// iteration. A level that is not an integer literal is taken to reach it,
/// and so is a `goto`, which may jump anywhere.
fn continue_reaches_loop(stmt: &Statement<'_>, depth: u32) -> bool {
    match stmt {
        Statement::Continue(cont) => {
            let level = match cont.level {
                None => Some(1),
                Some(_) => super::loop_control::exit_level(cont.level),
            };
            level.is_none_or(|level| level > depth)
        }
        Statement::Goto(_) => true,
        Statement::Foreach(_)
        | Statement::For(_)
        | Statement::While(_)
        | Statement::DoWhile(_)
        | Statement::Switch(_) => crate::parser::any_nested_statement(stmt, |inner| {
            continue_reaches_loop(inner, depth + 1)
        }),
        _ => crate::parser::any_nested_statement(stmt, |inner| continue_reaches_loop(inner, depth)),
    }
}

/// Record what each key of an iterated shape pairs with, so narrowing the
/// key variable narrows the value it was read with.
///
/// ```php
/// /** @var array{psr-4?: array<string, string>, classmap?: list<string>} $data */
/// foreach ($data as $key => $value) {
///     if ($key === 'classmap') {
///         $value;        // list<string>
///         $data[$key];   // list<string>
///     }
/// }
/// ```
///
/// Each shape entry becomes a proof held by the key variable: once the key
/// is shown to be that entry's key, the value variable and the offset read
/// `$data[$key]` hold that entry's value type.  The entry cannot be missing
/// there, since the loop is visiting it.  Reassigning the key drops every
/// proof, and reassigning the value or the array drops the one about it
/// (see [`ScopeState::invalidate_proofs`]), so the pairing only lasts as
/// long as they still describe the same iteration.
fn record_key_value_pairing(
    foreach: &Foreach<'_>,
    iter_type: Option<&PhpType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let ForeachTarget::KeyValue(kv) = &foreach.target else {
        return;
    };
    let Expression::Variable(Variable::Direct(key_dv)) = kv.key else {
        return;
    };
    let Some(TypeKind::ArrayShape(entries, _)) = iter_type.map(PhpType::kind) else {
        return;
    };
    if entries.len() < 2 {
        return;
    }
    let key_var = bytes_to_str(key_dv.name);
    let value_var = extract_foreach_var_name(kv.value);
    let element_key = condition_facts::expr_to_subject_key(foreach.expression)
        .map(|base| format!("{base}[{key_var}]"));
    let targets: Vec<crate::atom::Atom> = value_var
        .iter()
        .map(|v| atom(v))
        .chain(element_key.iter().map(|k| atom(k)))
        .collect();
    if targets.is_empty() {
        return;
    }

    let mut proofs = Vec::with_capacity(entries.len() * targets.len());
    let mut position = 0usize;
    for entry in entries.iter() {
        let key = match entry.key.as_deref() {
            None => {
                position += 1;
                PhpType::literal_int((position - 1).to_string())
            }
            // Only known by its spelling, so no key comparison can match it.
            Some(key) if key.contains("::") => continue,
            Some(key) if crate::php_type::is_canonical_int_key(key) => PhpType::literal_int(key),
            Some(key) => PhpType::literal_string_value(key),
        };
        let trigger: super::scope_state::ProofTypes =
            std::sync::Arc::from([ResolvedType::from_type_string(key)]);
        let types: super::scope_state::ProofTypes =
            ctx.resolved_types_for(entry.value_type.clone()).into();
        for target in &targets {
            proofs.push(super::scope_state::ImpliedNarrowing {
                trigger: super::scope_state::ProofTrigger::Within(trigger.clone()),
                key: *target,
                types: types.clone(),
            });
        }
    }
    // The key variable was just rebound, so whatever it stood for on the
    // previous iteration is gone.
    scope.implied_narrowings.insert(atom(key_var), proofs);
}

/// Record that the key a `foreach` binds is one the iterated array has, so a
/// write through it inside the body lands on an entry that already exists.
fn record_existing_keys(foreach: &Foreach<'_>, scope: &mut ScopeState) {
    match &foreach.target {
        ForeachTarget::KeyValue(kv) => {
            let Expression::Variable(Variable::Direct(key_dv)) = kv.key else {
                return;
            };
            let Some(subject) = condition_facts::expr_to_subject_key(foreach.expression) else {
                return;
            };
            let value_var = match kv.value {
                Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
                _ => None,
            };
            scope.record_foreach_keys(&subject, bytes_to_str(key_dv.name), value_var);
        }
        ForeachTarget::Value(_) => {
            if let Some((array_var, key_var)) = foreach_own_keys(foreach) {
                scope.record_foreach_keys(&array_var, &key_var, None);
            }
        }
    }
}

/// The (array variable, key variable) a `foreach` binds when it walks an
/// array's own keys: `foreach ($arr as $key => $_)` or
/// `foreach (array_keys($arr) as $key)`.
///
/// Returns `None` for any other shape of iterable or target, including a
/// keyed loop over a *different* array than the one the key came from.
fn foreach_own_keys<'b>(foreach: &'b Foreach<'b>) -> Option<(String, String)> {
    if let ForeachTarget::KeyValue(kv) = &foreach.target
        && let Expression::Variable(Variable::Direct(key_var)) = kv.key
    {
        let array = match foreach.expression {
            Expression::Variable(Variable::Direct(arr_var)) => {
                bytes_to_str(arr_var.name).to_string()
            }
            Expression::Access(Access::Property(_) | Access::StaticProperty(_)) => {
                condition_facts::expr_to_subject_key(foreach.expression)?
            }
            _ => return None,
        };
        return Some((array, bytes_to_str(key_var.name).to_string()));
    }

    let ForeachTarget::Value(val) = &foreach.target else {
        return None;
    };
    let Expression::Variable(Variable::Direct(key_var)) = val.value else {
        return None;
    };
    let Expression::Call(Call::Function(call)) = foreach.expression else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    if !crate::util::strip_fqn_prefix(bytes_to_str(ident.value()))
        .eq_ignore_ascii_case("array_keys")
    {
        return None;
    }
    let mut args = call.argument_list.arguments.iter();
    let arg = args.next()?;
    if args.next().is_some() {
        return None;
    }
    let Expression::Variable(Variable::Direct(arr_var)) = condition_facts::argument_value(arg)
    else {
        return None;
    };
    Some((
        bytes_to_str(arr_var.name).to_string(),
        bytes_to_str(key_var.name).to_string(),
    ))
}

/// Whether the loop body unconditionally writes into `array_var[key_var]`
/// (optionally nested deeper, `array_var[key_var][...] = …`), the pattern
/// [`foreach_own_keys`] needs to guarantee every entry gets rewritten.
///
/// Only walks statements that always run when the body does (`Block`,
/// plain expression statements): a write nested inside an `if`/`switch`/
/// `try` may not touch every key, so it does not qualify.
fn body_writes_own_key(stmts: &[&Statement<'_>], array_var: &str, key_var: &str) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Statement::Block(block) => {
            let inner: Vec<&Statement<'_>> = block.statements.iter().collect();
            body_writes_own_key(&inner, array_var, key_var)
        }
        Statement::Expression(expr_stmt) => {
            assignment_targets_own_key(expr_stmt.expression, array_var, key_var)
        }
        _ => false,
    })
}

/// Whether `expr` is an assignment whose target is `array_var[key_var]`
/// (or a deeper access through it), as opposed to some unrelated key.
fn assignment_targets_own_key(expr: &Expression<'_>, array_var: &str, key_var: &str) -> bool {
    let Expression::Assignment(assign) = expr else {
        return false;
    };
    let outer_access = match assign.lhs {
        Expression::ArrayAccess(aa) => Some(aa),
        Expression::ArrayAppend(aa) => match aa.array {
            Expression::ArrayAccess(inner) => Some(inner),
            _ => None,
        },
        _ => None,
    };
    let Some(outer_access) = outer_access else {
        return false;
    };
    let Some((base_name, key_chain)) =
        super::super::array_shape_writes::extract_nested_array_access_chain(outer_access)
    else {
        return false;
    };
    if base_name != array_var {
        return false;
    }
    matches!(
        key_chain.first(),
        Some(Expression::Variable(Variable::Direct(dv))) if bytes_to_str(dv.name) == key_var
    )
}

/// Every array variable that a write through `key_var` (`array_var[key_var]
/// = …`, at any depth) targets on *every* path through `stmts`, following
/// an `if`/`elseif`/`else` chain whose arms all write it as long as an
/// `else` makes the chain exhaustive.
///
/// Unlike [`body_writes_own_key`] (which only trusts a write outside any
/// branch, because it doesn't need to know which array), this only needs
/// to know whether *some* array is unconditionally rewritten at the
/// current key — so a write split across an if/else, like
/// `if (…) { $out[$k] = []; } else { $out[$k] = 'toto'; }`, still counts.
fn always_written_array_vars(
    stmts: &[&Statement<'_>],
    key_var: &str,
    depth: KeyWrite,
) -> HashSet<String> {
    let mut result = HashSet::new();
    for stmt in stmts {
        result.extend(statement_always_written_array_vars(stmt, key_var, depth));
    }
    result
}

/// Which writes through the key [`always_written_array_vars`] counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyWrite {
    /// Only a write of the entry itself (`$out[$k] = …`), which says what
    /// the entry holds.
    Direct,
    /// A write below the entry too (`$out[$k]['x'] = …`, `$out[$k][] = …`),
    /// which says only that the entry is there.
    AnyDepth,
}

fn statement_always_written_array_vars(
    stmt: &Statement<'_>,
    key_var: &str,
    depth: KeyWrite,
) -> HashSet<String> {
    match stmt {
        Statement::Block(block) => {
            let inner: Vec<&Statement<'_>> = block.statements.iter().collect();
            always_written_array_vars(&inner, key_var, depth)
        }
        Statement::Expression(expr_stmt) => {
            own_key_write_array_var(expr_stmt.expression, key_var, depth)
                .into_iter()
                .collect()
        }
        Statement::If(if_stmt) => if_always_written_array_vars(if_stmt, key_var, depth),
        _ => HashSet::new(),
    }
}

/// The arrays an `if`/`elseif`/`else` chain unconditionally writes
/// through `key_var`: the intersection of what every arm guarantees,
/// since exactly one of them runs. A chain without a trailing `else`
/// guarantees nothing, since it may run none of its arms.
fn if_always_written_array_vars(
    if_stmt: &If<'_>,
    key_var: &str,
    depth: KeyWrite,
) -> HashSet<String> {
    let IfBody::Statement(body) = &if_stmt.body else {
        return HashSet::new();
    };
    let Some(else_clause) = &body.else_clause else {
        return HashSet::new();
    };
    let mut arms = vec![statement_always_written_array_vars(
        body.statement,
        key_var,
        depth,
    )];
    arms.extend(
        body.else_if_clauses
            .iter()
            .map(|clause| statement_always_written_array_vars(clause.statement, key_var, depth)),
    );
    arms.push(statement_always_written_array_vars(
        else_clause.statement,
        key_var,
        depth,
    ));
    let mut arms = arms.into_iter();
    let first = arms.next().unwrap_or_default();
    arms.fold(first, |acc, arm| acc.intersection(&arm).cloned().collect())
}

/// Whether `expr` is an assignment through `key_var` (`array_var[key_var]
/// = …`, or, at [`KeyWrite::AnyDepth`], a deeper access through it),
/// returning the array it targets.
fn own_key_write_array_var(
    expr: &Expression<'_>,
    key_var: &str,
    depth: KeyWrite,
) -> Option<String> {
    let Expression::Assignment(assign) = expr else {
        return None;
    };
    let outer_access = match assign.lhs {
        Expression::ArrayAccess(aa) => Some(aa),
        Expression::ArrayAppend(aa) if depth == KeyWrite::AnyDepth => match aa.array {
            Expression::ArrayAccess(inner) => Some(inner),
            _ => None,
        },
        _ => None,
    };
    let (base_name, key_chain) =
        super::super::array_shape_writes::extract_nested_array_access_chain(outer_access?)?;
    (matches!(
        key_chain.first(),
        Some(Expression::Variable(Variable::Direct(dv))) if bytes_to_str(dv.name) == key_var
    ) && (depth == KeyWrite::AnyDepth || key_chain.len() == 1))
        .then_some(base_name)
}

/// The element type a by-reference `foreach` leaves in the array it
/// iterated, paired with that array's variable name.
///
/// `foreach ($list as &$value)` writes through `$value` into the entry it
/// is visiting, so every entry the loop finished with holds whatever
/// `$value` held at the end of the body (the fall-through and every
/// `continue`, which the walk has already joined into `scope`). A `break`
/// leaves the entry it stopped on with the value at that point and every
/// later entry untouched, so those alternatives join in too.
///
/// Returns `None` when the loop does not iterate a plain variable by
/// reference, or when the body leaves the entries as they were.
/// How many times a `foreach` over `iter_type` runs its body at the most:
/// the most entries a sealed shape of it holds.  `None` when an alternative
/// is not a sealed array shape, or when the loop binds its value by
/// reference, which visits the entries the body appends too.
fn max_passes(foreach: &Foreach<'_>, iter_type: Option<&PhpType>) -> Option<u32> {
    let value_expr = match &foreach.target {
        ForeachTarget::Value(val) => val.value,
        ForeachTarget::KeyValue(kv) => kv.value,
    };
    if matches!(
        value_expr,
        Expression::UnaryPrefix(up) if matches!(up.operator, UnaryPrefixOperator::Reference(_))
    ) {
        return None;
    }
    let mut most = 0;
    for member in iter_type?.union_members() {
        if !member.is_array_like() || member.as_unsealed_shape().is_some() {
            return None;
        }
        most = most.max(member.shape_entries()?.len());
    }
    u32::try_from(most).ok()
}

fn by_ref_written_element(
    foreach: &Foreach<'_>,
    entry_value_types: Option<&[ResolvedType]>,
    scope: &ScopeState,
    breaks: &[ScopeState],
) -> Option<(String, PhpType)> {
    let value_expr = match &foreach.target {
        ForeachTarget::Value(val) => val.value,
        ForeachTarget::KeyValue(kv) => kv.value,
    };
    let Expression::UnaryPrefix(up) = value_expr else {
        return None;
    };
    let (UnaryPrefixOperator::Reference(_), Expression::Variable(Variable::Direct(value_var))) =
        (&up.operator, up.operand)
    else {
        return None;
    };
    let Expression::Variable(Variable::Direct(iterated)) = foreach.expression else {
        return None;
    };
    let value_name = bytes_to_str(value_var.name);
    let entry = entry_value_types.filter(|types| !types.is_empty())?;

    let mut alternatives: Vec<ResolvedType> = Vec::new();
    if !scope.unreachable {
        alternatives.extend_from_slice(scope.get(value_name));
    }
    if !breaks.is_empty() {
        for edge in breaks {
            alternatives.extend_from_slice(edge.get(value_name));
        }
        alternatives.extend_from_slice(entry);
    }
    if alternatives.is_empty() {
        return None;
    }
    let element = ResolvedType::types_joined(&alternatives);
    if element.equivalent(&ResolvedType::types_joined(entry)) {
        return None;
    }
    Some((bytes_to_str(iterated.name).to_string(), element))
}

/// Bind the variable a by-reference `foreach` targets
/// (`foreach ($rows as $key => &$row)`) to the entry of the array it is
/// visiting, so that a write to it shows in the array, and in
/// `$rows[$key]`, inside the body.
///
/// Only a plain array variable is followed, as for `$row = &$rows[$key]`.
fn bind_reference_to_visited_entry(
    foreach: &Foreach<'_>,
    iter_type: Option<&PhpType>,
    scope: &mut ScopeState,
) {
    use super::scope_state::RefTarget;
    use crate::type_engine::variable::array_shape_writes::ArrayWriteKey;

    let (key_expr, value_expr) = match &foreach.target {
        ForeachTarget::Value(val) => (None, val.value),
        ForeachTarget::KeyValue(kv) => (Some(kv.key), kv.value),
    };
    let Expression::UnaryPrefix(up) = value_expr else {
        return;
    };
    let (UnaryPrefixOperator::Reference(_), Expression::Variable(Variable::Direct(value_var))) =
        (&up.operator, up.operand)
    else {
        return;
    };
    let Expression::Variable(Variable::Direct(iterated)) = foreach.expression else {
        return;
    };
    let base = bytes_to_str(iterated.name);
    let value = bytes_to_str(value_var.name);
    if base == value || base == "$this" || scope.get(value).is_empty() {
        return;
    }
    let key_type = iter_type
        .and_then(PhpType::iterable_key_type)
        .unwrap_or_else(|| PhpType::union(vec![PhpType::int(), PhpType::string()]));
    let subject = match key_expr {
        Some(Expression::Variable(Variable::Direct(key_var))) => {
            Some(atom(&format!("{base}[{}]", bytes_to_str(key_var.name))))
        }
        _ => None,
    };
    scope.bind_reference(
        value,
        RefTarget::Element {
            base: atom(base),
            keys: vec![ArrayWriteKey::Keyed {
                key_type,
                slot: None,
                existing: true,
                built: false,
            }],
            subject,
        },
    );
}

/// Give the array a by-reference `foreach` iterated the element type its
/// body wrote through the reference.
///
/// Only an array the body did not otherwise reassign is rewritten: once
/// the variable holds something other than what the loop started from,
/// the entries the reference wrote are no longer the ones it holds.  What
/// the entries hold is left out of that comparison, since the writes
/// through the reference already reached them.
fn write_back_by_ref_element(
    name: &str,
    element: PhpType,
    before: &[ResolvedType],
    scope: &mut ScopeState,
) {
    use crate::type_engine::variable::array_func_rules::with_element_type;

    let current = scope.get(name);
    if current.is_empty() || before.is_empty() {
        return;
    }
    let array_type = ResolvedType::types_joined(current);
    if !array_type.is_array_like() {
        return;
    }
    let before = ResolvedType::types_joined(before);
    if array_type != before
        && (with_element_type(&array_type, PhpType::mixed())
            != with_element_type(&before, PhpType::mixed())
            || with_element_type(&array_type, PhpType::mixed()).is_none())
    {
        return;
    }
    let Some(rewritten) = with_element_type(&array_type, element) else {
        return;
    };
    let mut entry = current[0].clone();
    entry.type_string = rewritten;
    scope.set(name, vec![entry]);
}

/// Resolve the iterable expression's type for a foreach.
///
/// Every answer is run through `resolve_type_alias_typed` so a
/// `@phpstan-type` / `@phpstan-import-type` alias is expanded to the array
/// type it names before the caller reads a key or element type off it.
/// The expansion lives here rather than in each branch of
/// [`resolve_foreach_iterable_type_raw`] so a new branch cannot forget it.
pub(crate) fn resolve_foreach_iterable_type<'b>(
    foreach: &'b Foreach<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let raw = resolve_foreach_iterable_type_raw(foreach, scope, ctx)?;
    Some(
        crate::type_engine::type_ops::aliases::resolve_type_alias_typed(
            &raw,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        )
        .unwrap_or(raw),
    )
}

/// Bind a foreach value variable from the iterable's element type.
///
/// Resolution strategy:
/// 1. Try `PhpType::extract_value_type` — works for types that already
///    carry generic parameters (e.g. `list<User>`, `array<int, Order>`,
///    `Collection<int, Product>`).
/// 2. Class-based fallback — when the type is a bare class name (e.g.
///    `OrderProductCollection`), resolve it to `ClassInfo`, merge
///    inheritance, and extract the element type from `@extends` /
///    `@implements` generics.
pub(crate) fn bind_foreach_value<'b>(
    value_expr: &'b Expression<'b>,
    iter_type: &Option<PhpType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Unwrap `&$value` (by-reference foreach) to get the inner variable,
    // which stops sharing a value with whatever it was bound to before.
    let value_expr = if let Expression::UnaryPrefix(up) = value_expr
        && matches!(up.operator, UnaryPrefixOperator::Reference(_))
    {
        if let Expression::Variable(Variable::Direct(dv)) = up.operand {
            scope.detach_reference_captures(bytes_to_str(dv.name));
            scope.unbind_reference(&crate::atom::atom(bytes_to_str(dv.name)));
        }
        up.operand
    } else {
        value_expr
    };
    // `foreach ($items as $this->current)` writes each element to the
    // property in turn, and `as $row['current']` to the array element.
    let is_property = super::property_writes::is_property_target(value_expr);
    if is_property || is_element_target(value_expr) {
        let types = iter_type
            .as_ref()
            .and_then(|it| {
                crate::type_engine::variable::iterable_elements::iteration_value_type(
                    it,
                    &iterable_ctx(ctx),
                )
            })
            .map_or_else(Vec::new, |vt| ctx.resolved_types_for(vt));
        if is_property {
            super::property_writes::record_property_write(value_expr, types, scope, ctx);
        } else {
            write_element_target(value_expr, types, scope, ctx);
        }
        return;
    }
    if let Expression::Variable(Variable::Direct(dv)) = value_expr {
        let var_name = bytes_to_str(dv.name).to_string();
        if let Some(it) = iter_type {
            // A union yields what any of its members does.
            if matches!(it.kind(), TypeKind::Union(_))
                && let Some(vt) =
                    crate::type_engine::variable::iterable_elements::iteration_value_type(
                        it,
                        &iterable_ctx(ctx),
                    )
            {
                scope.set_documented(&var_name, ctx.resolved_types_for(vt));
                return;
            }
            // Strategy 1: extract from the type's own generic parameters
            // (or, for tuple-style shapes, the union of positional values),
            // read through the class's traversal binding when it has one.
            let value_php_type =
                crate::type_engine::variable::iterable_elements::generic_traversal_value_type(
                    it,
                    ctx.file.class_loader,
                )
                .or_else(|| it.iterable_element_type());
            if let Some(vt) = value_php_type {
                scope.set_documented(&var_name, ctx.resolved_types_for(vt.clone()));
                return;
            }

            // Strategy 2: class-based fallback for bare collection names.
            let element_via_class = resolve_iterable_element_via_class(it, &iterable_ctx(ctx));
            if let TypeKind::Intersection(members) = it.kind()
                && let Some(element_type) =
                    crate::type_engine::variable::iterable_elements::intersection_iteration_value_type(
                        members,
                        &iterable_ctx(ctx),
                    )
                {
                    scope.set_documented(&var_name, ctx.resolved_types_for(element_type));
                    return;
                }

            if let Some(element_type) = element_via_class
                && !is_unsubstituted_template_param(&element_type)
            {
                scope.set_documented(&var_name, ctx.resolved_types_for(element_type));
                return;
            }
        }
        // Nothing settles the element type (a bare `array`, an untyped
        // iterable, a collection with no template).  Inside the loop the
        // variable holds an element, never what it held before the loop
        // (`$item = null;` ahead of it, or what an enclosing loop's earlier
        // pass narrowed it to), so it is `mixed`.  A loop that runs zero
        // times keeps the earlier value through the post-loop join.
        scope.set(
            &var_name,
            vec![ResolvedType::from_type_string(PhpType::mixed())],
        );
    } else if let Expression::Array(_) | Expression::List(_) = value_expr {
        // Array/list destructuring in foreach: `foreach ($items as [$a, $b])`
        // Extract the element type from the iterable, then resolve each
        // destructured variable's type from that element type using shape
        // keys or positional indices.
        let element_type: Option<PhpType> = iter_type.as_ref().and_then(|it| {
            crate::type_engine::variable::iterable_elements::iteration_value_type(
                it,
                &iterable_ctx(ctx),
            )
        });

        let elements_iter: Vec<&ArrayElement<'_>> = match value_expr {
            Expression::Array(arr) => arr.elements.iter().collect(),
            Expression::List(list) => list.elements.iter().collect(),
            _ => vec![],
        };

        let mut bound: Vec<(&str, Option<String>)> = Vec::new();
        let mut positional_index: usize = 0;
        for elem in elements_iter {
            let (target, shape_key) = match elem {
                ArrayElement::KeyValue(kv) => {
                    (kv.value, condition_facts::array_index_literal_key(kv.key))
                }
                ArrayElement::Value(val) => {
                    let key = Some(positional_index.to_string());
                    positional_index += 1;
                    (val.value, key)
                }
                // A hole (`foreach ($x as [, $parameter])`) names nothing
                // but still consumes the position.
                ArrayElement::Missing(_) => {
                    positional_index += 1;
                    continue;
                }
                _ => continue,
            };

            // Try shape key lookup first, then fall back to generic element
            // type.  An element that may be one of several shapes yields
            // what any of them holds there.
            let resolved_type = element_type.as_ref().and_then(|elem_type| {
                if matches!(elem_type.kind(), TypeKind::Union(_)) {
                    super::array_assignment::destructured_element_type(
                        elem_type,
                        shape_key.as_deref(),
                    )
                } else {
                    shape_key
                        .as_ref()
                        .and_then(|k| elem_type.shape_value_type(k).cloned())
                        .or_else(|| elem_type.extract_value_type(true).cloned())
                }
            });

            if super::property_writes::is_property_target(target) {
                let types = resolved_type.map_or_else(Vec::new, |vt| ctx.resolved_types_for(vt));
                super::property_writes::record_property_write(target, types, scope, ctx);
                continue;
            }
            let Expression::Variable(Variable::Direct(dv)) = target else {
                match resolved_type {
                    Some(ty) if matches!(target, Expression::Array(_) | Expression::List(_)) => {
                        bind_destructured_pattern(target, &ty, false, None, scope, ctx);
                    }
                    None if matches!(target, Expression::Array(_) | Expression::List(_)) => {
                        forget_destructured_vars(target, scope, ctx);
                    }
                    ty => {
                        let types = ty.map_or_else(Vec::new, |vt| ctx.resolved_types_for(vt));
                        write_element_target(target, types, scope, ctx);
                    }
                }
                continue;
            };
            let types = resolved_type.map_or_else(
                || vec![ResolvedType::from_type_string(PhpType::mixed())],
                |vt| ctx.resolved_types_for(vt),
            );
            let name = bytes_to_str(dv.name);
            scope.set(name, types);
            bound.push((name, shape_key));
        }
        if let Some(element_type) = &element_type {
            super::array_assignment::record_destructured_pairings(&bound, element_type, scope, ctx);
        }
    }
}

/// Store what a `foreach` hands the array element `target` on a pass.
fn write_element_target<'b>(
    target: &'b Expression<'b>,
    types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let key_types = process_write_keys(target, scope, ctx);
    super::array_assignment::process_element_target_write(
        target,
        types,
        scope,
        ctx,
        Some(&key_types),
    );
}

/// Returns `true` when `expr` is a non-empty array literal such as
/// `["a", "b", "c"]` or `array(1, 2, 3)`.
///
/// Used by `process_foreach` to detect iterables that are guaranteed to
/// have at least one element, so that the pre-loop type of the target
/// variable does not survive into the post-loop scope.
pub(crate) fn is_non_empty_array_literal(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Array(arr) => !arr.elements.is_empty(),
        Expression::LegacyArray(arr) => !arr.elements.is_empty(),
        _ => false,
    }
}

/// Extract the variable name from a foreach value expression, unwrapping
/// a leading `&` (by-reference) if present.
pub(crate) fn extract_foreach_var_name(expr: &Expression<'_>) -> Option<String> {
    let inner = if let Expression::UnaryPrefix(up) = expr
        && matches!(up.operator, UnaryPrefixOperator::Reference(_))
    {
        up.operand
    } else {
        expr
    };
    if let Expression::Variable(Variable::Direct(dv)) = inner {
        Some(bytes_to_str(dv.name).to_string())
    } else {
        None
    }
}

/// Bind a foreach key variable.
pub(crate) fn bind_foreach_key<'b>(
    key_expr: &'b Expression<'b>,
    iter_type: &Option<PhpType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if let Expression::Variable(Variable::Direct(dv)) = key_expr {
        let var_name = bytes_to_str(dv.name).to_string();
        // A bare `array` says nothing about its keys, and neither does an
        // untyped iterable: both leave the key `int|string`.
        let key_type = iter_type.as_ref().and_then(|it| {
            crate::type_engine::variable::iterable_elements::iteration_key_type(
                it,
                &iterable_ctx(ctx),
            )
        });
        // Benevolent, because `int|string` here is not something the array
        // said — it is the whole of PHP's key domain, standing in for a key
        // type nobody wrote down.  Holding the user to both branches of a
        // union we invented turns every `substr($key, …)` into a false
        // positive, so a single branch satisfies it (`is_type_compatible`
        // implements that half).
        let key_type = key_type.unwrap_or_else(|| {
            PhpType::benevolent(PhpType::union(vec![PhpType::int(), PhpType::string()]))
        });
        scope.set(&var_name, ctx.resolved_types_for(key_type));
    }
}
