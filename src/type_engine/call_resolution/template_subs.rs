//! Template substitution for method-level `@template` parameters: builds
//! a substitution map from call-site argument texts, and unifies argument
//! types with the template parameters of the callable and generic
//! parameters they are passed to.

use std::collections::HashMap;

use crate::Backend;
use crate::atom::{Atom, AtomMap};
use crate::class_lookup::{Fqn, ResolvedClassLoader, is_type_compatible};
use crate::php_type::{CallableParam, CallableType, PhpType, TypeKind};
use crate::types::*;

use crate::type_engine::resolver::ResolutionCtx;
use crate::type_engine::variable::rhs_resolution::{
    ArgWalkerTypes, TemplateBindingMode, classify_template_binding,
};

use super::called_method::{CalledMethod, handler_arg_texts};
use super::constant_operands::constant_operand_subs;

impl Backend {
    /// Build a template substitution map for a method-level `@template` call.
    ///
    /// Finds the method on the class (or inherited), checks for template
    /// params and bindings, resolves argument types from the pre-split
    /// `arg_texts` slice using the call resolution context, and returns a
    /// `HashMap` mapping template parameter names to their resolved
    /// concrete types.
    ///
    /// Callers with an AST `ArgumentList` should extract per-argument text
    /// via [`extract_arg_texts_from_ast`] and convert to `&[&str]`.
    /// Callers with only raw text should use [`split_top_level_commas`](crate::text_scan::split_top_level_commas) first.
    ///
    /// Returns an empty map if the method has no template params, no
    /// bindings, or if argument types cannot be resolved.
    pub(crate) fn build_method_template_subs(
        class_info: &ClassInfo,
        called: CalledMethod<'_>,
        arg_texts: &[&str],
        ctx: &ResolutionCtx<'_>,
    ) -> HashMap<String, PhpType> {
        Self::build_method_template_subs_walked(class_info, called, arg_texts, None, None, ctx)
    }

    /// [`Self::build_method_template_subs`] for a caller holding the call's
    /// AST: `walker_types` types an argument the text resolver cannot read
    /// (a nested pipe, a closure call), as for a function call.
    /// `receiver` is the type of the object an instance call is made on
    /// (see [`TemplateCallee::this_type`](super::TemplateCallee::this_type)).
    pub(crate) fn build_method_template_subs_walked(
        class_info: &ClassInfo,
        called: CalledMethod<'_>,
        arg_texts: &[&str],
        walker_types: Option<ArgWalkerTypes<'_>>,
        receiver: Option<&PhpType>,
        ctx: &ResolutionCtx<'_>,
    ) -> HashMap<String, PhpType> {
        // Find the method — first on the class directly, then via inheritance.
        // An override inherits in the merge the `@template` tags it does not
        // declare and the `@param` types it does not document, so a direct
        // method is looked up again there.  One that declares templates is
        // looked up again only on a class with none of its own: a generic
        // class may arrive here with its arguments already substituted,
        // which the merge would forget.
        let own = called.on(class_info);
        let may_inherit = class_info.parent_class.is_some()
            || !class_info.interfaces.is_empty()
            || !class_info.used_traits.is_empty();
        let method = match own {
            Some(m)
                if !may_inherit
                    || !m.template_params().is_empty()
                        && !class_info.template_params.is_empty() =>
            {
                Some(m.clone())
            }
            _ => {
                let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
                    class_info,
                    ctx.file.class_loader,
                    ctx.resolved_class_cache,
                );
                called.on(&merged).cloned().or_else(|| own.cloned())
            }
        };

        let Some(method) = method else {
            return HashMap::new();
        };
        let handed: Vec<String>;
        let handed_refs: Vec<&str>;
        let arg_texts = match called {
            CalledMethod::Handler { called, .. }
                if !method.template_params().is_empty()
                    || !class_info.template_params.is_empty() =>
            {
                handed = handler_arg_texts(called, arg_texts);
                handed_refs = handed.iter().map(String::as_str).collect();
                handed_refs.as_slice()
            }
            _ => arg_texts,
        };
        let class_subs = static_call_class_subs(class_info, &method, arg_texts, walker_types, ctx);
        if method.template_params().is_empty() {
            return class_subs;
        }

        if crate::stub_patches::mockery::is_mock_factory_method(
            class_info.fqn().as_str(),
            &method.name,
        ) && crate::stub_patches::mockery::is_patched(
            method.template_params(),
            method.template_bindings(),
        ) {
            return super::mockery::mock_template_subs(&method.name, arg_texts, |text| {
                walker_types
                    .and_then(|lookup| lookup(text))
                    .or_else(|| Backend::resolve_arg_text_to_type(text, ctx))
            });
        }

        let self_class = method_self_class(class_info, &method, ctx);
        let callee = super::TemplateCallee {
            self_class: self_class.as_ref().map(Atom::as_str),
            this_type: receiver,
            ..super::TemplateCallee::of_method(&method)
        };
        let mut subs = super::bind_template_args(&callee, arg_texts, walker_types, ctx);
        super::bind_empty_variadic_templates(
            &mut subs,
            &callee,
            arg_texts,
            method.return_type.as_ref(),
        );

        finish_template_subs(
            &mut subs,
            method.template_params(),
            method.template_param_bounds(),
            method.template_param_defaults(),
            method.return_type.as_ref(),
            ctx,
        );
        crate::laravel::narrow_conditionable_value_binding(&method, &mut subs, &|| {
            arg_texts
                .first()
                .and_then(|text| Backend::resolve_arg_text_to_type(text, ctx))
        });

        subs.extend(class_subs);
        subs
    }
}

/// What the arguments of a call to the static `method` bind the templates
/// of its class to.
///
/// A static call has no instance to say what the class's templates are, so
/// `@param T $value` binds the class's `T` the way a constructor's does. A
/// receiver that does say (`Box<int>`, `@extends Box<int>`) has put its
/// arguments in the templates' place already, which leaves nothing here to
/// bind. Neither does a template `method` declares again as its own.
fn static_call_class_subs(
    class: &ClassInfo,
    method: &MethodInfo,
    arg_texts: &[&str],
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) -> HashMap<String, PhpType> {
    if !method.is_static || class.template_params.is_empty() || method.parameters.is_empty() {
        return HashMap::new();
    }
    let templates: Vec<String> = class
        .template_params
        .iter()
        .filter(|name| !method.template_params().contains(name))
        .map(|name| name.to_string())
        .collect();
    let mut named = Vec::new();
    for param in method.parameters.iter() {
        if let Some(hint) = &param.type_hint {
            crate::docblock::templates::collect_template_bindings(
                hint,
                &templates,
                &param.name,
                &mut named,
            );
        }
    }
    if named.is_empty() {
        return HashMap::new();
    }
    let bindings: Vec<(Atom, Atom)> = named
        .iter()
        .map(|(template, param)| (crate::atom::atom(template), crate::atom::atom(param)))
        .collect();
    let class_fqn = class.fqn();
    let callee = super::TemplateCallee {
        template_bindings: &bindings,
        template_param_bounds: &class.template_param_bounds,
        self_class: Some(class_fqn.as_str()),
        ..super::TemplateCallee::of_method(method)
    };
    let mut subs = super::bind_template_args(&callee, arg_texts, walker_types, ctx);
    drop_bindings_outside_bounds(
        &mut subs,
        &class.template_params,
        &class.template_param_bounds,
        ctx,
    );
    for (name, ty) in &mut subs {
        let bound = class.template_param_bounds.get(&crate::atom::atom(name));
        *ty = generalize_object_template_arg(ty, bound);
    }
    subs
}

/// The class `self` names in `method`'s parameter hints, when one of the
/// hints that binds a template mentions it: the class that declares the
/// method, or `class_info` itself when the method is its own or comes from
/// one of its traits.
fn method_self_class(
    class_info: &ClassInfo,
    method: &MethodInfo,
    ctx: &ResolutionCtx<'_>,
) -> Option<Atom> {
    let mentions_self = method.template_bindings().iter().any(|(_, param_name)| {
        method
            .parameters
            .iter()
            .find(|p| p.name == *param_name)
            .and_then(|p| p.type_hint.as_ref())
            .is_some_and(PhpType::contains_self_ref)
    });
    if !mentions_self {
        return None;
    }
    if class_info.get_method(&method.name).is_some() {
        return Some(class_info.fqn());
    }
    let declares = |class: &ClassInfo| class.get_method(&method.name).is_some();
    let declaring =
        crate::inheritance::find_declaring_ancestor(class_info, ctx.file.class_loader, &declares)
            .filter(|(_, declaring)| declaring.kind != ClassLikeKind::Trait)
            .map(|(_, declaring)| declaring.fqn());
    Some(declaring.unwrap_or_else(|| class_info.fqn()))
}

