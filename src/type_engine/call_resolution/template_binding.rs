//! Binding a callee's `@template` parameters from the arguments written at
//! a call site.
//!
//! Functions, methods, and constructors all bind the same way: each
//! `@param` that names a template is matched against the argument PHP
//! routes to it, and what the argument resolves to is read off at the
//! position the hint names the template. What differs is only what
//! happens afterwards (filling in the templates nothing bound, or
//! generalizing a class template's literals), which the entry points
//! here and their callers take care of.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use crate::Backend;
use crate::atom::{Atom, AtomMap, atom};
use crate::class_lookup::Fqn;
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::resolver::ResolutionCtx;
use crate::type_engine::variable::rhs_resolution::{
    ArgWalkerTypes, TemplateBindingMode, array_element_binding, bound_binding_hint,
    candidate_binding_modes, class_string_generic_binding, class_string_inner_binding,
    classify_template_binding, extract_array_position, insert_or_union, is_array_like_wrapper,
    resolve_arg_call_raw_type, resolve_arg_iterable_raw_type, resolve_array_literal_generic,
};
use crate::types::{ClassInfo, FunctionInfo, MethodInfo, ParameterInfo};

use super::arg_text_types::{array_literal_element_type, array_literal_shape_type};
use super::constant_operands::type_operator_bound_literal;
use super::return_types::{literal_arg_type, split_top_level_ternary};
use super::template_subs::{
    bind_callable_param_template, bind_callable_return_template, callable_bindings_last,
    generalize_object_template_arg, names_template_directly, unify_template,
    with_literal_shape_keys, wrapper_arity,
};

/// The parts of a callee's signature its templates bind through.
pub(crate) struct TemplateCallee<'a> {
    pub parameters: &'a [ParameterInfo],
    /// `(template, parameter)` pairs, one per `@param` naming a template.
    pub template_bindings: &'a [(Atom, Atom)],
    /// The bounds of the templates the parameters name.  For a
    /// constructor these are the class's, which is where a class
    /// template's `of …` lives.
    pub template_param_bounds: &'a AtomMap<PhpType>,
    /// The namespace the parameters' defaults were written in, which an
    /// unqualified constant in one is looked up in before the global
    /// namespace.
    pub namespace: Option<&'a str>,
    /// The class that declares a method callee, which `self` and `static`
    /// in its parameter hints name: `@param self<To> $other` binds `To`
    /// from an argument of that class exactly as `@param Option<To>` would.
    pub self_class: Option<&'a str>,
    /// The type of the object a method callee is called on, which a
    /// callable parameter hint hands its callback for `$this` or `static`:
    /// `callable($this): T` passes a `Query<User>` receiver as such, not
    /// as a bare `Query`.
    pub this_type: Option<&'a PhpType>,
}

impl<'a> TemplateCallee<'a> {
    /// The signature of the standalone function `func`.
    pub(crate) fn of_function(func: &'a FunctionInfo) -> Self {
        Self {
            parameters: &func.parameters,
            template_bindings: &func.template_bindings,
            template_param_bounds: &func.template_param_bounds,
            namespace: func.namespace.as_deref(),
            self_class: None,
            this_type: None,
        }
    }

    /// The signature of `method`.
    pub(crate) fn of_method(method: &'a MethodInfo) -> Self {
        Self {
            parameters: &method.parameters,
            template_bindings: method.template_bindings(),
            template_param_bounds: method.template_param_bounds(),
            namespace: method.default_namespace(),
            self_class: None,
            this_type: None,
        }
    }
}

/// Bind each of `callee`'s templates from the call-site `arg_texts`,
/// leaving the templates no argument binds out of the map.
///
/// Every binding site unions into the substitution rather than
/// overwriting it, so a template bound from several parameters resolves
/// to what all of its arguments have in common: `@param T[] $a, T[] $b`
/// with `combine([1], ['x'])` binds `T` to `int|string`.  Letting the
/// last binding site win would leave every other argument measured
/// against a type taken from one of its siblings.
///
/// `walker_types` answers for an argument the text-driven resolver
/// cannot read, when the caller reached the call through the AST.
pub(crate) fn bind_template_args(
    callee: &TemplateCallee<'_>,
    arg_texts: &[&str],
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) -> HashMap<String, PhpType> {
    let mut subs = HashMap::new();

    // Bind the raw source-order argument texts to parameters by PHP's rules
    // so a named argument (`id: Foo::class`) is routed to the parameter it
    // targets rather than its ordinal slot, and its `name:` prefix is
    // stripped off the value.
    let bound = crate::call_args::bind_text_args_to_params(callee.parameters, arg_texts);

    let param_index = |param_name: &Atom| {
        callee
            .parameters
            .iter()
            .position(|p| p.name == param_name.as_str())
    };
    let is_written = |(_, param_name): &&(Atom, Atom)| {
        param_index(param_name).is_some_and(|idx| matches!(bound.get(idx), Some(Some(_))))
    };
    // A default only stands in for an argument, so the parameters left out
    // bind after every argument that was written.
    let ordered = callable_bindings_last(callee.template_bindings, callee.parameters);
    // A conditional `@param` binds through the branch its condition picks,
    // which can depend on what the other parameters bind, so it waits for
    // them. One the call writes a single argument for, that is.
    let is_conditional = |(_, param_name): &&(Atom, Atom)| {
        param_index(param_name).is_some_and(|idx| {
            let param = &callee.parameters[idx];
            !param.is_variadic
                && param
                    .type_hint
                    .as_ref()
                    .is_some_and(|hint| matches!(hint.kind(), TypeKind::Conditional(_)))
                && bound
                    .get(idx)
                    .and_then(Option::as_deref)
                    .is_some_and(|text| !text.trim_start().starts_with("..."))
        })
    };
    let (conditional, ordered): (Vec<&(Atom, Atom)>, Vec<_>) = ordered.partition(is_conditional);
    let (written, omitted): (Vec<&(Atom, Atom)>, Vec<_>) =
        ordered.into_iter().partition(is_written);
    let mut variadic_tail: Option<Vec<&str>> = None;
    let spreads = crate::call_args::text_arg_spreads(arg_texts);
    // A default was written in the callee's file, so the call site's imports
    // and namespace must not resolve the names in it.
    let declared_ctx = ctx.written_in(callee.namespace);

    for (tpl_name, param_name) in written.into_iter().chain(omitted) {
        let Some(param_idx) = param_index(param_name) else {
            continue;
        };
        let param = &callee.parameters[param_idx];
        let declared_hint = match (callee.self_class, param.type_hint.as_ref()) {
            (Some(self_class), Some(hint)) if hint.contains_self_ref() => {
                Some(Cow::Owned(match callee.this_type {
                    Some(this) if hint.callable_param_types().is_some() => {
                        hint.replace_self_exact(self_class, this)
                    }
                    _ => hint.replace_self(self_class),
                }))
            }
            (_, hint) => hint.map(Cow::Borrowed),
        };

        let via_bound = bound_binding_hint(
            tpl_name,
            declared_hint.as_deref(),
            callee.template_param_bounds,
        );
        let param_hint = via_bound.as_ref().or(declared_hint.as_deref());
        let tpl_bound = callee.template_param_bounds.get(&atom(tpl_name));

        let slot = bound.get(param_idx).and_then(|o| o.as_deref());
        // An unpacked argument fills the parameter it lands on and every one
        // after it that no named argument fills, so each of those binds from
        // what the array holds there.  Only an array known to stop short of
        // the parameter leaves it to its default.
        if let Some((first, spread_texts)) = &spreads
            && param_idx >= *first
            && slot.is_none_or(|text| text.starts_with("..."))
        {
            let offset = param_idx - first;
            if let Some(element) = spread_arg_type(spread_texts, offset, param, walker_types, ctx) {
                if let Some(bound) = param_hint.and_then(|h| unify_template(h, &element, tpl_name))
                {
                    insert_or_union(&mut subs, tpl_name.to_string(), bound);
                }
                continue;
            }
            if slot.is_some() {
                continue;
            }
        }

        let (arg_text, ctx) = match slot {
            Some(text) => (text, ctx),
            None => match omitted_arg_default(
                param.default_value.as_deref(),
                tpl_name,
                tpl_bound,
                param_hint,
                &subs,
            ) {
                Some(default) => (default, &declared_ctx),
                None => continue,
            },
        };
        // A variadic parameter binds its template from every argument it
        // collects, so `@param T ...$values` takes their union.
        let tail = if param.is_variadic {
            variadic_tail.get_or_insert_with(|| {
                crate::call_args::variadic_tail_text_args(callee.parameters, arg_texts)
            })
        } else {
            &[][..]
        };

        for arg_text in std::iter::once(arg_text).chain(tail.iter().copied()) {
            // `...$items` hands a variadic parameter each element of
            // `$items`, so an element is what the hint is matched against.
            if param.is_variadic
                && let Some(spread) = arg_text.trim_start().strip_prefix("...")
            {
                let from_walker = || walker_types.and_then(|lookup| lookup(spread));
                if let Some(bound) = bind_array_element(spread.trim(), ctx, from_walker)
                    .zip(param_hint)
                    .and_then(|(element, hint)| unify_template(hint, &element, tpl_name))
                {
                    insert_or_union(&mut subs, tpl_name.to_string(), bound);
                }
                continue;
            }
            if let Some(literal) = type_operator_bound_literal(tpl_bound, arg_text) {
                insert_or_union(&mut subs, tpl_name.to_string(), literal);
                continue;
            }

            // A union `@param` names one binding site per alternative
            // (`Collection<TKey, TValue>|array<TKey, TValue>`), and the one the
            // argument's own shape matches is the one that should bind. Try
            // them in order and stop at the first that resolves; a non-union
            // hint yields a single mode, which is the path every other
            // parameter takes.
            for mode in candidate_binding_modes(tpl_name, param_hint) {
                if apply_binding_mode(
                    &mut subs,
                    &mode,
                    tpl_name,
                    arg_text,
                    param_hint,
                    callee.template_bindings,
                    walker_types,
                    ctx,
                ) {
                    break;
                }
            }
        }
    }

    if !conditional.is_empty() {
        bind_conditional_params(&mut subs, &conditional, &bound, callee, walker_types, ctx);
    }

    subs
}

