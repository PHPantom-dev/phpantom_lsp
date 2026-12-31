use super::*;
use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;

use crate::atom::bytes_to_str;
use crate::class_lookup::Fqn;
use crate::inheritance::AccessedMember;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ResolvedType};

// ─── Callable parameter inference for the forward walker ────────────────────
//
// These functions extract `callable(...)`/`Closure(...)` parameter types
// from a call's target method/function, reusing the receiver and static-
// receiver resolution shared with `closure_resolution.rs`'s
// `@param-closure-this` lookup (`resolve_receiver_types`,
// `resolve_static_receiver_classes`).  They operate with
// a `ForwardWalkCtx` + `ScopeState` instead of a `VarResolutionCtx`,
// building a temporary `VarResolutionCtx` with a scope-based variable
// resolver injected so that variable lookups during receiver resolution
// read from the forward walker's scope.

/// Where the arguments beside a callback are read: at the call, not at the
/// request's cursor.  The cursor can be inside the callback, whose `$this`
/// is not the caller's: a `static` closure has none, and a
/// `@param-closure-this` parameter binds another object.
fn call_site_offset(argument_list: &ArgumentList<'_>) -> u32 {
    argument_list.span().start.offset
}

/// Infer callable parameter types for a closure passed at position
/// `arg_idx` to a standalone function call.
pub(crate) fn infer_callable_params_from_function_fw(
    func_name: &str,
    arg_idx: usize,
    argument_list: &ArgumentList<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let scope_resolver = scope_variable_resolver(scope);
    let var_ctx = ctx.var_ctx_for_with_scope(
        "$__infer",
        call_site_offset(argument_list),
        &scope_resolver,
        Some(scope.proofs()),
    );
    let rctx = var_ctx.as_resolution_ctx();
    let func_info = if let Some(fl) = rctx.function_loader {
        fl(func_name, 0)
    } else {
        None
    };
    if let Some(fi) = func_info {
        if let Some(params) =
            diff_intersect_callback_params(func_name, argument_list, arg_idx, &var_ctx)
                .or_else(|| array_map_callback_params(func_name, argument_list, arg_idx, &var_ctx))
        {
            return handed_to_callback(params, ctx);
        }
        let mut params =
            array_filter_callback_form(func_name, &fi.parameters, argument_list, arg_idx, ctx)
                .unwrap_or_else(|| {
                    extract_callable_params_at_fw(&fi.parameters, argument_list, arg_idx, ctx)
                });

        if !params.is_empty() && !fi.template_params.is_empty() && !fi.template_bindings.is_empty()
        {
            let arg_texts = super::super::raw_type_inference::extract_arg_texts_from_ast(
                argument_list,
                ctx.file.content,
            );
            let walker_types =
                super::super::rhs_resolution::walker_arg_types(argument_list, &var_ctx);
            let subs = super::super::rhs_resolution::build_function_template_subs(
                &fi,
                &arg_texts,
                Some(&walker_types),
                &rctx,
            );
            if !subs.is_empty() {
                params = params.into_iter().map(|p| p.substitute(&subs)).collect();
            }
        }

        // The callback's `$matches` holds one successful match of the
        // pattern, which the stub's plain `callable` cannot say.
        if arg_idx == 1
            && let Some(call) = crate::type_engine::regex_shape::preg_replace_callback_match(
                func_name,
                argument_list,
            )
            && let Some(matched) = super::by_ref_builtins::preg_matched_type(&call, scope, ctx)
        {
            match params.first_mut() {
                Some(first) => *first = matched,
                None => params.push(matched),
            }
        }

        handed_to_callback(params, ctx)
    } else {
        vec![]
    }
}

