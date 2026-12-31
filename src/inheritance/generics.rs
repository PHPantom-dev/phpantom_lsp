//! Generic type substitution and application.
//!
//! This module handles type parameter binding and concrete type substitution
//! across inheritance chains. When a class declares `@extends Parent<ConcreteType>`
//! or `@use Trait<Type>`, this module maps template parameters to concrete types
//! and rewrites method/property signatures accordingly.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::atom::Atom;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, MethodInfo, PropertyInfo};

use super::LateBoundRebind;

/// Apply generic type substitution to a method's return type, type
/// assertions and parameter type hints.
///
/// `subs` binds a class's templates. A name the method redeclares as its own
/// `@template` is a different parameter, which only the arguments of a call
/// bind (see [`bind_method_templates`]), so it is left as written, or renamed
/// where a type put in the signature names a template spelled the same.
pub(crate) fn apply_substitution_to_method(
    method: &mut MethodInfo,
    subs: &HashMap<String, PhpType>,
) {
    let subs = class_scoped_template_values(subs, method.template_params());
    if subs.is_empty() {
        return;
    }
    rename_captured_templates(
        method,
        |method, name| {
            subs.iter().any(|(key, value)| {
                value.contains_name_matching(&|n| n == name)
                    && method_references_params(method, std::slice::from_ref(key))
            })
        },
        |name| {
            subs.iter()
                .any(|(key, value)| key == name || value.contains_name_matching(&|n| n == name))
        },
    );
    bind_method_templates(method, &subs);
}

/// Rename each of `method`'s own templates that a type about to be put in its
/// signature names, as `captured` tells: `U` becomes `U2` in
/// `@return array{U, T}` when `T` is to be replaced by a subclass's `U`, so
/// the two stay apart. The new name is one that neither the signature nor
/// `taken` knows.
pub(super) fn rename_captured_templates(
    method: &mut MethodInfo,
    captured: impl Fn(&MethodInfo, &str) -> bool,
    taken: impl Fn(&str) -> bool,
) {
    let mut renames: Vec<(Atom, Atom)> = Vec::new();
    for own in method.template_params() {
        if !captured(method, own) {
            continue;
        }
        let fresh = (2..)
            .map(|i| format!("{own}{i}"))
            .find(|name| {
                !taken(name)
                    && !method.template_params().iter().any(|t| t == name.as_str())
                    && !renames.iter().any(|(_, new)| new == name.as_str())
                    && !method_references_params(method, std::slice::from_ref(name))
            })
            .expect("a signature names finitely many types");
        renames.push((*own, crate::atom::atom(&fresh)));
    }
    if renames.is_empty() {
        return;
    }

    let renamed = |name: &str| {
        renames
            .iter()
            .find(|(old, _)| old == name)
            .map(|(_, new)| *new)
    };
    let types: HashMap<String, PhpType> = renames
        .iter()
        .map(|(old, new)| (old.to_string(), PhpType::named(*new)))
        .collect();
    // A conditional can have the template itself for its subject
    // (`U is int ? …`), which is a name beside the types it holds.
    let rename = |ty: &mut PhpType| *ty = ty.substitute(&types).rename_conditional_params(&renamed);

    // The native hints are left alone: PHP has no templates, so a template
    // one names came with a bound `self` and is a class's.
    method.return_type.iter_mut().for_each(rename);
    if let Some(extras) = method.extras.as_deref_mut() {
        [
            &mut extras.conditional_return,
            &mut extras.if_this_is,
            &mut extras.self_out,
        ]
        .into_iter()
        .flatten()
        .for_each(rename);
        extras.throws.iter_mut().for_each(rename);
        for assertion in &mut extras.type_assertions {
            rename(&mut assertion.asserted_type);
        }
        for name in &mut extras.template_params {
            *name = renamed(name).unwrap_or(*name);
        }
        for (name, _) in &mut extras.template_bindings {
            *name = renamed(name).unwrap_or(*name);
        }
        for (name, default) in extras.template_param_defaults.iter_mut() {
            *name = renamed(name).unwrap_or(*name);
            rename(default);
        }
        for (old, new) in &renames {
            if let Some(bound) = extras.template_param_bounds.remove(old) {
                extras.template_param_bounds.insert(*new, bound);
            }
        }
        extras.template_param_bounds.values_mut().for_each(rename);
    }
    let names_renamed = |param: &crate::types::ParameterInfo| {
        [
            &param.type_hint,
            &param.param_out_type,
            &param.closure_this_type,
        ]
        .into_iter()
        .flatten()
        .any(|ty| ty.contains_name_matching(&|name| types.contains_key(name)))
    };
    if method.parameters.iter().any(names_renamed) {
        for param in method.parameters.make_mut() {
            [
                &mut param.type_hint,
                &mut param.param_out_type,
                &mut param.closure_this_type,
            ]
            .into_iter()
            .flatten()
            .for_each(rename);
        }
    }
}