/// Build the full template substitution map for a method call: class-level
/// substitutions from the receiver's own generic arguments, method-level
/// substitutions bound from the call's arguments, and `@psalm-if-this-is`
/// substitutions inferred from the receiver's concrete type.
///
/// Shared by call-site return-type resolution
/// ([`crate::type_engine::variable::rhs_resolution::calls`]) and
/// `@psalm-this-out` receiver mutation (the forward walker) — both need
/// the same three-layer substitution map, just applied to different
/// target types (the method's return type vs. its self-out type).
pub(crate) fn build_call_template_subs(
    owner: &ClassInfo,
    method_name: &str,
    arg_texts: &[&str],
    receiver_type: Option<&PhpType>,
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) -> HashMap<String, PhpType> {
    let class_level_subs: HashMap<String, PhpType> = receiver_type
        .map(|ty| {
            if ty.is_self_like()
                || matches!(ty.kind(), TypeKind::Generic(g) if g.args.iter().any(|a| a.is_self_like()))
            {
                return HashMap::new();
            }

            let mut values: HashMap<String, PhpType> = owner
                .template_param_defaults
                .iter()
                .map(|(name, default)| (name.to_string(), default.clone()))
                .collect();
            if let TypeKind::Generic(g) = ty.kind()
                && !g.args.is_empty()
                && !owner.template_params.is_empty()
            {
                values.extend(
                    owner
                        .template_params
                        .iter()
                        .zip(g.args.iter())
                        .map(|(name, ty)| (name.to_string(), ty.clone())),
                );
            }
            // A receiver typed without some of the owner's arguments (a bare
            // `Iterator` hint) has them erased, as `type_hint_to_classes_typed`
            // erases them for the class itself.  Inside the owner's own body
            // its parameters are still in scope and stay unbound.
            let inside_owner = ctx
                .current_class
                .is_some_and(|cc| cc.fqn().eq_ignore_ascii_case(&owner.fqn()));
            if !inside_owner && values.len() < owner.template_params.len() {
                for (name, arg) in owner
                    .template_params
                    .iter()
                    .zip(crate::inheritance::default_type_args(owner))
                {
                    values.entry(name.to_string()).or_insert(arg);
                }
            }
            values
        })
        .unwrap_or_default();

    // A receiver still spelled `$this` or `static` names nothing more than
    // the class the hint's own keywords already do.
    let receiver = receiver_type.filter(|ty| !ty.is_self_like());
    let method_template_subs = Backend::build_method_template_subs_walked(
        owner,
        method_name.into(),
        arg_texts,
        walker_types,
        receiver,
        ctx,
    );

    let if_this_is_subs: HashMap<String, PhpType> = owner
        .get_method_ci(method_name)
        .and_then(|m| m.if_this_is())
        .and_then(|pattern| {
            let method = owner.get_method_ci(method_name)?;
            Some(super::if_this_is::infer_if_this_is_subs(
                pattern,
                receiver_type?,
                method.template_params(),
                method.template_param_bounds(),
            ))
        })
        .unwrap_or_default();

    let mut template_subs = class_level_subs;
    // What the receiver says about a class template stands over what a
    // static method's arguments would bind it to.
    let shadowed = |name: &str| {
        owner
            .get_method_ci(method_name)
            .is_some_and(|m| m.template_params().iter().any(|t| t == name))
    };
    for (name, ty) in method_template_subs {
        if !template_subs.contains_key(&name) || shadowed(&name) {
            template_subs.insert(name, ty);
        }
    }
    template_subs.extend(if_this_is_subs);
    template_subs
}

/// Erase the templates of `owner` that a call on the class written by name
/// (`Box::make()`) leaves unbound in `subs`.
///
/// Such a call has no instance to say what they are, so they read as their
/// default, else their bound, else `mixed`, as those of a receiver typed
/// without arguments do.  Inside `owner`'s own body its templates are still
/// in scope and stay unbound.
///
/// `owner` must still be the declaration.  The members of a class already
/// specialised with arguments can name a template of the calling class
/// that is spelled like one of its own.
pub(crate) fn erase_unbound_class_templates(
    owner: &ClassInfo,
    caller: Option<&ClassInfo>,
    subs: &mut HashMap<String, PhpType>,
) {
    if owner.template_params.is_empty()
        || caller.is_some_and(|caller| caller.fqn().eq_ignore_ascii_case(&owner.fqn()))
    {
        return;
    }
    crate::inheritance::fill_template_bounds(owner, subs);
}

/// Whether `template_subs` hands one of `owner`'s templates a type that
/// names one of them again: `Pair<U, T>` read inside `Pair`, or a
/// `Box<list<T>>` held by another class whose own template is `T` too.
///
/// A member of a class specialised with those arguments already holds them
/// in place of its templates, so substituting them into it once more would
/// read the argument's `T` as the class's own.  The declaration takes them
/// exactly once, so a call with such values reads its method from there.
///
/// A template that stands for itself, or was left at its declared default,
/// is not an argument the receiver was written with.
pub(crate) fn template_values_name_own_templates(
    owner: &ClassInfo,
    template_subs: &HashMap<String, PhpType>,
) -> bool {
    if template_subs.is_empty() {
        return false;
    }
    owner.template_params.iter().any(|param| {
        template_subs.get(param.as_str()).is_some_and(|value| {
            let stands_for_itself = value.is_named(param.as_str())
                || value
                    .as_template_param()
                    .is_some_and(|(name, _)| name == *param);
            !stands_for_itself
                && owner.template_param_defaults.get(param) != Some(value)
                && value.references_any_name(&owner.template_params)
        })
    })
}

/// `self_out`, the type `method`'s `@phpstan-self-out` / `@psalm-this-out`
/// leaves the object it is called on with (any conditional in it already
/// decided for the call), given `template_subs`, the call's template
/// bindings (see [`build_call_template_subs`]).  A `self` / `static` in it
/// is left for the caller to bind to the receiver.
///
/// The object keeps what the call handed it, so a template bound from a
/// literal argument is widened the way an object's template is (see
/// [`generalize_object_template_arg`]).
pub(crate) fn substituted_self_out(
    method: &MethodInfo,
    self_out: &PhpType,
    template_subs: &HashMap<String, PhpType>,
) -> PhpType {
    let subs: HashMap<String, PhpType> = template_subs
        .iter()
        .map(|(name, ty)| {
            let bound = method.template_param_bounds().get(&crate::atom::atom(name));
            (name.clone(), generalize_object_template_arg(ty, bound))
        })
        .collect();
    self_out.substitute(&subs).simplified()
}