/// What a comparison callback of `array_udiff()`, `array_diff_ukey()` and
/// the rest of that family is called with: two entries drawn from any of
/// the arrays, compared by value or by key.
///
/// The callbacks come after a variadic list of arrays, which no stub
/// signature can relate to them, so the arrays are read here.  `None` for
/// any other call, for an argument that is not one of the callbacks, and
/// when a named or unpacked argument hides which position is which.
fn diff_intersect_callback_params(
    func_name: &str,
    argument_list: &ArgumentList<'_>,
    arg_idx: usize,
    ctx: &crate::type_engine::resolver::VarResolutionCtx<'_>,
) -> Option<Vec<PhpType>> {
    // Whether each trailing callback compares keys (`true`) or values.
    let callbacks: &[bool] = match crate::util::strip_fqn_prefix(func_name)
        .to_ascii_lowercase()
        .as_str()
    {
        "array_diff_ukey"
        | "array_diff_uassoc"
        | "array_intersect_ukey"
        | "array_intersect_uassoc" => &[true],
        "array_udiff" | "array_udiff_assoc" | "array_uintersect" | "array_uintersect_assoc" => {
            &[false]
        }
        "array_udiff_uassoc" | "array_uintersect_uassoc" => &[false, true],
        _ => return None,
    };
    let mut values = Vec::with_capacity(argument_list.arguments.len());
    for arg in argument_list.arguments.iter() {
        match arg {
            Argument::Positional(pos) if pos.ellipsis.is_none() => values.push(pos.value),
            _ => return None,
        }
    }
    let arrays = values.len().checked_sub(callbacks.len())?;
    let by_key = *callbacks.get(arg_idx.checked_sub(arrays)?)?;
    let iterable_ctx =
        crate::type_engine::variable::iterable_elements::IterableCtx::from_var_ctx(ctx);
    let mut members: Vec<PhpType> = Vec::new();
    for array in &values[..arrays] {
        let ty = crate::type_engine::variable::resolution::resolve_arg_raw_type(array, ctx)?;
        let member = if by_key {
            crate::type_engine::variable::iterable_elements::iteration_key_type(&ty, &iterable_ctx)
        } else {
            crate::type_engine::variable::iterable_elements::iteration_value_type(
                &ty,
                &iterable_ctx,
            )
        }?;
        if !members.contains(&member) {
            members.push(member);
        }
    }
    let compared = match members.len() {
        0 => return None,
        1 => members.pop()?,
        _ => PhpType::join_runtime_value_types(members),
    };
    Some(vec![compared.clone(), compared])
}

/// What `array_map()` hands its callback over several arrays: each
/// array's own value, with `null` for an array that can run out before the
/// longest one (see [`array_map_padded_values`]).
///
/// The stub's single variadic template folds the arrays after the first
/// into one type, so they are read here.  `None` for any other call, for a
/// single array, when an unpacked or named argument hides which array is
/// which, and when one of the arrays cannot be resolved.
///
/// [`array_map_padded_values`]: crate::type_engine::variable::array_func_rules::array_map_padded_values
fn array_map_callback_params(
    func_name: &str,
    argument_list: &ArgumentList<'_>,
    arg_idx: usize,
    ctx: &crate::type_engine::resolver::VarResolutionCtx<'_>,
) -> Option<Vec<PhpType>> {
    if arg_idx != 0
        || argument_list.arguments.len() < 3
        || !crate::util::strip_fqn_prefix(func_name).eq_ignore_ascii_case("array_map")
    {
        return None;
    }
    let iterable_ctx =
        crate::type_engine::variable::iterable_elements::IterableCtx::from_var_ctx(ctx);
    let mut arrays = Vec::with_capacity(argument_list.arguments.len() - 1);
    let mut values = Vec::with_capacity(argument_list.arguments.len() - 1);
    for arg in argument_list.arguments.iter().skip(1) {
        let Argument::Positional(pos) = arg else {
            return None;
        };
        if pos.ellipsis.is_some() {
            return None;
        }
        let ty = crate::type_engine::variable::resolution::resolve_arg_raw_type(pos.value, ctx)?;
        values.push(
            crate::type_engine::variable::iterable_elements::iteration_value_type(
                &ty,
                &iterable_ctx,
            )?,
        );
        arrays.push(ty);
    }
    Some(crate::type_engine::variable::array_func_rules::array_map_padded_values(values, &arrays))
}