/// Substitute what a call binds into `method`'s signature: its own
/// `@template` parameters along with its class's.
pub(crate) fn bind_method_templates(method: &mut MethodInfo, subs: &HashMap<String, PhpType>) {
    if let Some(ret) = &method.return_type {
        let substituted = ret.substitute(subs);
        method.return_type = Some(substituted_return_or_native(
            ret,
            substituted,
            method.native_return_type.as_ref(),
        ));
    }
    if let Some(extras) = method.extras.as_deref_mut() {
        if let Some(ref mut cond) = extras.conditional_return {
            apply_substitution_to_conditional(cond, subs);
        }
        // `@phpstan-assert-if-true T $id` on a generic interface promises the
        // implementation's `T`, not the bound.
        for assertion in &mut extras.type_assertions {
            assertion.asserted_type = assertion.asserted_type.substitute(subs);
        }
        // So does `@phpstan-self-out static<T>`.
        if let Some(ref mut self_out) = extras.self_out {
            *self_out = self_out.substitute(subs);
        }
        // `@template TResult = T` falls back to the class's `T`, which the
        // receiver binds just as it binds `T` in the signature.
        for (_, default) in extras.template_param_defaults.iter_mut() {
            *default = default.substitute(subs);
        }
        // So does `@template F of E`: an argument is held to the `E` the
        // receiver bound, not to `E`'s own bound.
        for bound in extras.template_param_bounds.values_mut() {
            *bound = bound.substitute(subs);
        }
    }
    // Only copy-on-write the shared parameter list when a parameter
    // actually references a substituted name — substitution usually
    // rewrites just the return type.
    let keys: Vec<String> = subs.keys().cloned().collect();
    let any_param_referenced = method.parameters.iter().any(|p| {
        [&p.type_hint, &p.param_out_type]
            .into_iter()
            .flatten()
            .any(|h| h.references_any_template_param(&keys))
    });
    if any_param_referenced {
        let accepting = accepting_substitutions(subs);
        for param in method.parameters.make_mut() {
            if let Some(hint) = &mut param.type_hint {
                *hint = match &accepting {
                    Some(accepting) => {
                        accepted_type(hint, param.native_type_hint.as_ref(), subs, accepting)
                    }
                    None => hint.substitute(subs),
                };
            }
            if let Some(out) = &mut param.param_out_type {
                *out = out.substitute(subs);
            }
        }
    }
}

/// `subs` with each [`OpenNever`](TypeKind::OpenNever) read as its bound, or
/// `None` when it binds none: a template an empty array was all there was to
/// infer from accepts whatever its bound does.
fn accepting_substitutions(subs: &HashMap<String, PhpType>) -> Option<HashMap<String, PhpType>> {
    subs.values().any(PhpType::contains_open_never).then(|| {
        subs.iter()
            .map(|(name, ty)| (name.clone(), ty.accepting_open_never()))
            .collect()
    })
}

/// What a parameter or property declared `hint` accepts once `subs` is
/// substituted in, `accepting` being its [`accepting_substitutions`].
fn accepted_type(
    hint: &PhpType,
    native: Option<&PhpType>,
    subs: &HashMap<String, PhpType>,
    accepting: &HashMap<String, PhpType>,
) -> PhpType {
    let accepted = hint.substitute_accepting(subs, accepting);
    // An inherited native `self` names the declaring class with the
    // inheriting class's templates as its arguments.
    let native = native.map(|native| native.substitute_accepting(subs, accepting));
    match native.as_ref() {
        // The bound says what the template could be, not what is taken here:
        // `T of object` on `Animal $animal` still takes only an `Animal`.
        Some(native) if names_open_never(hint, subs) && native.is_subtype_of(&accepted) => {
            native.clone()
        }
        native => substituted_return_or_native(hint, accepted, native),
    }
}

/// Whether `hint` is one of the templates `subs` binds to an
/// [`OpenNever`](TypeKind::OpenNever), nullable or not.
fn names_open_never(hint: &PhpType, subs: &HashMap<String, PhpType>) -> bool {
    let non_null = hint.non_null_type();
    let hint = non_null.as_ref().unwrap_or(hint);
    let name = match (hint.as_template_param(), hint.kind()) {
        (Some((name, _)), _) => name,
        (None, TypeKind::Named(name)) => *name,
        _ => return false,
    };
    subs.get(name.as_str()).is_some_and(PhpType::is_open_never)
}

/// What a method declared to return `declared` returns, or a parameter or
/// property declared `declared` accepts, once its templates are
/// `substituted` in. A template that falls back to `mixed` says less than the
/// native hint does, as a `mixed` docblock does where the parser first weighs
/// the two, so `@return T` on `: Config` stays a `Config`.
pub(crate) fn substituted_return_or_native(
    declared: &PhpType,
    substituted: PhpType,
    native: Option<&PhpType>,
) -> PhpType {
    match native {
        Some(native) if substituted.is_mixed() && !declared.is_mixed() => native.clone(),
        _ => substituted,
    }
}

/// Re-express each late-bound `static<…>` / `$this<…>` in what `method`
/// returns and in its self-out type, written with arguments for
/// `declaring`'s template parameters, with arguments for `child`'s: the
/// class late static binding names once `child` inherits the method.
///
/// `subs` binds `declaring`'s templates in `child`'s own terms
/// (`@implements Foo<U, T>` binds `Foo`'s `T` to `U`), and has already been
/// applied to the method.  A template of `child` that the binding hands
/// straight to one of `declaring`'s takes the argument written in that
/// one's place; any other takes its default or its bound, the way PHPStan
/// re-bases a generic `static`.
///
/// A `child` with no templates of its own is typed by its binding, so
/// `static<…>` is plain `static` there, as PHPStan has it, unless `rebind`
/// shows how the arguments name `child` with its `@extends` binding
/// replaced and they differ from it (see [`LateBoundRebind`]).
pub(crate) fn rebase_late_bound_returns(
    method: &mut MethodInfo,
    declaring: &[Atom],
    rebind: Option<&LateBoundRebind>,
    subs: &HashMap<String, PhpType>,
    child: &ClassInfo,
) {
    let rebase = |ty: &PhpType| {
        ty.map_late_bound_generics(&|name, args| {
            if child.template_params.is_empty() {
                return match rebind.and_then(|rebind| rebind.rebound_args(&args)) {
                    Some(rebound) => PhpType::generic_atom(name, rebound),
                    None => PhpType::named(name),
                };
            }
            let rebased = child
                .template_params
                .iter()
                .map(|param| {
                    declaring
                        .iter()
                        .position(|tpl| subs.get(tpl.as_str()).is_some_and(|b| b.is_named(param)))
                        .and_then(|at| args.get(at).cloned())
                        .unwrap_or_else(|| default_type_arg(child, param))
                })
                .collect();
            PhpType::generic_atom(name, rebased)
        })
    };
    if let Some(ret) = &mut method.return_type
        && ret.contains_late_bound_generic()
    {
        *ret = rebase(ret);
    }
    if let Some(extras) = method.extras.as_deref_mut() {
        for ty in [&mut extras.conditional_return, &mut extras.self_out]
            .into_iter()
            .flatten()
        {
            if ty.contains_late_bound_generic() {
                *ty = rebase(ty);
            }
        }
    }
}

