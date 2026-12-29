//! Call return-type resolution: the dispatcher over the three call forms
//! (resolved in [`function_calls`](super::function_calls),
//! [`method_calls`](super::method_calls) and
//! [`static_calls`](super::static_calls)), function-level `@template`
//! substitution, the helpers that read a call argument's raw type for
//! template binding, and the type a closure literal produces.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::Backend;
use crate::atom::{atom, bytes_to_str};
use crate::php_type::{CallableParam, PhpType, TypeKind};
use crate::type_engine::variable::closure_resolution::{property_read_type_at, with_calling_scope};
use crate::types::{ClassInfo, ParameterInfo, ResolvedType, SharedVec};

use crate::type_engine::call_resolution::{OutParamCallee, effective_out_type, named_callees};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::subject_expr::split_last_arrow_raw;
use crate::type_engine::variable::closure_resolution::resolve_static_receiver_classes;

use super::function_calls::{
    callable_invocation, first_class_function_return_type, partial_application_return,
    resolve_rhs_function_call,
};
use super::method_calls::{
    resolve_member_call_on_receiver, resolve_method_receiver, resolve_rhs_method_call_inner,
    selected_member_name,
};
use super::nullsafe::ReceiverNullability;
use super::static_calls::{StaticCallParts, resolve_rhs_static_call};
use super::{resolve_rhs_expression, resolve_var_types, resolved_type_with_lookup};

/// A call argument's type as the AST walker resolves it, looked up by the
/// argument's source text.
///
/// The argument resolver behind template binding reads an argument as
/// source *text*, so it can only answer for the expression shapes it has a
/// rule for. An operator it does not split (`$a + $b`) or a construct it
/// cannot parse leaves a `@template` unbound even though the walker
/// resolved that very expression on its way into the call. A caller that
/// reached the call through the AST hands this in so the binding modes can
/// ask the walker rather than grow a second set of expression rules.
pub(crate) type ArgWalkerTypes<'a> = &'a dyn Fn(&str) -> Option<PhpType>;

/// Build a template substitution map for a function-level `@template` call.
///
/// Uses the function's `template_bindings` to match template parameters to
/// their concrete types inferred from the call-site arguments.  Handles:
///   - Direct type: `@param T $bar` + `func(new Baz())` → `T = Baz`
///   - Array type: `@param T[] $items` + `func([new X()])` → `T = X`
///   - Generic wrapper: `@param array<TKey, TValue> $v` + `func($users)` →
///     positional resolution through the wrapper's generic arguments.
///
/// The binding itself is [`bind_template_args`](crate::type_engine::call_resolution::bind_template_args),
/// shared with methods and constructors.
pub(crate) fn build_function_template_subs(
    func_info: &crate::types::FunctionInfo,
    arg_texts: &[String],
    walker_types: Option<ArgWalkerTypes<'_>>,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> HashMap<String, PhpType> {
    let arg_refs: Vec<&str> = arg_texts.iter().map(|s| s.as_str()).collect();
    if func_info.namespace.is_none()
        && crate::stub_patches::mockery::is_mock_helper(&func_info.name)
        && crate::stub_patches::mockery::is_patched(
            &func_info.template_params,
            &func_info.template_bindings,
        )
    {
        return crate::type_engine::call_resolution::mockery::mock_template_subs(
            &func_info.name,
            &arg_refs,
            |text| {
                walker_types
                    .and_then(|lookup| lookup(text))
                    .or_else(|| crate::Backend::resolve_arg_text_to_type(text, rctx))
            },
        );
    }
    let callee = crate::type_engine::call_resolution::TemplateCallee::of_function(func_info);
    let mut subs = crate::type_engine::call_resolution::bind_template_args(
        &callee,
        &arg_refs,
        walker_types,
        rctx,
    );
    crate::type_engine::call_resolution::bind_empty_variadic_templates(
        &mut subs,
        &callee,
        &arg_refs,
        func_info.return_type.as_ref(),
    );

    crate::type_engine::call_resolution::finish_template_subs(
        &mut subs,
        &func_info.template_params,
        &func_info.template_param_bounds,
        &func_info.template_param_defaults,
        func_info.return_type.as_ref(),
        rctx,
    );

    subs
}

/// Fill in any function-level `@template` parameter a resolved type still
/// names, using the bindings the call-site arguments provide.
///
/// A conditional return type is evaluated on its own, before the general
/// substitution path runs, so its winning branch can still carry a bare
/// template name (`tap()` returns `TValue`). The arguments are only resolved
/// when the type actually names one, which keeps the common case free.
pub(crate) fn substitute_function_templates(
    func_info: &crate::types::FunctionInfo,
    ty: PhpType,
    arg_texts: &[String],
    walker_types: Option<ArgWalkerTypes<'_>>,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> PhpType {
    if !ty.references_any_name(&func_info.template_params) {
        return ty;
    }
    let subs = build_function_template_subs(func_info, arg_texts, walker_types, rctx);
    if subs.is_empty() {
        return ty;
    }
    crate::type_engine::call_resolution::substitute_call_return(
        &ty,
        &subs,
        &func_info.template_params,
        &func_info.template_param_bounds,
    )
}

