//! Instantiation (`new ClassName(…)`) resolution: the instantiated
//! class, constructor template-binding classification, and generic
//! substitution map construction for class-level `@template` parameters.

use std::collections::HashMap;

use mago_syntax::cst::*;

use crate::Backend;
use crate::atom::{atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ResolvedType};

use crate::type_engine::resolver::VarResolutionCtx;

use super::array_access::{class_string_inner_binding, insert_or_union};
use super::resolve_var_types;

/// Resolve `new ClassName(…)` to the instantiated class.
pub(super) fn resolve_rhs_instantiation(
    inst: &Instantiation<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let class_name = match inst.class {
        Expression::Self_(_) => Some("self".to_string()),
        // `new $this` builds another instance of `$this`'s class.
        Expression::Static(_) => Some("static".to_string()),
        Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
            Some("static".to_string())
        }
        Expression::Parent(_) => Some("parent".to_string()),
        Expression::Identifier(ident) => Some(bytes_to_str(ident.value()).to_string()),
        _ => None,
    };
    if let Some(ref name) = class_name {
        let fqn = match name.as_str() {
            // The enclosing class's *fully qualified* name, not its short
            // one: a namespaced class whose short name collides with a
            // global class (`App\Error` vs the built-in `\Error`) would
            // otherwise have every `new self(…)` resolve to the global one.
            // Inside a trait, the class using it.
            "self" | "static" | "parent" => {
                let Some(fqn) = ctx
                    .file
                    .resolve_class_keyword(name, Some(ctx.current_class))
                else {
                    return vec![];
                };
                fqn
            }
            other => ctx.written_names().resolve_class(other),
        };
        // `new static` builds whatever class the method was called on;
        // any other `new` builds the class it names and nothing below it.
        let exact = |ty: PhpType| {
            if name == "static" {
                ty
            } else {
                PhpType::exact_class(ty)
            }
        };
        let parsed_name = if name == "static" {
            PhpType::static_type(atom(&fqn))
        } else {
            PhpType::named(atom(&fqn))
        };
        let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
            &parsed_name,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        );

        // ── Reflected property construction ─────────────────────
        // `new ReflectionProperty(C::class, 'name')` is the value
        // `ReflectionClass::getProperty('name')` builds, written the
        // other way, so it carries the same class and name.
        if classes.len() == 1
            && crate::type_engine::call_resolution::is_reflected_property_class(
                classes[0].fqn().as_str(),
            )
            && let Some(ref arg_list) = inst.argument_list
        {
            let arg_texts =
                crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast(
                    arg_list,
                    ctx.file.content,
                );
            let arg_refs: Vec<&str> = arg_texts.iter().map(String::as_str).collect();
            let reflected = crate::type_engine::call_resolution::resolve_reflected_property_at_new(
                &classes[0],
                &arg_refs,
                &ctx.as_resolution_ctx(),
            );
            if let Some(ty) = reflected {
                return ResolvedType::from_classes_with_hint(classes, ty);
            }
        }

        if classes.len() == 1
            && classes[0].fqn() == "DatePeriod"
            && let Some(arg_list) = inst.argument_list.as_ref()
            && let Some(ty) = date_period_type(arg_list, ctx)
        {
            return crate::type_engine::type_ops::resolution::resolved_types_for_hint(
                ty,
                "",
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
        }

        // ── Constructor template inference ──────────────────────
        // When the class has `@template` params and the constructor
        // has `@param` bindings for them, infer concrete types from
        // the constructor arguments and apply the substitution to
        // the class so that methods returning `T` resolve correctly.
        //
        // The binding is matched against the declaration as written:
        // `type_hint_to_classes_typed` hands back the type the bare name
        // denotes, whose unsupplied parameters are already erased to
        // their bounds, leaving `@param array<TKey, TValue> $array` as
        // `array<mixed, mixed>` with nothing for the classifier to bind.
        let declaration = (classes.len() == 1 && !classes[0].template_params.is_empty())
            .then(|| {
                crate::type_engine::type_resolution::lookup_class_declaration(
                    &fqn,
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                )
            })
            .flatten();
        if let Some(cls) = declaration.as_deref() {
            // An omitted argument still binds through its parameter's
            // default, so `new E` and `new E()` go through here too.
            let arg_texts = inst
                .argument_list
                .as_ref()
                .map(|arg_list| {
                    crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast(
                        arg_list,
                        ctx.file.content,
                    )
                })
                .unwrap_or_default();
            let arg_refs: Vec<&str> = arg_texts.iter().map(String::as_str).collect();
            let (generic_type, substituted) =
                crate::type_engine::call_resolution::instantiate_class(
                    cls,
                    &arg_refs,
                    &ctx.as_resolution_ctx(),
                );
            return vec![ResolvedType::from_both_arc(
                exact(generic_type),
                substituted,
            )];
        }

        // A class that cannot be loaded is still the type `new` produces,
        // just without members to offer.
        if classes.is_empty() {
            return vec![ResolvedType::from_type_string(parsed_name)];
        }
        let mut resolved = ResolvedType::from_classes_with_hint(classes, parsed_name);
        for rt in &mut resolved {
            rt.type_string = exact(std::mem::replace(&mut rt.type_string, PhpType::mixed()));
        }
        return resolved;
    }

    // ── `new $var` / `new (<expr>)` where the operand holds a class name ──
    // `$f = Foo::class; new $f`, a `class-string<Foo>` parameter,
    // `new (Foo::class)`, or a string naming a class builds the class it
    // names.
    let operand_types = match inst.class {
        Expression::Variable(Variable::Direct(dv)) => {
            resolve_var_types(bytes_to_str(dv.name), ctx, ctx.cursor_offset)
        }
        operand => super::resolve_rhs_expression(operand, ctx),
    };

    crate::type_engine::variable::class_string_resolution::instances_built_by_new(
        &operand_types,
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    )
}

