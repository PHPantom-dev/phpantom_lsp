//! Seeding the scope a function-like body starts with: `$this`, the
//! parameters (the native hint, the `@param` docblock, the merged class
//! info, and the Eloquent scope enrichment), plus the property-hook scope
//! and the trait prototype lookup the parameter types resolve through.

use super::*;

use mago_span::HasSpan;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::parser::extract_hint_type;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, MethodInfo, ResolvedType};

/// What seeding a function-like body needs to know about its declaration.
#[derive(Clone, Copy)]
pub(crate) struct BodyOwner<'a> {
    /// The method's name; `None` for a function.
    pub method_name: Option<&'a str>,
    /// The body runs without `$this`.
    pub is_static: bool,
    /// The method carries `#[Scope]`, for Eloquent query scopes.
    pub has_scope_attr: bool,
    /// Declared `function &name()`: what it returns, callers can change.
    pub returns_by_reference: bool,
}

impl<'a> BodyOwner<'a> {
    /// A standalone function: no `$this`, and never a query scope.
    pub(crate) fn function(func: &Function<'_>) -> Self {
        Self {
            method_name: None,
            is_static: true,
            has_scope_attr: false,
            returns_by_reference: func.ampersand.is_some(),
        }
    }

    pub(crate) fn method(method: &'a Method<'a>) -> Self {
        Self {
            method_name: Some(bytes_to_str(method.name.value)),
            is_static: method.modifiers.contains_static(),
            has_scope_attr: crate::virtual_members::laravel::has_scope_attribute(method),
            returns_by_reference: method.ampersand.is_some(),
        }
    }
}

/// The scope a function-like body starts with: `$this` and the
/// constructor's readonly properties for an instance method (and no
/// `$this` at all for a static one), the parameters, the superglobals, and
/// the `static` locals `body` declares.
///
/// A function has no `$this` either, but it is not marked as having none:
/// an `@var` annotation can give it one, as a template compiled to a
/// function rendered inside a method has.
pub(crate) fn seed_body_scope<'b>(
    parameters: impl Iterator<Item = &'b FunctionLikeParameter<'b>>,
    body: &[&'b Statement<'b>],
    span_start: u32,
    owner: BodyOwner<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> ScopeState {
    let mut scope = ScopeState::new();
    if owner.is_static {
        scope.without_this = owner.method_name.is_some();
    } else {
        seed_this(&mut scope, ctx);
        super::readonly_properties::seed_constructor_readonly_properties(
            &mut scope,
            owner.method_name,
            ctx,
        );
    }
    seed_params(
        &mut scope,
        parameters,
        span_start,
        owner.method_name,
        owner.has_scope_attr,
        true,
        ctx,
    );
    seed_superglobals(&mut scope);
    // A `static $var;` local holds whatever an earlier call left in it,
    // which the top-to-bottom walk cannot see.
    super::static_locals::seed_static_locals(&mut scope, body, owner.returns_by_reference, ctx);
    scope
}