/// Bind the templates each `@param` typed with a conditional names, from
/// the branch its condition picks.
///
/// `@param ($wrap is true ? list<T> : T) $value` binds `T` through the
/// branch `$wrap`'s argument picks, and `@param (T is int ? U : list<U>)
/// $b` through the one `T`'s binding picks, whichever parameter binds `T`.
/// A condition on a template that another conditional parameter binds
/// waits for that one. A condition on a template only its own branches
/// bind keeps each branch whose binding agrees with it: `(T is int ?
/// list<T> : T)` handed `[1]` binds `T` to `1|array{1}`, and handed `'a'`
/// to `'a'` alone, since `'a'` is not a list. A condition left undecided
/// binds through both branches.
fn bind_conditional_params(
    subs: &mut HashMap<String, PhpType>,
    pending: &[&(Atom, Atom)],
    bound: &[Option<String>],
    callee: &TemplateCallee<'_>,
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) {
    let param_index = |name: &Atom| callee.parameters.iter().position(|p| p.name == *name);
    let declared_ctx = ctx.written_in(callee.namespace);
    let mut waiting: Vec<usize> = Vec::new();
    for (_, param_name) in pending {
        if let Some(idx) = param_index(param_name)
            && !waiting.contains(&idx)
        {
            waiting.push(idx);
        }
    }
    let conditional_of = |idx: usize| match callee.parameters[idx].type_hint.as_ref()?.kind() {
        TypeKind::Conditional(cond) => Some(cond.as_ref()),
        _ => None,
    };
    let templates_of = |idx: usize| -> Vec<&str> {
        pending
            .iter()
            .filter(|(_, param_name)| param_index(param_name) == Some(idx))
            .map(|(tpl, _)| tpl.as_str())
            .collect()
    };
    let mut settle_undecided = false;
    while !waiting.is_empty() {
        let mut progressed = false;
        let mut at = 0;
        while at < waiting.len() {
            let idx = waiting[at];
            let (Some(cond), Some(arg_text)) = (conditional_of(idx), bound[idx].as_deref()) else {
                waiting.remove(at);
                continue;
            };
            let templates = templates_of(idx);
            let subject = cond.param.as_str();
            let decision = if let Some(name) = subject.strip_prefix('$') {
                let subject_idx = callee
                    .parameters
                    .iter()
                    .position(|p| p.name.as_str().strip_prefix('$') == Some(name));
                // A parameter the call leaves out holds its default, which
                // was written where the callee is declared.
                let argument = subject_idx.and_then(|i| match bound.get(i)?.as_deref() {
                    Some(text) => Some((text, ctx, true)),
                    None => Some((
                        callee.parameters[i].default_value.as_deref()?,
                        &declared_ctx,
                        false,
                    )),
                });
                Some(
                    argument
                        .and_then(|(text, ctx, written)| {
                            let from_walker = || {
                                walker_types
                                    .filter(|_| written)
                                    .and_then(|lookup| lookup(text))
                            };
                            literal_arg_type(text.trim())
                                .or_else(|| Backend::resolve_arg_text_to_type(text, ctx))
                                .or_else(from_walker)
                        })
                        .and_then(|value| condition_holds(&value, cond)),
                )
            } else if let Some(value) = subs.get(subject) {
                Some(condition_holds(value, cond))
            } else if !settle_undecided
                && waiting
                    .iter()
                    .any(|&other| other != idx && templates_of(other).contains(&subject))
            {
                // Another conditional parameter binds the template this one
                // tests.
                None
            } else if templates.contains(&subject) {
                bind_through_self_condition(
                    subs,
                    cond,
                    &templates,
                    arg_text,
                    callee,
                    walker_types,
                    ctx,
                );
                waiting.remove(at);
                progressed = true;
                continue;
            } else {
                Some(None)
            };
            let Some(decision) = decision else {
                at += 1;
                continue;
            };
            let branches: &[&PhpType] = match decision {
                Some(true) => &[&cond.then_type],
                Some(false) => &[&cond.else_type],
                None => &[&cond.then_type, &cond.else_type],
            };
            for branch in branches {
                bind_through_branch(
                    subs,
                    &templates,
                    arg_text,
                    branch,
                    callee,
                    walker_types,
                    ctx,
                );
            }
            waiting.remove(at);
            progressed = true;
        }
        if !progressed {
            if settle_undecided {
                break;
            }
            // Parameters that only wait on each other bind through both
            // branches.
            settle_undecided = true;
        }
    }
}