/// Parameter names (`$`-prefixed) that are the *exclusive* binding site
/// for a `@template` parameter at this call site.
///
/// A template bound from exactly one argument has no independent
/// signal to check that argument against: the substituted type came from
/// resolving that same argument, so any diagnostic that compares the
/// argument to it again is comparing the argument against itself through
/// two potentially-diverging resolution paths. For example, PHPUnit's
/// `assertSame(ExpectedType $expected, mixed $actual)` binds
/// `ExpectedType` only from `$expected`, so checking `$expected` against
/// `ExpectedType` is circular and can never legitimately fail.
///
/// What counts is the binding sites the *caller filled*, not the ones the
/// signature declares. Laravel's `travelTo` names `TDate` in both `$date`
/// and the optional `$callback`'s callable signature; a call that passes
/// only a date still binds `TDate` from that one argument, so checking it
/// is just as circular as if `$callback` did not exist. Omitted
/// parameters are dropped here for that reason.
///
/// A template two arguments both bind is not covered: those disagree with
/// each other rather than with themselves, which is a real check.
///
/// The substitution is circular, but a template's `of` bound is not: it
/// is what the argument had to satisfy to bind the template at all. Each
/// parameter maps to its declared type with the templates only it binds
/// replaced by their bounds, or to `None` when none of those templates
/// declares one, since then there is nothing to check. Every other
/// template the declaration binds becomes `mixed`: another argument
/// decides it, and that argument's own check is where the two can
/// disagree.
///
/// The bound only stands in for the binding where the template is the
/// value handed over. A template bound from a callable's parameter list
/// (`@param callable(T): string`) is what the callback accepts, and a
/// callback accepting less than the whole bound is the point: `fn(User $u)`
/// binds `T` to `User`. There the binding, from `call_subs`, is checked in
/// place of the bound once it is known to satisfy it.
pub(crate) fn self_bound_template_params(
    bindings: &[(Atom, Atom)],
    parameters: &[ParameterInfo],
    arg_texts: &[&str],
    bound_of: &dyn Fn(&Atom) -> Option<PhpType>,
    call_subs: &HashMap<String, PhpType>,
    class_loader: &ResolvedClassLoader<'_>,
) -> AtomMap<Option<PhpType>> {
    let self_bound = exclusively_bound_templates(bindings, parameters, arg_texts);
    let mut result = AtomMap::default();
    for (tpl_name, param_name) in &self_bound {
        let bounds = result.entry(*param_name).or_insert_with(HashMap::new);
        let Some(bound) = bound_of(tpl_name) else {
            continue;
        };
        let hint = parameters
            .iter()
            .find(|p| p.name == param_name.as_str())
            .and_then(|p| p.type_hint.as_ref());
        let accepted_by_callback = matches!(
            classify_template_binding(tpl_name, hint),
            TemplateBindingMode::CallableParamType(_)
        );
        let checked = call_subs
            .get(tpl_name.as_str())
            .filter(|binding| {
                accepted_by_callback && is_type_compatible(binding, &bound, class_loader, false)
            })
            .cloned()
            .unwrap_or(bound);
        bounds.insert(tpl_name.to_string(), checked);
    }
    result
        .into_iter()
        .map(|(param_name, bounds): (Atom, HashMap<String, PhpType>)| {
            if bounds.is_empty() {
                return (param_name, None);
            }
            let declared = parameters
                .iter()
                .find(|p| p.name == param_name.as_str())
                .and_then(|p| p.type_hint.as_ref());
            let checked = declared.map(|hint| {
                let mut bound_subs: HashMap<String, PhpType> = bindings
                    .iter()
                    .map(|(tpl_name, _)| (tpl_name.to_string(), PhpType::mixed()))
                    .collect();
                bound_subs.extend(bounds);
                hint.substitute(&bound_subs)
            });
            (param_name, checked)
        })
        .collect()
}

/// The `(template, parameter)` bindings the call fills, keeping only the
/// templates exactly one filled parameter binds.
fn exclusively_bound_templates(
    bindings: &[(Atom, Atom)],
    parameters: &[ParameterInfo],
    arg_texts: &[&str],
) -> Vec<(Atom, Atom)> {
    let bound = crate::call_args::bind_text_args_to_params(parameters, arg_texts);
    let was_passed = |param_name: &Atom| {
        parameters
            .iter()
            .position(|p| p.name == param_name.as_str())
            .is_some_and(|idx| bound.get(idx).is_some_and(Option::is_some))
    };
    let filled: Vec<&(Atom, Atom)> = bindings
        .iter()
        .filter(|(_, param_name)| was_passed(param_name))
        .collect();

    // A hint naming the template more than once (`T|array<T>`) records
    // one binding per mention, all for the same parameter.
    let mut exclusive: Vec<(Atom, Atom)> = Vec::new();
    for &&(tpl_name, param_name) in &filled {
        if filled
            .iter()
            .all(|(t, p)| *t != tpl_name || *p == param_name)
            && !exclusive.contains(&(tpl_name, param_name))
        {
            exclusive.push((tpl_name, param_name));
        }
    }
    exclusive
}

/// Recover a template parameter no argument names directly, from the
/// *bound* of a template that an argument did bind.
///
/// `usort`'s stub declares `@template T` and `@template TArray of array<T>`
/// with `@param TArray $array` / `@param callable(T, T): int $callback`.
/// Nothing at the call site binds `T`: the array argument binds `TArray`,
/// and the callback is the very thing whose parameters `T` is meant to
/// type. Unifying `TArray`'s bound (`array<T>`) against what `TArray` was
/// bound to (`list<Error>`) recovers `T = Error`, which is what turns an
/// untyped `usort($errors, fn ($a, $b) => …)` callback into a typed one.
///
/// The bound may also name a *supertype* of what the other template was
/// bound to rather than its own shape. `CollectedDataNode::get()` declares
/// `@template TCollector of Collector<Node, TValue>` with
/// `@param class-string<TCollector>`, so `TValue` is whatever the collector
/// class's own `@implements Collector<…, …>` says it is — read off the
/// class's ancestry rather than off the argument's shape.
///
/// Runs before the fill-in below, so it only ever reads bindings that came
/// from real arguments, never a bound standing in for a missing one.
fn propagate_bound_template_bindings(
    subs: &mut HashMap<String, PhpType>,
    template_params: &[Atom],
    template_param_bounds: &crate::atom::AtomMap<PhpType>,
    ctx: &ResolutionCtx<'_>,
) {
    for tpl_name in template_params {
        if subs.contains_key(tpl_name.as_str()) {
            continue;
        }
        // Iterate the declared order rather than the bounds map so the
        // binding a template picks up does not depend on hash order.
        for other in template_params {
            if other == tpl_name {
                continue;
            }
            let Some(bound) = template_param_bounds.get(other) else {
                continue;
            };
            let Some(bound_to) = subs.get(other.as_str()) else {
                continue;
            };
            if let Some(recovered) = unify_template(bound, bound_to, tpl_name)
                .or_else(|| ancestor_bound_binding(bound, bound_to, tpl_name, ctx))
            {
                subs.insert(tpl_name.to_string(), recovered);
                break;
            }
        }
    }
}

/// Read `tpl_name` off the ancestry of what another template was bound to,
/// for a bound that names a generic supertype (`@template TCollector of
/// Collector<Node, TValue>`).
///
/// A `class-string<TCollector>` parameter binds the class itself, so the
/// generic arguments live on its `@extends`/`@implements` clauses, not on
/// the bound type it was matched against.
fn ancestor_bound_binding(
    bound: &PhpType,
    bound_to: &PhpType,
    tpl_name: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let TypeKind::Generic(g) = bound.kind() else {
        return None;
    };
    let position = g.args.iter().position(|a| a.is_named(tpl_name))?;
    let subject = bound_to.unwrap_class_string_inner().unwrap_or(bound_to);
    crate::inheritance::extract_generic_arg_from_ancestor(
        subject,
        &g.name,
        position,
        ctx.file.class_loader,
    )
}

/// Finish a template substitution map: bind the constants its types read
/// through a type operator, recover the templates only another template's
/// bound names, then fill in the template params no argument bound.
///
/// The halves exist so a raw name never leaks downstream. An unbound
/// template resolves to its declared default (`@template T of object =
/// \stdClass` → `stdClass`), else its upper bound (`@template T of Foo` →
/// `Foo`) or `mixed`, following PHPStan's `resolveToBounds()`. A constant
/// operand resolves to the array shape it names, which is what lets the
/// substitution every call site already runs finish the operator:
/// `key-of<TABLE>` becomes the table's own keys, and `TABLE[K]` picks out
/// the single value the argument bound `K` to.
///
/// The constant bindings are applied to the bounds as well, so a call that
/// leaves `K` unbound still reads `TABLE[key-of<TABLE>]` as the table's
/// value union rather than giving up on the operator.
pub(crate) fn finish_template_subs(
    subs: &mut HashMap<String, PhpType>,
    template_params: &[Atom],
    template_param_bounds: &crate::atom::AtomMap<PhpType>,
    template_param_defaults: &[(Atom, PhpType)],
    return_type: Option<&PhpType>,
    ctx: &ResolutionCtx<'_>,
) {
    drop_bindings_outside_bounds(subs, template_params, template_param_bounds, ctx);
    propagate_bound_template_bindings(subs, template_params, template_param_bounds, ctx);

    let constant_subs = constant_operand_subs(
        return_type
            .into_iter()
            .chain(template_param_bounds.values()),
        template_params,
        ctx,
    );

    let unbound: Vec<&Atom> = template_params
        .iter()
        .filter(|tpl_name| !subs.contains_key(tpl_name.as_str()))
        .collect();
    let fallbacks: Vec<PhpType> = unbound
        .iter()
        .map(|tpl_name| {
            template_param_defaults
                .iter()
                .find(|(name, _)| name == *tpl_name)
                .map(|(_, default)| default.substitute(subs))
                .or_else(|| {
                    template_param_bounds.get(*tpl_name).map(|bound| {
                        let bound = bound.substitute(&constant_subs);
                        if bound.references_any_name(template_params) {
                            bound.substitute(subs)
                        } else {
                            bound
                        }
                    })
                })
                .unwrap_or_else(PhpType::mixed)
        })
        .collect();
    let fallbacks = resolve_fallbacks_together(&unbound, fallbacks, subs);
    for (tpl_name, fallback) in unbound.into_iter().zip(fallbacks) {
        subs.insert(tpl_name.to_string(), fallback);
    }

    for (name, shape) in constant_subs {
        subs.entry(name).or_insert(shape);
    }
}