/// The parameters `array_filter()` hands its callback under the mode its
/// third argument names: the value by default, the key alone for
/// `ARRAY_FILTER_USE_KEY`, the value and the key for
/// `ARRAY_FILTER_USE_BOTH`.
///
/// The stub types the callback as the union of its three forms, value
/// form first, because a parameter type cannot read another argument.
/// Read as a union, the callback would be handed the value or the key in
/// its first parameter, so the form is picked here. A mode that is not
/// written as one of the constants is read as the default. `None` for any
/// other call.
fn array_filter_callback_form(
    func_name: &str,
    params: &[crate::types::ParameterInfo],
    argument_list: &ArgumentList<'_>,
    arg_idx: usize,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<PhpType>> {
    if arg_idx != 1
        || !crate::util::strip_fqn_prefix(func_name).eq_ignore_ascii_case("array_filter")
    {
        return None;
    }
    let mode = match super::super::resolution::nth_arg_expr(argument_list, 2) {
        Some(Expression::ConstantAccess(ca)) => {
            crate::util::strip_fqn_prefix(bytes_to_str(ca.name.value()))
        }
        Some(Expression::Literal(Literal::Integer(i))) => bytes_to_str(i.raw),
        _ => "",
    };
    let form = match mode {
        "ARRAY_FILTER_USE_KEY" | "2" => 1,
        "ARRAY_FILTER_USE_BOTH" | "1" => 2,
        _ => 0,
    };
    let hint = declared_param_at(params, argument_list, arg_idx)?
        .type_hint
        .as_ref()?;
    let TypeKind::Union(forms) = hint.kind() else {
        return None;
    };
    callable_param_hints(forms.get(form)?, ctx)
}

/// Infer callable parameter types for a closure passed at position
/// `arg_idx` to an instance method call.
pub(crate) fn infer_callable_params_from_receiver_fw(
    receiver: &Expression<'_>,
    method_name: &str,
    arg_idx: usize,
    argument_list: &ArgumentList<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let obj_start = receiver.span().start.offset;
    let scope_resolver = scope_variable_resolver(scope);
    let var_ctx =
        ctx.var_ctx_for_with_scope("$__infer", obj_start, &scope_resolver, Some(scope.proofs()));
    let rctx = var_ctx.as_resolution_ctx();
    // Keep the raw ResolvedTypes so we can extract generic args from
    // the receiver's type_string (e.g. `Builder<Product>` carries the
    // concrete `Product` arg that must substitute `TModel`).
    let resolved_types = super::super::rhs_resolution::resolve_rhs_expression(receiver, &var_ctx);
    let receiver_classes = ResolvedType::into_arced_classes(resolved_types.clone());

    // For relation-query methods (whereHas, etc.), override the closure
    // parameter type with Builder<RelatedModel>.
    if let Some(override_params) = crate::laravel::infer_relation_callback_params(
        &resolved_types,
        method_name,
        arg_idx,
        argument_list,
        scope,
        ctx,
    ) {
        return override_params;
    }

    // A private method of the walked class is looked up there, with what
    // the receiver binds its templates to.
    let member = AccessedMember::method(method_name, false);
    let method_owners: Vec<ResolvedType> = resolved_types
        .iter()
        .map(|rt| {
            rt.class_info
                .as_ref()
                .and_then(|class| ctx.private_member_owner(class, member, Some(scope)))
                .unwrap_or_else(|| rt.clone())
        })
        .collect();
    let owner_classes = ResolvedType::into_arced_classes(method_owners.clone());
    let params = find_callable_params_on_classes_fw(
        &owner_classes,
        method_name,
        arg_idx,
        argument_list,
        ctx,
    );

    // Build a template substitution map from the receiver's generic
    // args.  When the receiver resolves to e.g. `Builder<Product>`,
    // the type_string is `Generic("Builder", [Named("Product")])`.
    // We extract those args, pair them with the class's @template
    // params (e.g. `TModel`), and substitute so that callable params
    // like `Closure(Builder<TModel>)` become `Closure(Builder<Product>)`.
    let template_subs = build_receiver_template_subs(&method_owners, &owner_classes, ctx);
    let params = substitute_call_templates(
        params,
        template_subs,
        owner_classes.first().map(|owner| &**owner),
        method_name,
        argument_list,
        &rctx,
        ctx,
    );

    let receiver_is_this = matches!(
        receiver,
        Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this"
    );
    // Replace `$this`/`static` tokens with the receiver's full type.
    let params = if let Some(receiver) = receiver_classes.first() {
        let receiver_type = super::super::closure_resolution::build_receiver_self_type(
            receiver,
            ctx.file.class_loader,
        );
        // Late static binding only carries across a forwarding call
        // (`$this->`, or a receiver that is itself still bound); any other
        // receiver pins `static` to the class it was declared as, just as
        // it does for a `@return static` on the same call.
        let forwards = receiver_is_this
            || resolved_types.iter().any(|rt| {
                matches!(
                    rt.type_string.kind(),
                    TypeKind::StaticType(..) | TypeKind::ThisType(..)
                )
            });
        params
            .into_iter()
            .map(|p| {
                if forwards {
                    p.replace_self_with_type(&receiver_type)
                } else {
                    p.replace_self_fixed(&receiver_type)
                }
            })
            .collect()
    } else {
        params
    };
    handed_to_callback(params, ctx)
}

/// The types a callee hands a callback, with each base Eloquent collection
/// of a concrete model narrowed to the collection that model builds, the
/// same as the collection a caller gets back from `get()`.
fn handed_to_callback(params: Vec<PhpType>, ctx: &ForwardWalkCtx<'_>) -> Vec<PhpType> {
    params
        .into_iter()
        .map(|p| {
            crate::laravel::replace_eloquent_collections_in_type(&p, ctx.file.class_loader)
                .unwrap_or(p)
        })
        .collect()
}

/// Filter inferred callable param types, replacing any param whose type
/// has an unresolvable base (e.g. PHPStan pseudo-types we have no model
/// for) with `PhpType::mixed()`.  `mixed` is not considered informative
/// by `seed_closure_params`, so the param simply won't be seeded — much
/// better than skipping the entire closure body.
///
/// The Laravel model operators are resolved first rather than discarded:
/// `Closure(builder-of<static>)` is a real class once `static` is bound
/// to the receiver, which the caller has already done by the time this
/// runs, so the closure receives the model's builder instead of nothing.
pub(crate) fn filter_resolvable_inferred_params(
    inferred: &[PhpType],
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    inferred
        .iter()
        .map(|ty| {
            let ty = if crate::laravel::has_model_type_operator(ty) {
                crate::laravel::expand_model_type(ty, ctx.file.class_loader)
            } else {
                ty.clone()
            };
            if has_unresolvable_base(&ty) {
                PhpType::mixed()
            } else {
                ty
            }
        })
        .collect()
}

/// Recursively check whether any base name in the type is
/// unresolvable (see [`is_unresolvable_class_name`]).
fn has_unresolvable_base(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Named(name) => is_unresolvable_class_name(name),
        TypeKind::Generic(g) => {
            is_unresolvable_class_name(&g.name) || g.args.iter().any(has_unresolvable_base)
        }
        TypeKind::Union(parts) | TypeKind::Intersection(parts) => {
            parts.iter().any(has_unresolvable_base)
        }
        TypeKind::Nullable(inner) => has_unresolvable_base(inner),
        TypeKind::Callable(c) => {
            if let Some(ret) = &c.return_type
                && has_unresolvable_base(ret)
            {
                return true;
            }
            c.params.iter().any(|p| has_unresolvable_base(&p.type_hint))
        }
        _ => false,
    }
}