/// `new DatePeriod(…)`: the start date's class, then an end date or a
/// recurrence count, whichever form of the constructor was called. An ISO
/// 8601 interval string makes `DateTime`s and carries its count.
///
/// `None` when the arguments do not say which form was called.
fn date_period_type(arg_list: &ArgumentList<'_>, ctx: &VarResolutionCtx<'_>) -> Option<PhpType> {
    let args: Vec<&Expression<'_>> = arg_list
        .arguments
        .iter()
        .map(|arg| match arg {
            Argument::Positional(positional) if positional.ellipsis.is_none() => {
                Some(positional.value)
            }
            _ => None,
        })
        .collect::<Option<_>>()?;
    let resolve = |expr: &Expression<'_>| {
        crate::type_engine::variable::resolution::resolve_arg_raw_type(expr, ctx)
    };
    let date_period = |args: [PhpType; 3]| PhpType::generic_atom(atom("DatePeriod"), args.to_vec());
    let first = resolve(args.first()?)?;
    if first.is_string_type()
        || first
            .as_literal()
            .is_some_and(|l| l.string_content().is_some())
    {
        return Some(date_period([
            PhpType::named(atom("DateTime")),
            PhpType::null(),
            PhpType::int(),
        ]));
    }
    let third = resolve(args.get(2)?)?;
    let is_date = |ty: &PhpType| {
        ty.class_name().is_some_and(|name| {
            (ctx.file.class_loader)(crate::class_lookup::Fqn::new(name)).is_some_and(|class| {
                crate::class_lookup::is_subtype_of(
                    &class,
                    "DateTimeInterface",
                    ctx.file.class_loader,
                )
            })
        })
    };
    if !is_date(&first) {
        return None;
    }
    if is_date(&third) {
        Some(date_period([first, third, PhpType::null()]))
    } else if third.is_int() || third.is_int_literal() {
        Some(date_period([first, PhpType::null(), third]))
    } else {
        None
    }
}