/// Resolve a variable argument to its raw type string.
///
/// For `$pens` with `/** @var Pen[] $pens */`, returns `Some("Pen[]")`.
/// For `$users` with `/** @var array<int, User> $users */`, returns
/// `Some("array<int, User>")`.
///
/// Tries docblock annotations first, then falls back to AST-based
/// raw type inference.
pub(crate) fn resolve_arg_variable_raw_type(
    arg_text: &str,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> Option<PhpType> {
    let var_name = arg_text.trim();
    // A property chain is read from its base expression below, whatever the
    // base is spelled as (`$this`, `Labels::MEDICAL`, …); everything after
    // that looks the argument up as a variable, so it has to be one.
    if !var_name.starts_with('$') && !var_name.contains("->") {
        return None;
    }

    // ── Property chain: `$this->items`, `$a->b->prop` ───────────
    // The last link names the property and everything before it is the
    // object it is read from.  This is needed for template substitution in
    // calls like `array_any($this->items, fn($item) => …)` where
    // `$this->items` is `array<int, PurchaseFileProduct>` after generic
    // substitution.
    if let Some((base, prop)) = split_last_arrow_raw(var_name)
        && !prop.contains('(')
    {
        let base_classes =
            ResolvedType::into_arced_classes(crate::type_engine::resolver::resolve_target_classes(
                base,
                crate::types::AccessKind::Arrow,
                rctx,
            ));
        let mut hints: Vec<PhpType> = Vec::new();
        for cls in &base_classes {
            if let Some(hint) = property_read_type_at(cls, prop, rctx) {
                // `(self::VARIANCE_*)[]` names its values only once the
                // constants are read, against the class that declares
                // them rather than the caller's.
                let owner_ctx = crate::type_engine::resolver::ResolutionCtx {
                    current_class: Some(cls),
                    bound_scope: None,
                    ..*rctx
                };
                let hint = crate::type_engine::call_resolution::evaluate_constant_operands(
                    &hint, &owner_ctx,
                )
                .unwrap_or(hint);
                if !hints.contains(&hint) {
                    hints.push(hint);
                }
            }
        }
        if !hints.is_empty() {
            let read = if hints.len() == 1 {
                hints.swap_remove(0)
            } else {
                PhpType::union(hints)
            };
            return Some(
                if !read.accepts_null() && chain_text_short_circuits(var_name, rctx) {
                    read.or_null()
                } else {
                    read
                },
            );
        }
    }

    // Past this point every lookup is keyed on a variable name, so a chain
    // whose property could not be read has nothing left to answer it.
    if !var_name.starts_with('$') {
        return None;
    }

    // 1. When the diagnostic scope cache is active (and not still being
    //    built), read the variable's type from the pre-computed forward-
    //    walked scope snapshots.  This avoids hitting the backward
    //    scanner during diagnostic collection.
    if crate::type_engine::variable::forward_walk::is_diagnostic_scope_active()
        && !crate::type_engine::variable::forward_walk::is_building_scopes()
    {
        let prefixed = if var_name.starts_with('$') {
            var_name.to_string()
        } else {
            format!("${}", var_name)
        };
        // An entry the walker holds but has no type for says "tracked,
        // unknown", not "mixed" — the walker seeds a subject key before it
        // can answer it. Joining nothing produces `mixed`, which is an
        // answer, so the caller stops looking and a call argument
        // (`array_keys($this->templates())`) never reaches the call
        // resolver that does know its type. Step 3 below already declines
        // an empty entry for the same reason.
        if let Some(types) = crate::type_engine::variable::forward_walk::lookup_diagnostic_scope(
            &prefixed,
            rctx.cursor_offset,
        ) {
            if types.is_empty() {
                return None;
            }
            return Some(ResolvedType::types_joined(&types));
        }
    }

    // 3. When a scope_var_resolver is available (forward walker is
    //    active on either diagnostic or completion path), read from
    //    the in-progress ScopeState.  If the variable isn't there,
    //    it hasn't been assigned yet — return None rather than
    //    falling through to resolve_variable_types which would
    //    re-enter the forward walker and cause stack overflow.
    if let Some(resolver) = rctx.scope_var_resolver {
        let prefixed = if var_name.starts_with('$') {
            var_name.to_string()
        } else {
            format!("${}", var_name)
        };
        let from_scope = resolver(&prefixed);
        if from_scope.is_empty() {
            return None;
        }
        return Some(ResolvedType::types_joined(&from_scope));
    }

    // 4. During the build phase, the forward walker is the authority.
    //    If the variable isn't in the scope cache, don't fall through
    //    to the backward scanner — return None so the caller treats
    //    it as unresolved.
    if crate::type_engine::variable::forward_walk::is_building_scopes() {
        return None;
    }

    // 5. Fall back to unified variable resolution pipeline (backward
    //    scanner).  This path is only reached for interactive features
    //    (hover, completion, goto-def) where no scope cache is active
    //    and no scope_var_resolver was provided.
    //
    // Guard: resolve_variable_types is designed for bare `$variable`
    // names.  Complex expressions (array access like `$arr['key']`,
    // comparisons like `$x === 'foo'`, boolean chains, null coalescing)
    // are not variable names and will never match a scope entry.
    // Skip them to avoid wasted backward scans and fallthrough noise.
    if var_name.contains("->")
        || var_name.contains("::")
        || var_name.contains('[')
        || var_name.contains("===")
        || var_name.contains("&&")
        || var_name.contains("??")
        || var_name.contains("||")
    {
        return None;
    }

    let resolved = rctx.resolve_variable_at_cursor(var_name);
    if resolved.is_empty() {
        None
    } else {
        Some(ResolvedType::types_joined(&resolved))
    }
}

/// Whether a `?->` in the member chain `text` can find `null` on its left,
/// which makes the whole chain `null`.
fn chain_text_short_circuits(
    mut text: &str,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> bool {
    while let Some((base, _)) = split_last_arrow_raw(text) {
        if text[base.len()..].starts_with('?') {
            let receiver = crate::type_engine::resolver::resolve_target_classes(
                base,
                crate::types::AccessKind::Arrow,
                rctx,
            );
            if ReceiverNullability::of(&receiver) != ReceiverNullability::Never {
                return true;
            }
        }
        text = base;
    }
    false
}

/// Resolve a call-expression argument (`$obj->method()`, `self::method()`,
/// `helper()`) to its declared return type, preserving generic arguments
/// that don't resolve to loadable classes (e.g. `array<string, Config>`).
///
/// Routes through the shared call-resolution pipeline
/// (`resolve_call_return_type_hint`) so class-level and
/// method-level template substitutions apply to the returned type.
/// Returns `None` when the text is not a call expression or the callee
/// has no declared return type.
pub(crate) fn resolve_arg_call_raw_type(
    arg_text: &str,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> Option<PhpType> {
    let trimmed = arg_text.trim();
    if !trimmed.ends_with(')') {
        return None;
    }
    // Closure/arrow-function literals also end with `)` but are not
    // call expressions — their types are handled by the callable
    // binding modes, not here.
    if crate::completion::source::helpers::is_closure_like_text(trimmed) {
        return None;
    }
    let expr = crate::type_engine::subject_expr::SubjectExpr::parse(trimmed);
    let crate::type_engine::subject_expr::SubjectExpr::CallExpr { callee, args_text } = &expr
    else {
        return None;
    };
    Backend::resolve_call_return_type_hint(callee, args_text, rctx)
}

/// Resolve an argument's raw iterable type for positional generic
/// extraction, regardless of the argument's syntax shape.
///
/// Variables and property chains resolve through
/// [`resolve_arg_variable_raw_type`] (docblock annotations, forward-walk
/// scope, assignment scanning); call expressions resolve through the
/// shared call return-type pipeline via [`resolve_arg_call_raw_type`];
/// an element read out of another array goes through
/// [`resolve_arg_dim_raw_type`].  Anything left over is handed to the
/// general argument resolver.
pub(crate) fn resolve_arg_iterable_raw_type(
    arg_text: &str,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> Option<PhpType> {
    if let Some(ty) = Backend::resolve_narrowed_branches(arg_text.trim(), rctx) {
        return Some(ty);
    }
    // Each operand of a `??` or a ternary may itself be one of these.
    if let Some(ty) =
        crate::type_engine::call_resolution::branch_expression_type(arg_text.trim(), &|operand| {
            resolve_arg_iterable_raw_type(operand, rctx)
        })
    {
        return ty;
    }
    resolve_arg_variable_raw_type(arg_text, rctx)
        .or_else(|| resolve_arg_call_raw_type(arg_text, rctx))
        .or_else(|| resolve_arg_dim_raw_type(arg_text, rctx))
        .or_else(|| Backend::resolve_arg_text_to_type(arg_text, rctx))
}

/// Resolve `$base['key']` by reading one element out of `$base`'s own raw
/// type.
///
/// The general resolver answers with the *classes* an expression can be, so
/// an element that is itself an array — an `array<string, Config>` read out
/// of an `array<string, array<string, Config>>` — comes back from it empty,
/// and a `@template TKey` bound from `array_keys($delta['old'])` has
/// nothing to bind to.  The container's own raw type does carry the answer,
/// so it is resolved through the same entry point (which shortens the text
/// by one subscript each time, so the recursion terminates) and indexed.
fn resolve_arg_dim_raw_type(
    arg_text: &str,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> Option<PhpType> {
    let trimmed = arg_text.trim();
    let inner = trimmed.strip_suffix(']')?;
    let open = crate::text_scan::find_matching_backward(trimmed, trimmed.len() - 1, b'[', b']')?;
    let base = inner[..open].trim();
    // An array literal (`[1, 2, 3]`) is all subscript and no base.
    if base.is_empty() {
        return None;
    }
    let base_type = resolve_arg_iterable_raw_type(base, rctx)?;
    // A shape answers per key, so a literal subscript is looked up by name
    // before falling back to the one element type a generic array has.
    let dim = inner[open + 1..].trim();
    let literal_key = dim
        .strip_prefix('\'')
        .and_then(|d| d.strip_suffix('\''))
        .or_else(|| dim.strip_prefix('"').and_then(|d| d.strip_suffix('"')))
        .unwrap_or(dim);
    base_type
        .shape_value_type(literal_key)
        .cloned()
        .or_else(|| base_type.extract_value_type(false).cloned())
}

/// Whether a wrapper type name should be treated as array-like for
/// positional generic argument extraction.
///
/// When `@param Wrapper<TKey, TValue> $value` binds a template param
/// via `GenericWrapper`, and the wrapper is an array-like type, we can
/// resolve the argument variable's raw type (e.g. `User[]`) and extract
/// the positional generic component (key at 0, value at 1).
///
/// This covers `array`, `iterable`, `list`, and common Laravel/PHPStan
/// collection interfaces whose generic args follow `<TKey, TValue>`.
pub(crate) fn is_array_like_wrapper(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "array" | "list" | "non-empty-array" | "non-empty-list" | "iterable"
    ) || crate::util::short_name(name).eq_ignore_ascii_case("arrayable")
}

/// Whether evaluating any argument in `argument_list` never completes.
///
/// PHP evaluates call arguments before the call itself, so a `never`
/// argument (an expression already proven unreachable, e.g. a variable
/// narrowed to nothing by a prior guard clause) means the call can never
/// be reached either, regardless of what its callee is declared to
/// return.
pub(super) fn any_argument_is_never(
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> bool {
    argument_list.arguments.iter().any(|arg| {
        resolve_rhs_expression(arg.value(), ctx)
            .iter()
            .any(|rt| rt.type_string.is_never())
    })
}

/// Resolve function, method, and static method calls to their return
/// types.
pub(super) fn resolve_rhs_call<'b>(
    call: &'b Call<'b>,
    expr: &'b Expression<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let argument_list = match call {
        Call::Function(func_call) => &func_call.argument_list,
        Call::Method(method_call) => &method_call.argument_list,
        Call::NullSafeMethod(method_call) => &method_call.argument_list,
        Call::StaticMethod(static_call) => &static_call.argument_list,
    };
    if any_argument_is_never(argument_list, ctx) {
        return vec![ResolvedType::from_type_string(PhpType::never())];
    }

    let mut resolved = match call {
        Call::Function(func_call) => resolve_rhs_function_call(func_call, expr, ctx),
        Call::Method(method_call) => resolve_rhs_method_call_inner(
            method_call.object,
            &method_call.method,
            &method_call.argument_list,
            ctx,
        ),
        Call::NullSafeMethod(method_call) => resolve_rhs_method_call_inner(
            method_call.object,
            &method_call.method,
            &method_call.argument_list,
            ctx,
        ),
        Call::StaticMethod(static_call) => {
            resolve_rhs_static_call(StaticCallParts::of_call(static_call), ctx)
        }
    };

    finish_return_constant_operands(&mut resolved, ctx);
    resolved
}

/// Evaluate the type operators a call's return type reads through a
/// constant.
///
/// A `@return value-of<ID_TABLE>` arrives with the operator still standing:
/// the docblock parser saw a name it could not read, and only the template
/// path reads the constant behind it.  Finish it so the caller gets the
/// value union the table describes rather than a type expression that
/// widens to `mixed`.
pub(super) fn finish_return_constant_operands(
    resolved: &mut [ResolvedType],
    ctx: &VarResolutionCtx<'_>,
) {
    if !resolved
        .iter()
        .any(|rt| rt.type_string.needs_constant_evaluation())
    {
        return;
    }
    let rctx = ctx.as_resolution_ctx();
    for rt in resolved {
        if let Some(evaluated) =
            crate::type_engine::call_resolution::evaluate_constant_operands(&rt.type_string, &rctx)
        {
            rt.type_string = evaluated;
        }
    }
}

/// The values a call whose return type is `ty` produces.
///
/// Prefers class-backed results when the type names concrete classes, keeping
/// the full type string as the hint (so generics like `Collection<int, User>`
/// survive).  When the type names no class (a bare `array<…>`, `list<…>`,
/// scalar, or shape) a type-string-only entry is returned so consumers that
/// read `.type_string` still see it.
pub(super) fn resolve_return_type(ty: PhpType, ctx: &VarResolutionCtx<'_>) -> Vec<ResolvedType> {
    let current_class_name = ctx.current_class.fqn();
    let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
        &ty,
        &current_class_name,
        ctx.file.all_classes,
        ctx.file.class_loader,
    );
    if !classes.is_empty() {
        return ResolvedType::from_classes_with_hint(classes, ty);
    }
    vec![resolved_type_with_lookup(
        ty,
        ctx.file.all_classes,
        ctx.file.class_loader,
    )]
}

/// The `Generator` a closure or arrow function literal returns when its
/// body yields: its keys and values from its own `yield`s, and its return
/// from `returned`, what the body's own `return`s carry (`void` when they
/// carry nothing).  `None` when the body does not yield.
///
/// `ctx` reads the variables the yielded expressions name.
fn closure_generator_type(
    expr: &Expression<'_>,
    returned: Option<PhpType>,
    walked: &[(
        u32,
        crate::type_engine::variable::forward_walk::YieldReading,
    )],
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let mut found = false;
    let mut keys: Vec<PhpType> = Vec::new();
    let mut values: Vec<PhpType> = Vec::new();
    let joined = |types: &[ResolvedType]| {
        if types.is_empty() {
            PhpType::mixed()
        } else {
            ResolvedType::types_joined(types)
        }
    };
    let resolved = |expr: &Expression<'_>| joined(&resolve_rhs_expression(expr, ctx));
    let delegated = |iterable: PhpType| {
        (
            iterable.iterable_key_type().unwrap_or_else(PhpType::mixed),
            iterable
                .iterable_element_type()
                .unwrap_or_else(PhpType::mixed),
        )
    };
    let mut visit = |yield_expr: &Yield<'_>| {
        found = true;
        // A `yield` the body walk reached was read with the scope where it
        // runs; one it did not falls back to `ctx`.
        let reading = walked
            .binary_search_by_key(&yield_expr.span().start.offset, |(at, _)| *at)
            .ok()
            .map(|idx| &walked[idx].1);
        let (key, value) = match (yield_expr, reading) {
            (Yield::From(_), Some(reading)) => {
                delegated(reading.value.as_deref().map_or_else(PhpType::mixed, joined))
            }
            // `yield from` hands on the keys and values of the iterable it
            // delegates to.
            (Yield::From(from), None) => delegated(resolved(from.iterator)),
            (_, Some(reading)) => (
                // A bare `yield $value` is keyed by position.
                reading.key.as_deref().map_or_else(PhpType::int, joined),
                reading.value.as_deref().map_or_else(PhpType::null, joined),
            ),
            (Yield::Value(value), None) => (
                PhpType::int(),
                value.value.map_or_else(PhpType::null, resolved),
            ),
            (Yield::Pair(pair), None) => (resolved(pair.key), resolved(pair.value)),
        };
        keys.push(key);
        values.push(value);
    };
    match expr {
        Expression::Closure(closure) => {
            crate::parser::for_each_own_yield(closure.body.statements.iter(), &mut visit);
        }
        Expression::ArrowFunction(arrow) => {
            crate::parser::for_each_own_yield_in_expression(arrow.expression, &mut visit);
        }
        _ => return None,
    }
    if !found {
        return None;
    }
    let join = |types: Vec<PhpType>, empty: PhpType| match types.len() {
        0 => empty,
        _ => PhpType::join_runtime_value_types(types),
    };
    Some(PhpType::generic(
        "Generator",
        vec![
            join(keys, PhpType::int()),
            join(values, PhpType::mixed()),
            PhpType::mixed(),
            returned.unwrap_or_else(PhpType::void),
        ],
    ))
}

/// What a full closure's body returns, read by walking it with its
/// captures and parameters seeded: the join of every reachable `return`,
/// with `null` for a bare `return;` or a path that runs off the end
/// beside a valued one; `void` when no `return` carries a value; `never`
/// when no path leaves the body normally.  A body that yields returns
/// the `Generator` its `yield`s and `return`s make.
///
/// `param_seeds` holds, per position, what the call site hands a
/// parameter (`array_map($cb, $users)` hands `$cb` a `User`); see
/// [`seed_closure_params`] for when a seed wins over the declaration.
///
/// `None` when some `return` of a body that does not yield carries a
/// value nothing resolves.
///
/// [`seed_closure_params`]: crate::type_engine::variable::forward_walk::seed_closure_params
pub(crate) fn closure_body_type(
    expr: &Expression<'_>,
    closure: &Closure<'_>,
    param_seeds: &[PhpType],
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    use crate::type_engine::variable::forward_walk::{ForwardWalkCtx, ScopeState, WalkFlow};

    let flow = WalkFlow::default();
    let walk_ctx = ForwardWalkCtx::fresh_from_var_ctx(ctx, &flow);
    let mut scope = ScopeState::new();
    // A non-static closure captures `$this`, and every closure what its
    // `use` clause names, as they stand where it is written.  A static one
    // has no `$this`, and neither does one written where there is none.
    scope.without_this = closure.r#static.is_some() || ctx.without_this;
    let captured = (!scope.without_this).then_some("$this").into_iter().chain(
        closure.use_clause.iter().flat_map(|clause| {
            clause
                .variables
                .iter()
                .map(|var| bytes_to_str(var.variable.name))
        }),
    );
    let mut captured_types = Vec::new();
    for name in captured {
        let types = resolve_var_types(name, ctx, ctx.cursor_offset);
        captured_types.push(if types.is_empty() {
            PhpType::mixed()
        } else {
            ResolvedType::types_joined(&types)
        });
        if !types.is_empty() {
            scope.set(name, types);
        }
    }

    let span = closure.span();
    let key: ClosureReturnKey = (
        (ctx.file.content.as_ptr() as usize, ctx.file.content.len()),
        (span.start.offset, span.end.offset),
        ctx.current_class.name,
        crate::type_engine::call_resolution::body_inference_context(),
        captured_types.into_boxed_slice(),
        param_seeds.into(),
    );
    if let Some(hit) = CLOSURE_RETURN_MEMO.with(|cell| {
        cell.borrow()
            .as_ref()
            .and_then(|memo| memo.get(&key).cloned())
    }) {
        return hit;
    }
    let inferred = walked_closure_body_type(expr, closure, param_seeds, scope, &walk_ctx);
    CLOSURE_RETURN_MEMO.with(|cell| {
        if let Some(memo) = cell.borrow_mut().as_mut() {
            memo.insert(key, inferred.clone());
        }
    });
    inferred
}

thread_local! {
    /// When `Some`, what each closure literal's body was found to return,
    /// keyed by [`ClosureReturnKey`].  Activated with the rest of the
    /// request-scoped type-engine memos.
    ///
    /// A closure is resolved wherever its value is read, and the walk that
    /// answers reads the closures nested in it as well, so without this a
    /// closure nested `n` deep would be walked once per enclosing closure
    /// reading it, for every way the walk around it reaches it.
    static CLOSURE_RETURN_MEMO: RefCell<Option<HashMap<ClosureReturnKey, Option<PhpType>>>> =
        const { RefCell::new(None) };
}

/// What identifies one reading of a closure body: the source (`(pointer,
/// length)`), the literal's span, the class it is written in, the
/// body-inference context it is read under, the types of what it
/// captures (the only part of the scope around it its body sees), and
/// what the call site seeds its parameters with.
type ClosureReturnKey = (
    (usize, usize),
    (u32, u32),
    crate::atom::Atom,
    u64,
    Box<[PhpType]>,
    Box<[PhpType]>,
);

/// The guard [`with_closure_return_memo`] hands back.
pub(crate) type ClosureReturnMemoGuard =
    crate::type_engine::MemoGuard<HashMap<ClosureReturnKey, Option<PhpType>>>;

/// Activate [`CLOSURE_RETURN_MEMO`] for the current thread.  Nested
/// activation is a no-op.
pub(crate) fn with_closure_return_memo(
    scope: crate::type_engine::MemoScope,
) -> ClosureReturnMemoGuard {
    crate::type_engine::activate_memo(&CLOSURE_RETURN_MEMO, scope)
}

/// [`closure_body_type`] for a body entered with `scope`, which holds its
/// captures.
fn walked_closure_body_type(
    expr: &Expression<'_>,
    closure: &Closure<'_>,
    param_seeds: &[PhpType],
    mut scope: crate::type_engine::variable::forward_walk::ScopeState,
    walk_ctx: &crate::type_engine::variable::forward_walk::ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    use crate::type_engine::variable::forward_walk::{
        seed_closure_params, walk_closure_body_exits,
    };

    seed_closure_params(
        &mut scope,
        &closure.parameter_list,
        closure.span().start.offset,
        param_seeds,
        walk_ctx,
    );

    let exits = walk_closure_body_exits(closure, scope, walk_ctx);

    let mut valued: Vec<PhpType> = Vec::new();
    let mut bare = false;
    let mut unresolved = false;
    for value in &exits.returns {
        match value {
            None => bare = true,
            Some(types) if types.is_empty() => {
                unresolved = true;
                valued.push(PhpType::mixed());
            }
            Some(types) => valued.push(ResolvedType::types_joined(types)),
        }
    }
    let leaves_without_value = bare || exits.falls_through;

    let end_scope = |name: &str| -> Vec<ResolvedType> { exits.scope.get(name).to_vec() };
    let yield_ctx = walk_ctx.var_ctx_for_with_scope(
        "",
        closure.span().end.offset,
        &end_scope,
        Some(exits.scope.proofs()),
    );
    let generator_return = (!valued.is_empty()).then(|| {
        let mut returned = valued.clone();
        if leaves_without_value {
            returned.push(PhpType::null());
        }
        PhpType::join_runtime_value_types(returned)
    });
    if let Some(generator) =
        closure_generator_type(expr, generator_return, &exits.yields, &yield_ctx)
    {
        return Some(generator);
    }
    if unresolved {
        return None;
    }

    Some(if !valued.is_empty() {
        if leaves_without_value {
            valued.push(PhpType::null());
        }
        PhpType::join_runtime_value_types(valued)
    } else if leaves_without_value {
        PhpType::void()
    } else {
        PhpType::never()
    })
}

/// Whether returning `body` through the declared return type `declared`
/// turns an integer into a float.
///
/// An `int` is accepted where `float` is declared, so it passes the subtype
/// check, but PHP converts it on the way out: `fn (int $x): float => $x / 2`
/// returns a `float`, never the `int` the body can produce. Only a declared
/// type with no member that holds an integer as itself does this.
fn int_becomes_float(body: &PhpType, declared: &PhpType, ctx: &VarResolutionCtx<'_>) -> bool {
    let loader = ctx.file.class_loader;
    let int = PhpType::named(atom("int"));
    body.union_members()
        .iter()
        .any(|member| crate::class_lookup::is_subtype_of_typed(member, &int, loader))
        && !declared.union_members().iter().any(|member| {
            !member.is_float() && crate::class_lookup::is_subtype_of_typed(&int, member, loader)
        })
}

pub(crate) fn infer_closure_literal_type(
    expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> PhpType {
    infer_closure_literal_type_seeded(expr, &[], ctx)
}

/// [`infer_closure_literal_type`] for a literal whose parameters are
/// handed `param_seeds` by position, as an immediately invoked closure's
/// are by its call's arguments.  A seed wins over an absent parameter
/// hint, and over a present one it is a subtype of.
pub(crate) fn infer_closure_literal_type_seeded(
    expr: &Expression<'_>,
    param_seeds: &[PhpType],
    ctx: &VarResolutionCtx<'_>,
) -> PhpType {
    // `$fn(...)` wraps a callable value rather than naming a function.
    if let Expression::PartialApplication(pa @ PartialApplication::Function(fpa)) = expr
        && !matches!(fpa.function, Expression::Identifier(_))
    {
        return closure_from_value(fpa.function, pa.is_first_class_callable(), ctx);
    }
    // `$closure->__invoke(...)` is the closure itself: its signature, not
    // the `Closure` stub's `__invoke(...$args)`.
    if let Expression::PartialApplication(pa @ PartialApplication::Method(ma)) = expr
        && pa.is_first_class_callable()
        && selected_member_name(&ma.method, ctx)
            .is_some_and(|name| name.eq_ignore_ascii_case("__invoke"))
        && let receiver = ResolvedType::types_joined(&resolve_rhs_expression(ma.object, ctx))
        && let TypeKind::Callable(callable) = receiver.kind()
        && callable.is_closure()
    {
        return receiver;
    }

    let declared = extract_closure_or_arrow_return_type(expr, ctx);

    // What the body actually produces, independent of any declared
    // return type: an arrow function's expression (or the `Generator` its
    // `yield` makes), or what every way out of a full closure's body
    // carries.
    let body_return = || -> Option<PhpType> {
        let arrow = match expr {
            Expression::ArrowFunction(arrow) => arrow,
            Expression::Closure(closure) => {
                return closure_body_type(expr, closure, param_seeds, ctx);
            }
            _ => return None,
        };
        if let Some(generator) = closure_generator_type(expr, None, &[], ctx) {
            return Some(generator);
        }
        let parameter_list = &arrow.parameter_list;
        let ret_expr = arrow.expression;
        // `fn () => throw …` never returns.
        if matches!(ret_expr, Expression::Throw(_)) {
            return Some(PhpType::never());
        }

        // The body may read the arrow function's own parameters (`fn
        // (?string $value): string => $value ?? '-'`), which nothing
        // outside it ever assigns, so the outer scope's variable resolution
        // cannot see them. Seed each hinted one so the body resolves
        // against its own signature the way a call to it would. Each seed
        // carries the classes its hint names, so a member access on the
        // parameter (`$u->label()`) has an owner to look the member up on.
        let param_types: HashMap<String, Vec<ResolvedType>> = parameter_list
            .parameters
            .iter()
            .enumerate()
            .filter_map(|(idx, param)| {
                let declared = closure_param_hint(param, expr, ctx);
                let seed = param_seeds
                    .get(idx)
                    .filter(|_| param.ellipsis.is_none())
                    .filter(|seed| !seed.is_mixed());
                let ty = match (declared, seed) {
                    (Some(declared), Some(seed))
                        if crate::class_lookup::is_subtype_of_typed(
                            seed,
                            &declared,
                            ctx.file.class_loader,
                        ) =>
                    {
                        seed.clone()
                    }
                    (Some(declared), _) => declared,
                    (None, seed) => seed?.clone(),
                };
                let name = bytes_to_str(param.variable.name).to_string();
                Some((name, resolve_return_type(ty, ctx)))
            })
            .collect();

        // A static arrow function reads no `$this` from the code around it,
        // as a static closure's body does not.
        let static_ctx;
        let ctx = if arrow.r#static.is_some() && !ctx.without_this {
            static_ctx = VarResolutionCtx {
                without_this: true,
                ..ctx.clone()
            };
            &static_ctx
        } else {
            ctx
        };

        let resolved = if param_types.is_empty() {
            resolve_rhs_expression(ret_expr, ctx)
        } else {
            let param_aware_resolver = |name: &str| -> Vec<ResolvedType> {
                match param_types.get(name) {
                    Some(seeded) => seeded.clone(),
                    None => resolve_var_types(name, ctx, ctx.cursor_offset),
                }
            };
            let mut param_ctx = ctx.clone();
            param_ctx.scope_var_resolver = Some(&param_aware_resolver);
            resolve_rhs_expression(ret_expr, &param_ctx)
        };

        if resolved.is_empty() {
            None
        } else {
            Some(ResolvedType::types_joined(&resolved))
        }
    };

    let inferred_return = match declared {
        // A closure really returns what its body produces narrowed by
        // what it declares: an explicit `: ReturnType` only wins when
        // the body does not resolve to something narrower (e.g. a bare
        // `: Closure` on a closure whose body returns a closure with a
        // known signature). A body that never returns narrows any
        // declaration, `void` included.
        Some(declared) => {
            let narrowed = body_return().filter(|body| {
                body.is_never()
                    || crate::class_lookup::is_subtype_of_typed(
                        body,
                        &declared,
                        ctx.file.class_loader,
                    ) && !int_becomes_float(body, &declared, ctx)
            });
            Some(narrowed.unwrap_or(declared))
        }
        None => body_return().or_else(|| match expr {
            // First-class callable syntax: `strlen(...)`,
            // `$this->method(...)`, `ClassName::method(...)` and
            // `$invokable(...)` return what calling the callable does,
            // and a partial application what the arguments it binds
            // decide.
            Expression::PartialApplication(pa) => partial_application_return(pa, ctx)
                .filter(|resolved| !resolved.is_empty())
                .map(|resolved| ResolvedType::types_joined(&resolved))
                .or_else(|| first_class_callable_return_type(pa, expr, ctx)),
            _ => None,
        }),
    };

    // `static` in a closure's declared return type binds to the class the
    // closure is lexically declared in, the same way it does for a method.
    // A closure has no receiver at the call site to bind it against later,
    // so it must be bound once here, at the point the closure value is
    // created.
    let inferred_return = inferred_return.map(|t| {
        if ctx.current_class.name.is_empty() {
            t
        } else {
            t.resolve_self_refs_bounded(
                &ctx.current_class.fqn(),
                ctx.current_class.parent_class.as_deref(),
            )
        }
    });

    let params = match expr {
        Expression::PartialApplication(pa) => partial_application_params(pa, ctx),
        _ => declared_closure_params(expr, ctx),
    };
    let (params, inferred_return, templates) = match expr {
        Expression::PartialApplication(pa) if pa.is_first_class_callable() => {
            first_class_generics(pa, params, inferred_return, ctx)
        }
        _ => (params, inferred_return, Vec::new()),
    };
    if inferred_return.is_some() || !params.is_empty() {
        PhpType::callable_type(crate::php_type::CallableType {
            kind: atom("Closure"),
            params,
            return_type: inferred_return,
            templates,
            binding: super::method_calls::closure_binding(expr, ctx),
        })
    } else {
        PhpType::closure()
    }
}

/// The closure a first-class callable of a generic function or method
/// makes has the callee's own templates as its own (`identity(...)` is
/// `Closure<V>(V): V`), so each call to it binds them afresh instead of a
/// name only the callee declares leaking into the signature.
///
/// `params` and `ret` are the closure as read without them. The return is
/// the callee's declared one where that names a template, since reading it
/// through a call with no arguments erased them to their bounds.
fn first_class_generics(
    pa: &PartialApplication<'_>,
    params: Vec<CallableParam>,
    ret: Option<PhpType>,
    ctx: &VarResolutionCtx<'_>,
) -> (
    Vec<CallableParam>,
    Option<PhpType>,
    Vec<crate::php_type::CallableTemplate>,
) {
    let Some((templates, declared_ret)) = first_class_callee_templates(pa, ctx) else {
        return (params, ret, Vec::new());
    };
    let names: Vec<crate::atom::Atom> = templates.iter().map(|t| t.name).collect();
    let declared_ret =
        declared_ret.filter(|r| r.references_any_name(&names) && !r.contains_self_ref());
    if declared_ret.is_none()
        && !params
            .iter()
            .any(|p| p.type_hint.references_any_name(&names))
    {
        return (params, ret, Vec::new());
    }
    let markers = crate::type_engine::call_resolution::callable_template_markers(&templates);
    let params = params
        .into_iter()
        .map(|p| CallableParam {
            type_hint: p.type_hint.substitute(&markers),
            out_type: p.out_type.map(|out| out.substitute(&markers)),
            ..p
        })
        .collect();
    let ret = declared_ret.or(ret).map(|r| r.substitute(&markers));
    (params, ret, templates)
}

/// The own templates of the function or method the first-class callable
/// `pa` names, and its declared return type with the receiver's type
/// arguments in. `None` when it declares none or cannot be found.
fn first_class_callee_templates(
    pa: &PartialApplication<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<(Vec<crate::php_type::CallableTemplate>, Option<PhpType>)> {
    use crate::type_engine::call_resolution::callable_templates as templates_of;
    let rctx = ctx.as_resolution_ctx();
    match pa {
        PartialApplication::Function(fa) => {
            let Expression::Identifier(ident) = fa.function else {
                return None;
            };
            let func =
                ctx.function_loader()?(bytes_to_str(ident.value()), ident.span().start.offset)?;
            (!func.template_params.is_empty()).then(|| {
                (
                    templates_of(&func.template_params, &func.template_param_bounds),
                    func.return_type.clone(),
                )
            })
        }
        PartialApplication::Method(ma) => {
            let name = selected_member_name(&ma.method, ctx)?;
            let (classes, resolved) = resolve_method_receiver(ma.object, ctx);
            let receivers: Vec<ResolvedType> = if resolved.is_empty() {
                classes.into_iter().map(ResolvedType::from_arc).collect()
            } else {
                resolved
            };
            receivers.iter().find_map(|rt| {
                let method = rt.class_info.as_ref()?.get_method_ci(&name)?;
                if method.template_params().is_empty() {
                    return None;
                }
                let templates =
                    templates_of(method.template_params(), method.template_param_bounds());
                let target = Backend::method_target_on_receiver(rt, &name, &rctx, None)?;
                Some((templates, target.return_type))
            })
        }
        PartialApplication::StaticMethod(sma) => {
            let name = selected_member_name(&sma.method, ctx)?;
            let templates = resolve_static_receiver_classes(sma.class, &rctx)
                .into_iter()
                .find_map(|class| {
                    let method = class.get_method_ci(&name)?;
                    Some(templates_of(
                        method.template_params(),
                        method.template_param_bounds(),
                    ))
                })
                .filter(|templates| !templates.is_empty())?;
            let span = sma.class.span();
            let class = ctx
                .file
                .content
                .get(span.start.offset as usize..span.end.offset as usize)?;
            let target = Backend::resolve_static_method_callable(class, &name, &rctx, None)?;
            Some((templates, target.return_type))
        }
    }
}

/// What calling the first-class callable `pa` (written as `at`) returns:
/// the method it names, called with no arguments to decide anything, or
/// what invoking the value it wraps returns.
pub(crate) fn first_class_callable_return_type<'b>(
    pa: &'b PartialApplication<'b>,
    at: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let resolved = match pa {
        PartialApplication::Method(ma) => {
            resolve_member_call_on_receiver(ma.object, &ma.method, None, None, false, ctx)
        }
        PartialApplication::StaticMethod(sma) => resolve_rhs_static_call(
            StaticCallParts {
                class: sma.class,
                method: &sma.method,
                argument_list: None,
            },
            ctx,
        ),
        PartialApplication::Function(fa) if matches!(fa.function, Expression::Identifier(_)) => {
            return first_class_function_return_type(fa, ctx);
        }
        PartialApplication::Function(fa) => callable_invocation(fa.function, at, &[], None, ctx),
    };
    (!resolved.is_empty()).then(|| ResolvedType::types_joined(&resolved))
}

/// The closure `Closure::fromCallable($value)` and `$value(...)` make from
/// the callable `value`: a closure literal unchanged, a value whose type
/// carries a callable signature with that signature, and otherwise a
/// closure returning what invoking the value does (an array callable, a
/// callable string, an object with `__invoke()`), taking the parameters
/// what it calls declares.
pub(crate) fn closure_from_callable(value: &Expression<'_>, ctx: &VarResolutionCtx<'_>) -> PhpType {
    closure_from_value(value, true, ctx)
}

/// [`closure_from_callable`], for a closure that takes every parameter
/// calling `value` does when `all_params` is set.  `$obj(1, ?)` binds some
/// of them, which an object's `__invoke()` signature does not show, so it
/// gets no parameter list.
fn closure_from_value(
    value: &Expression<'_>,
    all_params: bool,
    ctx: &VarResolutionCtx<'_>,
) -> PhpType {
    let value = crate::parser::unwrap_parens(value);
    if matches!(
        value,
        Expression::Closure(_) | Expression::ArrowFunction(_) | Expression::PartialApplication(_)
    ) {
        return infer_closure_literal_type(value, ctx);
    }
    let resolved = match value {
        Expression::Variable(Variable::Direct(dv)) => {
            resolve_var_types(bytes_to_str(dv.name), ctx, ctx.cursor_offset)
        }
        _ => resolve_rhs_expression(value, ctx),
    };
    if let TypeKind::Callable(callable) = ResolvedType::types_joined(&resolved).kind() {
        return PhpType::callable_type(crate::php_type::CallableType {
            kind: atom("Closure"),
            ..(**callable).clone()
        });
    }
    let returned = super::function_calls::value_invocation(&resolved, None, ctx);
    let params: Vec<CallableParam> = if all_params {
        invoke_parameters(&resolved, ctx)
            .or_else(|| named_callee_parameters(&resolved, ctx))
            .map(|params| params.iter().map(CallableParam::from).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    // Without a signature to show, the closure is only known to be one.
    if returned.is_empty() && params.is_empty() {
        return PhpType::closure();
    }
    let returned = (!returned.is_empty()).then(|| ResolvedType::types_joined(&returned));
    PhpType::callable_spec("Closure", params, returned)
}

/// The parameters a call to the closure the partial application `pa` makes
/// takes: those of the method or function it wraps, narrowed to the ones its
/// placeholders leave open.  `$r->make(1, ?)` over `make(int $id, string
/// $class)` takes a `string`, and `$r->find(...)` everything `find()` does.
///
/// Empty when the wrapped callable cannot be found.
fn partial_application_params(
    pa: &PartialApplication<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<CallableParam> {
    let rctx = ctx.as_resolution_ctx();
    let declared = match pa {
        PartialApplication::Function(fa) => match fa.function {
            Expression::Identifier(ident) => ctx
                .function_loader()
                .and_then(|load| load(bytes_to_str(ident.value()), ident.span().start.offset))
                .map(|func| {
                    let parameters = func.parameters.clone();
                    with_out_types(
                        parameters,
                        OutParamCallee::Function(Box::new(func)),
                        None,
                        ctx,
                    )
                }),
            _ => None,
        },
        PartialApplication::Method(ma) => selected_member_name(&ma.method, ctx).and_then(|name| {
            let (classes, resolved) = resolve_method_receiver(ma.object, ctx);
            // `$this` resolves to its classes alone.
            let receivers = if resolved.is_empty() {
                classes.into_iter().map(ResolvedType::from_arc).collect()
            } else {
                resolved
            };
            receivers
                .iter()
                .find_map(|rt| method_parameters(rt, &name, &rctx, ctx))
        }),
        PartialApplication::StaticMethod(sma) => {
            selected_member_name(&sma.method, ctx).and_then(|name| {
                let span = sma.class.span();
                let class = ctx
                    .file
                    .content
                    .get(span.start.offset as usize..span.end.offset as usize)?;
                Backend::resolve_static_method_callable(class, &name, &rctx, None).map(|target| {
                    let takes_reference = target.parameters.iter().any(|p| p.is_reference);
                    let owner = takes_reference
                        .then(|| {
                            resolve_static_receiver_classes(sma.class, &rctx)
                                .into_iter()
                                .find_map(|class| method_callee(&class, &name, ctx))
                        })
                        .flatten();
                    match owner {
                        Some(callee) => {
                            let called = match (sma.class, &callee) {
                                (
                                    Expression::Static(_)
                                    | Expression::Self_(_)
                                    | Expression::Parent(_),
                                    _,
                                ) => Some(PhpType::static_type(ctx.current_class.fqn())),
                                (_, OutParamCallee::Method(owner, _)) => {
                                    Some(PhpType::named(owner.fqn()))
                                }
                                (_, OutParamCallee::Function(_)) => None,
                            };
                            with_out_types(target.parameters, callee, called.as_ref(), ctx)
                        }
                        None => target.parameters,
                    }
                })
            })
        }
    };
    let Some(declared) = declared else {
        return Vec::new();
    };
    if pa.is_first_class_callable() {
        return declared.iter().map(CallableParam::from).collect();
    }
    let list = pa.get_argument_list();
    let bound = ctx
        .file
        .content
        .get(
            list.left_parenthesis.end.offset as usize..list.right_parenthesis.start.offset as usize,
        )
        .unwrap_or("");
    crate::call_args::partial_application_params(&declared, bound)
        .iter()
        .map(CallableParam::from)
        .collect()
}

/// `parameters` of `callee`, each by-reference one stating in its
/// `param_out_type` what a call leaves in its argument, so the type of a
/// closure over the callee still says so once the callee is out of sight.
///
/// An out type only a call's own arguments decide (one naming the callee's
/// templates) becomes `mixed`, which leaves the argument as it was.
/// `called` is the object or class the method is taken from, which is what
/// `static` in an out type stands for.
fn with_out_types(
    parameters: SharedVec<ParameterInfo>,
    callee: OutParamCallee,
    called: Option<&PhpType>,
    ctx: &VarResolutionCtx<'_>,
) -> SharedVec<ParameterInfo> {
    if !parameters.iter().any(|param| param.is_reference) {
        return parameters;
    }
    let templates = callee.template_params();
    let typed: Vec<ParameterInfo> = parameters
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let mut param = param.clone();
            if param.is_reference {
                // Nor can a conditional out type be decided here, but the
                // declared type still bounds what every branch may write.
                let out = effective_out_type(&param, index, &callee, ctx.file.backend)
                    .filter(|out| !matches!(out.kind(), TypeKind::Conditional(_)))
                    .or_else(|| param.type_hint.clone());
                param.param_out_type = out.map(|out| {
                    if out.references_any_name(templates) {
                        PhpType::mixed()
                    } else {
                        match called {
                            Some(called) if out.contains_self_ref() => {
                                out.replace_self_fixed(called)
                            }
                            _ => out,
                        }
                    }
                });
            }
            param
        })
        .collect();
    typed.into()
}

/// The method `name` on `class`, once everything the class inherits is
/// merged in, as the callee its out types are read from.
fn method_callee(
    class: &Arc<ClassInfo>,
    name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Option<OutParamCallee> {
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let name = merged.get_method_ci(name)?.name;
    Some(OutParamCallee::Method(merged, name))
}

/// The parameters of the method `name` on the receiver `rt`, with what a
/// call leaves in its by-reference ones.
fn method_parameters(
    rt: &ResolvedType,
    name: &str,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<SharedVec<ParameterInfo>> {
    let parameters = Backend::method_target_on_receiver(rt, name, rctx, None)?.parameters;
    if !parameters.iter().any(|param| param.is_reference) {
        return Some(parameters);
    }
    let callee = rt
        .class_info
        .as_ref()
        .and_then(|class| method_callee(class, name, ctx));
    Some(match callee {
        Some(callee) => {
            let called = match rt.type_string.non_null_type() {
                Some(ty) => ty,
                None => rt.type_string.clone(),
            };
            with_out_types(parameters, callee, Some(&called), ctx)
        }
        None => parameters,
    })
}

/// The parameters of the function or method a callable string or array of
/// one of `types` names, when they name just one.
fn named_callee_parameters(
    types: &[ResolvedType],
    ctx: &VarResolutionCtx<'_>,
) -> Option<SharedVec<ParameterInfo>> {
    let (mut callees, all_named) = with_calling_scope(&ctx.as_resolution_ctx(), |scope| {
        named_callees(
            types.iter().map(|rt| &rt.type_string),
            &ctx.file,
            scope,
            ctx.function_loader(),
            ctx.resolved_class_cache,
        )
    });
    if !all_named || callees.len() != 1 {
        return None;
    }
    let callee = callees.pop()?;
    Some(with_out_types(callee.parameters(), callee, None, ctx))
}

/// The parameters calling an object of one of `types` takes through its
/// class's `__invoke()`.
///
/// When several classes declare one (`A&E`, `A|E`), the longest parameter
/// list wins: the extra parameters of `__invoke(B $b, bool $option = true)`
/// are optional, so it accepts every call `__invoke(B $b)` does.
fn invoke_parameters(
    types: &[ResolvedType],
    ctx: &VarResolutionCtx<'_>,
) -> Option<SharedVec<ParameterInfo>> {
    let rctx = ctx.as_resolution_ctx();
    types
        .iter()
        .filter_map(|rt| method_parameters(rt, "__invoke", &rctx, ctx))
        .max_by_key(|params| params.len())
}

/// `hint`, written in the signature of the closure literal `closure`,
/// qualified against the file's imports and with `self`, `static` and
/// `parent` bound to the class the closure is scoped to.
fn closure_signature_hint(
    hint: &Hint<'_>,
    closure: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> PhpType {
    crate::type_engine::variable::closure_resolution::bind_closure_signature_type(
        ctx.written_names()
            .resolve_hint(&crate::parser::extract_hint_type(hint)),
        || Some(closure.span().end.offset),
        &ctx.as_resolution_ctx(),
    )
}

/// The type a closure parameter's hint gives it (see
/// [`closure_signature_hint`]). A `null` default makes the hint nullable, the
/// implicit-nullable `Type $x = null` form PHP reads as `?Type`.
fn closure_param_hint(
    param: &FunctionLikeParameter<'_>,
    closure: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let ty = closure_signature_hint(param.hint.as_ref()?, closure, ctx);
    Some(if crate::parser::param_default_is_null(param) {
        ty.or_null()
    } else {
        ty
    })
}

/// The parameter list a closure or arrow function literal declares, as
/// callable-signature parameters.
///
/// A literal's arity and parameter types are part of the type it produces:
/// `fn (BrandView $b) => …` is a `Closure(BrandView): …`, and dropping the
/// parameters makes it fail every declared `Closure(BrandView): …` it is
/// handed to. A parameter with no native hint contributes `mixed`, which a
/// contravariant check accepts from any expected parameter type; a hinted
/// one is qualified against the file's namespace before the global one,
/// the way PHP reads the hint, so `Error` inside `namespace App` names
/// `App\Error` and matches the fully-qualified name in the expectation.
fn declared_closure_params(
    expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<CallableParam> {
    let parameter_list = match expr {
        Expression::Closure(closure) => &closure.parameter_list,
        Expression::ArrowFunction(arrow) => &arrow.parameter_list,
        _ => return Vec::new(),
    };

    parameter_list
        .parameters
        .iter()
        .map(|param| CallableParam {
            name: Some(atom(bytes_to_str(param.variable.name))),
            type_hint: closure_param_hint(param, expr, ctx).unwrap_or_else(PhpType::mixed),
            optional: param.default_value.is_some(),
            variadic: param.ellipsis.is_some(),
            by_ref: param.ampersand.is_some(),
            out_type: None,
        })
        .collect()
}

/// The return type a closure or arrow function literal declares, e.g.
/// `Foo` for `fn (): Foo => …` (see [`closure_signature_hint`]).
///
/// `None` for any other expression, or a literal with no return type.
pub(super) fn extract_closure_or_arrow_return_type(
    expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let hint = match expr {
        Expression::ArrowFunction(arrow) => arrow.return_type_hint.as_ref()?,
        Expression::Closure(closure) => closure.return_type_hint.as_ref()?,
        _ => return None,
    };
    Some(closure_signature_hint(&hint.hint, expr, ctx))
}

/// Answer a call argument's type from the AST expression it was written
/// as, matched by that expression's own source text.
///
/// The text a binding mode is handed came out of one of these spans, so
/// comparing the two finds the expression it names. Two arguments written
/// identically resolve identically, which is what makes matching on the
/// text rather than the position safe here.
pub(crate) fn walker_arg_types<'b, 'c>(
    argument_list: &'b ArgumentList<'b>,
    ctx: &'c VarResolutionCtx<'c>,
) -> impl Fn(&str) -> Option<PhpType> + use<'b, 'c> {
    move |arg_text| {
        let wanted = arg_text.trim();
        argument_list.arguments.iter().find_map(|arg| {
            let value = match arg {
                Argument::Positional(positional) => positional.value,
                Argument::Named(named) => named.value,
            };
            let span = value.span();
            let written = ctx
                .file
                .content
                .get(span.start.offset as usize..span.end.offset as usize)?;
            if written.trim() != wanted {
                return None;
            }
            crate::type_engine::variable::resolution::resolve_arg_raw_type(value, ctx)
        })
    }
}