/// A class name is "unresolvable" when it is hyphenated (e.g.
/// `collection-of`) and not one of the PHPStan pseudo-types the type
/// engine knows (`non-empty-list`, `positive-int`, `int-mask`, …).
/// Hyphenated names can never be valid PHP class names, so flagging them
/// is safe; non-hyphenated names that fail resolution might just be
/// missing from the index (vendor code, etc.) and must not trigger the
/// guard.
fn is_unresolvable_class_name(name: &str) -> bool {
    name.contains('-') && !crate::php_type::is_keyword_type(name)
}

/// Build a template substitution map from the receiver's resolved types.
///
/// When the receiver resolves to a generic type like `Builder<Product>`,
/// this extracts the generic args from the `type_string` and pairs them
/// with the class's `@template` parameters to produce a substitution map
/// (e.g. `{TModel => Product}`).  This enables callable parameter types
/// that reference template params to be fully substituted.
///
/// When the `type_string` is self-like (`static`, `self`, `$this`) —
/// which happens when a method returns `static` on a generic class —
/// the function reconstructs the generic args from the class_info's
/// method return types via `build_receiver_self_type_pub`.  This
/// preserves generic context through method chains like
/// `Model::where(…)->orderBy(…)->each(fn)` where intermediate steps
/// return `static`.
pub(crate) fn build_receiver_template_subs(
    resolved_types: &[ResolvedType],
    receiver_classes: &[Arc<ClassInfo>],
    ctx: &ForwardWalkCtx<'_>,
) -> HashMap<String, PhpType> {
    // Use the first resolved type that has generic args and a matching
    // class with template params.
    for rt in resolved_types {
        let generic_args = match &rt.type_string.kind() {
            TypeKind::Generic(g) if !g.args.is_empty() => &g.args,
            _ => continue,
        };
        // Find the matching class info (by FQN or short name).
        let base_name = rt.type_string.base_name().unwrap_or_default();
        let class = receiver_classes.iter().find(|c| {
            c.fqn() == base_name
                || c.name == base_name
                || crate::util::short_name(&c.fqn()) == crate::util::short_name(base_name)
        });
        if let Some(cls) = class
            && !cls.template_params.is_empty()
        {
            return crate::inheritance::build_generic_subs(cls, generic_args);
        }
    }

    // Fallback: when the type_string is self-like (e.g. `Named("static")`)
    // but the class has template params, reconstruct the generic args from
    // the class_info's method return types.  This handles method chains
    // where `static` returns lose generic context in the type_string.
    for rt in resolved_types {
        if !rt.type_string.is_self_like() {
            continue;
        }
        let cls = match &rt.class_info {
            Some(c) if !c.template_params.is_empty() => c,
            _ => continue,
        };
        let reconstructed =
            super::super::closure_resolution::build_receiver_self_type(cls, ctx.file.class_loader);
        if let TypeKind::Generic(g) = reconstructed.kind()
            && !g.args.is_empty()
        {
            return crate::inheritance::build_generic_subs(cls, &g.args);
        }
    }

    HashMap::new()
}