/// Seed the scope with types from function/method parameters.
///
/// For each parameter, resolves its type from:
/// 1. The native type hint
/// 2. The `@param` docblock annotation (which may be more specific)
/// 3. The merged class info (from parent/interface inheritance)
/// 4. Eloquent scope Builder enrichment
pub(crate) fn seed_params<'b>(
    scope: &mut ScopeState,
    parameters: impl Iterator<Item = &'b FunctionLikeParameter<'b>>,
    method_span_start: u32,
    method_name: Option<&str>,
    has_scope_attr: bool,
    can_implement_hook: bool,
    ctx: &ForwardWalkCtx<'_>,
) {
    // While a body is being read for its return type, the call site that
    // asked has already resolved the arguments; a parameter they decide
    // more precisely than the signature seeds from them instead.
    let call_args = method_name
        .and_then(|name| {
            crate::type_engine::call_resolution::call_site_param_types(
                &ctx.current_class.fqn(),
                name,
            )
        })
        .or_else(|| {
            crate::type_engine::call_resolution::declaration_param_types(
                ctx.file.uri,
                method_span_start,
            )
        });

    let trait_prototype = trait_prototype_method(method_name, ctx);
    // The parameters Drupal upcasts to an entity before a controller runs,
    // looked up once, when there is a parameter it could be.
    let mut drupal_upcasts: Option<Vec<(String, crate::atom::Atom, bool)>> = None;
    // A Drupal hook implementation that leaves a parameter untyped takes
    // the type its hook's documentation gives it; looked up once, when
    // there is such a parameter.
    let mut hook_documentation: Option<Option<crate::drupal::hooks::HookDocumentation>> = None;

    for (index, param) in parameters.enumerate() {
        let pname = bytes_to_str(param.variable.name).to_string();
        let is_variadic = param.ellipsis.is_some();
        let native_type = param.hint.as_ref().map(|h| extract_hint_type(h));

        // For promoted constructor properties, check for an inline
        // `/** @var Type */` docblock on the parameter itself.  The
        // property parser already uses this for the property's type_hint,
        // but the forward walker resolves parameter variables via
        // `resolve_param_type` which only checks `@param` tags on the
        // method docblock.  When an inline `@var` is present, resolve it
        // directly and seed the scope, bypassing `resolve_param_type`
        // (which would otherwise fall back to the merged class's native
        // parameter type, losing the docblock refinement).
        if param.is_promoted_property() {
            let param_offset = param.span().start.offset as usize;
            if let Some((var_type, _name)) = docblock_above(ctx.file.content, param_offset)
                .and_then(crate::docblock::extract_var_type_with_name)
            {
                let var_type = ctx.written_names().resolve_type(&var_type);
                let native = native_type
                    .as_ref()
                    .map(|written| ctx.written_names().resolve_hint(written));
                let effective =
                    crate::docblock::resolve_effective_type_typed(native.as_ref(), Some(&var_type))
                        .unwrap_or(var_type);
                let effective = if native.as_ref() == Some(&effective) {
                    effective
                } else {
                    use super::super::resolution::{ParamDocVerdict, param_docblock_in_body};
                    match param_docblock_in_body(
                        &effective,
                        native_type.as_ref(),
                        method_span_start as usize,
                        ctx.current_class,
                        ctx.file.content,
                        ctx.file.class_loader,
                        ctx.file.source_class_loader,
                    ) {
                        ParamDocVerdict::Keep => effective,
                        ParamDocVerdict::Reread(read) => read,
                        ParamDocVerdict::Native => native.clone().unwrap_or(effective),
                    }
                };

                let results = ctx.resolved_types_for(effective);

                scope.seed(&pname, results);
                record_param_native_bound(scope, &pname, native.as_ref());
                continue;
            }
        }

        if native_type.is_none()
            && can_implement_hook
            && let Some(backend) = ctx.file.backend
            && backend.is_drupal_project()
            && super::super::resolution::declared_param_docblock_type(
                ctx.file.content,
                method_span_start as usize,
                &pname,
            )
            .is_none()
            && let Some(documented) = hook_documentation
                .get_or_insert_with(|| {
                    backend.drupal_hook_documentation_function(
                        ctx.file.content,
                        method_span_start,
                        method_name,
                        &ctx.current_class.fqn(),
                    )
                })
                .as_ref()
                .and_then(|documentation| {
                    documentation.parameter_type(index, ctx.file.class_loader)
                })
        {
            scope.seed(&pname, ctx.resolved_types_for(documented));
            record_param_native_bound(scope, &pname, None);
            continue;
        }

        let native = native_type
            .as_ref()
            .map(|written| ctx.written_names().resolve_hint(written));
        let param_results = resolve_param_type(
            &pname,
            param,
            &EnclosingMethod {
                span_start: method_span_start,
                name: method_name,
                has_scope_attr,
                trait_prototype: trait_prototype.as_ref(),
            },
            ctx,
        );

        if let Some(entity) = drupal_upcast_entity(
            &pname,
            native_type.as_ref(),
            &param_results,
            crate::parser::param_default_is_null(param),
            method_name,
            &mut drupal_upcasts,
            ctx,
        ) {
            scope.seed(&pname, ctx.resolved_types_for(entity));
            continue;
        }

        // A variadic parameter collects the arguments into an array
        // rather than taking the one at its index, so the call site's
        // types don't line up with it.
        if !is_variadic
            && let Some(arg_type) = call_args.as_ref().and_then(|args| args.get(index))
            && let Some(seeded) = seed_from_call_site(arg_type, &param_results, ctx)
        {
            scope.seed(&pname, seeded);
            record_param_native_bound(scope, &pname, native.as_ref());
            continue;
        }

        if !param_results.is_empty() {
            scope.seed(&pname, param_results);
            if !is_variadic {
                record_param_native_bound(scope, &pname, native.as_ref());
            }
        } else {
            // Seed untyped parameters with empty types so they exist
            // in scope.  This allows instanceof narrowing to find them
            // (apply_condition_narrowing iterates scope.locals.keys()).
            scope.set_empty(&pname);
        }
    }

    // Only `$this` and the parameters are in scope yet, and a conditional
    // `@param` is rare, so the names are only collected when there is one.
    let conditional: Vec<Atom> = scope
        .locals
        .variables()
        .filter(|(_, types)| {
            matches!(types.as_slice(), [only] if matches!(only.type_string.kind(), TypeKind::Conditional(_)))
        })
        .map(|(name, _)| *name)
        .collect();
    for name in conditional {
        seed_conditional_param(name.as_str(), scope, ctx);
    }
}

/// Resolve a parameter whose `@param` type is conditional on another
/// parameter, and record what checking that parameter proves about it.
///
/// `@param ($k is 'a' ? int : string) $v` makes `$v` an `int` once `$k`
/// is shown to be `'a'`, and a `string` once it is shown not to be.  The
/// two outcomes are recorded as proofs held by `$k`, so whichever branch
/// narrows `$k` narrows `$v` with it.  Until then `$v` is whatever the
/// condition answers for `$k`'s declared type: one branch when that type
/// settles it, both otherwise.
fn seed_conditional_param(name: &str, scope: &mut ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let [declared] = scope.get(name) else {
        return;
    };
    let TypeKind::Conditional(cond) = declared.type_string.kind() else {
        return;
    };
    let cond = cond.clone();
    let holder = cond.param.as_str();
    if holder == name || holder == "$this" || scope.get(holder).is_empty() {
        return;
    }
    let (when_holds, when_fails) = if cond.negated {
        (&cond.else_type, &cond.then_type)
    } else {
        (&cond.then_type, &cond.else_type)
    };
    let holder_types = scope.get(holder);
    let settled = match holder_types {
        [only] => crate::type_engine::type_ops::conditional::condition_holds_for_type(
            &only.type_string,
            &cond.condition,
            ctx.file.class_loader,
        ),
        _ => None,
    };
    let seeded = match settled {
        Some(true) => when_holds.clone(),
        Some(false) => when_fails.clone(),
        None => PhpType::union(vec![when_holds.clone(), when_fails.clone()]).simplified(),
    };
    scope.seed(name, ctx.resolved_types_for(seeded));
    if settled.is_some() {
        return;
    }
    let condition = vec![ResolvedType::from_type_string(cond.condition.clone())];
    let key = atom(name);
    let proofs = [
        (ProofTrigger::Within(condition.clone()), when_holds),
        (ProofTrigger::Outside(condition), when_fails),
    ]
    .into_iter()
    .map(|(trigger, ty)| ImpliedNarrowing {
        trigger,
        key,
        types: ctx.resolved_types_for(ty.clone()),
    })
    .collect::<Vec<_>>();
    scope
        .implied_narrowings
        .update(atom(holder), |held| held.extend(proofs));
}