/// Resolve the fallbacks of a call's unbound templates against each other.
///
/// A bound can name another template (`@template U of SomeFoo<T>`), which
/// is filled with what the call bound that template to, or with that
/// template's own fallback when it is unbound too, so `U` falls back to
/// `SomeFoo<mixed>` rather than leaking `T`. A name still left after every
/// fallback has had a chance to fill it (a template whose bound names
/// itself, or two whose bounds name each other) becomes `mixed`.
fn resolve_fallbacks_together(
    unbound: &[&Atom],
    mut fallbacks: Vec<PhpType>,
    subs: &HashMap<String, PhpType>,
) -> Vec<PhpType> {
    let names: Vec<Atom> = unbound.iter().map(|name| **name).collect();
    if !fallbacks.iter().any(|f| f.references_any_name(&names)) {
        return fallbacks;
    }
    for _ in 0..names.len() {
        let mut changed = false;
        for i in 0..fallbacks.len() {
            if !fallbacks[i].references_any_name(&names) {
                continue;
            }
            let mut others: HashMap<String, PhpType> = subs.clone();
            others.extend(
                names
                    .iter()
                    .zip(&fallbacks)
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, (name, fallback))| (name.to_string(), fallback.clone())),
            );
            let resolved = fallbacks[i].substitute(&others);
            changed |= resolved != fallbacks[i];
            fallbacks[i] = resolved;
        }
        if !changed {
            break;
        }
    }
    let leftover: HashMap<String, PhpType> = names
        .iter()
        .map(|name| (name.to_string(), PhpType::mixed()))
        .collect();
    fallbacks
        .into_iter()
        .map(|f| {
            if f.references_any_name(&names) {
                f.substitute(&leftover)
            } else {
                f
            }
        })
        .collect()
}

/// Unbind every template an argument bound to a class its bound rules out.
///
/// `@template F of User` handed an `Article` cannot be `Article`: the call
/// is an error, and the template falls back to the bound it fails to
/// satisfy, which is what the call is declared to deal in (PHPStan does the
/// same).  Only a class judged against a class bound is decided here; a
/// class nobody can load, a bound that still names a template, or anything
/// but a class on either side keeps its binding.
fn drop_bindings_outside_bounds(
    subs: &mut HashMap<String, PhpType>,
    template_params: &[Atom],
    template_param_bounds: &AtomMap<PhpType>,
    ctx: &ResolutionCtx<'_>,
) {
    if template_param_bounds.is_empty() || subs.is_empty() {
        return;
    }
    let loaded_class_names = |ty: &PhpType| -> Option<Vec<Atom>> {
        let mut names = Vec::new();
        for member in ty.union_members() {
            let name = match member.kind() {
                TypeKind::Named(name) if !crate::php_type::is_keyword_type(name) => *name,
                TypeKind::Generic(g) if !crate::php_type::is_keyword_type(&g.name) => g.name,
                _ => return None,
            };
            if template_params.contains(&name) || (ctx.file.class_loader)(Fqn::new(&name)).is_none()
            {
                return None;
            }
            names.push(name);
        }
        Some(names)
    };
    for tpl_name in template_params {
        let Some(bound) = template_param_bounds.get(tpl_name) else {
            continue;
        };
        let Some(bound_to) = subs.get(tpl_name.as_str()) else {
            continue;
        };
        let (Some(bound_classes), Some(bound_to_classes)) =
            (loaded_class_names(bound), loaded_class_names(bound_to))
        else {
            continue;
        };
        let satisfies = bound_to_classes.iter().all(|sub| {
            bound_classes.iter().any(|sup| {
                crate::class_lookup::is_subtype_of_names(sub, sup, ctx.file.class_loader)
            })
        });
        if !satisfies {
            subs.remove(tpl_name.as_str());
        }
    }
}

/// `bindings` in the order they should be bound: those read off a
/// callable-typed parameter come after all the rest.
///
/// A callable argument's return type is inferred with its parameters
/// seeded from the templates the other arguments bound, and a template it
/// names in a parameter position only binds when nothing else did, so both
/// need every other argument bound first, whatever order the `@param` tags
/// are written in.
pub(crate) fn callable_bindings_last<'a>(
    bindings: &'a [(Atom, Atom)],
    params: &'a [ParameterInfo],
) -> impl Iterator<Item = &'a (Atom, Atom)> {
    let is_callable = move |binding: &&(Atom, Atom)| {
        params
            .iter()
            .find(|p| p.name == binding.1.as_str())
            .and_then(|p| p.type_hint.as_ref())
            .is_some_and(|h| h.callable_param_types().is_some())
    };
    bindings
        .iter()
        .filter(move |b| !is_callable(b))
        .chain(bindings.iter().filter(is_callable))
}

/// Bind a template parameter that a `@param Closure(T): void` hint names in
/// the callback's *parameter* list, reading the type off the closure
/// argument's own annotation at `position`.
///
/// The annotation is raw source text, so it carries the file's spelling of
/// the class rather than its FQCN (`Support\Pen` behind a `use App\Support;`).
/// A template bound from it is compared against types that arrived fully
/// qualified, so the spelling is canonicalised here.
///
/// A parameter position is contravariant: the closure accepting a
/// `Timeline` says nothing about the `Timeline<Percentage>` the call hands
/// it.  Callers therefore only bind from here when no other argument bound
/// the template (see [`callable_bindings_last`]).
pub(crate) fn bind_callable_param_template(
    arg_text: &str,
    position: usize,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    if let Some(param_type) =
        crate::completion::source::helpers::extract_closure_param_type_from_text(arg_text, position)
    {
        let qualified = ctx.written_names().resolve_type(&param_type);
        return Some(super::closure_returns::bind_closure_text_type(
            qualified, arg_text, ctx,
        ));
    }
    if crate::completion::source::helpers::is_closure_like_text(arg_text.trim()) {
        return None;
    }
    // A callable held in a variable says what it takes in its own type. A
    // parameter typed by one of its own templates (`Closure<T>(T): T`)
    // takes whatever it is handed, which says nothing about the callee's.
    let arg_type = Backend::resolve_arg_text_to_type(arg_text, ctx)?;
    let TypeKind::Callable(callable) = arg_type.kind() else {
        return None;
    };
    let param_type = &callable.params.get(position)?.type_hint;
    let own: Vec<Atom> = callable.templates.iter().map(|t| t.name).collect();
    (!param_type.references_any_name(&own)).then(|| param_type.clone())
}