/// Whether `value` meets the condition `cond` tests, or `None` when it
/// meets it for some of its values only.
fn condition_holds(value: &PhpType, cond: &crate::php_type::ConditionalType) -> Option<bool> {
    let holds = if value.is_subtype_of(&cond.condition) {
        true
    } else if crate::php_type::values_disjoint(value, &cond.condition) {
        false
    } else {
        return None;
    };
    Some(holds != cond.negated)
}

/// Bind `templates` from `arg_text` as `branch`, one branch of a
/// conditional `@param`, binds them. Whether any of them bound.
fn bind_through_branch(
    subs: &mut HashMap<String, PhpType>,
    templates: &[&str],
    arg_text: &str,
    branch: &PhpType,
    callee: &TemplateCallee<'_>,
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) -> bool {
    let mut any = false;
    for tpl_name in templates {
        if !branch.references_any_name(&[atom(tpl_name)]) {
            continue;
        }
        for mode in candidate_binding_modes(tpl_name, Some(branch)) {
            if apply_binding_mode(
                subs,
                &mode,
                tpl_name,
                arg_text,
                Some(branch),
                callee.template_bindings,
                walker_types,
                ctx,
            ) {
                any = true;
                break;
            }
        }
    }
    any
}

/// Bind `templates` through a conditional `@param` whose condition tests a
/// template only its own branches bind: each branch binds on its own, and
/// is kept when what it binds the tested template to does not contradict
/// the branch's side of the condition.
fn bind_through_self_condition(
    subs: &mut HashMap<String, PhpType>,
    cond: &crate::php_type::ConditionalType,
    templates: &[&str],
    arg_text: &str,
    callee: &TemplateCallee<'_>,
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) {
    let subject = cond.param.as_str();
    let mut kept: Vec<HashMap<String, PhpType>> = Vec::with_capacity(2);
    for (branch, side) in [(&cond.then_type, true), (&cond.else_type, false)] {
        let mut trial = subs.clone();
        if !bind_through_branch(
            &mut trial,
            templates,
            arg_text,
            branch,
            callee,
            walker_types,
            ctx,
        ) {
            continue;
        }
        let agrees = trial
            .get(subject)
            .is_none_or(|value| condition_holds(value, cond) != Some(!side));
        if agrees {
            kept.push(trial);
        }
    }
    let mut joined: HashMap<String, PhpType> = HashMap::new();
    for trial in &kept {
        for tpl_name in templates {
            if subs.contains_key(*tpl_name) {
                continue;
            }
            if let Some(value) = trial.get(*tpl_name) {
                insert_or_union(&mut joined, tpl_name.to_string(), value.clone());
            }
        }
    }
    subs.extend(joined);
}

/// Bind to `never` each template only a variadic parameter the call
/// passes nothing to names, where it is one alternative of `return_type`.
///
/// No argument says the template holds no value, so `@return TE|TR` for
/// `collect("a")` is just what `TE` is.  PHPStan reads it as an implicit
/// `never` that drops out of a union.  A template that is the whole return
/// type, or sits inside a larger one, keeps falling back to its bound:
/// `never` there would claim the call never returns.
pub(crate) fn bind_empty_variadic_templates(
    subs: &mut HashMap<String, PhpType>,
    callee: &TemplateCallee<'_>,
    arg_texts: &[&str],
    return_type: Option<&PhpType>,
) {
    let Some(return_type) = return_type else {
        return;
    };
    let alternatives = return_type.union_members();
    if alternatives.len() < 2
        || !callee.parameters.last().is_some_and(|p| p.is_variadic)
        || !callee.template_bindings.iter().any(|(tpl, _)| {
            !subs.contains_key(tpl.as_str()) && alternatives.iter().any(|a| a.is_named(tpl))
        })
    {
        return;
    }
    let bound = crate::call_args::bind_text_args_to_params(callee.parameters, arg_texts);
    // An unpacked argument may hold the values a variadic parameter after it
    // collects.
    let spread_from = crate::call_args::text_arg_spreads(arg_texts).map(|(first, _)| first);
    let left_empty = |param_name: &Atom| {
        callee
            .parameters
            .iter()
            .position(|p| p.name == param_name.as_str())
            .is_some_and(|idx| {
                callee.parameters[idx].is_variadic
                    && matches!(bound.get(idx), Some(None) | None)
                    && spread_from.is_none_or(|first| first > idx)
            })
    };
    let empty: Vec<Atom> = callee
        .template_bindings
        .iter()
        .map(|(tpl, _)| *tpl)
        .filter(|tpl| {
            !subs.contains_key(tpl.as_str())
                && alternatives.iter().any(|a| a.is_named(tpl))
                && callee
                    .template_bindings
                    .iter()
                    .filter(|(t, _)| t == tpl)
                    .all(|(_, param_name)| left_empty(param_name))
        })
        .collect();
    let keeps_a_value = alternatives
        .iter()
        .any(|a| !empty.iter().any(|tpl| a.is_named(tpl)));
    if !keeps_a_value {
        return;
    }
    for tpl in empty {
        subs.insert(tpl.to_string(), PhpType::never());
    }
}

/// Bind a constructor's templates from `new` arguments, the class's own
/// templates included.
///
/// An object outlives the call that shaped it, so a literal argument is
/// generalized to its base type unless the template's bound says the
/// literal is the point (see [`generalize_object_template_arg`]). A
/// `@template-covariant` template keeps it: the object can only hand the
/// value back out, so a `FooCovariant<1>` can stand wherever a
/// `FooCovariant<int>` is wanted.
fn bind_constructor_template_args(
    class: &ClassInfo,
    ctor: &MethodInfo,
    arg_texts: &[&str],
    ctx: &ResolutionCtx<'_>,
) -> HashMap<String, PhpType> {
    // A constructor rarely declares templates of its own, but when it does
    // their bounds sit beside the class's.
    let bounds = if ctor.template_param_bounds().is_empty() {
        Cow::Borrowed(&class.template_param_bounds)
    } else {
        let mut merged = ctor.template_param_bounds().clone();
        merged.extend(
            class
                .template_param_bounds
                .iter()
                .map(|(name, bound)| (*name, bound.clone())),
        );
        Cow::Owned(merged)
    };
    let callee = TemplateCallee {
        template_param_bounds: &bounds,
        ..TemplateCallee::of_method(ctor)
    };
    let mut subs = bind_template_args(&callee, arg_texts, None, ctx);
    for (name, ty) in subs.iter_mut() {
        if !class.is_template_covariant(name) {
            *ty = generalize_object_template_arg(ty, bounds.get(&atom(name)));
        }
    }
    subs
}