/// Bind a template a `class-string<Wrapper<T>>` hint names, from the class
/// the argument names: `T` is whatever that class's `Wrapper` ancestor was
/// given at `tpl_position`.
pub(crate) fn class_string_generic_binding(
    arg_text: &str,
    wrapper_name: &str,
    tpl_position: usize,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> Option<PhpType> {
    let class = class_string_inner_binding(arg_text, rctx)?;
    crate::inheritance::extract_generic_arg_from_ancestor(
        &class,
        wrapper_name,
        tpl_position,
        rctx.file.class_loader,
    )
}

/// Remap constructor template substitutions from ancestor param names to child
/// param names when a constructor is inherited.
///
/// When `CollectionChild<T, V>` extends `Collection<V>` and `Collection` has
/// `@template T` with constructor `@param array<T> $arr`, the inherited
/// constructor's `template_bindings` map `("T", "$arr")` where `T` is
/// `Collection`'s template param.  After inference, `raw_subs` contains
/// `{"T" => Dog}`.  We need to translate this to `{"V" => Dog}` because
/// `Collection.T` maps to `CollectionChild.V` via `@extends Collection<V>`.
pub(crate) fn remap_inherited_ctor_subs(
    child: &ClassInfo,
    raw_subs: &HashMap<String, PhpType>,
    class_loader: &ResolvedClassLoader<'_>,
) -> HashMap<String, PhpType> {
    // Walk up the extends chain to find the class that originally declares
    // the constructor, building a cumulative mapping from ancestor template
    // params to child template params.
    //
    // Start with an identity map for the child's own template params.
    let mut ancestor_to_child: HashMap<String, PhpType> = child
        .template_params
        .iter()
        .map(|p| (p.to_string(), PhpType::named(atom(p.as_ref()))))
        .collect();

    // Track the current node's extends info as owned data so we don't
    // need a reference across loop iterations.
    let mut cur_parent_class = child.parent_class;
    let mut cur_extends_generics = child.extends_generics.clone();
    let mut owner_params: Vec<crate::atom::Atom> = Vec::new();

    for _ in 0..15 {
        let parent_name = match cur_parent_class {
            Some(ref p) => *p,
            None => break,
        };
        let parent = match class_loader(Fqn::new(&parent_name)) {
            Some(p) => p,
            None => break,
        };

        // Find @extends generics for this parent (e.g. @extends Collection<V>).
        let parent_short = crate::util::short_name(&parent.name);
        if let Some((_, type_args)) = cur_extends_generics
            .iter()
            .find(|(name, _)| crate::util::short_name(name) == parent_short)
        {
            // Build a mapping: parent.template_params[i] → type_args[i],
            // then resolve type_args through ancestor_to_child to get
            // parent param → child param.
            let mut new_mapping = HashMap::new();
            for (i, parent_param) in parent.template_params.iter().enumerate() {
                if let Some(arg) = type_args.get(i) {
                    let resolved = arg.substitute(&ancestor_to_child);
                    new_mapping.insert(parent_param.to_string(), resolved);
                }
            }
            ancestor_to_child = new_mapping;
            owner_params.clone_from(&parent.template_params);
        } else {
            // No @extends generics — can't map further.
            break;
        }

        // If the parent has the constructor, we've found our ancestor.
        if parent.get_method("__construct").is_some() {
            break;
        }

        cur_parent_class = parent.parent_class;
        cur_extends_generics = parent.extends_generics.clone();
    }

    // Now remap: for each entry in raw_subs (keyed by ancestor param name),
    // find which child param it maps to via ancestor_to_child. Several
    // ancestor params can land on one child param (`@extends P<T, T>`), and
    // then the child's is what all of them were bound to, joined in the
    // ancestor's declaration order so the union reads the way the arguments
    // were written.
    let mut ordered: Vec<(&String, &PhpType)> = raw_subs.iter().collect();
    ordered.sort_by_key(|(name, _)| {
        owner_params
            .iter()
            .position(|param| param.as_str() == name.as_str())
            .unwrap_or(usize::MAX)
    });
    let mut result = HashMap::new();
    for (ancestor_param, inferred_type) in ordered {
        if let Some(child_type) = ancestor_to_child.get(ancestor_param) {
            // child_type is typically PhpType::named("V") — extract the name.
            match child_type.kind() {
                TypeKind::Named(child_param) => {
                    insert_or_union(&mut result, child_param.to_string(), inferred_type.clone());
                }
                _ => {
                    // Complex mapping (e.g. mapped to a concrete type, not a
                    // param name) — keep the original key as fallback.
                    result.insert(ancestor_param.to_string(), inferred_type.clone());
                }
            }
        } else {
            // No mapping found — keep the original key.
            result.insert(ancestor_param.to_string(), inferred_type.clone());
        }
    }
    result
}

/// What an `@param T[] $items` template binds to for an argument that
/// resolved to `resolved_type`.
///
/// A container binds the element type iteration would yield, so `T` names
/// one element rather than the whole array. Anything that is not a
/// container is itself the element (`@param T[] $items` bound from a
/// spread-like single value).
///
/// Returns `None` for a container whose elements cannot be read — a bare
/// `array`, or a union whose array-like members are all opaque. Leaving
/// `T` unbound lets it fall back to its declared bound (or `mixed`),
/// which beats binding it to the container and typing every callback
/// parameter as the array it iterates.
pub(crate) fn array_element_binding(resolved_type: PhpType) -> Option<PhpType> {
    if resolved_type
        .union_members()
        .iter()
        .any(|member| member.is_array_like())
    {
        return resolved_type.iterable_element_type();
    }
    Some(resolved_type)
}

/// How a template parameter is referenced in a `@param` type annotation.
#[derive(Debug, PartialEq)]
pub(crate) enum TemplateBindingMode {
    /// `@param T $bar` — the whole type is the template param.
    Direct,
    /// `@param T[] $items` — the template param is the array element type.
    ArrayElement,
    /// `@param Wrapper<..., T, ...> $a` — the template param is a generic
    /// argument of the wrapper class at the given position.
    GenericWrapper(String, usize),
    /// `@param callable(...): T $cb` — the template param appears in the
    /// callable's return type.  The binding is resolved by extracting the
    /// return type annotation from the closure/arrow-function argument.
    CallableReturnType,
    /// `@param callable(...): array<TKey, TValue> $cb` — the template
    /// param appears at a specific position (0 = key, 1 = value) of the
    /// callable's array-shaped return type, e.g. `mapWithKeys()`'s
    /// `callable(TValue, TKey): array<TMapWithKeysKey, TMapWithKeysValue>`.
    /// The binding is resolved from that position of the callback's
    /// inferred return type, rather than the whole return type the way
    /// `CallableReturnType` would (which would bind two distinct template
    /// params to the same, wrong, whole-array value).
    CallableReturnArrayPosition(usize),
    /// `@param Closure(T): void $cb` — the template param appears in the
    /// callable's parameter list at the given position (0-based).  The
    /// binding is resolved by extracting the closure's parameter type
    /// annotation at that index from the argument text.
    CallableParamType(usize),
    /// `@param class-string<T> $class` — the template param appears inside
    /// `class-string<>`.  The binding is resolved by unwrapping the
    /// `class-string<>` layer from the resolved argument type.
    ClassStringInner,
    /// `@param class-string<Wrapper<T>> $class` — the template param is a
    /// generic argument (at the given position) of the class the
    /// class-string names.  The binding is read off that class's ancestry,
    /// where it implements or extends `Wrapper` with concrete arguments.
    ClassStringGeneric(String, usize),
}

/// The hint a binding of `tpl_name` is classified against, when the
/// `@param` reaches it only through another template's bound.
///
/// `@template T as (Closure(TValue): TMappedValue)` with `@param T $cb`
/// binds `TMappedValue` from `$cb` the way `@param (Closure(TValue):
/// TMappedValue) $cb` would, so the templates the hint names are replaced
/// by their bounds. `None` when the hint names `tpl_name` itself, or no
/// bound in it does.
pub(crate) fn bound_binding_hint(
    tpl_name: &str,
    param_hint: Option<&PhpType>,
    bounds: &crate::atom::AtomMap<PhpType>,
) -> Option<PhpType> {
    let hint = param_hint?;
    let tpl = [atom(tpl_name)];
    if bounds.is_empty() || hint.references_any_name(&tpl) {
        return None;
    }
    let subs: HashMap<String, PhpType> = bounds
        .iter()
        .filter(|(name, bound)| {
            hint.references_any_name(&[**name]) && bound.references_any_name(&tpl)
        })
        .map(|(name, bound)| (name.to_string(), bound.clone()))
        .collect();
    (!subs.is_empty()).then(|| hint.substitute(&subs))
}

/// Classify how a template parameter name appears in a `@param` type hint.
///
/// Handles union types like `Arrayable<TKey, TValue>|iterable<TKey, TValue>|null`
/// by recursively inspecting the [`PhpType`] structure.
pub(crate) fn classify_template_binding(
    tpl_name: &str,
    param_hint: Option<&PhpType>,
) -> TemplateBindingMode {
    let hint = match param_hint {
        Some(h) => h,
        None => return TemplateBindingMode::Direct,
    };

    classify_from_php_type(tpl_name, hint)
}

/// Every binding site a `@param` annotation offers for `tpl_name`, most
/// likely first.
///
/// [`classify_template_binding`] has to answer with a single mode, so for a
/// union it picks one alternative and the rest are lost. But each
/// alternative of
/// `Collection<TKey, TValue>|EloquentCollection<TKey, TValue>|array<TKey, TValue>`
/// is a binding site in its own right, and which one applies is decided by
/// the argument, not by the order they were written in. The caller tries
/// these in turn and keeps the first that resolves.
///
/// Alternatives that do not name `tpl_name` at all are left out: they would
/// classify as [`Direct`](TemplateBindingMode::Direct) by default and bind
/// the *whole* argument type, which is worse than not binding — an
/// `array<TKey, …>` handed a `list<string>` would report
/// `array<array<int, string>, …>`.
pub(crate) fn candidate_binding_modes(
    tpl_name: &str,
    param_hint: Option<&PhpType>,
) -> Vec<TemplateBindingMode> {
    let primary = classify_template_binding(tpl_name, param_hint);
    let Some(hint) = param_hint else {
        return vec![primary];
    };
    let TypeKind::Union(members) = hint.kind() else {
        return vec![primary];
    };

    let mut modes = vec![primary];
    for member in members {
        if member.is_null() || !mentions_template(tpl_name, member) {
            continue;
        }
        let mode = classify_from_php_type(tpl_name, member);
        if !modes.contains(&mode) {
            modes.push(mode);
        }
    }
    modes
}

/// Whether `ty` names `tpl_name` anywhere inside it.
fn mentions_template(tpl_name: &str, ty: &PhpType) -> bool {
    if ty.is_named(tpl_name) {
        return true;
    }
    match ty.kind() {
        TypeKind::Nullable(inner) | TypeKind::Array(inner) => mentions_template(tpl_name, inner),
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            members.iter().any(|m| mentions_template(tpl_name, m))
        }
        TypeKind::Generic(g) => g.args.iter().any(|a| mentions_template(tpl_name, a)),
        TypeKind::Callable(c) => {
            c.return_type
                .as_ref()
                .is_some_and(|r| mentions_template(tpl_name, r))
                || c.params
                    .iter()
                    .any(|p| mentions_template(tpl_name, &p.type_hint))
        }
        _ => false,
    }
}