/// Bind the template a `@param callable(...): …` hint names in its return
/// type, from the closure argument written at the call site.
///
/// A closure's return type is what its body produces, narrowed by what it
/// declares (PHPStan's `intersectButNotNever`).  `fn (Timeline $t): Timeline
/// => $t` handed a `Timeline<Percentage>` returns `Timeline<Percentage>`,
/// and `fn ($c): array => arrStr($c)` returns the `array<int, string>` that
/// `arrStr()` declares.  The body is resolved with each closure parameter
/// seeded from the hint's own parameter types wherever the templates they
/// name are already in `bound`, so an untyped `fn ($t) => $t` receives what
/// the call hands it.  An annotation the body cannot narrow (a scalar, or a
/// body that resolves to something unrelated) stands as written, and an
/// unannotated closure falls back to its generator yields.
///
/// The template is rarely the whole return type: `array<TKey, TValue>`,
/// `list<TValue>`, and Laravel's `Collection<TKey, TValue>|array<TKey,
/// TValue>` each name it at a position inside a larger shape.  The inferred
/// type is matched against that shape so each template binds to its own
/// part rather than to the whole return type.
///
/// `bindings` is the callee's full template binding list, which is how an
/// unbound template in the hint's parameter types is told apart from a
/// class name.
pub(crate) fn bind_callable_return_template(
    arg_text: &str,
    param_hint: Option<&PhpType>,
    tpl_name: &str,
    bound: &HashMap<String, PhpType>,
    bindings: &[(Atom, Atom)],
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let declared_ret = param_hint.and_then(|h| h.callable_return_type());
    let ret_type = if crate::completion::source::helpers::is_closure_like_text(arg_text.trim()) {
        let seeds = callable_param_seeds(param_hint, bound, bindings);
        let ret = Backend::infer_closure_return_type_seeded(arg_text, &seeds, ctx)?;
        let ret =
            settle_lengthened_feedback(ret, arg_text, param_hint, tpl_name, bound, bindings, ctx);
        feedback_widened(ret, param_hint, tpl_name, bound)
    } else if let Some(ret) = named_callable_invocation(arg_text, param_hint, bound, bindings, ctx)
    {
        ret
    } else {
        // A callable held in a variable or returned by a call has no body
        // to read, but its own type (`callable(callable(): int): string`)
        // still says what it returns, and an array callable or callable
        // string returns what the method or function it names does.
        // A string literal is read as written: the general resolver widens
        // it to `string`, which no longer names anything.
        let arg_type = super::return_types::literal_arg_type(arg_text.trim())
            .or_else(|| Backend::resolve_arg_text_to_type(arg_text, ctx))?;
        if let TypeKind::Callable(callable) = arg_type.kind()
            && !callable.templates.is_empty()
        {
            generic_callable_arg_return(callable, param_hint, bound, bindings)?
        } else if let Some(ret) = arg_type.callable_return_type() {
            ret.clone()
        } else {
            // What the hint promises the callable decides the templates of
            // the function or method it names.
            callable_param_seeds(param_hint, bound, bindings)
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .filter(|seeds| !seeds.is_empty())
                .and_then(|seeds| Backend::infer_callable_value_return_type(&arg_type, &seeds, ctx))
                .or_else(|| super::array_callable_return_type(&arg_type, ctx))
                .or_else(|| super::string_callable_return_type(&arg_type, ctx))
                // A bare `callable` or `Closure` may return anything.
                .or_else(|| {
                    matches!(arg_type.kind(), TypeKind::Named(name)
                    if name.eq_ignore_ascii_case("callable")
                        || name.trim_start_matches('\\').eq_ignore_ascii_case("Closure"))
                    .then(PhpType::mixed)
                })?
        }
    };
    // A `null` the declared return takes in its own right (`Closure(): ?T`)
    // says nothing about `T`.
    if ret_type.is_null()
        && declared_ret.is_some_and(|declared| {
            matches!(declared.kind(), TypeKind::Nullable(_))
                || declared.union_members().iter().any(|m| m.is_null())
        })
    {
        return None;
    }
    let Some(declared) = declared_ret else {
        return Some(ret_type);
    };
    if let Some(bound) = unify_template(declared, &ret_type, tpl_name) {
        return Some(bound);
    }
    // Only a return declared as the template itself is the whole value;
    // one that wraps it (`Collection<TKey, TValue>`) handed a return the
    // wrapper's arguments cannot be read off (a bare `Collection`) binds
    // nothing, rather than the whole return at every position.
    declared
        .union_members()
        .iter()
        .any(|m| m.is_named(tpl_name))
        .then_some(ret_type)
}

/// What a callable argument with templates of its own (`Closure<U>(U):
/// list<U>`) returns when the callee calls it: each of them is decided by
/// what `param_hint` promises to hand it, with the callee's bound templates
/// substituted in.
///
/// `None` when the return still names one of the argument's templates
/// because the callee promises nothing concrete for it (only a template of
/// its own signature, as `Closure<T>(T): R` does): what the argument
/// returns then is not known, and the name only means something inside the
/// argument's signature.
fn generic_callable_arg_return(
    callable: &CallableType,
    param_hint: Option<&PhpType>,
    bound: &HashMap<String, PhpType>,
    bindings: &[(Atom, Atom)],
) -> Option<PhpType> {
    let instantiated = instantiate_callable_arg(callable, param_hint, bound, bindings);
    let ret = instantiated.return_type?;
    let left: Vec<Atom> = instantiated.templates.iter().map(|t| t.name).collect();
    (!ret.references_any_name(&left)).then_some(ret)
}

/// What the function or method a callable argument names (`array_values(...)`,
/// `'array_values'`, `[Foo::class, 'make']`) returns when called with what
/// the callable hint promises its parameters, so the callee's own templates
/// and conditional return are decided by those values rather than left open.
///
/// `None` when the argument names no callable, or a parameter the hint
/// promises still names an unbound template.
fn named_callable_invocation(
    arg_text: &str,
    param_hint: Option<&PhpType>,
    bound: &HashMap<String, PhpType>,
    bindings: &[(Atom, Atom)],
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let seeds: Vec<PhpType> = callable_param_seeds(param_hint, bound, bindings)
        .into_iter()
        .collect::<Option<_>>()?;
    if seeds.is_empty() {
        return None;
    }
    let invocation = crate::type_engine::variable::array_func_rules::callable_invocation_arrow(
        arg_text,
        seeds.len(),
    )?;
    Backend::infer_callable_invocation_type(&invocation, &seeds, ctx)
}

/// A closure's return, widened to its base types when it feeds the template
/// its own parameter receives and lies outside what that template is bound
/// to so far.
///
/// `callable(T): T` handed `[1, 2, 3]` and `fn ($x) => $x * 2` makes `T`
/// at least `1|2|3`, so `$x` may be any of those, so `T` takes `2|4|6` as
/// well, so `$x` may be `4` or `6`, and so on without end: the only type
/// the cycle settles on is `int`. A return already inside the binding
/// (`fn ($x) => $x`) has settled, and keeps its literals.
fn feedback_widened(
    ret: PhpType,
    param_hint: Option<&PhpType>,
    tpl_name: &str,
    bound: &HashMap<String, PhpType>,
) -> PhpType {
    let Some(current) = bound.get(tpl_name) else {
        return ret;
    };
    if receives_template(param_hint, tpl_name) && !ret.is_subtype_of(current) {
        ret.widen_scalar_literals()
    } else {
        ret
    }
}

/// Whether the callable `param_hint` describes takes the template
/// `tpl_name` in one of its own parameters, so what it returns for the
/// template feeds back into what it is handed.
fn receives_template(param_hint: Option<&PhpType>, tpl_name: &str) -> bool {
    param_hint
        .and_then(|h| h.callable_param_types())
        .is_some_and(|params| {
            params.iter().any(|p| {
                crate::type_engine::variable::rhs_resolution::type_contains_name(
                    &p.type_hint,
                    tpl_name,
                )
            })
        })
}

/// A closure's return `ret`, settled against the template its own
/// parameter receives when the return lengthens a shape that template is
/// bound to.
///
/// `callable(TCarry, T): TCarry` handed `[]` and `fn ($c, $x) => [...$c,
/// $x]` binds `TCarry` to `array{}`, then to `array{int}` as well, then to
/// a list one entry longer on every round, without end. The closure is
/// read once more with what the template holds after the first round: a
/// return that lengthens the shape again becomes the array it describes,
/// as a loop doing the same widens it, and one that does not (`fn ($c, $x)
/// => [$x, $x]`) has settled.
fn settle_lengthened_feedback(
    ret: PhpType,
    arg_text: &str,
    param_hint: Option<&PhpType>,
    tpl_name: &str,
    bound: &HashMap<String, PhpType>,
    bindings: &[(Atom, Atom)],
    ctx: &ResolutionCtx<'_>,
) -> PhpType {
    let Some(current) = bound.get(tpl_name) else {
        return ret;
    };
    if !receives_template(param_hint, tpl_name) || ret.widen_lengthened_shape(&[current]).is_none()
    {
        return ret;
    }
    let mut grown = bound.clone();
    grown.insert(
        tpl_name.to_string(),
        PhpType::union(vec![current.clone(), ret.clone()]),
    );
    let seeds = callable_param_seeds(param_hint, &grown, bindings);
    let Some(next) = Backend::infer_closure_return_type_seeded(arg_text, &seeds, ctx) else {
        return ret;
    };
    match next.widen_lengthened_shape(&[current, &ret]) {
        Some(widened) => PhpType::union(vec![ret, widened]),
        None => PhpType::union(vec![ret, next]),
    }
}