/// The type a Drupal route's controller receives for the parameter `name`
/// (written with its `$`) of the method being seeded, when Drupal upcasts
/// it (see [`crate::drupal::upcasting`]) and its native hint, if any,
/// accepts the entity: the entity class, or `null` too when the hint is
/// nullable, the parameter defaults to `null`, or a route's default leaves
/// it `NULL`.  `None` when `declared`, the type the signature or the
/// docblock gives it, already names a subclass of the entity class, such as
/// a bundle class.  `upcasts` caches the method's upcast parameters.
fn drupal_upcast_entity(
    name: &str,
    native_type: Option<&PhpType>,
    declared: &[ResolvedType],
    defaults_to_null: bool,
    method_name: Option<&str>,
    upcasts: &mut Option<Vec<(String, crate::atom::Atom, bool)>>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let method = method_name?;
    let name = name.strip_prefix('$').unwrap_or(name);
    let backend = ctx
        .file
        .backend
        .filter(|backend| backend.is_drupal_project())?;
    let (entity, route_null) = upcasts
        .get_or_insert_with(|| {
            backend.drupal_upcast_parameters(
                &ctx.current_class.fqn(),
                method,
                ctx.file.class_loader,
            )
        })
        .iter()
        .find(|(parameter, _, _)| parameter.as_str() == name)
        .map(|(_, entity, route_null)| (*entity, *route_null))?;
    let narrower = |resolved: &ResolvedType| {
        resolved.type_string.is_null()
            || resolved.class_info.as_ref().is_some_and(|class| {
                class.fqn().trim_start_matches('\\') != entity.trim_start_matches('\\')
                    && crate::class_lookup::is_subtype_of(class, &entity, ctx.file.class_loader)
            })
    };
    if declared
        .iter()
        .any(|resolved| !resolved.type_string.is_null())
        && declared.iter().all(narrower)
    {
        return None;
    }
    let mut nullable = route_null || defaults_to_null;
    if let Some(written) = native_type {
        // A builtin or union hint takes no entity, nor a class the entity's
        // is not.
        let resolved = ctx.written_names().resolve_hint(written);
        let hint = crate::drupal::upcasting::hinted_class(&resolved)?;
        let fits =
            (ctx.file.class_loader)(crate::class_lookup::Fqn::new(&entity)).is_some_and(|class| {
                crate::class_lookup::is_subtype_of(&class, hint, ctx.file.class_loader)
            });
        if !fits {
            return None;
        }
        nullable |= resolved.non_null_type().is_some();
    }
    let entity = PhpType::named(entity);
    Some(if nullable {
        PhpType::nullable(entity)
    } else {
        entity
    })
}

/// The scope entry a parameter gets from the argument the call site
/// passed it, or `None` when the declaration already says as much.
///
/// The call site only wins where it is strictly more specific than the
/// declaration: an untyped parameter, or one whose declared type the
/// argument is a proper subtype of (`string` handed `'shell'`,
/// `\ReflectionClass` handed a `ReflectionObject<Configuration>`).  A
/// wider or unrelated argument is a call the declaration already rejects,
/// and reading the body as if it were valid would only spread the error.
fn seed_from_call_site(
    arg_type: &PhpType,
    declared: &[ResolvedType],
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if !arg_type.is_informative() {
        return None;
    }
    if !declared.is_empty() {
        let declared_type = ResolvedType::types_joined(declared);
        if declared_type.equivalent(arg_type)
            || !crate::class_lookup::is_subtype_of_typed(
                arg_type,
                &declared_type,
                ctx.file.class_loader,
            )
        {
            return None;
        }
    }

    let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
        arg_type,
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    );
    Some(if classes.is_empty() {
        vec![ResolvedType::from_type_string(arg_type.clone())]
    } else {
        ResolvedType::from_classes_with_hint(classes, arg_type.clone())
    })
}