/// Rebind `TKey` and `TValue` of a `RecursiveIteratorIterator` over a
/// `RecursiveArrayIterator` to what the traversal yields.
///
/// The array iterator descends into every entry that is an array or an
/// object, so in the default `LEAVES_ONLY` mode the traversal yields only the
/// other entries, at whatever depth, with their own keys: `['a' => [1, 2]]`
/// yields `0 => 1` and `1 => 2`, not `'a' => [1, 2]`.  The other modes yield
/// the entries it descends into as well.  An object, or an array whose
/// entries are unknown, may hold anything, which makes the leaves `mixed`.
fn bind_recursive_array_leaves(
    subs: &mut HashMap<String, PhpType>,
    ctor: &MethodInfo,
    arg_texts: &[&str],
    ctx: &ResolutionCtx<'_>,
) {
    let Some(inner) = subs.get("T") else {
        return;
    };
    let array_iterator = PhpType::named(atom("RecursiveArrayIterator"));
    if !crate::class_lookup::is_subtype_of_typed(inner, &array_iterator, ctx.file.class_loader) {
        return;
    }
    let (Some(key), Some(value)) = (subs.get("TKey"), subs.get("TValue")) else {
        return;
    };
    let mut keys = Vec::new();
    let mut values = Vec::new();
    let known = collect_array_leaves(key, value, &mut keys, &mut values) && !values.is_empty();
    // The entries are read out of the array the inner iterator was built
    // from, so they are generalized as its own `TValue` was.
    let (mut leaf_key, mut leaf_value) = if known {
        (
            generalize_object_template_arg(&PhpType::join_runtime_value_types(keys), None),
            generalize_object_template_arg(&PhpType::join_runtime_value_types(values), None),
        )
    } else {
        (PhpType::mixed(), PhpType::mixed())
    };
    let bound = crate::call_args::bind_text_args_to_params(&ctor.parameters, arg_texts);
    let mode = bound.get(1).and_then(|arg| arg.as_deref()).map(str::trim);
    let leaves_only = mode.is_none_or(|mode| {
        mode == "0"
            || mode
                .rsplit_once("::")
                .is_some_and(|(_, name)| name == "LEAVES_ONLY")
    });
    if !leaves_only && known {
        leaf_key = PhpType::join_runtime_value_types(vec![key.clone(), leaf_key]);
        leaf_value = PhpType::join_runtime_value_types(vec![value.clone(), leaf_value]);
    }
    subs.insert("TKey".to_string(), leaf_key);
    subs.insert("TValue".to_string(), leaf_value);
}

/// Push the keys and values of the entries of an array keyed `key` and
/// holding `value` that a `RecursiveArrayIterator` does not descend into,
/// descending into the rest (see [`bind_recursive_array_leaves`]).
///
/// Returns `false` when some entry may hold anything.
fn collect_array_leaves(
    key: &PhpType,
    value: &PhpType,
    keys: &mut Vec<PhpType>,
    values: &mut Vec<PhpType>,
) -> bool {
    let mut leaf_here = false;
    for member in value.union_members() {
        if member.is_array_like() {
            let (Some(inner_key), Some(inner_value)) =
                (member.iterable_key_type(), member.iterable_element_type())
            else {
                return false;
            };
            if !collect_array_leaves(&inner_key, &inner_value, keys, values) {
                return false;
            }
        } else if member.is_scalar()
            && !matches!(
                member.kind(),
                TypeKind::ObjectShape(_) | TypeKind::Callable(_)
            )
        {
            leaf_here = true;
            values.push(member.clone());
        } else {
            return false;
        }
    }
    if leaf_here {
        keys.push(key.clone());
    }
    true
}

/// The default an omitted argument binds its template through, if any.
///
/// A default is only a binding where it says something the call site
/// would otherwise have said: a literal a type-operator bound resolves
/// against, a `Foo::class` naming the class, or a `null` that nothing
/// else in the hint takes.  An argument that already bound the template
/// wins over any default.
fn omitted_arg_default<'d>(
    default_value: Option<&'d str>,
    tpl_name: &str,
    tpl_bound: Option<&PhpType>,
    param_hint: Option<&PhpType>,
    subs: &HashMap<String, PhpType>,
) -> Option<&'d str> {
    let default = default_value?;
    if subs.contains_key(tpl_name) {
        return None;
    }
    // A template bounded by a type operator resolves against the one
    // literal it binds to, and an omitted argument has such a literal
    // whenever the parameter declares a scalar default — known at the
    // declaration site exactly as an explicit argument is known at the
    // call site.
    if type_operator_bound_literal(tpl_bound, default).is_some() {
        return Some(default);
    }
    match classify_template_binding(tpl_name, param_hint) {
        TemplateBindingMode::ClassStringInner => Some(default),
        // A `null` default binds `T` only when nothing else in the hint
        // takes the null: for `@param T|null $t = null` it is the `null`
        // alternative's, and `T` is left unbound.
        TemplateBindingMode::Direct => {
            let hint_takes_null = param_hint.is_some_and(|h| {
                matches!(h.kind(), TypeKind::Nullable(_))
                    || h.union_members().iter().any(|m| m.is_null())
            });
            // A scalar literal is the value PHP passes in the argument's
            // place, so `@param T $test = 0` binds `T` to `0`.
            let scalar_literal = default.parse::<f64>().is_ok()
                || ["true", "false"]
                    .iter()
                    .any(|b| default.eq_ignore_ascii_case(b))
                || (default.len() >= 2
                    && (default.starts_with('\'') && default.ends_with('\'')
                        || default.starts_with('"') && default.ends_with('"')));
            ((default == "null" && !hint_takes_null)
                || default.ends_with("::class")
                || scalar_literal)
                .then_some(default)
        }
        _ => None,
    }
}