/// The parameter types an immediately invoked closure (`(function ($x) {
/// … })($arg)`) receives: what each positional argument resolves to,
/// by position.
///
/// The arguments are read up to the first named or spread one, after
/// which positions no longer line up with parameters.  An argument that
/// resolves to nothing stands as `mixed`, which leaves a declared
/// parameter type alone.
pub(crate) fn immediately_invoked_arg_types(
    argument_list: &ArgumentList<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let mut types = Vec::new();
    for arg in argument_list.arguments.iter() {
        let Argument::Positional(pos) = arg else {
            break;
        };
        if pos.ellipsis.is_some() {
            break;
        }
        types.push(handed_value_type(pos.value, scope, ctx));
    }
    types
}

/// What `value` resolves to in `scope`, as the type a closure parameter
/// receives it as: `mixed` when nothing resolves it.
pub(crate) fn handed_value_type(
    value: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> PhpType {
    let scope_resolver = scope_variable_resolver(scope);
    let var_ctx = ctx.var_ctx_for_with_scope(
        "",
        value.span().start.offset,
        &scope_resolver,
        Some(scope.proofs()),
    );
    let resolved = super::super::rhs_resolution::resolve_rhs_expression(value, &var_ctx);
    if resolved.is_empty() {
        PhpType::mixed()
    } else {
        ResolvedType::types_joined(&resolved)
    }
}

/// Reads a variable's types from the forward walker's scope, for a
/// resolution context built mid-walk.
pub(super) fn scope_variable_resolver(
    scope: &ScopeState,
) -> impl Fn(&str) -> Vec<ResolvedType> + '_ {
    |var_name: &str| {
        scope
            .locals
            .get_named(var_name)
            .cloned()
            .unwrap_or_default()
    }
}

/// Substitute the receiver's template values (`template_subs`) and the
/// method's own `@template` params into a callee's callable `params`.
///
/// A method-level `@template` is bound by this call's own arguments, so
/// `@param callable(T): void $fn` only becomes concrete once the argument
/// that binds `T` is resolved.
fn substitute_call_templates(
    params: Vec<PhpType>,
    mut template_subs: HashMap<String, PhpType>,
    owner: Option<&ClassInfo>,
    method_name: &str,
    argument_list: &ArgumentList<'_>,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    if let Some(owner) = owner {
        template_subs.extend(method_template_subs_for_call(
            owner,
            method_name,
            argument_list,
            rctx,
            ctx,
        ));
    }
    if template_subs.is_empty() {
        return params;
    }
    params
        .into_iter()
        .map(|p| p.substitute(&template_subs))
        .collect()
}

/// Build the substitution map for a method's own `@template` params from
/// the call-site argument texts, so a `@param callable(T): X` signature
/// hands the closure the type `T` was bound to.
fn method_template_subs_for_call(
    owner: &ClassInfo,
    method_name: &str,
    argument_list: &ArgumentList<'_>,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> HashMap<String, PhpType> {
    let arg_texts = super::super::raw_type_inference::extract_arg_texts_from_ast(
        argument_list,
        ctx.file.content,
    );
    let arg_refs: Vec<&str> = arg_texts.iter().map(String::as_str).collect();
    crate::Backend::build_method_template_subs(owner, method_name.into(), &arg_refs, rctx)
}

/// Infer callable parameter types for a closure passed at position
/// `arg_idx` to a static method call.
pub(crate) fn infer_callable_params_from_static_receiver_fw(
    class_expr: &Expression<'_>,
    method_name: &str,
    arg_idx: usize,
    argument_list: &ArgumentList<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let scope_resolver = scope_variable_resolver(scope);
    let var_ctx = ctx.var_ctx_for_with_scope(
        "$__infer",
        call_site_offset(argument_list),
        &scope_resolver,
        Some(scope.proofs()),
    );
    let rctx = var_ctx.as_resolution_ctx();
    let callback = StaticCallback {
        class_expr,
        method_name,
        arg_idx,
        argument_list,
    };
    super::super::closure_resolution::resolve_static_receiver_classes(class_expr, &rctx)
        .iter()
        .map(|owner| callable_params_on_static_owner(owner, &callback, scope, &rctx, ctx))
        .find(|params| !params.is_empty())
        .unwrap_or_default()
}