/// Seed a fresh scope for a property hook body.
///
/// A hook body is a method body in every way the walker cares about:
/// `$this` is the enclosing instance (a hook can never be static), and a
/// `set` hook receives the assigned value as a parameter.  When a `set`
/// hook writes no parameter list of its own, PHP still gives it a `$value`
/// typed as the property.
///
/// `property_name` is the hooked property's variable (with its `$`) and
/// `property_hint` its native hint.  The property's declared type, `@var`
/// or a promoted constructor parameter's `@param` included, is read from
/// `ctx.current_class`.
pub(crate) fn seed_property_hook_scope(
    property_name: &str,
    property_hint: Option<&Hint<'_>>,
    hook: &PropertyHook<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> ScopeState {
    let mut scope = ScopeState::new();
    seed_this(&mut scope, ctx);

    let property = property_name.strip_prefix('$').and_then(|name| {
        ctx.current_class
            .properties
            .iter()
            .find(|p| !p.is_static && p.name == name)
    });

    if let Some(params) = &hook.parameter_list {
        let hook_start = hook.span().start.offset;
        seed_params(
            &mut scope,
            params.parameters.iter(),
            hook_start,
            None,
            false,
            false,
            ctx,
        );
        if let Some(property) = property {
            seed_set_param_from_property(&mut scope, params, hook_start, property, ctx);
        }
    } else if hook.name.value.eq_ignore_ascii_case(b"set") {
        let declared = property.and_then(|p| p.type_hint.clone()).or_else(|| {
            property_hint.map(|hint| ctx.written_names().resolve_hint(&extract_hint_type(hint)))
        });
        match declared {
            Some(declared) => scope.seed("$value", ctx.resolved_types_for(declared)),
            None => scope.set_empty("$value"),
        }
    }

    seed_superglobals(&mut scope);
    scope
}

/// Give a `set` hook's declared parameter the property's docblock type.
///
/// `set (array $val)` on a `@var array<string>` property takes the same
/// values the property holds, so the parameter reads as `array<string>`.
/// That holds only while the parameter's native hint is the property's
/// own: a hook that widens it (`set (int|string $val)` on an `int`) takes
/// values the property's type does not describe.  A `@param` on the hook
/// itself has already been applied and wins.
fn seed_set_param_from_property(
    scope: &mut ScopeState,
    params: &FunctionLikeParameterList<'_>,
    hook_start: u32,
    property: &crate::types::PropertyInfo,
    ctx: &ForwardWalkCtx<'_>,
) {
    let [param] = params.parameters.as_slice() else {
        return;
    };
    let (Some(declared), Some(native)) = (&property.type_hint, &property.native_type_hint) else {
        return;
    };
    if declared == native {
        return;
    }
    let Some(hint) = &param.hint else {
        return;
    };
    let pname = bytes_to_str(param.variable.name);
    if super::super::resolution::declared_param_docblock_type(
        ctx.file.content,
        hook_start as usize,
        pname,
    )
    .is_some()
    {
        return;
    }
    let param_native = ctx.written_names().resolve_hint(&extract_hint_type(hint));
    if !param_native.equivalent(native) {
        return;
    }
    scope.seed(pname, ctx.resolved_types_for(declared.clone()));
}

/// Finish the type operators a declared type reads through a constant, or
/// `None` when it has none to finish.
///
/// `key-of<ID_TABLE>` names a set of values as concrete as any written-out
/// union, but the docblock parser only ever saw the constant's name.  Every
/// place a declared parameter type is read has to read the constant behind
/// it too, or the operator widens to whatever a key could be in general and
/// the parameter constrains nothing.
fn finish_constant_operands(ty: &PhpType, ctx: &ForwardWalkCtx<'_>) -> Option<PhpType> {
    if !ty.needs_constant_evaluation() {
        return None;
    }
    crate::type_engine::call_resolution::evaluate_constant_operands(ty, &ctx.as_resolution_ctx())
}

/// Finish a `@param` type the docblock parser could only read as text:
/// expand the type aliases it names, qualify the class names in it, bind
/// `self` to the enclosing class, then evaluate the type operators it reads
/// through a constant.
///
/// Aliases go first, while their names are still as written: qualifying
/// would turn `Shape` into a class name that nothing declares.  Expanding
/// them here, once, is what lets narrowing see the members of a
/// `@param Row|null` alias at all.
///
/// Reading the constant here means the body sees the keys the table
/// actually has, and the declaration is judged a refinement of the native
/// `string` hint rather than an operator nothing can compare.
pub(crate) fn resolve_docblock_param_type(raw: &PhpType, ctx: &ForwardWalkCtx<'_>) -> PhpType {
    let expanded = crate::type_engine::type_ops::aliases::expand_nested_type_aliases(
        raw,
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    );
    let raw = expanded.as_ref().unwrap_or(raw);
    let resolved = ctx.written_names().resolve_type(raw);
    let resolved = bind_enclosing_self(&resolved, ctx).unwrap_or(resolved);
    finish_constant_operands(&resolved, ctx).unwrap_or(resolved)
}

/// A declared parameter type with `self` bound to the enclosing class, or
/// `None` when there is nothing to bind.
///
/// `self` is lexical, so it names the enclosing class wherever the value
/// travels afterwards (`$o->foo` on an `object{foo: self}`).  A trait is
/// left alone: there `self` is whichever class uses it.
fn bind_enclosing_self(ty: &PhpType, ctx: &ForwardWalkCtx<'_>) -> Option<PhpType> {
    let class = ctx.current_class;
    (!class.name.is_empty()
        && class.kind != crate::types::ClassLikeKind::Trait
        && ty.contains_bare_self())
    .then(|| ty.replace_bare_self(&class.fqn()))
}

/// The declaration a parameter belongs to, as far as resolving its type
/// needs to know it.
#[derive(Clone, Copy)]
pub(crate) struct EnclosingMethod<'a> {
    /// Byte offset the declaration starts at, which the `@param` scan
    /// reads backward from.
    pub span_start: u32,
    /// `None` for a top-level function, where no method-shaped enrichment
    /// applies.
    pub name: Option<&'a str>,
    /// The declaration carries `#[Scope]`, for Eloquent query scopes.
    pub has_scope_attr: bool,
    /// The declaration a trait method implements, which the trait itself
    /// cannot reach — see [`trait_prototype_method`].
    pub trait_prototype: Option<&'a MethodInfo>,
}

/// Resolve a single parameter's type through the full resolution
/// pipeline: native hint → Eloquent Builder enrichment → docblock
/// `@param` → template substitution → merged class fallback →
/// type-string-only fallback.
///
/// Used by [`seed_params`] (forward walker) and
/// [`super::super::resolution::resolve_abstract_method_param`] (abstract
/// methods with no body).
pub(crate) fn resolve_param_type(
    pname: &str,
    param: &FunctionLikeParameter<'_>,
    enclosing: &EnclosingMethod<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    let docblock = super::super::resolution::declared_param_docblock_type(
        ctx.file.content,
        enclosing.span_start as usize,
        pname,
    );
    let mut param_results = declared_param_type(pname, param, docblock, enclosing, ctx).results;
    if param.ellipsis.is_some() {
        if forbids_named_arguments(enclosing, ctx) {
            wrap_variadic_list(&mut param_results);
        } else {
            wrap_variadic(&mut param_results);
        }
    }
    param_results
}