/// Apply one binding mode for `tpl_name`, recording whatever it resolves
/// into `subs`.
///
/// Returns `false` without touching `subs` when the mode cannot bind the
/// argument it was given, which is what lets a union `@param` try its
/// alternatives in turn (see [`candidate_binding_modes`]).
#[allow(clippy::too_many_arguments)]
fn apply_binding_mode(
    subs: &mut HashMap<String, PhpType>,
    binding_mode: &TemplateBindingMode,
    tpl_name: &str,
    arg_text: &str,
    param_hint: Option<&PhpType>,
    bindings: &[(Atom, Atom)],
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) -> bool {
    // Only consulted where the text-driven resolver came back empty, so a
    // caller that reached this through the AST pays for the walk exactly
    // on the arguments that would otherwise bind nothing.
    let from_walker = || walker_types.and_then(|lookup| lookup(arg_text));
    let bound = match *binding_mode {
        TemplateBindingMode::Direct => bind_direct(
            tpl_name,
            arg_text,
            param_hint,
            subs,
            bindings,
            ctx,
            from_walker,
        ),
        TemplateBindingMode::GenericWrapper(ref wrapper_name, tpl_position) => {
            bind_generic_wrapper(
                tpl_name,
                wrapper_name,
                tpl_position,
                arg_text,
                param_hint,
                ctx,
                from_walker,
            )
        }
        TemplateBindingMode::CallableReturnType => {
            bind_callable_return_template(arg_text, param_hint, tpl_name, subs, bindings, ctx)
        }
        // `@param callable(...): array<TKey, TValue> $cb` (`mapWithKeys()`,
        // `mapToGroups()`) — bind from the key (0) or value (1) of the
        // callback's array-shaped return, not the whole return type. A bare
        // `: array` annotation carries no key/value information, but the
        // inferred return is narrowed by the body's own array (e.g.
        // `fn ($o): array => ['x' => $o]`).
        TemplateBindingMode::CallableReturnArrayPosition(position) => {
            Backend::infer_closure_return_type(arg_text, ctx)
                .and_then(|ret_type| extract_array_position(&ret_type, position))
        }
        // `@param Closure(T): void $cb` — the closure's parameter type
        // annotation at the given position, unless another argument already
        // bound the template.
        TemplateBindingMode::CallableParamType(position) => {
            if subs.contains_key(tpl_name) {
                None
            } else {
                bind_callable_param_positions(tpl_name, arg_text, position, param_hint, ctx)
            }
        }
        TemplateBindingMode::ArrayElement => bind_array_element(arg_text, ctx, from_walker),
        TemplateBindingMode::ClassStringInner => class_string_inner_binding(arg_text, ctx),
        TemplateBindingMode::ClassStringGeneric(ref wrapper_name, tpl_position) => {
            class_string_generic_binding(arg_text, wrapper_name, tpl_position, ctx)
        }
    };
    let Some(bound) = bound else {
        return false;
    };
    insert_or_union(subs, tpl_name.to_string(), bound);
    true
}

/// `@param Closure(T, T): void $cb`: `T` from the closure's parameter
/// annotations, starting at `first`, the first position naming it.
///
/// Parameter positions are contravariant: the closure must accept the
/// template's type at every one of them, so when they disagree the most
/// specific annotation is the one that holds for all.  `function (A $a, B
/// $b)` with `B extends A` binds `T` to `B`.
fn bind_callable_param_positions(
    tpl_name: &str,
    arg_text: &str,
    first: usize,
    param_hint: Option<&PhpType>,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let mut bound = bind_callable_param_template(arg_text, first, ctx);
    let Some(params) = param_hint.and_then(PhpType::callable_param_types) else {
        return bound;
    };
    for (position, param) in params.iter().enumerate().skip(first + 1) {
        if !param.type_hint.is_named(tpl_name) {
            continue;
        }
        let Some(candidate) = bind_callable_param_template(arg_text, position, ctx) else {
            continue;
        };
        let narrower = match &bound {
            None => true,
            Some(current) => {
                candidate != *current
                    && crate::class_lookup::is_type_compatible(
                        &candidate,
                        current,
                        ctx.file.class_loader,
                        false,
                    )
            }
        };
        if narrower {
            bound = Some(candidate);
        }
    }
    bound
}

/// What an argument resolves to, from its text or, where that says nothing,
/// from the walker.
///
/// The condition of a ternary narrows what its branches read, which the text
/// resolver does not see, so there the walker answers first.
fn text_or_walker(
    arg_text: &str,
    from_text: impl FnOnce() -> Option<PhpType>,
    from_walker: impl FnOnce() -> Option<PhpType>,
) -> Option<PhpType> {
    if split_top_level_ternary(arg_text).is_some_and(|ternary| ternary.then.is_some()) {
        from_walker().or_else(from_text)
    } else {
        from_text().or_else(from_walker)
    }
}

/// `@param T $bar`, or a hint that buries `T` deeper than the classifier
/// models (`array<string, array<string, T>>`).
fn bind_direct(
    tpl_name: &str,
    arg_text: &str,
    param_hint: Option<&PhpType>,
    subs: &HashMap<String, PhpType>,
    bindings: &[(Atom, Atom)],
    ctx: &ResolutionCtx<'_>,
    from_walker: impl FnOnce() -> Option<PhpType>,
) -> Option<PhpType> {
    // A literal handed to a hint that takes it as `T` itself, alone or as
    // one alternative of a union (`T|string`, `T|Closure(): T`), binds as
    // that literal. Which alternative takes it is the union's business
    // below.
    let literal = param_hint
        .is_some_and(|h| offers_bare_template(h, tpl_name))
        .then(|| literal_arg_type(arg_text.trim()))
        .flatten();
    let resolved_type = match literal {
        Some(literal) if param_hint.is_some_and(|h| h.is_named(tpl_name)) => {
            return Some(literal);
        }
        Some(literal) => literal,
        None => text_or_walker(
            arg_text,
            || Backend::resolve_arg_text_to_type(arg_text, ctx),
            from_walker,
        )?,
    };

    // A callable argument with templates of its own (`f(...)` of a generic
    // function) is the callable the hint calls it as, and a part of it
    // still naming one of them, with nothing to say what it is, binds
    // nothing.
    let mut left: Vec<Atom> = Vec::new();
    let resolved_type = match resolved_type.kind() {
        TypeKind::Callable(callable)
            if !callable.templates.is_empty()
                && param_hint.is_some_and(|h| !h.is_named(tpl_name)) =>
        {
            let instantiated = super::template_subs::instantiate_callable_arg(
                callable, param_hint, subs, bindings,
            );
            left = instantiated.templates.iter().map(|t| t.name).collect();
            PhpType::callable_type(instantiated)
        }
        _ => resolved_type,
    };

    // `resolve_arg_text_to_type` leaves a `[...]` literal with an element
    // it cannot type as the bare `array` keyword, which loses the
    // argument's own keys. When the template binds directly (e.g.
    // `@template T of array<array-key, mixed>` with `@param T $items`),
    // that erased shape is the only source of type information — there is
    // no wrapping hint to unify against — so build the literal's key/value
    // shape here instead, letting `key-of<T>`/`value-of<T>` on the bound
    // template project the caller's actual keys.
    let literal_shape = resolved_type
        .is_bare_array()
        .then(|| array_literal_shape_type(arg_text, ctx))
        .flatten();

    // Binding the whole argument through a hint that is not just the
    // template name would re-wrap it, so unify the two shapes there. A
    // union of `T` and other types (`T|string`) gives `T` what the others
    // don't take.
    let unified = param_hint.filter(|h| !h.is_named(tpl_name)).and_then(|h| {
        // A union hint that offers an array-like alternative alongside the
        // bare template name (`iterable<array-key, T>|T`) still classifies
        // as `Direct`, because the bare alternative matches any argument.
        // An array *literal* argument resolves to its exact shape though,
        // which unifying against falls through to `mixed` — unwrap the
        // literal's elements the way `GenericWrapper` binding does and
        // retry before that fallback.  The elements are widened the way a
        // scalar argument through such a hint is.
        let wraps_template = h.union_members().iter().any(|m| {
            !m.is_named(tpl_name)
                && crate::type_engine::variable::rhs_resolution::type_contains_name(m, tpl_name)
        });
        if wraps_template
            && is_array_literal(arg_text)
            && let Some(elem) = array_literal_element_type(arg_text, ctx)
            && let Some(unified) = unify_template(
                h,
                &PhpType::array_of(elem.widen_scalar_literals()),
                tpl_name,
            )
        {
            return Some(unified);
        }
        unify_template(h, &resolved_type, tpl_name)
    });
    if !left.is_empty() {
        return unified.filter(|u| !u.references_any_name(&left));
    }
    if unified.is_some() {
        return unified;
    }
    // A hint that only holds `T` somewhere inside it (`array{k?:
    // class-string<T>}`) and does not match the argument says nothing of
    // what `T` is, and the whole argument is not it.
    if param_hint.is_some_and(|h| {
        h.references_any_name(&[atom(tpl_name)]) && !exposes_bare_template(h, tpl_name)
    }) {
        return None;
    }
    Some(literal_shape.unwrap_or(resolved_type))
}