/// Whether [`rebase_late_bound_returns`] would rewrite anything in
/// `method`.
pub(crate) fn method_has_late_bound_generic(method: &MethodInfo) -> bool {
    method
        .return_type
        .as_ref()
        .is_some_and(PhpType::contains_late_bound_generic)
        || method.extras.as_deref().is_some_and(|extras| {
            [&extras.conditional_return, &extras.self_out]
                .into_iter()
                .flatten()
                .any(PhpType::contains_late_bound_generic)
        })
}

/// What `child`'s template parameters are, folded into the
/// fingerprint of a transform that re-bases late-bound returns onto them
/// (see [`rebase_late_bound_returns`]), since two children can bind an
/// ancestor the same way while ordering their own templates differently.
/// For a child without templates it is how `rebind` maps the arguments,
/// and otherwise empty, which still sets its copies apart from a plain
/// substitution of the ancestor (`Foo<int>`), where `static<…>` keeps its
/// arguments.
pub(crate) fn late_bound_rebase_key(child: &ClassInfo, rebind: Option<&LateBoundRebind>) -> String {
    let mut key = String::new();
    if let Some(rebind) = rebind {
        rebind.write_key(&mut key);
    }
    for param in &child.template_params {
        key.push_str(param);
        key.push('=');
        key.push_str(&default_type_arg(child, param).to_string());
        key.push(';');
    }
    key
}

/// Whether [`replace_bare_self_in_method`] would rewrite anything in
/// `method`.
///
/// Checks the same fields the replacement touches (return type,
/// `@phpstan-self-out` and parameter hints) so callers can keep the shared
/// `Arc<MethodInfo>` when the rewrite would be a no-op.
pub(crate) fn method_has_bare_self(method: &MethodInfo) -> bool {
    method
        .return_type
        .as_ref()
        .is_some_and(|r| r.contains_bare_self())
        || method.self_out().is_some_and(PhpType::contains_bare_self)
        || method.parameters.iter().any(param_has_bare_self)
}

/// Whether either of a parameter's hints, the type it leaves in a by-reference
/// argument, or the `$this` it binds in a closure passed to it, names a
/// bare `self`.
fn param_has_bare_self(param: &crate::types::ParameterInfo) -> bool {
    [
        &param.type_hint,
        &param.native_type_hint,
        &param.param_out_type,
        &param.closure_this_type,
    ]
    .into_iter()
    .any(|ty| ty.as_ref().is_some_and(PhpType::contains_bare_self))
}

/// Whether an inheritance merge would rewrite a relative class keyword in
/// `method`: bare `self`, or bare `parent` when the declaring class's own
/// parent is known.
pub(crate) fn method_has_inherited_class_keyword(
    method: &MethodInfo,
    declaring_parent: Option<&str>,
) -> bool {
    method_has_bare_self(method) || (declaring_parent.is_some() && method_has_bare_parent(method))
}

fn method_has_bare_parent(method: &MethodInfo) -> bool {
    method
        .return_type
        .as_ref()
        .is_some_and(|r| r.contains_bare_parent())
        || method.parameters.iter().any(|p| {
            [&p.type_hint, &p.native_type_hint]
                .into_iter()
                .flatten()
                .any(PhpType::contains_bare_parent)
        })
}

/// Bind the relative class keywords of an inherited method to concrete
/// classes: bare `self` to `self_type`, bare `parent` to
/// `declaring_parent`.
///
/// Both bind to the class that *declares* the method, so an inherited copy
/// must carry those classes rather than the keywords — resolving them against
/// the class a call is made on names the wrong class as soon as a subclass
/// sits in between. `static` is deliberately left alone: it binds late, to the
/// class the call is made on.
pub(crate) fn bind_inherited_class_keywords(
    method: &mut MethodInfo,
    self_type: &PhpType,
    declaring_parent: Option<&str>,
) {
    replace_bare_self_in_method(method, self_type);
    let Some(declaring_parent) = declaring_parent else {
        return;
    };
    let bind = |ty: &mut Option<PhpType>| {
        if let Some(t) = ty
            && t.contains_bare_parent()
        {
            *t = t.replace_bare_parent(declaring_parent);
        }
    };
    bind(&mut method.return_type);
    bind(&mut method.native_return_type);
    if method_has_bare_parent(method) {
        for param in method.parameters.make_mut() {
            bind(&mut param.type_hint);
            bind(&mut param.native_type_hint);
        }
    }
}

/// Whether an inheritance merge would rewrite a relative class keyword in
/// `property`'s effective or native type: bare `self`, or bare `parent` when
/// the declaring class's own parent is known.
pub(crate) fn property_has_inherited_class_keyword(
    property: &PropertyInfo,
    declaring_parent: Option<&str>,
) -> bool {
    [&property.type_hint, &property.native_type_hint]
        .into_iter()
        .flatten()
        .any(|h| h.contains_bare_self() || (declaring_parent.is_some() && h.contains_bare_parent()))
}