/// Whether the declaration is tagged `@no-named-arguments`, or overrides a
/// method that is, so its variadic parameter can only receive a list.
fn forbids_named_arguments(enclosing: &EnclosingMethod<'_>, ctx: &ForwardWalkCtx<'_>) -> bool {
    let Some(name) = enclosing.name else {
        return docblock_above(ctx.file.content, enclosing.span_start as usize)
            .and_then(crate::docblock::parse_docblock_for_tags)
            .is_some_and(|info| crate::docblock::declares_no_named_arguments(&info));
    };
    let class = ctx.current_class;
    if class
        .get_method(name)
        .is_some_and(MethodInfo::no_named_arguments)
    {
        return true;
    }
    if class.parent_class.is_none() && class.interfaces.is_empty() {
        return false;
    }
    crate::virtual_members::resolve_class_fully_maybe_cached(
        class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    )
    .get_method(name)
    .is_some_and(MethodInfo::no_named_arguments)
}

/// What a parameter's declaration says it holds: [`resolve_param_type`]
/// before a variadic parameter is wrapped into the array it receives.
pub(crate) struct DeclaredParam {
    /// The native hint, refined by the `@param` type where that may stand
    /// in for it, with the declaration's template bounds substituted.
    pub(crate) effective: Option<PhpType>,
    /// What the parameter holds.
    pub(crate) results: Vec<ResolvedType>,
}