/// The types a callable hint promises each of its parameters, with the
/// callee's already-bound templates substituted in.
///
/// A position whose hint still names an unbound template has nothing
/// concrete to promise and is left `None`.
fn callable_param_seeds(
    param_hint: Option<&PhpType>,
    bound: &HashMap<String, PhpType>,
    bindings: &[(Atom, Atom)],
) -> Vec<Option<PhpType>> {
    let Some(params) = param_hint.and_then(|h| h.callable_param_types()) else {
        return Vec::new();
    };
    params
        .iter()
        .map(|p| {
            let names_unbound = bindings.iter().any(|(t, _)| {
                !bound.contains_key(t.as_str())
                    && crate::type_engine::variable::rhs_resolution::type_contains_name(
                        &p.type_hint,
                        t,
                    )
            });
            (!names_unbound).then(|| p.type_hint.substitute(bound))
        })
        .collect()
}

/// Bind a template parameter by walking a parameter hint and an argument
/// type together.
///
/// Returns the argument's subtree at whichever position `tpl_name` occupies
/// in `param_hint`.  For `@param array<string, array<string, T>> $in` and an
/// argument typed `array<string, array<string, Leaf>>`, that is `Leaf` —
/// where positional extraction, which unwraps a single level, would bind the
/// whole inner array.
///
/// A union hint offers several shapes and the argument picks one: for
/// `@param iterable<array-key, T>|T $value` (Laravel's `Collection::wrap()`)
/// an `array<string>` argument binds `T` to `string` through the iterable
/// alternative, while a `string` argument binds `T` to `string` through the
/// bare one.  The bare alternative matches anything, so it is only used when
/// no other alternative fits.
///
/// An argument that is a union the hint's shape cannot take whole (the
/// `TypeInterface<int>|TypeInterface<string>` values of an array literal
/// against `TypeInterface<T>`) binds the template from each alternative, and
/// the bindings union.
///
/// Returns `None` when the hint does not name the template, or when the two
/// shapes disagree, leaving the caller's positional extraction to run.
pub(super) fn unify_template(
    param_hint: &PhpType,
    arg_type: &PhpType,
    tpl_name: &str,
) -> Option<PhpType> {
    if let Some(unified) = unify_template_shape(param_hint, arg_type, tpl_name) {
        return Some(unified);
    }
    let TypeKind::Union(arg_members) = arg_type.kind() else {
        return None;
    };
    let bound: Vec<PhpType> = arg_members
        .iter()
        .filter_map(|member| unify_template(param_hint, member, tpl_name))
        .collect();
    (!bound.is_empty()).then(|| PhpType::union(bound))
}

/// The signature `callable` has for one call handed `args` by position:
/// each of its own templates (`Closure<T>(T): T`) bound to what the
/// arguments passed for the parameters naming it, or to its bound when
/// none does.  A callable without templates comes back as it is.
pub(crate) fn instantiate_callable_templates(callable: &CallableType, args: &[PhpType]) -> PhpType {
    if callable.templates.is_empty() {
        return PhpType::callable_type(callable.clone());
    }
    let args: Vec<Option<&PhpType>> = args.iter().map(Some).collect();
    let mut subs = bind_callable_templates(callable, &args);
    for template in &callable.templates {
        subs.entry(template.name.to_string())
            .or_insert_with(|| template.bound.clone().unwrap_or_else(PhpType::mixed));
    }
    substituted_callable(callable, &subs, Vec::new())
}

/// A function's or method's `@template` parameters as a callable's own.
pub(crate) fn callable_templates(
    params: &[Atom],
    bounds: &AtomMap<PhpType>,
) -> Vec<crate::php_type::CallableTemplate> {
    params
        .iter()
        .map(|name| crate::php_type::CallableTemplate {
            name: *name,
            bound: bounds.get(name).cloned(),
        })
        .collect()
}

/// What each of `templates` reads as inside the signature that declares
/// it: the template marker, carrying its bound.
pub(crate) fn callable_template_markers(
    templates: &[crate::php_type::CallableTemplate],
) -> HashMap<String, PhpType> {
    templates
        .iter()
        .map(|t| {
            (
                t.name.to_string(),
                PhpType::template_param(t.name, t.bound.clone().unwrap_or_else(PhpType::mixed)),
            )
        })
        .collect()
}

/// The closure `f(...)` makes of `func`, a function that declares
/// templates: its signature, with those templates as the closure's own
/// (`Closure<V>(V): V` for an identity function).
pub(crate) fn generic_function_closure(func: &FunctionInfo) -> PhpType {
    let templates = callable_templates(&func.template_params, &func.template_param_bounds);
    let markers = callable_template_markers(&templates);
    PhpType::callable_type(CallableType {
        kind: crate::atom::atom("Closure"),
        params: func
            .parameters
            .iter()
            .map(|p| {
                let param = CallableParam::from(p);
                CallableParam {
                    type_hint: param.type_hint.substitute(&markers),
                    ..param
                }
            })
            .collect(),
        return_type: func.return_type.as_ref().map(|r| r.substitute(&markers)),
        templates,
        binding: Default::default(),
    })
}

/// A callable argument with templates of its own, instantiated for the
/// parameter `param_hint` it is handed to: each of its templates is bound
/// from what the hint promises the parameter naming it, with the callee's
/// bound templates (`bound`) substituted in.
///
/// A template the hint promises nothing concrete for (a position naming
/// a template of the callee's no argument has bound yet, or one of the
/// hint's own, as `Closure<T>(T): R` does) is still the argument's, so it
/// stays declared on the result; its name means nothing outside it.
pub(crate) fn instantiate_callable_arg(
    callable: &CallableType,
    param_hint: Option<&PhpType>,
    bound: &HashMap<String, PhpType>,
    bindings: &[(Atom, Atom)],
) -> CallableType {
    let hint_own: Vec<Atom> = match param_hint.map(PhpType::kind) {
        Some(TypeKind::Callable(hint)) => hint.templates.iter().map(|t| t.name).collect(),
        _ => Vec::new(),
    };
    let seeds: Vec<Option<PhpType>> = callable_param_seeds(param_hint, bound, bindings)
        .into_iter()
        .map(|seed| seed.filter(|seed| !seed.references_any_name(&hint_own)))
        .collect();
    let seeds: Vec<Option<&PhpType>> = seeds.iter().map(Option::as_ref).collect();
    let subs = bind_callable_templates(callable, &seeds);
    if subs.is_empty() {
        return callable.clone();
    }
    let left = callable
        .templates
        .iter()
        .filter(|t| !subs.contains_key(t.name.as_str()))
        .cloned()
        .collect();
    match substituted_callable(callable, &subs, left).kind() {
        TypeKind::Callable(instantiated) => (**instantiated).clone(),
        _ => callable.clone(),
    }
}

/// What `args` (by position, `None` where nothing is known) bind each of
/// `callable`'s own templates to, for those any of them binds.
fn bind_callable_templates(
    callable: &CallableType,
    args: &[Option<&PhpType>],
) -> HashMap<String, PhpType> {
    // Inside the signature each template is a marker that reads as its
    // bound, so the hints are unified against the bare names instead.
    let bare: HashMap<String, PhpType> = callable
        .templates
        .iter()
        .map(|t| (t.name.to_string(), PhpType::named(t.name)))
        .collect();
    let hints: Vec<PhpType> = callable
        .params
        .iter()
        .map(|p| p.type_hint.substitute(&bare))
        .collect();
    let variadic_tail = callable.params.last().is_some_and(|p| p.variadic);

    let mut subs: HashMap<String, PhpType> = HashMap::with_capacity(callable.templates.len());
    for template in &callable.templates {
        let mut bound: Vec<PhpType> = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            let hint = match hints.get(i) {
                Some(hint) => hint,
                None if variadic_tail => &hints[hints.len() - 1],
                None => break,
            };
            if let Some(arg) = arg
                && let Some(value) = unify_template(hint, arg, &template.name)
            {
                bound.push(value);
            }
        }
        if !bound.is_empty() {
            subs.insert(template.name.to_string(), PhpType::union(bound));
        }
    }
    subs
}

/// `callable` with `subs` applied to its signature, declaring `templates`.
fn substituted_callable(
    callable: &CallableType,
    subs: &HashMap<String, PhpType>,
    templates: Vec<crate::php_type::CallableTemplate>,
) -> PhpType {
    PhpType::callable_type(CallableType {
        kind: callable.kind,
        params: callable
            .params
            .iter()
            .map(|p| CallableParam {
                type_hint: p.type_hint.substitute(subs),
                out_type: p.out_type.as_ref().map(|out| out.substitute(subs)),
                ..p.clone()
            })
            .collect(),
        return_type: callable.return_type.as_ref().map(|r| r.substitute(subs)),
        templates,
        binding: callable.binding,
    })
}