/// Bind the relative class keywords in an inherited property's type to the
/// classes the declaration meant, like [`bind_inherited_class_keywords`]
/// does for a method.
pub(crate) fn bind_inherited_class_keywords_in_property(
    property: &mut PropertyInfo,
    self_type: &PhpType,
    declaring_parent: Option<&str>,
) {
    for ty in [
        &mut property.type_hint,
        &mut property.native_type_hint,
        &mut property.accepted_type,
    ] {
        let Some(hint) = ty else {
            continue;
        };
        if hint.contains_bare_self() {
            *hint = hint.replace_bare_self_with(self_type);
        }
        if let Some(declaring_parent) = declaring_parent
            && hint.contains_bare_parent()
        {
            *hint = hint.replace_bare_parent(declaring_parent);
        }
    }
}

/// The type a bare `self` written in `class` stands for: the class, with
/// its own template parameters as arguments when it is generic, bound
/// through `subs` (the arguments an `@extends` gives them).
///
/// A generic class's `self` is the class with the arguments of the
/// instance at hand, so a call through `Builder<Book>` to a method that
/// returns `self` gives `Builder<Book>`, wherever the method is declared.
pub(crate) fn declared_self_type(class: &ClassInfo, subs: &HashMap<String, PhpType>) -> PhpType {
    let fqn = class.fqn();
    if class.template_params.is_empty() {
        return PhpType::named(fqn);
    }
    PhpType::generic_atom(
        fqn,
        class
            .template_params
            .iter()
            .map(|param| {
                subs.get(param.as_str())
                    .cloned()
                    .unwrap_or_else(|| PhpType::named(*param))
            })
            .collect(),
    )
}

/// Replace bare `self` in a method's return type and parameter hints
/// with `self_type` (see [`declared_self_type`]).
///
/// `self` binds to the class that declares the method, so an inherited
/// or trait-imported method must carry the declaring class rather than
/// the literal keyword. `static` is deliberately left alone: it binds
/// late, to the class the call is made on.
///
/// The native hints are bound alongside the effective ones. Enrichment
/// reads an effective type that differs from its native hint as a
/// docblock override, so binding only one side would make the bound copy
/// look richer than it is and let it overwrite an override's narrower
/// native return type.
pub(crate) fn replace_bare_self_in_method(method: &mut MethodInfo, self_type: &PhpType) {
    if method_has_bare_self(method) {
        let named = |name: &str| self_type.contains_name_matching(&|n| n == name);
        rename_captured_templates(method, |_, name| named(name), named);
    }
    let bind = |ty: &mut Option<PhpType>| {
        if let Some(t) = ty
            && t.contains_bare_self()
        {
            *t = t.replace_bare_self_with(self_type);
        }
    };
    bind(&mut method.return_type);
    bind(&mut method.native_return_type);
    if method.self_out().is_some_and(PhpType::contains_bare_self) {
        bind(&mut method.extras_mut().self_out);
    }
    if method.parameters.iter().any(param_has_bare_self) {
        for param in method.parameters.make_mut() {
            bind(&mut param.type_hint);
            bind(&mut param.native_type_hint);
            bind(&mut param.param_out_type);
            bind(&mut param.closure_this_type);
        }
    }
}

/// Apply generic type substitution to a conditional return type tree.
///
/// Delegates to [`PhpType::substitute`] which recursively walks all
/// type variants (including nested conditionals) and replaces template
/// parameter names with their concrete types.
pub(crate) fn apply_substitution_to_conditional(
    cond: &mut PhpType,
    subs: &HashMap<String, PhpType>,
) {
    *cond = cond.substitute(subs);
}

/// Apply generic type substitution to a property's type hint, keeping what
/// the property accepts beside it where the two come to differ.
pub(crate) fn apply_substitution_to_property(
    property: &mut PropertyInfo,
    subs: &HashMap<String, PhpType>,
) {
    if let Some(accepted) = &mut property.accepted_type {
        *accepted = accepted.substitute(subs).accepting_open_never();
    }
    if let Some(hint) = &mut property.type_hint {
        let held = hint.substitute(subs);
        if property.accepted_type.is_none()
            && let Some(accepting) = accepting_substitutions(subs)
        {
            let accepted =
                accepted_type(hint, property.native_type_hint.as_ref(), subs, &accepting);
            property.accepted_type = (accepted != held).then_some(accepted);
        }
        *hint = held;
    }
    if !property.get_assertions.is_empty() {
        for assertion in property.get_assertions.iter_mut() {
            assertion.asserted_type = assertion.asserted_type.substitute(subs);
        }
    }
}

/// Whether [`apply_substitution_to_method`] would rewrite anything in
/// `method` given a substitution keyed by `template_params`.
///
/// When this returns `false` the substitution is a guaranteed no-op, so
/// callers can keep the shared `Arc<MethodInfo>` (copy-on-write) instead
/// of deep-cloning and re-substituting. This is the dominant memory
/// saving in the inheritance merge: an Eloquent subclass inherits
/// hundreds of parent methods, but only the handful that actually mention
/// a template parameter need a distinct, substituted copy. The checked
/// fields mirror [`apply_substitution_to_method`] exactly (return type,
/// conditional return, type assertions, self-out type, parameter in and out
/// types, template defaults and bounds), and so do the names it leaves
/// alone: those the method declares as its own templates.
pub(crate) fn method_references_params(method: &MethodInfo, template_params: &[String]) -> bool {
    let own = method.template_params();
    let is_own = |name: &String| own.iter().any(|param| param.as_str() == name.as_str());
    let class_scoped: Vec<String>;
    let template_params = if !own.is_empty() && template_params.iter().any(is_own) {
        class_scoped = template_params
            .iter()
            .filter(|name| !is_own(name))
            .cloned()
            .collect();
        class_scoped.as_slice()
    } else {
        template_params
    };
    if template_params.is_empty() {
        return false;
    }
    method
        .return_type
        .as_ref()
        .is_some_and(|r| r.references_any_template_param(template_params))
        || method
            .conditional_return()
            .as_ref()
            .is_some_and(|c| c.references_any_template_param(template_params))
        || method.type_assertions().iter().any(|a| {
            a.asserted_type
                .references_any_template_param(template_params)
        })
        || method
            .self_out()
            .is_some_and(|out| out.references_any_template_param(template_params))
        || method.parameters.iter().any(|p| {
            [&p.type_hint, &p.param_out_type]
                .into_iter()
                .flatten()
                .any(|h| h.references_any_template_param(template_params))
        })
        || method
            .template_param_defaults()
            .iter()
            .any(|(_, d)| d.references_any_template_param(template_params))
        || method
            .template_param_bounds()
            .values()
            .any(|b| b.references_any_template_param(template_params))
}