/// Whether `hint` is `T` itself, or names it as a member of a union, an
/// intersection or a nullable type, where the argument may stand for it
/// whole.
fn exposes_bare_template(hint: &PhpType, tpl_name: &str) -> bool {
    match hint.kind() {
        TypeKind::Nullable(inner) => exposes_bare_template(inner, tpl_name),
        TypeKind::Union(members) | TypeKind::Intersection(members) => members
            .iter()
            .any(|member| exposes_bare_template(member, tpl_name)),
        _ => hint.is_named(tpl_name),
    }
}

/// Whether `hint` is `T`, or a union with `T` as one of its alternatives.
fn offers_bare_template(hint: &PhpType, tpl_name: &str) -> bool {
    hint.is_named(tpl_name) || hint.union_members().iter().any(|m| m.is_named(tpl_name))
}

/// Whether `arg_text` is an array literal, `[…]` or `array(…)`.
fn is_array_literal(arg_text: &str) -> bool {
    let text = arg_text.trim();
    (text.starts_with('[') && text.ends_with(']'))
        || (text.starts_with("array(") && text.ends_with(')'))
}

/// `@param T[] $items` or `@param array<T> $items`: `T` is one element.
fn bind_array_element(
    arg_text: &str,
    ctx: &ResolutionCtx<'_>,
    from_walker: impl FnOnce() -> Option<PhpType>,
) -> Option<PhpType> {
    if arg_text.starts_with('[') && arg_text.ends_with(']') {
        return array_literal_element_type(arg_text, ctx);
    }
    // The call-expression fallback covers arguments whose declared return
    // type is an array (`getConfigs()` returning `array<string, Config>`)
    // — those carry no class info, so the general resolver yields nothing.
    let from_text = || {
        Backend::resolve_arg_text_to_type(arg_text, ctx)
            .or_else(|| resolve_arg_call_raw_type(arg_text, ctx))
    };
    let resolved_type = text_or_walker(arg_text, from_text, from_walker)?;
    array_element_binding(resolved_type)
}

/// What the arguments a call unpacks (`spreads`, each the text after its
/// `...`) hand `param`, which sits `offset` places past the parameter the
/// first of them lands on.
///
/// A lone spread of a shape hands the parameter the entry PHP routes to it:
/// the `offset`-th positional entry, or the one keyed by the parameter's
/// name.  Any other array hands every parameter it reaches its value type,
/// and so does more than one spread, since how many entries the first holds
/// decides where the next begins.  A variadic parameter collects whatever is
/// left over, so it takes the value type too.
///
/// `None` when the arrays cannot be read, or the shapes hold no entry for
/// the parameter, which then takes its default.
fn spread_arg_type(
    spreads: &[&str],
    offset: usize,
    param: &ParameterInfo,
    walker_types: Option<ArgWalkerTypes<'_>>,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    if let [spread] = spreads
        && !param.is_variadic
        && let Some(array) = Backend::resolve_arg_text_to_type(spread, ctx)
            .or_else(|| walker_types.and_then(|lookup| lookup(spread)))
    {
        let shapes = array.union_members();
        if shapes.iter().all(|m| m.shape_parts().is_some()) {
            let entries: Vec<PhpType> = shapes
                .iter()
                .filter_map(|shape| shape_entry_for_param(shape, offset, param.bare_name()))
                .collect();
            return (!entries.is_empty()).then(|| PhpType::union(entries));
        }
    }
    let elements: Vec<PhpType> = spreads
        .iter()
        .filter_map(|spread| {
            bind_array_element(spread, ctx, || {
                walker_types.and_then(|lookup| lookup(spread))
            })
        })
        .collect();
    (!elements.is_empty()).then(|| PhpType::union(elements))
}

/// The value of the entry unpacking `shape` hands the parameter named
/// `param_name`, `offset` places past where the shape lands.  An unsealed
/// shape hands a parameter past its listed entries a value of its tail.
fn shape_entry_for_param(shape: &PhpType, offset: usize, param_name: &str) -> Option<PhpType> {
    let parts = shape.shape_parts()?;
    match parts.unpacked_entry(offset, param_name) {
        Some(entry) => Some(entry.value_type.clone()),
        None => parts.tail.map(|(_, value)| value.clone()),
    }
}