/// `generalized`, the container a keyed shape describes, with the shape's
/// own keys as its key type: a template bound to the keys of
/// `array{foo: 1, bar: 2}` is `'foo'|'bar'`, as one bound to its values
/// is `1|2`.
pub(super) fn with_literal_shape_keys(shape: &PhpType, generalized: PhpType) -> PhpType {
    let TypeKind::ArrayShape(entries, _) = shape.kind() else {
        return generalized;
    };
    let TypeKind::Generic(generic) = generalized.kind() else {
        return generalized;
    };
    if generic.args.len() != 2 {
        return generalized;
    }
    let Some(keys) = crate::php_type::runtime_shape_keys(entries) else {
        return generalized;
    };
    let mut literals: Vec<PhpType> = Vec::with_capacity(keys.len());
    for key in &keys {
        let ty = crate::php_type::shape_key_type(key);
        if !literals.contains(&ty) {
            literals.push(ty);
        }
    }
    PhpType::generic_array(PhpType::union(literals), generic.args[1].clone())
}

fn unify_template_shape(
    param_hint: &PhpType,
    arg_type: &PhpType,
    tpl_name: &str,
) -> Option<PhpType> {
    match param_hint.kind() {
        TypeKind::Named(name) if &**name == tpl_name => Some(arg_type.clone()),
        TypeKind::Union(members) => {
            let mut has_bare = false;
            for member in members {
                if member.is_null() {
                    continue;
                }
                if member.is_named(tpl_name) {
                    has_bare = true;
                    continue;
                }
                if let Some(unified) = unify_template(member, arg_type, tpl_name) {
                    return Some(unified);
                }
            }
            has_bare.then(|| bare_template_remainder(members, arg_type, tpl_name))
        }
        TypeKind::Generic(hint) => {
            // A shape spells its entries out one by one; against a container
            // hint it stands for the container it describes, whose key and
            // value are what its entries have in common.
            let generalized;
            let arg_type = if !arg_type.is_empty_array_shape()
                && crate::type_engine::variable::rhs_resolution::is_array_like_wrapper(&hint.name)
            {
                generalized = with_literal_shape_keys(arg_type, arg_type.generalized_array());
                &generalized
            } else {
                arg_type
            };
            if let TypeKind::Generic(arg) = arg_type.kind()
                && arg.args.len() == hint.args.len()
            {
                return hint
                    .args
                    .iter()
                    .zip(arg.args.iter())
                    .find_map(|(h, a)| unify_template(h, a, tpl_name));
            }
            // Two container types whose arguments don't line up positionally
            // (`iterable<TKey, TValue>` against `list<string>`) still line up
            // key-to-key and value-to-value.
            if !crate::type_engine::variable::rhs_resolution::is_array_like_wrapper(&hint.name) {
                return None;
            }
            // An empty array has no key or value for the template to be.
            if arg_type.is_empty_array_shape() && names_template_directly(param_hint, tpl_name) {
                return Some(PhpType::open_never());
            }
            let key_match = (hint.args.len() >= 2)
                .then(|| arg_type.extract_key_type(false))
                .flatten()
                .and_then(|k| unify_template(&hint.args[0], k, tpl_name));
            key_match.or_else(|| {
                let value_hint = hint.args.last()?;
                // An untyped `array` still says "the argument is a container",
                // its elements are just unknown — `mixed`.  Without this the
                // hint does not match at all and a bare `T` alternative in a
                // union hint binds the array itself as the element type.
                let mixed = PhpType::mixed();
                let value = match arg_type.extract_value_type(false) {
                    Some(v) => v,
                    None if arg_type.is_bare_array() => &mixed,
                    None => return None,
                };
                unify_template(value_hint, value, tpl_name)
            })
        }
        TypeKind::Array(inner) => match arg_type.kind() {
            TypeKind::Array(arg_inner) => unify_template(inner, arg_inner, tpl_name),
            // `T[]` against `array<K, V>` / `list<V>`: the value type lines up.
            _ => arg_type
                .extract_value_type(false)
                .and_then(|v| unify_template(inner, v, tpl_name)),
        },
        // `array{k: T}` against a shape: `T` is what the argument holds under
        // the same key.
        TypeKind::ArrayShape(entries, _) => {
            let mut position = 0usize;
            entries.iter().find_map(|entry| {
                let value = match &entry.key {
                    Some(key) => arg_type.shape_value_type(key),
                    None => {
                        position += 1;
                        arg_type.shape_value_type(&(position - 1).to_string())
                    }
                }?;
                unify_template(&entry.value_type, value, tpl_name)
            })
        }
        TypeKind::Nullable(inner) => unify_template(inner, arg_type.unwrap_nullable(), tpl_name),
        // `class-string<T>` against the class a class-string names, or the
        // one a literal spells (what `Foo::class` is once it sits in an
        // array).
        TypeKind::ClassString(Some(inner)) => {
            let class = match arg_type.kind() {
                TypeKind::ClassString(Some(class)) => class.clone(),
                _ => {
                    let name = arg_type.as_literal()?.string_content()?;
                    let name = name.trim_start_matches('\\');
                    if name.is_empty() {
                        return None;
                    }
                    PhpType::named(crate::atom::atom(name))
                }
            };
            unify_template(inner, &class, tpl_name)
        }
        // `Closure(): T` against `Closure(): Foo`: what the argument returns,
        // else what it takes at the parameter the hint names `T` in.
        // A union of callables binds from each of them, below.
        //
        // The callable is nested in a larger hint here (the value type of
        // `iterable<Tk, (Closure(): Tv)>`), so what it returns ends up held
        // as a value, and a `void` closure's value is `null`.
        TypeKind::Callable(hint) => {
            let TypeKind::Callable(arg) = arg_type.kind() else {
                return None;
            };
            let null;
            let arg_return = match arg.return_type.as_ref() {
                Some(ret) if ret.is_void() => {
                    null = PhpType::null();
                    Some(&null)
                }
                ret => ret,
            };
            if let Some(unified) = hint
                .return_type
                .as_ref()
                .zip(arg_return)
                .and_then(|(h, a)| unify_template(h, a, tpl_name))
            {
                return Some(unified);
            }
            hint.params
                .iter()
                .zip(&arg.params)
                .find_map(|(h, a)| unify_template(&h.type_hint, &a.type_hint, tpl_name))
        }
        _ => None,
    }
}

/// What a bare `T` alternative of a union hint binds to: the part of the
/// argument the hint's other alternatives don't already account for.
///
/// For `@param Tvalue|string|null` and a `string|float|bool|null` argument
/// that is `float|bool`, so the return type's `Tvalue` does not bring the
/// `null` back.  When the other alternatives cover the whole argument, the
/// argument itself is the binding.
fn bare_template_remainder(
    hint_members: &[PhpType],
    arg_type: &PhpType,
    tpl_name: &str,
) -> PhpType {
    let others: Vec<&PhpType> = hint_members
        .iter()
        .filter(|m| !crate::type_engine::variable::rhs_resolution::type_contains_name(m, tpl_name))
        .collect();
    if others.is_empty() {
        return arg_type.clone();
    }
    // `?Foo` is `Foo|null`, so a `T|null` hint leaves `T` the `Foo`.
    let null;
    let arg_members = match arg_type.kind() {
        TypeKind::Nullable(inner) => {
            null = PhpType::null();
            vec![inner, &null]
        }
        _ => arg_type.union_members(),
    };
    let remainder: Vec<PhpType> = arg_members
        .iter()
        .filter(|a| !others.iter().any(|o| a.is_subtype_of(o)))
        .map(|a| (*a).clone())
        .collect();
    if remainder.is_empty() || remainder.len() == arg_members.len() {
        arg_type.clone()
    } else {
        PhpType::union(remainder)
    }
}