/// Whether [`apply_substitution_to_property`] would rewrite `property`'s
/// types or `get` hook assertions given a substitution keyed by
/// `template_params`.
pub(crate) fn property_references_params(
    property: &PropertyInfo,
    template_params: &[String],
) -> bool {
    if template_params.is_empty() {
        return false;
    }
    [&property.type_hint, &property.accepted_type]
        .into_iter()
        .flatten()
        .any(|h| h.references_any_template_param(template_params))
        || property.get_assertions.iter().any(|assertion| {
            assertion
                .asserted_type
                .references_any_template_param(template_params)
        })
}

/// Fill in every template parameter of `source` that `subs` leaves
/// unbound, using the parameter's declared default (`@template T = Foo`),
/// else its bound (`@template T of object` → `object`), else `mixed`. A
/// default or bound naming another parameter reads what that one is bound
/// to.
///
/// A class that extends, uses, or implements a generic without saying what
/// it binds the parameters to would otherwise leak the raw template names
/// into the members it inherits.
pub(crate) fn fill_template_bounds(source: &ClassInfo, subs: &mut HashMap<String, PhpType>) {
    fill_unbound_templates(
        &source.template_params,
        |param| default_type_arg(source, param),
        subs,
    );
}

/// What each of `method`'s own `@template` parameters reads as when
/// nothing binds it: its declared default, else its bound, else `mixed`,
/// as [`fill_template_bounds`] reads a class's.
#[cfg(feature = "laravel")]
pub(crate) fn method_template_fallbacks(method: &MethodInfo) -> HashMap<String, PhpType> {
    let mut fallbacks = HashMap::new();
    fill_unbound_templates(
        method.template_params(),
        |param| {
            method
                .template_param_defaults()
                .iter()
                .find(|(name, _)| name == param)
                .map(|(_, default)| default)
                .or_else(|| method.template_param_bounds().get(param))
                .cloned()
                .unwrap_or_else(PhpType::mixed)
        },
        &mut fallbacks,
    );
    fallbacks
}

/// Map each of `params` that `subs` leaves unbound to its `fallback`, read
/// against what the parameters before it are bound to.
fn fill_unbound_templates(
    params: &[Atom],
    fallback: impl Fn(&Atom) -> PhpType,
    subs: &mut HashMap<String, PhpType>,
) {
    for param_name in params {
        let key = param_name.to_string();
        if subs.contains_key(key.as_str()) {
            continue;
        }
        let fallback = fallback(param_name).substitute(subs);
        subs.insert(key, fallback);
    }
}

/// Build a substitution map for a parent class based on the child's
/// `@extends` generics and the parent's `@template` parameters.
///
/// If the child declares `@extends Collection<int, Language>` and the
/// parent `Collection` has `@template TKey` and `@template TValue`,
/// the returned map is `{TKey => int, TValue => Language}`.
///
/// When `active_subs` is non-empty (from a higher-level ancestor), the
/// type arguments are first resolved through those substitutions.  This
/// handles chained generics like:
///
/// ```text
/// class A { @template U }
/// class B extends A { @template T, @extends A<T> }
/// class C extends B { @extends B<Foo> }
/// ```
///
/// When resolving `C`: at level 1 (B), `active_subs` is empty and we
/// build `{T => Foo}`.  At level 2 (A), `current` is B whose
/// `@extends A<T>` gets the active substitution `{T => Foo}` applied,
/// yielding `{U => Foo}`.
pub(crate) fn build_substitution_map(
    current: &ClassInfo,
    parent: &ClassInfo,
    active_subs: &HashMap<String, PhpType>,
) -> HashMap<String, PhpType> {
    // Search `current.extends_generics` for an entry matching this parent.
    // Also check `implements_generics` for interface inheritance.  With
    // no entry, nothing binds the parent's templates: `active_subs` belongs
    // to `current`'s, which a parent's template of the same name is not.
    bind_template_args(
        parent,
        current
            .extends_generics
            .iter()
            .chain(current.implements_generics.iter()),
        active_subs,
    )
    .unwrap_or_default()
}