/// `@param Wrapper<…, T, …> $w`: `T` is the argument's generic argument
/// at `tpl_position`, however the argument comes to be a `Wrapper`.
///
/// When nothing reads a `Wrapper` argument off the argument, `T` is left
/// unbound rather than bound to the whole argument, which would put the
/// container where its element belongs.
fn bind_generic_wrapper(
    tpl_name: &str,
    wrapper_name: &str,
    tpl_position: usize,
    arg_text: &str,
    param_hint: Option<&PhpType>,
    ctx: &ResolutionCtx<'_>,
    from_walker: impl FnOnce() -> Option<PhpType>,
) -> Option<PhpType> {
    // When the argument is a closure and the param hint union contains a
    // Callable variant (e.g. `iterable<T>|(Closure(): Generator<T>)`), try
    // yield inference first — before array-like or hierarchy extraction,
    // which would incorrectly bind `Closure`.
    if let Some(concrete) = Backend::try_closure_return_type_for_template(
        arg_text,
        tpl_name,
        tpl_position,
        param_hint,
        ctx,
    ) {
        return Some(concrete);
    }

    // `classify_template_binding` assigns positions by index in the hint's
    // generic args: `array<TKey, TValue>` → positions 0 and 1.  A wrapper
    // written with a single argument (`iterable<T>`) names only the value,
    // even though it sits at index 0.
    let arity = wrapper_arity(param_hint, wrapper_name);

    if is_array_like_wrapper(wrapper_name) {
        if arg_text.starts_with('[') && arg_text.ends_with(']') {
            // The literal's entries are resolved directly, which still
            // answers when one of them leaves the whole literal untyped.
            return if arity >= 2 && tpl_position == 0 {
                resolve_array_literal_generic(0, arg_text, ctx)
            } else {
                array_literal_element_type(arg_text, ctx)
            };
        }

        // Resolve the argument's raw iterable type — from a variable's
        // annotations/assignments (`$users` as `array<int, User>`) or from
        // a call expression's declared return type — and extract the
        // positional generic argument.
        let resolved = text_or_walker(
            arg_text,
            || resolve_arg_iterable_raw_type(arg_text, ctx),
            from_walker,
        )?;
        // An object handed to `iterable<K, V>` binds what its class iterates
        // as, which its own generic arguments need not spell positionally.
        let resolved = if wrapper_name.eq_ignore_ascii_case("iterable") {
            use crate::type_engine::variable::iterable_elements::{IterableCtx, iteration_view};
            let no_class = ClassInfo::default();
            iteration_view(&resolved, &IterableCtx::from_resolution_ctx(ctx, &no_class))
                .unwrap_or(resolved)
        } else {
            resolved
        };
        // Walk the parameter hint and the argument type together first.
        // Positional extraction only unwraps one level, so it binds the
        // whole inner array for a hint like `array<string, array<string, T>>`.
        if let Some(unified) = param_hint
            .filter(|h| !names_template_directly(h, tpl_name))
            .and_then(|h| unify_template(h, &resolved, tpl_name))
        {
            return Some(unified);
        }
        // `array{}` has no entries to read a key or value off, which is
        // what `never` says.
        if resolved.is_empty_array_shape() {
            return Some(PhpType::open_never());
        }
        let resolved = with_literal_shape_keys(&resolved, resolved.generalized_array());
        return match (arity, tpl_position) {
            (0 | 1, _) | (_, 1) => resolved.extract_value_type(false).cloned(),
            // `array<V>`, `V[]` and a bare `array` name no key type, so
            // their keys are any PHP allows rather than the `int` iteration
            // assumes. That is still a binding: left unbound, the template
            // would be taken from a callback's parameter annotation instead.
            (_, 0) if resolved.has_open_key_domain() => Some(PhpType::named(atom("array-key"))),
            (_, 0) => crate::type_engine::variable::array_func_rules::array_key_domain(&resolved),
            _ => None,
        };
    }

    let resolved = text_or_walker(
        arg_text,
        || Backend::resolve_arg_text_to_type(arg_text, ctx),
        from_walker,
    );

    // `class-string<T>` handed a `class-string<Foo>` binds `Foo`, not a
    // doubly wrapped `class-string<class-string<Foo>>`.
    if wrapper_name == "class-string" && tpl_position == 0 {
        let resolved = resolved?;
        return Some(match resolved.unwrap_class_string_inner() {
            Some(inner) => inner.clone(),
            None => resolved,
        });
    }

    // For a class wrapper the argument may be the wrapper itself
    // (`Container<Foo>`) or a class whose ancestry reaches it with concrete
    // arguments (`FooContainer extends Container<Foo>`).  A hint with a
    // single argument where the ancestor takes several (`Iterator<T>` for an
    // `Iterator<int, Foo>`) names the value, the last one.
    if let Some(args) = resolved.as_ref().and_then(|ty| {
        crate::inheritance::extract_generic_args_from_ancestor(
            ty,
            wrapper_name,
            ctx.file.class_loader,
        )
    }) {
        let arg = if arity == 1 && args.len() > 1 {
            args.last()
        } else {
            args.get(tpl_position)
        };
        return arg.cloned();
    }

    // The bare wrapper class (`P` for `P<TAsync>`) stands for its declared
    // defaults, the same as a member call on it does.
    if let Some(default) = resolved
        .as_ref()
        .and_then(|ty| bare_wrapper_default(ty, wrapper_name, tpl_position, arity, ctx))
    {
        return Some(default);
    }

    // `new Wrapper(new X())` binds the wrapper's own templates from its
    // constructor arguments.
    wrapper_constructor_template(wrapper_name, tpl_position, arg_text, ctx)
}

/// The `@template` default the class `ty` names declares for the type
/// argument `tpl_position` of a wrapper hint written with `arity`
/// arguments, when `ty` is that wrapper class itself without arguments.
///
/// Only a declared default binds: a template with just a bound leaves the
/// callee's own bound to stand in for it.
fn bare_wrapper_default(
    ty: &PhpType,
    wrapper_name: &str,
    tpl_position: usize,
    arity: usize,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let (TypeKind::Named(name) | TypeKind::StaticType(name, _) | TypeKind::ThisType(name, _)) =
        ty.kind()
    else {
        return None;
    };
    if !crate::util::short_name(name).eq_ignore_ascii_case(crate::util::short_name(wrapper_name)) {
        return None;
    }
    let cls = (ctx.file.class_loader)(Fqn::new(name))?;
    let offset = crate::inheritance::generic_arg_offset(&cls, arity.max(1));
    let param = cls.template_params.get(offset + tpl_position)?;
    cls.template_param_defaults.get(param).cloned()
}

/// What `new Wrapper(…)` binds the wrapper's template at `tpl_position`
/// to, from the wrapper's own constructor arguments.
fn wrapper_constructor_template(
    wrapper_name: &str,
    tpl_position: usize,
    arg_text: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    let rest = arg_text.trim().strip_prefix("new")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let wrapper_cls = (ctx.file.class_loader)(Fqn::new(wrapper_name)).or_else(|| {
        ctx.file
            .all_classes
            .iter()
            .find(|c| crate::util::short_name(&c.name) == crate::util::short_name(wrapper_name))
            .cloned()
    })?;
    let wrapper_ctor = wrapper_cls.get_method("__construct")?;
    if wrapper_ctor.template_bindings().is_empty() {
        return None;
    }
    // The argument list is the one that ends the expression: in
    // `new W($a)->m()` the value is whatever `m()` returns, not a `W`.
    let paren_start = rest.find('(')?;
    let paren_end = crate::text_scan::find_matching_forward(rest, paren_start, b'(', b')')?;
    if !rest[paren_end + 1..].trim().is_empty() {
        return None;
    }
    let inner_args = rest[paren_start + 1..paren_end].trim();
    let wrapper_arg_texts = crate::text_scan::split_top_level_commas(inner_args);
    let wrapper_subs =
        bind_constructor_template_args(&wrapper_cls, wrapper_ctor, &wrapper_arg_texts, ctx);
    let wrapper_tpl = wrapper_cls.template_params.get(tpl_position)?;
    wrapper_subs.get(wrapper_tpl.as_str()).cloned()
}