/// Recursively classify how a template parameter name appears in a parsed
/// [`PhpType`].
pub(super) fn classify_from_php_type(tpl_name: &str, ty: &PhpType) -> TemplateBindingMode {
    match ty.kind() {
        TypeKind::Nullable(inner) => classify_from_php_type(tpl_name, inner),
        TypeKind::Union(members) => {
            let mut fallback: Option<TemplateBindingMode> = None;
            let mut has_direct = false;
            let mut has_class_string_inner = false;
            for member in members {
                if member.is_null() {
                    continue;
                }
                if member.is_named(tpl_name) {
                    has_direct = true;
                    continue;
                }
                let result = classify_from_php_type(tpl_name, member);
                if matches!(result, TemplateBindingMode::ClassStringInner) {
                    has_class_string_inner = true;
                }
                if !matches!(result, TemplateBindingMode::Direct) && fallback.is_none() {
                    fallback = Some(result);
                }
            }
            // `class-string<T>|T` — the argument may be a class name or
            // an instance.  ClassStringInner binding handles both: it
            // unwraps `class-string<Foo>` to `Foo` and binds instance
            // types directly, whereas Direct would keep the class-string
            // wrapper on a `Foo::class` argument.
            if has_direct && has_class_string_inner {
                return TemplateBindingMode::ClassStringInner;
            }
            // If the template name appears directly as a union member,
            // prefer Direct.  Direct always works regardless of what
            // the argument is, while CallableReturnType only works when
            // the argument is a closure.  This handles the common
            // Laravel `(Closure($this): T)|T|null` pattern in `when()`.
            if has_direct {
                return TemplateBindingMode::Direct;
            }
            fallback.unwrap_or(TemplateBindingMode::Direct)
        }
        TypeKind::Array(inner) => {
            if inner.is_named(tpl_name) {
                return TemplateBindingMode::ArrayElement;
            }
            // `(class-string<T>|T)[]` — detect a class-string<T>
            // alternative in the element type the same way it is
            // detected when it appears unwrapped.
            if matches!(
                classify_from_php_type(tpl_name, inner),
                TemplateBindingMode::ClassStringInner
            ) {
                return TemplateBindingMode::ClassStringInner;
            }
            TemplateBindingMode::Direct
        }
        TypeKind::Named(n) if n == tpl_name => TemplateBindingMode::Direct,
        TypeKind::Generic(g) => {
            let (wrapper_name, args) = (&g.name, &g.args);
            // `array<T>` (single arg) should be treated as ArrayElement,
            // not GenericWrapper — "array" is not a real class that can
            // be resolved for constructor inference.  Multi-arg forms
            // like `array<TKey, TValue>` stay as GenericWrapper so that
            // function-level template inference can extract each arg
            // from a concrete generic type (e.g. `array<int, Foo>`).
            let is_array_like = matches!(
                wrapper_name.to_ascii_lowercase().as_str(),
                "array" | "list" | "non-empty-array" | "non-empty-list"
            );
            if is_array_like && args.len() == 1 {
                if args[0].is_named(tpl_name) {
                    return TemplateBindingMode::ArrayElement;
                }
                // `array<class-string<T>|T|...>` (the shape of variadic
                // parameter hints, e.g. Mockery's `mock(...$args)`) —
                // detect a class-string<T> alternative nested in the
                // element type the same way it is detected unwrapped,
                // so a `Foo::class` argument binds T to Foo rather
                // than to class-string<Foo>.
                if matches!(
                    classify_from_php_type(tpl_name, &args[0]),
                    TemplateBindingMode::ClassStringInner
                ) {
                    return TemplateBindingMode::ClassStringInner;
                }
            }
            for (i, arg) in args.iter().enumerate() {
                if arg.is_named(tpl_name) {
                    return TemplateBindingMode::GenericWrapper(wrapper_name.to_string(), i);
                }
            }
            TemplateBindingMode::Direct
        }
        TypeKind::Callable(c) => {
            if let Some(rt) = &c.return_type {
                if let Some(position) = array_key_value_position(rt, tpl_name) {
                    return TemplateBindingMode::CallableReturnArrayPosition(position);
                }
                if type_contains_name(rt, tpl_name) {
                    return TemplateBindingMode::CallableReturnType;
                }
            }
            for (i, p) in c.params.iter().enumerate() {
                if type_contains_name(&p.type_hint, tpl_name) {
                    return TemplateBindingMode::CallableParamType(i);
                }
            }
            TemplateBindingMode::Direct
        }
        TypeKind::ClassString(Some(inner)) | TypeKind::InterfaceString(Some(inner)) => {
            if inner.is_named(tpl_name) {
                return TemplateBindingMode::ClassStringInner;
            }
            if let TypeKind::Generic(g) = inner.kind()
                && let Some(position) = g.args.iter().position(|a| a.is_named(tpl_name))
            {
                return TemplateBindingMode::ClassStringGeneric(g.name.to_string(), position);
            }
            TemplateBindingMode::Direct
        }
        _ => TemplateBindingMode::Direct,
    }
}