/// Bind `parent`'s `@template` parameters to the type arguments of the
/// `generics` entry (`@extends`/`@implements`/`@use`) that names it.
///
/// Each argument is first resolved through `active_subs`, so a chained
/// `@extends A<T>` binds what `T` stands for at the level below.  A short
/// argument list is right-aligned onto the trailing parameters, matching
/// `build_generic_subs` and PHPStan/Psalm convention, so
/// `@extends Collection<User>` binds `User` to the value parameter.
///
/// `None` when `parent` declares no template parameters or no entry
/// names it; callers pick their own fallback.
pub(crate) fn bind_template_args<'g>(
    parent: &ClassInfo,
    generics: impl IntoIterator<Item = &'g (Atom, Vec<PhpType>)>,
    active_subs: &HashMap<String, PhpType>,
) -> Option<HashMap<String, PhpType>> {
    if parent.template_params.is_empty() {
        return None;
    }
    let parent_fqn = parent.fqn();
    let type_args = generics
        .into_iter()
        .find(|(name, _)| {
            name.strip_prefix('\\')
                .unwrap_or(name)
                .eq_ignore_ascii_case(&parent_fqn)
        })
        .map(|(_, args)| args)?;

    let mut map = HashMap::new();
    let offset = generic_arg_offset(parent, type_args.len());

    let mut omitted: Vec<&Atom> = Vec::new();
    for (i, param_name) in parent.template_params.iter().enumerate() {
        match i.checked_sub(offset).and_then(|index| type_args.get(index)) {
            Some(arg) => {
                let resolved = if active_subs.is_empty() {
                    arg.clone()
                } else {
                    arg.substitute(active_subs)
                };
                map.insert(param_name.to_string(), resolved);
            }
            // A skipped leading (key-like) param falls back to its declared
            // default, bound, or `mixed` so the raw template name never
            // leaks.
            None if i < offset => omitted.push(param_name),
            // A trailing param the arguments stop short of takes its
            // declared default, which can name another parameter
            // (`@template EO of DI = DI`) and so stands for what that one
            // received. Without a default it is left for
            // `fill_template_bounds`.
            None if parent.template_param_defaults.contains_key(param_name) => {
                omitted.push(param_name);
            }
            None => {}
        }
    }
    let fallbacks: Vec<PhpType> = omitted
        .iter()
        .map(|param_name| default_type_arg(parent, param_name).substitute(&map))
        .collect();
    for (param_name, fallback) in omitted.into_iter().zip(fallbacks) {
        map.insert(param_name.to_string(), fallback);
    }

    Some(map)
}

/// Apply a substitution map to a type string.
///
/// Handles:
///   - Direct match: `"TValue"` → `"Language"`
///   - Nullable: `"?TValue"` → `"?Language"`
///   - Union types: `"TValue|null"` → `"Language|null"`
///   - Intersection types: `"TValue&Countable"` → `"Language&Countable"`
///   - Generic params: `"array<TKey, TValue>"` → `"array<int, Language>"`
///   - Nested generics: `"Collection<TKey, list<TValue>>"` →
///     `"Collection<int, list<Language>>"`
///   - Combinations: `"?Collection<TKey, TValue>|null"` → resolved correctly
///
/// Internally delegates to [`PhpType::substitute`] which walks the
/// parsed type tree.  This wrapper preserves the `&str → Cow<str>` API
/// for test assertions that compare type strings before and after
/// substitution.
#[cfg(test)]
pub(crate) fn apply_substitution<'a>(
    type_str: &'a str,
    subs: &HashMap<String, PhpType>,
) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    let s = type_str.trim();
    if s.is_empty() || subs.is_empty() {
        return Cow::Borrowed(s);
    }

    // ── Early exit: if the type string doesn't contain any of the
    // substitution keys as a substring, no replacement can happen.
    // This skips the vast majority of type strings that don't reference
    // template parameters, avoiding all allocation and recursion.
    if !subs.keys().any(|key| s.contains(key.as_str())) {
        return Cow::Borrowed(s);
    }

    let parsed = PhpType::parse(s);
    let substituted = parsed.substitute(subs);
    let result = substituted.to_string();

    // If the result is identical to the input, return borrowed to
    // avoid unnecessary allocation in callers that check for changes.
    if result == s {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(result)
    }
}

/// Build a substitution map from a class's template parameters and
/// concrete type arguments.
///
/// Handles right-alignment when fewer arguments than template parameters
/// are provided (see [`apply_generic_args`] for details on the heuristic).
///
/// Returns an empty map when no substitutions can be made (e.g. when
/// `template_params` or `type_args` is empty).
pub(crate) fn build_generic_subs(
    class: &ClassInfo,
    type_args: &[PhpType],
) -> HashMap<String, PhpType> {
    if class.template_params.is_empty() || type_args.is_empty() {
        return HashMap::new();
    }

    // When fewer type arguments are provided than template parameters,
    // right-align the args so that trailing (value) params get bound
    // and leading key-like params stay unbound.  This handles the
    // common PHP pattern of writing `Collection<Model>` instead of
    // `Collection<int, Model>` — the single arg should bind to
    // `TValue`/`TModel`, not `TKey`.
    //
    // The heuristic only activates when every skipped leading param
    // has an `array-key` (or `int` / `string`) bound, which is the
    // universal convention for collection key parameters.
    let offset = generic_arg_offset(class, type_args.len());

    let mut subs = HashMap::new();
    let mut omitted: Vec<(&Atom, PhpType)> = Vec::new();
    for (i, param_name) in class.template_params.iter().enumerate() {
        // Skipped (right-aligned) params, and params left over once the
        // arguments run out, fall back to their declared default, upper
        // bound, or `mixed` so the raw template name never leaks into
        // downstream consumers.
        match i.checked_sub(offset).and_then(|index| type_args.get(index)) {
            // `mixed` (which is also what a `*` projection parses to) is
            // outside any bound, so it reads as the bound, the way a call
            // treats an argument its template's bound rules out.
            Some(arg) if arg.is_mixed() && class.template_param_bounds.contains_key(param_name) => {
                omitted.push((param_name, class.template_param_bounds[param_name].clone()));
            }
            Some(arg) => {
                subs.insert(param_name.to_string(), arg.clone());
            }
            None => omitted.push((param_name, default_type_arg(class, param_name))),
        }
    }
    // A default or bound can name another parameter (`@template EO of DI =
    // DI`), which stands for whatever that parameter received here.
    for (_, fallback) in &mut omitted {
        *fallback = fallback.substitute(&subs);
    }
    for (param_name, fallback) in omitted {
        subs.insert(param_name.to_string(), fallback);
    }
    bound_open_nevers(class, &mut subs);

    subs
}