/// The type a parameter's declaration gives it, from its native hint and
/// `docblock`, the `@param` type the declaration's docblock spells for it,
/// as written.  The caller reads the docblock, since a closure's is the one
/// attached to the closure rather than to a declaration.
pub(crate) fn declared_param_type(
    pname: &str,
    param: &FunctionLikeParameter<'_>,
    docblock: Option<PhpType>,
    enclosing: &EnclosingMethod<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> DeclaredParam {
    let EnclosingMethod {
        span_start: method_span_start,
        name: method_name,
        has_scope_attr,
        trait_prototype,
    } = *enclosing;
    // The hint as written, which is what the declarations it is compared
    // against below record.
    let written_native = param.hint.as_ref().map(|h| extract_hint_type(h));
    // A method's own declaration records the same hint fully qualified
    // against its namespace block's imports, which the file-wide class
    // loader cannot do when blocks reuse a short name.  That is also the
    // form the declarations it is compared against below record.  A
    // closure has no declaration, so its hint is qualified here.
    let raw_native = written_native
        .as_ref()
        .and_then(|_| {
            let own = ctx
                .current_class
                .get_method(method_name?)?
                .parameters
                .iter()
                .find(|p| p.name == pname)?;
            own.native_type_hint.clone()
        })
        .or_else(|| {
            written_native
                .as_ref()
                .map(|hint| ctx.written_names().resolve_hint(hint))
        });
    // A `null` default makes the parameter accept null whatever its type
    // says (`bool $a = null` is `?bool`).
    let default_is_null = crate::parser::param_default_is_null(param);
    let accept_default = |ty: PhpType| if default_is_null { ty.or_null() } else { ty };
    let native_type = raw_native.clone().map(accept_default);
    let native_type = native_type.as_ref();
    // Eloquent scope Builder enrichment: when the enclosing class
    // extends Eloquent Model and this is a scope method (convention
    // or #[Scope] attribute), enrich bare `Builder` to
    // `Builder<EnclosingModel>`.
    let enriched_type = raw_native
        .as_ref()
        .and_then(|nt| {
            if let Some(mname) = method_name {
                super::super::resolution::enrich_builder_type_in_scope(
                    nt,
                    mname,
                    has_scope_attr,
                    ctx.current_class,
                    ctx.file.class_loader,
                )
            } else {
                None
            }
        })
        .map(accept_default);

    // Check the `@param` docblock annotation.  The declaration's bounded
    // templates are marked with their bounds before the docblock is
    // weighed against the native hint, so `@param T $foo` on `int $foo`
    // (`@template T of int`) is judged by what `T` is known to be.
    let unmarked_docblock_type = docblock.map(|t| resolve_docblock_param_type(&t, ctx));
    let raw_docblock_type = unmarked_docblock_type.clone().map(|t| {
        super::super::resolution::substitute_template_param_bounds(
            t,
            ctx.file.content,
            method_span_start as usize,
            &ctx.written_names(),
        )
    });

    // With no `@param` of its own, an override inherits the ancestor's,
    // which `@extends`/`@implements` template substitution may have
    // narrowed below the native hint PHP forced the override to restate.
    let inherited_refinement = if raw_docblock_type.is_none() && enriched_type.is_none() {
        inherited_param_refinement(pname, method_name, raw_native.as_ref(), ctx).map(accept_default)
    } else {
        None
    };

    // A trait's own merged declaration is the un-refined one, so unlike an
    // override's it cannot be read back below — the prototype's `@param`
    // has to be carried through as the effective type instead.
    let trait_refinement =
        if inherited_refinement.is_none() && raw_docblock_type.is_none() && enriched_type.is_none()
        {
            trait_prototype
                .and_then(|proto| prototype_param_refinement(proto, pname, raw_native.as_ref()))
                .map(accept_default)
        } else {
            None
        };
    let inherited_refinement = inherited_refinement.or_else(|| trait_refinement.clone());

    let type_for_resolution: Option<&PhpType> = inherited_refinement
        .as_ref()
        .or(enriched_type.as_ref())
        .or(native_type);

    // Pick the effective type: docblock overrides native when it is
    // a compatible refinement.  Use the enriched type (e.g.
    // `Builder<User>`) rather than the bare native type so that
    // the generic args survive into the resolved ClassInfo.
    let native_for_effective = type_for_resolution.cloned();
    let doc_parsed = raw_docblock_type.clone();
    // A template can take the `null` itself, so it keeps its own name
    // (`@param T $t = null` stays `T`).
    let doc_accepts_default = default_is_null
        && !doc_parsed.as_ref().is_some_and(|doc| {
            super::super::resolution::references_method_template(
                doc,
                ctx.file.content,
                method_span_start as usize,
            )
        });
    let effective_type = crate::docblock::resolve_effective_type_typed(
        native_for_effective.as_ref(),
        doc_parsed.as_ref(),
    )
    .map(|ty| {
        if doc_accepts_default {
            ty.or_null()
        } else {
            ty
        }
    });
    let effective_type = match effective_type {
        Some(settled) if native_for_effective.as_ref() != Some(&settled) => {
            use super::super::resolution::{ParamDocVerdict, param_docblock_in_body};
            match param_docblock_in_body(
                &settled,
                written_native.as_ref(),
                method_span_start as usize,
                ctx.current_class,
                ctx.file.content,
                ctx.file.class_loader,
                ctx.file.source_class_loader,
            ) {
                ParamDocVerdict::Keep => Some(settled),
                ParamDocVerdict::Reread(read) => Some(read),
                ParamDocVerdict::Native => native_for_effective.clone(),
            }
        }
        effective => effective,
    };

    // Substitute method-level template params with their bounds, and the
    // class's own templates the method does not shadow.
    let effective_type = effective_type.map(|ty| {
        let ty = super::super::resolution::substitute_template_param_bounds(
            ty,
            ctx.file.content,
            method_span_start as usize,
            &ctx.written_names(),
        );
        let ty = super::super::resolution::substitute_class_template_bounds(
            ty,
            ctx.current_class,
            ctx.file.content,
            method_span_start as usize,
        );
        // Also substitute inside class-string<T> so that
        // `class-string<T>` with `@template T of Foo` becomes
        // `class-string<Foo>`.
        super::super::resolution::substitute_class_string_template_bounds(
            ty,
            ctx.file.content,
            method_span_start as usize,
            &ctx.written_names(),
        )
    });

    let mut resolved_from_effective = effective_type
        .as_ref()
        .map(|ty| {
            crate::type_engine::type_resolution::type_hint_to_classes_typed(
                ty,
                &ctx.current_class.fqn(),
                ctx.file.all_classes,
                ctx.file.class_loader,
            )
        })
        .unwrap_or_default();

    // When the effective type is `class-string<Foo>`, the base
    // type `class-string` doesn't resolve to a class.  Unwrap the
    // inner type and resolve it so that `$class::KEY` finds
    // static members on `Foo`.
    let mut class_string_inner: Option<PhpType> = None;
    if resolved_from_effective.is_empty()
        && let Some(ref eff) = effective_type
        && let Some(inner) = eff.unwrap_class_string_inner()
    {
        let inner_resolved = crate::type_engine::type_resolution::type_hint_to_classes_typed(
            inner,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        if !inner_resolved.is_empty() {
            resolved_from_effective = inner_resolved;
            class_string_inner = Some(inner.clone());
        }
    }

    let mut param_results = if !resolved_from_effective.is_empty() {
        // Several classes from a `class-string<…>` are read against the
        // type inside it, which says how they combine (`A|B`, or a trait
        // and the classes it requires); the wrapper is put back below.
        let hint = match class_string_inner {
            Some(ref inner) if resolved_from_effective.len() > 1 => inner.clone(),
            _ => effective_type.clone().unwrap_or_else(|| {
                type_for_resolution
                    .cloned()
                    .unwrap_or_else(PhpType::untyped)
            }),
        };
        ResolvedType::from_classes_with_hint(resolved_from_effective, hint)
    } else if let Some(ref eff) = effective_type
        && (trait_refinement.is_some()
            || unmarked_docblock_type
                .as_ref()
                .is_some_and(|rdt| *rdt != *eff))
    {
        // The effective type differs from the docblock type as written,
        // meaning template marking produced a bounded type (e.g. `K` →
        // `K of array-key`).  Use it so that downstream narrowing (type
        // guards, instanceof) operates on the bound rather than on a bare
        // template parameter name nothing can resolve.
        vec![ResolvedType::from_type_string(eff.clone())]
    } else if let Some(ref rdt) = raw_docblock_type {
        let parsed_docblock = rdt.clone();
        let resolved = crate::type_engine::type_resolution::type_hint_to_classes_typed(
            &parsed_docblock,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        if !resolved.is_empty() {
            ResolvedType::from_classes_with_hint(resolved, parsed_docblock)
        } else {
            // Try the merged class for a richer type.
            try_resolve_from_merged_class(pname, method_name, ctx).unwrap_or_else(|| {
                build_type_string_only_result(
                    raw_docblock_type.as_ref(),
                    type_for_resolution,
                    ctx,
                    method_span_start as usize,
                )
            })
        }
    } else {
        // Try the merged class.
        try_resolve_from_merged_class(pname, method_name, ctx).unwrap_or_else(|| {
            build_type_string_only_result(
                raw_docblock_type.as_ref(),
                type_for_resolution,
                ctx,
                method_span_start as usize,
            )
        })
    };

    // Preserve the `class-string<...>` wrapper on the resolved value
    // type.  When `class-string<A|B>` unwraps to multiple classes, they
    // were read against the bare inner type above, which would make the
    // value look like an instance of the class rather than a class-string
    // naming it.  Re-wrap each member so the value keeps its class-string
    // type (matching the single-class case, which already carries
    // `class-string<Foo>`).
    if class_string_inner.is_some() && param_results.len() > 1 {
        for rt in &mut param_results {
            rt.type_string = PhpType::class_string(Some(rt.type_string.clone()));
        }
    }

    // Inside the body, a `static` parameter holds whatever class the method
    // was called on, at least the one being walked, wherever its docblock
    // was read from.
    if param_results
        .iter()
        .any(|rt| rt.type_string.is_late_static_bound())
    {
        let class = ctx.current_class.fqn();
        for rt in &mut param_results {
            if rt.type_string.is_late_static_bound() {
                rt.type_string = rt.type_string.replace_self_bound(&class, Some(&class));
            }
        }
    }

    // A `self` parameter in a trait holds a class using the trait, so it is
    // what `$this` is.
    if is_the_current_trait(&param_results, ctx.current_class) {
        let nullable = param_results[0].type_string.has_null_member();
        crate::type_engine::trait_context::settle_this_on_trait_users(
            &mut param_results,
            ctx.current_class,
            ctx.file.all_classes,
            ctx.file.class_loader,
            ctx.file.backend,
        );
        // The user or the bounds replace the hint, so put back the `null`
        // a `?self` or `self $x = null` admits.
        if nullable && !param_results[0].type_string.has_null_member() {
            for rt in &mut param_results {
                rt.type_string = PhpType::union(vec![rt.type_string.clone(), PhpType::null()]);
            }
        }
    }

    DeclaredParam {
        effective: effective_type,
        results: param_results,
    }
}

/// Whether a parameter holds an instance of the trait being analysed, which
/// is what a `self` or `?self` hint inside a trait resolves to. A wrapper
/// such as `class-string<self>` resolves to the trait too but holds a name,
/// not an instance, so the declared type itself must name the trait.
fn is_the_current_trait(param_results: &[ResolvedType], current_class: &ClassInfo) -> bool {
    if current_class.kind != crate::types::ClassLikeKind::Trait {
        return false;
    }
    let [only] = param_results else {
        return false;
    };
    if !only
        .class_info
        .as_ref()
        .is_some_and(|ci| ci.fqn() == current_class.fqn())
    {
        return false;
    }
    let non_null = only.type_string.non_null_type();
    non_null
        .as_ref()
        .unwrap_or(&only.type_string)
        .base_name()
        .is_some_and(|name| name == current_class.fqn() || name.eq_ignore_ascii_case("self"))
}

/// Turn a variadic parameter's element types into the array it receives.
///
/// Named arguments land in it under their names, so its keys are
/// `int|string` rather than a list's (PHPStan and Psalm agree).  The array
/// exists even when the elements are untyped.
pub(crate) fn wrap_variadic(param_results: &mut Vec<ResolvedType>) {
    if param_results.is_empty() {
        param_results.push(ResolvedType::from_type_string(PhpType::mixed()));
    }
    for rt in param_results {
        rt.type_string = PhpType::generic(
            "array",
            vec![
                PhpType::union(vec![PhpType::int(), PhpType::string()]),
                rt.type_string.clone(),
            ],
        );
        rt.class_info = None;
    }
}

/// Turn a variadic parameter's element types into the list it receives
/// when the callable refuses named arguments.
fn wrap_variadic_list(param_results: &mut Vec<ResolvedType>) {
    if param_results.is_empty() {
        param_results.push(ResolvedType::from_type_string(PhpType::mixed()));
    }
    for rt in param_results {
        rt.type_string = PhpType::list(rt.type_string.clone());
        rt.class_info = None;
    }
}

/// The declaration a trait's own method implements.
///
/// A trait has no parent class and no interface list, so
/// [`inherited_param_refinement`] has nothing to read. PHP flattens the
/// trait into each using class, and the interface method it implements is
/// declared there, so the bounds every host is guaranteed to satisfy (see
/// [`crate::type_engine::trait_context`]) are where the prototype lives.
///
/// Resolved once per body rather than per parameter: finding a trait's
/// hosts means reading the reverse-inheritance index and loading each one.
pub(crate) fn trait_prototype_method(
    method_name: Option<&str>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<MethodInfo> {
    let method_name = method_name?;
    let class = ctx.current_class;
    if class.kind != crate::types::ClassLikeKind::Trait {
        return None;
    }
    crate::type_engine::trait_context::trait_this_bounds(
        class,
        ctx.file.all_classes,
        ctx.file.class_loader,
        ctx.file.backend,
    )
    .iter()
    .find_map(|bound| {
        crate::virtual_members::resolve_class_fully_maybe_cached(
            bound,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        )
        .get_method(method_name)
        .cloned()
    })
}

/// The `@param` type `prototype` declares for `pname`, when the current
/// declaration only restates the native hint (or, like the prototype,
/// has none).
///
/// Same test as [`inherited_param_refinement`]: the prototype parameter
/// must be the same declaration (identical native hint, or none on
/// either) carrying a docblock type that differs from it, which is the
/// refinement PHP's own signature rules could not express.
fn prototype_param_refinement(
    prototype: &MethodInfo,
    pname: &str,
    native_type: Option<&PhpType>,
) -> Option<PhpType> {
    let param = prototype.parameters.iter().find(|p| p.name == pname)?;
    let hint = param.type_hint.as_ref()?;
    (param.native_type_hint.as_ref() == native_type && Some(hint) != native_type)
        .then(|| hint.clone())
}

/// The narrower parameter type an override inherits from its ancestor's
/// `@param` docblock.
///
/// PHP requires an override to restate every native type hint, so
/// `processNode(Node $node)` implementing `@param TNodeType $node` on
/// `@implements Rule<CallLike>` still receives a `CallLike`.  The merged
/// class carries that substituted type (see
/// `inheritance::enrichment::child_native_hint_overrides`); this reads it
/// back out so the walker seeds the body with the refined type instead of
/// the restated hint.
///
/// Only consulted for parameters whose native hint names a class and that
/// carry no `@param` of their own, so the merged-class lookup stays off
/// the common path.
fn inherited_param_refinement(
    pname: &str,
    method_name: Option<&str>,
    native_type: Option<&PhpType>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let method_name = method_name?;
    let native = native_type?;
    // Only a class-named hint can be refined by an inherited docblock.
    native.base_name()?;
    let class = ctx.current_class;
    if class.name.is_empty()
        || (class.parent_class.is_none() && class.interfaces.is_empty() && class.mixins.is_empty())
    {
        return None;
    }

    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let param = merged
        .get_method(method_name)?
        .parameters
        .iter()
        .find(|p| p.name == pname)?;
    let hint = param.type_hint.as_ref()?;

    // The merged parameter must be the same declaration (same native
    // hint) carrying a docblock type that differs from it.  Enrichment
    // only copies an ancestor type when it is a genuine refinement, so
    // the difference is the inherited narrowing.
    (param.native_type_hint.as_ref() == Some(native) && hint != native).then(|| hint.clone())
}

/// Try to resolve a parameter type from the fully-merged class info
/// (with interface members merged and `@implements` generics applied).
///
/// When a class declares `@implements CastsAttributes<Decimal, Decimal>`
/// and the interface method `set()` has a generic parameter `TSet $value`,
/// the merged class will have `set($value: Decimal)`.  This function
/// looks up the merged method and returns the substituted parameter type.
pub(crate) fn try_resolve_from_merged_class(
    pname: &str,
    method_name: Option<&str>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let method_name = method_name?;

    // Only attempt this for real classes (not the default/dummy class
    // used for top-level functions).
    if ctx.current_class.name.is_empty() {
        return None;
    }

    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        ctx.current_class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );

    let merged_method = merged.get_method(method_name)?;

    // Find the matching parameter by name.
    // ParameterInfo.name includes the `$` prefix.
    let merged_param = merged_method.parameters.iter().find(|p| p.name == pname)?;
    let declared = merged_param.type_hint.as_ref()?;
    // The merged declaration is as much a place a `key-of<CONSTANT>` is read
    // as the source docblock is, and for a method it is the one that wins.
    let expanded = crate::type_engine::type_ops::aliases::expand_nested_type_aliases(
        declared,
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    );
    let declared = expanded.as_ref().unwrap_or(declared);
    let in_host = ctx.written_names().read_in_trait_host(declared);
    let declared = in_host.as_ref().unwrap_or(declared);
    let bound = bind_enclosing_self(declared, ctx);
    let declared = bound.as_ref().unwrap_or(declared);
    let finished = finish_constant_operands(declared, ctx);
    let hint = finished.as_ref().unwrap_or(declared);

    let resolved = crate::type_engine::type_resolution::type_hint_to_classes_typed(
        hint,
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    );

    if !resolved.is_empty() {
        Some(ResolvedType::from_classes_with_hint(resolved, hint.clone()))
    } else {
        // The merged type doesn't resolve to a class (e.g. `list<Pen>`,
        // `array<string, int>`).  Return a type-string-only result so
        // the merged hint (which may be richer than the native type
        // from the child's signature, e.g. `list<Pen>` vs bare `array`)
        // is preserved in the scope.  This allows array-access
        // resolution to extract the element type from `list<Pen>`.
        Some(vec![ResolvedType::from_type_string(hint.clone())])
    }
}

/// Build a type-string-only `ResolvedType` result for a parameter whose
/// type does not resolve to any class.
pub(crate) fn build_type_string_only_result(
    raw_docblock_type: Option<&PhpType>,
    type_for_resolution: Option<&PhpType>,
    ctx: &ForwardWalkCtx<'_>,
    method_span_start: usize,
) -> Vec<ResolvedType> {
    let best_type = if let Some(rdt) = raw_docblock_type {
        Some(rdt.clone())
    } else {
        type_for_resolution.cloned()
    };
    if let Some(mut parsed) = best_type {
        parsed = super::super::resolution::substitute_class_string_template_bounds(
            parsed,
            ctx.file.content,
            method_span_start,
            &ctx.written_names(),
        );
        vec![ResolvedType::from_type_string(parsed)]
    } else {
        vec![]
    }
}

/// Record what PHP enforces for parameter `pname` when the type it was
/// seeded with says more than its native hint (`mixed` when it has none).
///
/// That is a type only a docblock declares, which PHP does not check; see
/// [`ScopeState::native_bounds`].
fn record_param_native_bound(scope: &mut ScopeState, pname: &str, native: Option<&PhpType>) {
    let seeded = scope.get(pname);
    if seeded.is_empty() {
        return;
    }
    let declared = match seeded {
        [single] => single.type_string.clone(),
        _ => PhpType::union(seeded.iter().map(|rt| rt.type_string.clone()).collect()),
    };
    let native = native.cloned().unwrap_or_else(PhpType::mixed);
    if declared != native && !declared.is_mixed() {
        scope.set_native_bound(pname, native);
    }
}