/// Extract the key (position 0) or value (position 1) type of an
/// array-like return type, for [`TemplateBindingMode::CallableReturnArrayPosition`].
///
/// Delegates to [`PhpType::iterable_key_type`] / [`PhpType::iterable_element_type`]
/// rather than [`PhpType::extract_key_type`] / [`PhpType::extract_value_type`]
/// so an array *literal*'s inferred shape (`array{x: Order}`, from a
/// closure body like `['x' => $o]`) is destructured the same as an
/// explicit `array<K, V>` annotation.
pub(crate) fn extract_array_position(ty: &PhpType, position: usize) -> Option<PhpType> {
    match position {
        0 => ty.iterable_key_type(),
        1 => ty.iterable_element_type(),
        _ => None,
    }
}

/// Whether `ty` is a two-argument `array<K, V>`/`non-empty-array<K, V>`
/// type with `tpl_name` at position 0 (key) or 1 (value).
///
/// Restricted to the exact two-argument form: `list<T>`/`T[]` have no key
/// slot of their own, so a template param there is a plain array element
/// (handled by the `ArrayElement`/`GenericWrapper` modes), not this
/// key/value destructuring.
fn array_key_value_position(ty: &PhpType, tpl_name: &str) -> Option<usize> {
    let TypeKind::Generic(g) = ty.kind() else {
        return None;
    };
    let is_array_like = matches!(
        g.name.to_ascii_lowercase().as_str(),
        "array" | "non-empty-array"
    );
    if !is_array_like || g.args.len() != 2 {
        return None;
    }
    g.args.iter().position(|a| a.is_named(tpl_name))
}

