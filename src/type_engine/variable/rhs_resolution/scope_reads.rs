//! Reads of the forward walker's scope: what a variable holds, and the
//! narrowed type a check left under a member path or a call's own text.

use mago_span::HasSpan;
use mago_syntax::cst::Expression;

use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::variable::{forward_walk, resolution};
use crate::types::ResolvedType;

/// Resolve a variable's type for use in RHS expression evaluation.
///
/// When `ctx.scope_var_resolver` is set (forward-walker RHS
/// resolution), the scope resolver is consulted first.  This reads
/// directly from the forward walker's in-progress `ScopeState`,
/// avoiding re-entry into the forward walk.  Otherwise falls back to
/// [`resolution::resolve_variable_types`] (which itself checks the
/// diagnostic scope cache and then delegates to the forward walker).
pub(in crate::type_engine) fn resolve_var_types(
    var_name: &str,
    ctx: &VarResolutionCtx<'_>,
    cursor_offset: u32,
) -> Vec<ResolvedType> {
    // Where there is no `$this` the scope read here can still hold one: a
    // static arrow function read for what it returns reads the scope
    // around it.
    if ctx.without_this && matches!(var_name, "$this" | "this") {
        return vec![];
    }

    // A narrowing established by the enclosing match arm or ternary
    // condition outranks the scope: it describes this position, while the
    // scope entry describes the variable before the condition was tested.
    if let Some(narrowed) = ctx.arm_narrowed(var_name) {
        return narrowed.clone();
    }

    // ── Forward-walker fast path ────────────────────────────────
    // When a scope_var_resolver is available, read variable types
    // directly from the forward walker's ScopeState.  This avoids
    // the feedback loop where the backward scanner hits the
    // (incomplete) diagnostic scope cache during the forward walk.
    if let Some(resolver) = ctx.scope_var_resolver {
        let prefixed = if var_name.starts_with('$') {
            var_name.to_string()
        } else {
            format!("${}", var_name)
        };
        let from_scope = resolver(&prefixed);
        if !from_scope.is_empty() {
            return from_scope;
        }
        // The forward walker is the authority for variable types.
        // If the variable isn't in its ScopeState, it hasn't been
        // assigned yet at this point in the walk.  Falling through
        // to `resolve_variable_types` would re-enter the forward
        // walker, causing O(N²) blowup
        // or stack overflow.  Return empty so the RHS resolver
        // treats the variable as unresolved.
        return vec![];
    }

    resolution::resolve_variable_types(ctx.var_query(var_name, cursor_offset))
}

/// The narrowed type recorded for `key` at this expression's position,
/// if any.
///
/// An enclosing ternary arm or `match` arm comes first: it proved
/// something the surrounding statement's scope does not know, because the
/// check is part of the expression rather than a statement above it.  That
/// is what carries `getDocComment() !== false ? getDocComment() : null`
/// over to the repeated call in the true arm.
///
/// Failing that, the forward walker's scope answers: the live scope when
/// this resolution runs inside a walk, the snapshot the diagnostic walk
/// recorded at the expression, or, for a member path read by a request
/// made outside any walk (hover, completion), a walk to the request's
/// position.  Each is the same walk, so diagnostics, hover and completion
/// agree.
///
/// Where there is no `$this`, nothing is narrowed under it: a static arrow
/// function's body reads the scope around it, whose `$this` it does not
/// have.
pub(super) fn narrowed_subject_from_scope(
    key: &str,
    expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if ctx.without_this
        && (key == "$this"
            || crate::type_engine::type_ops::condition_facts::key_reads_variable(key, "$this"))
    {
        return None;
    }
    if let Some(from_arm) = ctx.arm_narrowed(key)
        && !from_arm.is_empty()
    {
        return Some(from_arm.clone());
    }
    let from_scope = match ctx.scope_var_resolver {
        Some(resolver) => resolver(key),
        None if forward_walk::is_diagnostic_scope_active() => {
            if forward_walk::is_building_scopes() {
                return None;
            }
            forward_walk::lookup_diagnostic_scope(key, expr.span().start.offset)?
        }
        // Only a path read through `->` is worth a walk: the static and
        // offset keys a callee's body reads while its return type is
        // inferred would each walk that body again for every file that
        // calls it, and nothing narrows them often enough to pay for that.
        None if !key.contains("->") => return None,
        None => resolution::resolve_variable_types(ctx.var_query(key, ctx.cursor_offset)),
    };
    (!from_scope.is_empty()).then_some(from_scope)
}