/// A closure passed at position `arg_idx` to the static method call
/// `class_expr::method_name(argument_list)`.
struct StaticCallback<'a, 'b> {
    class_expr: &'a Expression<'b>,
    method_name: &'a str,
    arg_idx: usize,
    argument_list: &'a ArgumentList<'b>,
}

/// [`infer_callable_params_from_static_receiver_fw`] for `owner`, one of
/// the classes the static call's receiver names.
fn callable_params_on_static_owner(
    owner: &Arc<ClassInfo>,
    callback: &StaticCallback<'_, '_>,
    scope: &ScopeState,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let &StaticCallback {
        class_expr,
        method_name,
        arg_idx,
        argument_list,
    } = callback;
    let private_owner = ctx
        .private_member_owner(
            owner,
            AccessedMember::method(method_name, true),
            Some(scope),
        )
        .and_then(|private| private.class_info);
    let owner = private_owner.as_ref().unwrap_or(owner);

    // For relation-query methods, override with Builder<RelatedModel>.
    if crate::laravel::relation_query_method(method_name).is_some()
        && let Some(override_params) = crate::laravel::infer_relation_callback_params(
            &[ResolvedType::from_arc(Arc::clone(owner))],
            method_name,
            arg_idx,
            argument_list,
            scope,
            ctx,
        )
    {
        return override_params;
    }

    // `parent::each()` (or `Foo::each()` written out) from inside a class
    // that `@extends Foo<Dog>` hands the closure the `Dog` the child bound,
    // just as `$this->each()` does.  Inside a trait the call is made from
    // the class using it.
    let host = ctx.file.trait_host(ctx.current_class);
    let caller = host.as_deref().unwrap_or(ctx.current_class);
    let extends_args = (!owner.template_params.is_empty())
        .then(|| crate::inheritance::extends_type_args(caller, owner))
        .flatten();

    let (resolved, receiver_type, template_subs) = match extends_args {
        // The arguments are applied to the whole class here.  Substituting
        // them again would swap the names of a child declaring
        // `@extends Foo<B, A>` over templates `A` and `B` back.
        Some(args) => (
            crate::virtual_members::resolve_class_fully_with_type_args(
                owner,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
                &args,
            ),
            PhpType::generic_atom(owner.fqn(), args),
            HashMap::new(),
        ),
        None => {
            // Build a template substitution map from the owner class.
            // When the owner is a generic class (e.g. `Builder<Customer>`
            // via `@extends`), reconstruct its full generic type and pair
            // the args with the class's @template params so that callable
            // params like `Closure(Collection<int, TModel>)` become
            // `Closure(Collection<int, Customer>)`.
            let receiver_type = super::super::closure_resolution::build_receiver_self_type(
                owner,
                ctx.file.class_loader,
            );
            let template_subs = match receiver_type.kind() {
                TypeKind::Generic(g) if !g.args.is_empty() => {
                    crate::inheritance::build_generic_subs(owner, &g.args)
                }
                _ => HashMap::new(),
            };
            let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
                owner,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            );
            (resolved, receiver_type, template_subs)
        }
    };
    let params =
        find_callable_params_on_method_fw(&resolved, method_name, arg_idx, argument_list, ctx);
    let params = substitute_call_templates(
        params,
        template_subs,
        Some(&resolved),
        method_name,
        argument_list,
        rctx,
        ctx,
    );

    // `parent::` forwards late static binding, so `static` is the class the
    // call is made from while `self` stays the parent.
    let forwarded_from = matches!(class_expr, Expression::Parent(_)).then(|| caller.fqn());
    let params = params
        .into_iter()
        .map(|p| match &forwarded_from {
            Some(called) => p.replace_self_forwarded(&receiver_type, called),
            None => p.replace_self_with_type(&receiver_type),
        })
        .collect();
    handed_to_callback(params, ctx)
}