/// Check whether a [`PhpType`] tree contains a [`TypeKind::Named`] with the
/// given name anywhere in its structure.
pub(crate) fn type_contains_name(ty: &PhpType, name: &str) -> bool {
    match ty.kind() {
        TypeKind::Named(n) => n == name,
        TypeKind::Nullable(inner) | TypeKind::Array(inner) => type_contains_name(inner, name),
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            members.iter().any(|m| type_contains_name(m, name))
        }
        TypeKind::Generic(g) => g.args.iter().any(|a| type_contains_name(a, name)),
        TypeKind::Callable(c) => {
            c.params
                .iter()
                .any(|p| type_contains_name(&p.type_hint, name))
                || c.return_type
                    .as_ref()
                    .is_some_and(|rt| type_contains_name(rt, name))
        }
        TypeKind::ClassString(Some(inner))
        | TypeKind::InterfaceString(Some(inner))
        | TypeKind::KeyOf(inner)
        | TypeKind::ValueOf(inner) => type_contains_name(inner, name),
        _ => false,
    }
}

/// Extract a generic type argument from an array literal.
///
/// For `@param array<TKey, TValue> $kv` with argument `["a" => 1]`:
/// - `tpl_position == 0` → key type (`string`)
/// - `tpl_position == 1` → value type (`int`)
///
/// For single-param wrappers like `list<T>`, position 0 is the element type.
pub(crate) fn resolve_array_literal_generic(
    tpl_position: usize,
    arg_text: &str,
    rctx: &crate::type_engine::resolver::ResolutionCtx<'_>,
) -> Option<PhpType> {
    let trimmed = arg_text.trim();

    let inner = if trimmed.starts_with('[') && trimmed.ends_with(']') {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        let s = trimmed.strip_prefix("array(")?;
        s.strip_suffix(')')?.trim()
    };

    if inner.is_empty() {
        return Some(PhpType::open_never());
    }

    let elements = crate::text_scan::split_top_level_commas(inner);

    let first = elements.first()?.trim();
    if let Some((key_text, val_text)) = crate::text_scan::split_top_level_arrow(first) {
        // Collect key types (position 0) or value types (position 1)
        // from the first element (sufficient for inference).
        match tpl_position {
            0 => Backend::resolve_arg_text_to_type(key_text.trim(), rctx),
            1 => Backend::resolve_arg_text_to_type(val_text.trim(), rctx),
            _ => None,
        }
    } else {
        // No keys — this is a list-style array.
        // Position 0 in `array<T>` or `list<T>` is the element type.
        // Position 0 in `array<TKey, TValue>` would be `int` (implicit key).
        // Position 1 in `array<TKey, TValue>` is the element type.
        match tpl_position {
            0 => Some(PhpType::named(atom("int"))),
            1 => Backend::resolve_arg_text_to_type(first, rctx),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_direct_param() {
        let ty = PhpType::parse("T");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::Direct));
    }

    #[test]
    fn classify_array_element() {
        let ty = PhpType::parse("T[]");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::ArrayElement));
    }

    #[test]
    fn classify_generic_wrapper() {
        let ty = PhpType::parse("Collection<T>");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::GenericWrapper(_, 0)));
    }

    #[test]
    fn classify_callable_return_type() {
        let ty =
            PhpType::parse("callable(TReduceInitial|TReduceReturnType, TValue): TReduceReturnType");
        let mode = classify_template_binding("TReduceReturnType", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::CallableReturnType));
    }

    #[test]
    fn classify_closure_return_type() {
        let ty = PhpType::parse("Closure(int, string): T");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::CallableReturnType));
    }

    #[test]
    fn classify_callable_param_type() {
        // Template appears only in params, not in return type — should be CallableParamType.
        let ty = PhpType::parse("callable(T): void");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::CallableParamType(0)));
    }

    #[test]
    fn classify_callable_param_type_second_position() {
        let ty = PhpType::parse("Closure(int, T): void");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::CallableParamType(1)));
    }

    #[test]
    fn classify_callable_return_type_preferred_over_param() {
        // When T appears in both params and return type, return type wins.
        let ty = PhpType::parse("callable(T): T");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::CallableReturnType));
    }

    #[test]
    fn classify_nullable_union_callable() {
        // Template in callable return type within a union.
        let ty = PhpType::parse("callable(int): T|null");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::CallableReturnType));
    }

    #[test]
    fn classify_class_string_or_direct_union() {
        // `class-string<T>|T` — a class name or an instance may be
        // passed; ClassStringInner binding handles both.
        let ty = PhpType::parse("class-string<T>|T");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::ClassStringInner));
    }

    #[test]
    fn classify_class_string_union_nested_in_array_element() {
        // The variadic-parameter shape: `array<class-string<T>|T|array<T>>`.
        let ty = PhpType::parse("array<class-string<T>|T|array<T>>");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::ClassStringInner));
    }

    #[test]
    fn classify_closure_or_direct_union_stays_direct() {
        // The Laravel `when()` pattern must keep preferring Direct.
        let ty = PhpType::parse("(Closure(int): T)|T|null");
        let mode = classify_template_binding("T", Some(&ty));
        assert!(matches!(mode, TemplateBindingMode::Direct));
    }

    #[test]
    fn classify_none_hint() {
        let mode = classify_template_binding("T", None);
        assert!(matches!(mode, TemplateBindingMode::Direct));
    }

    #[test]
    fn type_contains_name_simple() {
        let ty = PhpType::named(atom("Foo"));
        assert!(type_contains_name(&ty, "Foo"));
        assert!(!type_contains_name(&ty, "Bar"));
    }

    #[test]
    fn type_contains_name_nested_callable() {
        let ty = PhpType::parse("callable(int): Decimal");
        assert!(type_contains_name(&ty, "Decimal"));
        assert!(type_contains_name(&ty, "int"));
        assert!(!type_contains_name(&ty, "string"));
    }

    #[test]
    fn type_contains_name_union() {
        let ty = PhpType::parse("Foo|Bar|null");
        assert!(type_contains_name(&ty, "Foo"));
        assert!(type_contains_name(&ty, "Bar"));
        assert!(type_contains_name(&ty, "null"));
        assert!(!type_contains_name(&ty, "Baz"));
    }
}