/// Give each of `class`'s templates that `subs` binds to an
/// [`OpenNever`](TypeKind::OpenNever) the template's own bound, read against
/// what the parameters before it are bound to. One that already has a bound,
/// from the class that handed it on, keeps it.
pub(crate) fn bound_open_nevers(class: &ClassInfo, subs: &mut HashMap<String, PhpType>) {
    if class.template_param_bounds.is_empty() || !subs.values().any(PhpType::is_open_never) {
        return;
    }
    let mut accepting: HashMap<String, PhpType> = subs
        .iter()
        .map(|(name, ty)| (name.clone(), ty.accepting_open_never()))
        .collect();
    for param in &class.template_params {
        let Some(bound) = class.template_param_bounds.get(param) else {
            continue;
        };
        let unbounded = subs.get(param.as_str()).is_some_and(PhpType::is_open_never)
            && accepting.get(param.as_str()).is_some_and(PhpType::is_mixed);
        if !unbounded {
            continue;
        }
        let bound = bound.substitute_accepting(subs, &accepting);
        accepting.insert(param.to_string(), bound.clone());
        subs.insert(param.to_string(), PhpType::open_never_within(bound));
    }
}

/// Build default type arguments for a class whose template parameters
/// have no concrete bindings (e.g. `new Collection()` without a generic
/// annotation).
///
/// Each template parameter is mapped to its declared default when present
/// (`@template T of Foo = Bar` → `Bar`), otherwise to its upper bound
/// (`@template T of Foo` → `Foo`) or `mixed` when neither exists.
/// The returned vector is ordered to match `class.template_params`.
///
/// A declared default is the concrete argument an omitted generic parameter
/// receives. Parameters without one follow PHPStan's `resolveToBounds()`
/// semantics so downstream consumers never see raw names like `TValue`.
/// A bound or default naming an earlier parameter (`@template U of T`)
/// reads what that one falls back to.
pub(crate) fn default_type_args(class: &ClassInfo) -> Vec<PhpType> {
    let args: Vec<PhpType> = class
        .template_params
        .iter()
        .map(|p| default_type_arg(class, p))
        .collect();
    if !args
        .iter()
        .any(|arg| arg.references_any_name(&class.template_params))
    {
        return args;
    }
    let mut subs = HashMap::new();
    fill_template_bounds(class, &mut subs);
    class
        .template_params
        .iter()
        .map(|p| subs.remove(p.as_str()).unwrap_or_else(PhpType::mixed))
        .collect()
}

/// The type arguments `child`'s `@extends` tag hands its parent `parent`,
/// so a call written against the parent from inside the child
/// (`parent::get()`) sees `@extends Foo<Dog>`'s `Dog` where the parent
/// says `T`.  `None` when the child does not extend `parent` generically.
pub(crate) fn extends_type_args(child: &ClassInfo, parent: &ClassInfo) -> Option<Vec<PhpType>> {
    let parent_fqn = parent.fqn();
    child
        .extends_generics
        .iter()
        .find(|(name, _)| {
            name.strip_prefix('\\')
                .unwrap_or(name)
                .eq_ignore_ascii_case(&parent_fqn)
        })
        .map(|(_, args)| args.clone())
}

/// Overlay call-site template values on a class's declared defaults.
///
/// Known receiver or method substitutions take precedence. The borrowed fast
/// path avoids work for the common case where the class declares no defaults,
/// or where the receiver already supplies every defaulted parameter.
pub(crate) fn template_values_with_defaults<'a>(
    class: &ClassInfo,
    values: &'a HashMap<String, PhpType>,
) -> Cow<'a, HashMap<String, PhpType>> {
    if class.template_param_defaults.is_empty()
        || class
            .template_param_defaults
            .keys()
            .all(|name| values.contains_key(name.as_str()))
    {
        return Cow::Borrowed(values);
    }

    let mut merged = HashMap::with_capacity(class.template_param_defaults.len() + values.len());
    merged.extend(
        class
            .template_param_defaults
            .iter()
            .map(|(name, default)| (name.to_string(), default.clone())),
    );
    merged.extend(
        values
            .iter()
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    Cow::Owned(merged)
}