/// Search for method `method_name` on each of `classes` and extract
/// callable parameter types at `arg_idx`.
///
/// Tries the input class first — when the receiver came from a generic
/// instantiation (e.g. `Stream<int, Product>`), its `class_info` already
/// has template substitutions applied by `type_hint_to_classes_typed` →
/// `resolve_class_fully_with_generics`.  Extracting callable params from
/// that class preserves the concrete types (e.g. `callable(Product)`
/// instead of `callable(TVal)`).
///
/// Falls back to `resolve_class_fully_maybe_cached` only when the method
/// isn't found on the input class — this handles methods that come
/// exclusively from virtual member providers or late-merged traits.
pub(crate) fn find_callable_params_on_classes_fw(
    classes: &[Arc<ClassInfo>],
    method_name: &str,
    arg_idx: usize,
    argument_list: &ArgumentList<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    for cls in classes {
        // First: try the class as-is.  When it came from a generic
        // instantiation, template params are already substituted in
        // all method signatures.  Re-resolving via
        // `resolve_class_fully_maybe_cached` would load the base
        // class definition (keyed by FQN with empty generic args),
        // discarding those substitutions.
        let result =
            find_callable_params_on_method_fw(cls, method_name, arg_idx, argument_list, ctx);
        if !result.is_empty() {
            return result;
        }

        // Fallback: the method wasn't found on the input class.
        // This can happen when the method comes from a virtual member
        // provider, a late-merged trait, or a mixin that wasn't
        // included in the original resolution.  Re-resolve fully
        // and try again.
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            cls,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        let result =
            find_callable_params_on_method_fw(&resolved, method_name, arg_idx, argument_list, ctx);
        if !result.is_empty() {
            return result;
        }
    }
    vec![]
}

/// Look up method `method_name` on `class` and extract callable
/// parameter types from the parameter bound to call-position `arg_idx`.
///
/// A parameter typed with a type alias (`@param SettingsFactory $fn`) is
/// read through the alias, looked up on `class` and the classes it
/// inherits members from.
pub(crate) fn find_callable_params_on_method_fw(
    class: &ClassInfo,
    method_name: &str,
    arg_idx: usize,
    argument_list: &ArgumentList<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let Some(m) = class.get_method(method_name) else {
        return vec![];
    };
    let Some(hint) =
        declared_param_at(&m.parameters, argument_list, arg_idx).and_then(|p| p.type_hint.as_ref())
    else {
        return vec![];
    };
    if let Some(params) = callable_param_hints(hint, ctx) {
        return params;
    }
    crate::type_engine::type_ops::aliases::expand_member_type_aliases(
        hint,
        class,
        ctx.file.all_classes,
        ctx.file.class_loader,
    )
    .and_then(|expanded| callable_param_hints(&expanded, ctx))
    .unwrap_or_default()
}

/// The parameter call-position `arg_idx` binds to, accounting for named
/// arguments, which can reorder or skip parameters.
fn declared_param_at<'p>(
    params: &'p [crate::types::ParameterInfo],
    argument_list: &ArgumentList<'_>,
    arg_idx: usize,
) -> Option<&'p crate::types::ParameterInfo> {
    let declared_idx =
        crate::call_args::resolve_declared_arg_indices(params, argument_list.arguments.nodes)
            .get(arg_idx)
            .copied()
            .flatten()?;
    params.get(declared_idx)
}

/// The parameter types of a `callable(...)` / `Closure(...)` hint.
///
/// A union of callable types may call the closure as any one of them, so
/// each position takes the types of every member with a parameter there:
/// `callable(int): void|callable(int, string): void` hands `int` and then
/// `string`. An invokable object in such a union counts as its
/// `__invoke()`.
fn callable_param_hints(hint: &PhpType, ctx: &ForwardWalkCtx<'_>) -> Option<Vec<PhpType>> {
    let param_types = |params: &[crate::php_type::CallableParam]| -> Vec<PhpType> {
        params.iter().map(|cp| cp.type_hint.clone()).collect()
    };
    let members = hint.union_members();
    if members.len() < 2 {
        return hint.callable_param_types().map(param_types);
    }
    let mut signatures: Vec<Vec<PhpType>> = Vec::new();
    let mut objects = Vec::new();
    for member in members {
        match member.callable_param_types() {
            Some(params) => signatures.push(param_types(params)),
            None => objects.push(member),
        }
    }
    if signatures.is_empty() {
        return None;
    }
    signatures.extend(
        objects
            .into_iter()
            .filter_map(|object| invoke_param_hints(object, ctx)),
    );
    if signatures.len() == 1 {
        return signatures.pop();
    }
    let arity = signatures.iter().map(Vec::len).max().unwrap_or(0);
    Some(
        (0..arity)
            .map(|position| {
                PhpType::join_runtime_value_types(
                    signatures
                        .iter()
                        .filter_map(|signature| signature.get(position).cloned())
                        .collect(),
                )
            })
            .collect(),
    )
}