/// Whether there is no `$this` where `this`, a `$this` read outside any
/// walk, sits (see [`find_closure_this_types`]).
///
/// Inside a walk the scope says, through [`VarResolutionCtx::without_this`],
/// and this is `false`.  Outside one nothing else does: a diagnostic's scope
/// snapshot holds no `$this` in a static method or closure, and a request
/// made outside a diagnostic pass has no scope at all.
///
/// [`find_closure_this_types`]: crate::type_engine::variable::closure_resolution::find_closure_this_types
pub(super) fn no_this_outside_walk(this: &Expression<'_>, ctx: &VarResolutionCtx<'_>) -> bool {
    if ctx.scope_var_resolver.is_some() {
        return false;
    }
    let rctx = crate::type_engine::resolver::ResolutionCtx {
        cursor_offset: this.span().start.offset,
        ..ctx.as_resolution_ctx()
    };
    crate::type_engine::variable::closure_resolution::find_closure_this_types(&rctx)
        .is_some_and(|bound| bound.is_empty())
}

/// The type a check on `call` narrowed it to, given what the method it
/// invokes declares it returns.
///
/// The narrowing is keyed under the call's own text, the same key the
/// subject-expression resolver builds, so the check and every later
/// occurrence of the call agree on what they are talking about.
pub(super) fn narrowed_call(
    call: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let key = crate::type_engine::type_ops::condition_facts::expr_to_subject_key(call)?;
    narrowed_subject_from_scope(&key, call, ctx)
}

/// What a call the scope remembers holds where it is read again, given
/// `fresh`, what it returns for the types its arguments have here.
///
/// A check on an argument made after the call was recorded narrows the
/// argument without changing its value, so the call still holds what it
/// did, and both descriptions of it hold at once: `array_filter($c, …)`
/// recorded while `$c` was `mixed` is an `array`, and once `is_array($c)`
/// has held it is also an `array<string, mixed>`. What a check proved about
/// the call itself survives the same way: a `non-empty-array` meets that
/// to `non-empty-array<string, mixed>`.
pub(super) fn refine_remembered_call(
    remembered: Vec<ResolvedType>,
    fresh: Vec<ResolvedType>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    if fresh.is_empty() {
        return remembered;
    }
    let fresh_ty = ResolvedType::types_joined(&fresh);
    // An argument a check exhausted leaves the call nothing to return, which
    // says the path cannot run rather than anything about the call.
    if fresh_ty.is_never() {
        return remembered;
    }
    let loader = ctx.file.class_loader;
    let remembered_ty = ResolvedType::types_joined(&remembered);
    if crate::class_lookup::is_subtype_of_typed(&remembered_ty, &fresh_ty, loader) {
        return remembered;
    }
    if crate::class_lookup::is_subtype_of_typed(&fresh_ty, &remembered_ty, loader) {
        return fresh;
    }
    // Two descriptions that share nothing mean the remembered one no longer
    // matches the call, which a later write the scope missed would explain;
    // what was recorded is kept, as it was before arguments were re-read.
    match crate::type_engine::type_ops::conditional::meet_values(&remembered_ty, &fresh_ty, loader)
    {
        Some(met) => crate::type_engine::type_ops::resolution::resolved_types_for_hint(
            met,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            loader,
        ),
        None => remembered,
    }
}

/// Whether `call` reads a variable, as an argument, a receiver or the
/// class it calls through, so that a check on that variable made since the
/// call was recorded can tell more about what it returns.
pub(super) fn call_reads_a_variable(call: &Expression<'_>) -> bool {
    !forward_walk::variables_named_by(call).is_empty()
}