/// Drop a method's own `@template` parameters from a call's template values.
///
/// A conditional keyed on a class-level parameter (`TAsync is false`) is
/// decided by the value that parameter holds, but one keyed on the method's
/// own (`T is int`) is decided by the argument that binds `T` — comparing it
/// against the substituted value instead reads a resolved type as though it
/// were a literal and picks the wrong branch. Stripping the method's names
/// leaves those conditionals to the argument-binding path.
pub(crate) fn class_scoped_template_values<'a>(
    values: &'a HashMap<String, PhpType>,
    method_template_params: &[Atom],
) -> Cow<'a, HashMap<String, PhpType>> {
    if method_template_params.is_empty()
        || !method_template_params
            .iter()
            .any(|name| values.contains_key(name.as_str()))
    {
        return Cow::Borrowed(values);
    }

    Cow::Owned(
        values
            .iter()
            .filter(|(name, _)| {
                !method_template_params
                    .iter()
                    .any(|param| param.as_str() == name.as_str())
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
}

#[inline]
fn default_type_arg(class: &ClassInfo, param: &Atom) -> PhpType {
    class
        .template_param_defaults
        .get(param)
        .or_else(|| class.template_param_bounds.get(param))
        .cloned()
        .unwrap_or_else(PhpType::mixed)
}

/// Apply explicit generic type arguments to a class's members.
///
/// When a type hint includes generic parameters (e.g. `Collection<int, User>`),
/// this function maps them to the class's `@template` parameters and rewrites
/// all method return types, method parameter types, and property type hints
/// with the concrete types.
///
/// If the class has no `template_params` or no `type_args` are provided,
/// returns a clone of the class unchanged.
///
/// # Example
///
/// Given a `Collection` class with `@template TKey` and `@template TValue`,
/// calling `apply_generic_args(&collection_class, &[PhpType::parse("int"), PhpType::parse("User")])`
/// will substitute every occurrence of `TKey` with `int` and `TValue` with `User`
/// in the class's methods and properties.
pub(crate) fn apply_generic_args(class: &ClassInfo, type_args: &[PhpType]) -> ClassInfo {
    let subs = build_generic_subs(class, type_args);

    if subs.is_empty() {
        return class.clone();
    }

    let mut result = class.clone();
    let sub_keys: Vec<String> = subs.keys().cloned().collect();

    // Only copy-on-write the member vectors (and the individual members)
    // that actually reference a substituted template parameter.  A
    // generic variant like `Builder<User>` shares every method that does
    // not mention `TModel` with the base resolution instead of
    // deep-cloning the entire member set per instantiation.
    if result
        .methods
        .iter()
        .any(|m| method_references_params(m, &sub_keys))
    {
        let fp = crate::virtual_members::TransformFingerprint::new(Some(&subs), None, 0);
        for method in result.methods.make_mut() {
            if method_references_params(method, &sub_keys) {
                let transformed =
                    crate::virtual_members::intern_transformed_method(method, fp, || {
                        let mut m = (**method).clone();
                        apply_substitution_to_method(&mut m, &subs);
                        m
                    });
                *method = transformed;
            }
        }
    }
    if result
        .properties
        .iter()
        .any(|p| property_references_params(p, &sub_keys))
    {
        let fp = crate::virtual_members::TransformFingerprint::new(Some(&subs), None, 0);
        for property in result.properties.make_mut() {
            if property_references_params(property, &sub_keys) {
                let transformed =
                    crate::virtual_members::intern_transformed_property(property, fp, || {
                        let mut p = (**property).clone();
                        apply_substitution_to_property(&mut p, &subs);
                        p
                    });
                *property = transformed;
            }
        }
    }

    // Substitute template params in generic annotations so that
    // downstream consumers (e.g. foreach element-type extraction)
    // see concrete types instead of raw template param names.
    // For example, `@implements IteratorAggregate<TKey, TValue>`
    // becomes `@implements IteratorAggregate<int, Customer>` when
    // TKey=int, TValue=Customer.
    apply_substitution_to_generics(&mut result.implements_generics, &subs);
    apply_substitution_to_generics(&mut result.extends_generics, &subs);
    apply_substitution_to_generics(&mut result.use_generics, &subs);

    result
}

/// Compute the right-alignment offset when fewer type arguments are
/// provided than template parameters.
///
/// PHP/PHPStan/Psalm bind a short generic argument list to the *trailing*
/// template parameters: `Collection<User>` against `Collection<TKey,
/// TValue>` binds `TValue => User` and leaves `TKey` to its bound. The
/// heuristic only activates when every skipped leading parameter has a
/// key-like bound (`array-key`, `int`, or `string`), the universal
/// convention for collection key parameters. Otherwise it returns `0`
/// (left-aligned) so unrelated generics are not mis-bound.
pub(crate) fn right_align_offset(
    template_params: &[Atom],
    template_param_bounds: &crate::atom::AtomMap<PhpType>,
    num_args: usize,
) -> usize {
    if num_args >= template_params.len() {
        return 0;
    }
    let skip = template_params.len() - num_args;
    let all_skipped_are_key_like = template_params[..skip].iter().all(|param| {
        template_param_bounds
            .get(param)
            .is_some_and(is_key_like_bound)
    });
    if all_skipped_are_key_like { skip } else { 0 }
}

/// Where the written arguments of a generic `class` start among its
/// template parameters.
///
/// [`right_align_offset`] decides it from the parameters' bounds, which
/// leaves the core iterable interfaces out: their `TKey` is unbounded, yet
/// `Iterator<Foo>` names the value, not the key. PHPStan hard-codes the same
/// reading for `Traversable`, `Iterator`, `IteratorAggregate` and
/// `Generator`.
pub(crate) fn generic_arg_offset(class: &ClassInfo, num_args: usize) -> usize {
    if num_args == 1
        && class.template_params.len() > 1
        && matches!(
            class.fqn().as_str(),
            "Traversable" | "Iterator" | "IteratorAggregate" | "Generator"
        )
    {
        return 1;
    }
    right_align_offset(
        &class.template_params,
        &class.template_param_bounds,
        num_args,
    )
}

/// Whether a template parameter bound represents a key-like type.
///
/// Returns `true` for `array-key`, `int`, `string`, and other types
/// that are conventionally used as collection key bounds.  This is
/// used by [`apply_generic_args`] to right-align generic arguments
/// when fewer arguments than template parameters are provided.
fn is_key_like_bound(bound: &PhpType) -> bool {
    match bound.kind() {
        TypeKind::Named(_) => bound.is_array_key() || bound.is_int() || bound.is_string_type(),
        TypeKind::Union(members) => {
            // `int|string` is equivalent to `array-key`.
            !members.is_empty() && members.iter().all(|m| m.is_int() || m.is_string_type())
        }
        _ => false,
    }
}

/// Apply a substitution map to a list of generic annotations.
///
/// Each entry is `(ClassName, [TypeArg1, TypeArg2, …])`.  Only the type
/// arguments are substituted; the class name is left unchanged.
fn apply_substitution_to_generics(
    generics: &mut [(Atom, Vec<PhpType>)],
    subs: &HashMap<String, PhpType>,
) {
    for (_class_name, type_args) in generics.iter_mut() {
        for arg in type_args.iter_mut() {
            let substituted = arg.substitute(subs);
            if substituted != *arg {
                *arg = substituted;
            }
        }
    }
}