/// The parameter types of the `__invoke()` an object type declares, with
/// the class's templates bound to the type's arguments.
fn invoke_param_hints(object: &PhpType, ctx: &ForwardWalkCtx<'_>) -> Option<Vec<PhpType>> {
    let (name, args): (&str, &[PhpType]) = match object.kind() {
        TypeKind::Generic(g) => (g.name.as_str(), &g.args),
        _ => (object.class_name()?, &[]),
    };
    let class = (ctx.file.class_loader)(crate::class_lookup::Fqn::new(name))?;
    let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
        &class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let invoke = resolved.get_method("__invoke")?;
    let subs = crate::inheritance::build_generic_subs(&resolved, args);
    Some(
        invoke
            .parameters
            .iter()
            .map(|p| {
                let ty = p.type_hint.clone().unwrap_or_else(PhpType::mixed);
                if subs.is_empty() {
                    ty
                } else {
                    ty.substitute(&subs)
                }
            })
            .collect(),
    )
}

/// Given a list of parameters and the call's argument list, resolve the
/// call-position `arg_idx` to its *declared* parameter index (accounting
/// for named arguments, which can reorder or skip parameters) and extract
/// callable parameter types if that parameter's type hint is
/// `callable(...)` or `Closure(...)`.
pub(crate) fn extract_callable_params_at_fw(
    params: &[crate::types::ParameterInfo],
    argument_list: &ArgumentList<'_>,
    arg_idx: usize,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    declared_param_at(params, argument_list, arg_idx)
        .and_then(|p| p.type_hint.as_ref())
        .and_then(|hint| callable_param_hints(hint, ctx))
        .unwrap_or_default()
}

/// Seed `$this` in the scope as `$this(C)` over the enclosing class `C`:
/// the instance the method runs on, which may be one of `C`'s subclasses,
/// so a `static` it hands on stays bound late.  Callers invoke this only
/// for non-static class methods; the scope-based variable resolver then
/// serves `$this` lookups from this entry instead of leaving them
/// unresolved.
///
/// Inside a trait, `$this` is an instance of a class using the trait, so
/// the seed carries the bounds those classes are known to satisfy as well
/// (see [`crate::type_engine::trait_context`]).
pub(crate) fn seed_this(scope: &mut ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let current_class = ctx.current_class;
    if current_class.name.is_empty() {
        return;
    }
    let this_type = PhpType::this_type(current_class.fqn());
    let mut this_types = vec![match loaded_current_class(ctx) {
        Some(loaded) => ResolvedType::from_both_arc(this_type, loaded),
        None => ResolvedType::from_both(this_type, current_class.clone()),
    }];
    crate::type_engine::trait_context::settle_this_on_trait_users(
        &mut this_types,
        current_class,
        ctx.file.all_classes,
        ctx.file.class_loader,
        ctx.file.backend,
    );
    scope.set("$this", this_types);
}

/// The enclosing class as loaded, when the loader answers its name with
/// this very declaration: it carries what loading lays over the file's own
/// parse, such as an override stub.
fn loaded_current_class(ctx: &ForwardWalkCtx<'_>) -> Option<Arc<ClassInfo>> {
    let current = ctx.current_class;
    let loaded = (ctx.file.class_loader)(Fqn::new(&current.fqn()))?;
    (loaded.start_offset == current.start_offset && loaded.end_offset == current.end_offset)
        .then_some(loaded)
}

/// Infer callable parameter types for a specific argument index of a
/// call expression.  This reuses the same inference functions as the
/// diagnostic path (`infer_callable_params_from_function_fw`,
/// `infer_callable_params_from_receiver_fw`,
/// `infer_callable_params_from_static_receiver_fw`) so that closure
/// parameters on the completion/hover path receive the same
/// generic-substituted types.
pub(crate) fn infer_callable_params_for_call(
    call: &Call<'_>,
    arg_idx: usize,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let (receiver, method, argument_list) = match call {
        Call::Function(fc) => {
            let Expression::Identifier(ident) = fc.function else {
                return vec![];
            };
            return infer_callable_params_from_function_fw(
                bytes_to_str(ident.value()),
                arg_idx,
                &fc.argument_list,
                scope,
                ctx,
            );
        }
        Call::StaticMethod(sc) => {
            let ClassLikeMemberSelector::Identifier(ident) = &sc.method else {
                return vec![];
            };
            return infer_callable_params_from_static_receiver_fw(
                sc.class,
                bytes_to_str(ident.value),
                arg_idx,
                &sc.argument_list,
                scope,
                ctx,
            );
        }
        Call::Method(mc) => (mc.object, &mc.method, &mc.argument_list),
        Call::NullSafeMethod(mc) => (mc.object, &mc.method, &mc.argument_list),
    };
    let ClassLikeMemberSelector::Identifier(ident) = method else {
        return vec![];
    };
    infer_callable_params_from_receiver_fw(
        receiver,
        bytes_to_str(ident.value),
        arg_idx,
        argument_list,
        scope,
        ctx,
    )
}