/// How many arguments the `wrapper_name<…>` in a parameter hint takes, or 1
/// when the hint holds no such generic.
///
/// The wrapper can sit inside a union (`ArrayIterator`'s constructor takes
/// `array<TKey, TValue>|object`), and reading the arity off the union
/// itself would count one argument and bind the key template to the value
/// type.
pub(super) fn wrapper_arity(param_hint: Option<&PhpType>, wrapper_name: &str) -> usize {
    let wrapper_short = crate::util::short_name(wrapper_name);
    let find = |ty: &PhpType| -> Option<usize> {
        let members: &[PhpType] = match ty.kind() {
            TypeKind::Union(members) => members,
            _ => std::slice::from_ref(ty),
        };
        members
            .iter()
            .find_map(|m| match m.unwrap_nullable().kind() {
                TypeKind::Generic(g)
                    if crate::util::short_name(&g.name).eq_ignore_ascii_case(wrapper_short) =>
                {
                    Some(g.args.len())
                }
                _ => None,
            })
    };
    match param_hint {
        Some(hint) => find(hint).unwrap_or(match hint.kind() {
            TypeKind::Generic(g) => g.args.len(),
            _ => 1,
        }),
        None => 1,
    }
}

/// Whether a generic hint names `tpl_name` as one of its own arguments.
///
/// The flat case (`array<TKey, TValue>`) is the positional extractor's
/// business — it knows the key/value arity quirks — so structural
/// unification stays out of its way.
pub(super) fn names_template_directly(hint: &PhpType, tpl_name: &str) -> bool {
    matches!(hint.kind(), TypeKind::Generic(g)
        if g.args.iter().any(|a| matches!(a.kind(), TypeKind::Named(n) if &**n == tpl_name)))
}

/// Generalize a literal bound to a template of an object type.
///
/// An object outlives the call that shaped it, so `new Box(42)` is a
/// `Box<int>` that can hold any int later rather than a `Box<42>`, the way
/// PHPStan generalizes it; a `@phpstan-self-out self<T>` result is the same
/// kind of type. A bound that is itself a scalar (`@template T of 'a'|'b'`,
/// `of int`) says the literal is the point, except `array-key`, which only
/// says the value can index an array.
pub(crate) fn generalize_object_template_arg(ty: &PhpType, bound: Option<&PhpType>) -> PhpType {
    let keeps_literals = bound.is_some_and(|bound| {
        !bound.is_array_key()
            && bound.union_members().iter().all(|member| {
                member.is_string_subtype()
                    || member.is_int_subtype()
                    || member.is_float_subtype()
                    || member.is_bool()
                    || member.is_true()
                    || member.is_false()
                    || matches!(member.kind(), TypeKind::Named(n)
                        if n.eq_ignore_ascii_case("scalar") || n.eq_ignore_ascii_case("numeric"))
            })
    });
    if keeps_literals {
        ty.clone()
    } else {
        ty.widen_scalar_literals()
    }
}

/// Substitute a call's template bindings into the callee's declared
/// return type.
///
/// Where one of the callee's own templates (`call_templates`, not the
/// class templates a receiver supplies) lands inside an object's type
/// arguments, a literal the call bound it to is generalized the way
/// `new Foo(1)` generalizes it (see [`generalize_object_template_arg`]):
/// `@return Foo<T>` handed `1` is a `Foo<int>`. Everywhere else the
/// literal stays, so `@return T[]` handed `1` is still `array<1>`. A
/// function or method template has no variance of its own to keep the
/// literal by.
pub(crate) fn substitute_call_return(
    ret: &PhpType,
    subs: &HashMap<String, PhpType>,
    call_templates: &[Atom],
    bounds: &AtomMap<PhpType>,
) -> PhpType {
    let generalized: Vec<(&Atom, PhpType)> = call_templates
        .iter()
        .filter_map(|name| {
            let ty = subs.get(name.as_str())?;
            let general = generalize_object_template_arg(ty, bounds.get(name));
            (general != *ty).then_some((name, general))
        })
        .collect();
    if generalized.is_empty() {
        return ret.substitute(subs);
    }
    let renames: HashMap<String, PhpType> = generalized
        .iter()
        .map(|(name, _)| {
            (
                name.to_string(),
                PhpType::named(crate::atom::atom(&object_position_name(name))),
            )
        })
        .collect();
    let marked = rename_in_object_args(ret, &renames);
    if marked == *ret {
        return ret.substitute(subs);
    }
    let mut all = subs.clone();
    all.extend(
        generalized
            .into_iter()
            .map(|(name, general)| (object_position_name(name), general)),
    );
    marked.substitute(&all)
}

/// The name a call template is renamed to where it sits in an object's
/// type arguments, so one substitution can give it its generalized binding
/// there and its literal one elsewhere. No type name can contain `\0`.
fn object_position_name(name: &str) -> String {
    format!("{name}\0")
}

/// Rename the templates in `renames` wherever they occur inside the type
/// arguments of an object type (`Foo<T>`, `static<T>`), leaving arrays,
/// lists and other built-in generics alone outside of one.
fn rename_in_object_args(ty: &PhpType, renames: &HashMap<String, PhpType>) -> PhpType {
    match ty.raw_kind() {
        TypeKind::Generic(g)
            if !ty.is_int_mask()
                && !g.name.contains('-')
                && !crate::php_type::is_builtin_non_class_type(&g.name)
                && !crate::php_type::is_array_like_name(&g.name) =>
        {
            ty.substitute(renames)
        }
        _ => ty.map_children(&|child| rename_in_object_args(child, renames)),
    }
}

#[cfg(test)]
mod class_template_sub_tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::{build_call_template_subs, template_values_name_own_templates};
    use crate::atom::atom;
    use crate::class_lookup::Fqn;
    use crate::php_type::PhpType;
    use crate::type_engine::resolver::{FileCtx, ResolutionCtx};
    use crate::types::ClassInfo;

    #[test]
    fn unresolved_self_like_receivers_do_not_apply_class_defaults() {
        let owner = ClassInfo {
            name: atom("PendingRequest"),
            template_params: vec![atom("TAsync")],
            template_param_defaults: [(atom("TAsync"), PhpType::parse("false"))]
                .into_iter()
                .collect(),
            ..ClassInfo::default()
        };
        let classes = Vec::new();
        let class_loader = |_: Fqn<'_>| -> Option<Arc<ClassInfo>> { None };
        let ctx = ResolutionCtx::new(
            FileCtx::new(
                "",
                &classes,
                &class_loader,
                crate::test_fixtures::fqn_source_loader(&class_loader),
            ),
            None,
            0,
        );

        assert!(
            build_call_template_subs(
                &owner,
                "send",
                &[],
                Some(&PhpType::parse("static")),
                None,
                &ctx,
            )
            .is_empty()
        );
        assert!(
            build_call_template_subs(
                &owner,
                "send",
                &[],
                Some(&PhpType::parse("PendingRequest<static>")),
                None,
                &ctx,
            )
            .is_empty()
        );
    }

    #[test]
    fn values_naming_the_owners_templates_are_told_from_ones_that_stand_for_them() {
        let owner = ClassInfo {
            name: atom("Pair"),
            template_params: vec![atom("T"), atom("U")],
            template_param_defaults: [(atom("U"), PhpType::parse("T"))].into_iter().collect(),
            ..ClassInfo::default()
        };
        let values = |pairs: &[(&str, PhpType)]| -> HashMap<String, PhpType> {
            pairs
                .iter()
                .map(|(name, ty)| (name.to_string(), ty.clone()))
                .collect()
        };
        let object = PhpType::parse("object");

        for (subs, names_own, why) in [
            (values(&[]), false, "no values"),
            (
                values(&[("T", PhpType::parse("int")), ("U", PhpType::parse("User"))]),
                false,
                "arguments naming no template",
            ),
            (
                values(&[("T", PhpType::parse("T")), ("U", PhpType::parse("U"))]),
                false,
                "each template standing for itself",
            ),
            (
                values(&[("T", PhpType::template_param(atom("T"), object.clone()))]),
                false,
                "a template standing for itself, known by its bound",
            ),
            (
                values(&[("T", PhpType::parse("int")), ("U", PhpType::parse("T"))]),
                false,
                "a template left at the default that names another",
            ),
            (
                values(&[("T", PhpType::parse("U")), ("U", PhpType::parse("int"))]),
                true,
                "one template handed another",
            ),
            (
                values(&[("T", PhpType::parse("list<T>"))]),
                true,
                "a template handed a type built from itself",
            ),
            (
                values(&[("T", PhpType::template_param(atom("U"), object.clone()))]),
                true,
                "one template handed another, known by its bound",
            ),
            (
                values(&[("V", PhpType::parse("T"))]),
                false,
                "a method's own template handed one of the owner's",
            ),
        ] {
            assert_eq!(
                template_values_name_own_templates(&owner, &subs),
                names_own,
                "{why}"
            );
        }
    }
}