/// The class `new` produces from `arg_texts`: its type, with each template
/// bound from the constructor arguments, and the class resolved against
/// those arguments.
///
/// A template no argument binds takes its declared default, else its bound,
/// else `mixed`, so a raw template name never reaches the members.
pub(crate) fn instantiate_class(
    cls: &ClassInfo,
    arg_texts: &[&str],
    ctx: &ResolutionCtx<'_>,
) -> (PhpType, Arc<ClassInfo>) {
    let subs = constructor_class_subs(cls, arg_texts, ctx);
    // A fallback is read against what the arguments bound, so `@template U
    // of T` stands for whatever `T` received rather than the name `T`.
    let bound_any = !subs.is_empty();
    let mut filled = subs;
    crate::inheritance::fill_template_bounds(cls, &mut filled);
    crate::inheritance::bound_open_nevers(cls, &mut filled);
    let type_args: Vec<PhpType> = cls
        .template_params
        .iter()
        .map(|param| filled.remove(param.as_str()).unwrap_or_else(PhpType::mixed))
        .collect();
    let mut substituted = crate::virtual_members::resolve_class_fully_with_type_args(
        cls,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
        &type_args,
    );

    // A `@mixin TParam` naming a template cannot be resolved while the class
    // is, because the mixin is not known until the template is bound.
    if bound_any
        && cls
            .mixins
            .iter()
            .any(|m| cls.template_params.iter().any(|t| t == m.as_str()))
    {
        let generic_subs = crate::inheritance::build_generic_subs(cls, &type_args);
        crate::virtual_members::phpdoc::merge_template_param_mixins(
            Arc::make_mut(&mut substituted),
            cls,
            &generic_subs,
            ctx.file.class_loader,
        );
    }

    (PhpType::generic_atom(cls.fqn(), type_args), substituted)
}

/// `cls`'s templates as its constructor's arguments bind them, keyed by
/// `cls`'s own template names even when the constructor is inherited.
fn constructor_class_subs(
    cls: &ClassInfo,
    arg_texts: &[&str],
    ctx: &ResolutionCtx<'_>,
) -> HashMap<String, PhpType> {
    // The constructor is taken from the class that declares it, unsubstituted,
    // so its bindings still name that class's templates.
    let (ctor_owner, inherited) = if cls.get_method("__construct").is_some() {
        (None, false)
    } else {
        match crate::inheritance::ancestors(cls, ctx.file.class_loader)
            .find(|(_, parent)| parent.get_method("__construct").is_some())
        {
            Some((_, ancestor)) => (Some(ancestor), true),
            None => return HashMap::new(),
        }
    };
    let owner = ctor_owner.as_deref().unwrap_or(cls);
    let Some(ctor) = owner.get_method("__construct") else {
        return HashMap::new();
    };
    if ctor.template_bindings().is_empty() {
        return HashMap::new();
    }

    let subs = bind_constructor_template_args(owner, ctor, arg_texts, ctx);
    let mut subs = if inherited && !subs.is_empty() {
        crate::type_engine::variable::rhs_resolution::remap_inherited_ctor_subs(
            cls,
            &subs,
            ctx.file.class_loader,
        )
    } else {
        subs
    };
    if !subs.is_empty() {
        infer_templates_from_bound_args(cls, &mut subs, ctx);
    }
    if cls.fqn().eq_ignore_ascii_case("RecursiveIteratorIterator") {
        bind_recursive_array_leaves(&mut subs, ctor, arg_texts, ctx);
    }
    subs
}

/// Bind the templates a bound's generic arguments name, from what the
/// bounded template itself was bound to.
///
/// A traversal bound is read off what the argument iterates as:
/// `TIterator as Iterator<TKey, TValue>` bound to `Generator<int, string>`
/// makes `TKey` `int` and `TValue` `string`, and bound to a class that
/// declares no type arguments at all (`RecursiveDirectoryIterator`) still
/// binds them from its `current()` and `key()`.  Any other generic bound
/// is matched argument by argument.  Each member of a union bound is
/// tried in turn.
fn infer_templates_from_bound_args(
    cls: &ClassInfo,
    subs: &mut HashMap<String, PhpType>,
    ctx: &ResolutionCtx<'_>,
) {
    let unbound_template = |ty: &PhpType, subs: &HashMap<String, PhpType>| match ty.kind() {
        TypeKind::Named(name)
            if cls.template_params.contains(name) && !subs.contains_key(name.as_str()) =>
        {
            Some(name.to_string())
        }
        _ => None,
    };
    for (bound_param, bound_type) in cls.template_param_bounds.iter() {
        let Some(concrete) = subs.get(bound_param.as_str()).cloned() else {
            continue;
        };
        let members = match bound_type.kind() {
            TypeKind::Union(members) => &members[..],
            _ => std::slice::from_ref(bound_type),
        };
        for member in members {
            let TypeKind::Generic(bound) = member.kind() else {
                continue;
            };
            if is_traversal_bound(&bound.name) {
                let (key_arg, value_arg) = match bound.args.as_slice() {
                    [value] => (None, value),
                    [key, value, ..] => (Some(key), value),
                    [] => continue,
                };
                let key_tpl = key_arg.and_then(|k| unbound_template(k, subs));
                let value_tpl = unbound_template(value_arg, subs);
                if key_tpl.is_none() && value_tpl.is_none() {
                    continue;
                }
                use crate::type_engine::variable::iterable_elements::{
                    IterableCtx, iteration_key_type, iteration_value_type,
                };
                let no_class = ClassInfo::default();
                let iter_ctx = IterableCtx::from_resolution_ctx(ctx, &no_class);
                if let Some(tpl) = value_tpl
                    && let Some(value) = iteration_value_type(&concrete, &iter_ctx)
                {
                    subs.insert(tpl, value);
                }
                if let Some(tpl) = key_tpl
                    && let Some(key) = iteration_key_type(&concrete, &iter_ctx)
                {
                    subs.insert(tpl, key);
                }
                continue;
            }
            let TypeKind::Generic(concrete) = concrete.kind() else {
                continue;
            };
            let inferred: Vec<(String, PhpType)> = bound
                .args
                .iter()
                .zip(concrete.args.iter())
                .filter_map(|(bound_arg, concrete_arg)| {
                    unbound_template(bound_arg, subs).map(|tpl| (tpl, concrete_arg.clone()))
                })
                .collect();
            subs.extend(inferred);
        }
    }
}

/// Whether a bound naming `name` describes what its template iterates as,
/// with `<TKey, TValue>` (or a lone `<TValue>`) arguments.
fn is_traversal_bound(name: &str) -> bool {
    matches!(
        crate::util::short_name(name),
        "Traversable" | "Iterator" | "IteratorAggregate" | "RecursiveIterator" | "OuterIterator"
    )
}
