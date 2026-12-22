//! Reading one member's type through the inheritance chain.

use crate::class_lookup::{ResolvedClassLoader, is_subtype_of};
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, MethodInfo, Visibility};

use super::{build_generic_subs, extract_generic_args_from_ancestor, fill_template_bounds};

/// Look up a method's return type through the inheritance chain.
///
/// Resolves inheritance for `class`, finds the method named
/// `method_name`, and returns its `return_type`.  This is a
/// convenience wrapper around [`resolve_class_fully`](crate::virtual_members::resolve_class_fully)
/// that eliminates the repeated merge → find → extract pattern
/// used across many modules.
///
/// Uses full resolution (base inheritance + virtual member providers)
/// so that virtual methods from `@method` tags, `@mixin` classes,
/// and framework providers are included.
pub(crate) fn resolve_method_return_type(
    class: &ClassInfo,
    method_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    with_answering_method(class, method_name, class_loader, |m| m.return_type.clone())
}

/// Whether the declaration of `method_name` that states its return type
/// decides it with a conditional, which only the call resolver, seeing the
/// receiver and the arguments, can evaluate.
pub(crate) fn method_return_is_conditional(
    class: &ClassInfo,
    method_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    with_answering_method(class, method_name, class_loader, |m| {
        Some(m.conditional_return().is_some())
    })
    .unwrap_or(false)
}

/// Apply `answer` to the declaration of `method_name` that states the
/// method's return type.
fn with_answering_method<T>(
    class: &ClassInfo,
    method_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
    answer: impl FnOnce(&MethodInfo) -> Option<T>,
) -> Option<T> {
    // Try the class directly first — it may already be fully resolved
    // with generic substitutions applied.  Falling through to the cache
    // would return the un-substituted base class (keyed by bare FQN),
    // losing template parameter substitutions like TModel → Product.
    //
    // A declaration that states no return type at all is not an answer,
    // though: an override written `public function getFileName()` with
    // `{@inheritDoc}` above it says nothing, and what it means is what the
    // ancestor said.  That type lives on the merged class, so fall through
    // to it rather than reporting the override's silence as "unknown".
    if let Some(m) = class.get_method(method_name)
        && m.return_type.is_some()
    {
        return answer(m);
    }
    let cache = crate::virtual_members::active_resolved_class_cache();
    let merged =
        crate::virtual_members::resolve_class_fully_maybe_cached(class, class_loader, cache);
    merged
        .methods
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(method_name))
        .and_then(|m| answer(m))
}

/// Look up a property's type hint through the inheritance chain.
///
/// Resolves inheritance for `class`, finds the property named
/// `prop_name`, and returns its `type_hint`.  This is a
/// convenience wrapper around [`resolve_class_fully`](crate::virtual_members::resolve_class_fully)
/// that eliminates the repeated merge → find → extract pattern
/// used across many modules.
///
/// Uses full resolution (base inheritance + virtual member providers)
/// so that virtual properties from `@property` tags, `@mixin` classes,
/// and framework providers are included.
///
/// This is the type a *read* yields: a `@property-write` property cannot
/// be read, so it is `never` whatever type the tag declares.
pub(crate) fn resolve_property_type_hint(
    class: &ClassInfo,
    prop_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    // Try the class directly first — it may already have the property
    // with generic substitutions applied.
    if let Some(p) = read_declaration(class, prop_name) {
        if p.is_write_only {
            return Some(PhpType::never());
        }
        if let Some(hint) = &p.type_hint {
            return Some(replace_self_in_property_type(hint.clone(), class));
        }
    }
    let cache = crate::virtual_members::active_resolved_class_cache();
    let merged =
        crate::virtual_members::resolve_class_fully_maybe_cached(class, class_loader, cache);
    property_type_hint_in(class, &merged, prop_name)
}

/// The declaration a read of `prop_name` on `class` goes by: the first one
/// of that name, unless that is a `@property-write` tag and a readable one
/// stands beside it.
fn read_declaration<'a>(
    class: &'a ClassInfo,
    prop_name: &str,
) -> Option<&'a crate::types::PropertyInfo> {
    let mut named = class.properties.iter().filter(|p| p.name == prop_name);
    let first = named.next()?;
    if !first.is_write_only {
        return Some(first);
    }
    Some(named.find(|p| !p.is_write_only).unwrap_or(first))
}

/// The type a read of `prop_name` yields from `merged`, the assembled
/// form of `class`, once `class`'s own declarations have had their say.
fn property_type_hint_in(
    class: &ClassInfo,
    merged: &ClassInfo,
    prop_name: &str,
) -> Option<PhpType> {
    if let Some(p) = read_declaration(merged, prop_name) {
        if p.is_write_only {
            return Some(PhpType::never());
        }
        if let Some(hint) = &p.type_hint {
            return Some(replace_self_in_property_type(hint.clone(), class));
        }
    }

    // Eloquent relation properties resolve case-insensitively: access like
    // `$model->orderproducts` flows through `__get()` → `isRelation()` →
    // `method_exists()`, so a relation-backed virtual property matches the
    // relationship regardless of the case used at the access site.
    if crate::laravel::class_has_relation_method_ci(merged, prop_name)
        && let Some(hint) = merged
            .properties
            .iter()
            .find(|p| p.is_virtual && p.name.eq_ignore_ascii_case(prop_name))
            .and_then(|p| p.type_hint.clone())
    {
        return Some(replace_self_in_property_type(hint, class));
    }

    // Fallback: if the class has a `__get` method with method-level
    // template parameters and an IndexAccess return type (e.g.
    // `@template K as key-of<TData>` / `@return TData[K]`), infer K
    // from the property name and evaluate the indexed access.
    // Try the original class first — it may already carry generic
    // substitutions (e.g. from `apply_generic_args`) so `__get`'s
    // return type is already concrete.
    if let Some(ty) = resolve_magic_get_return_type(class, prop_name) {
        return Some(ty);
    }
    resolve_magic_get_return_type(merged, prop_name)
}

/// The type an instance read of `prop_name` on `class` yields when the
/// read is written in `current_class`.
///
/// Outside the scope that may see a protected or private property, PHP
/// does not read it: it calls `__get` when the class has one, and the
/// read is whatever `__get` returns.  Only then does this differ from
/// [`resolve_property_type_hint`].
pub(crate) fn resolve_property_read_type(
    class: &ClassInfo,
    prop_name: &str,
    current_class: Option<&ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    // A public property, which is nearly every read, and a read from
    // inside the class itself, which covers `$this->prop`, are settled
    // without assembling the hierarchy.
    let reaches_directly = current_class.is_some_and(|c| c.fqn() == class.fqn())
        || class
            .properties
            .iter()
            .any(|p| p.name == prop_name && p.visibility == Visibility::Public);
    if reaches_directly {
        return resolve_property_type_hint(class, prop_name, class_loader);
    }
    let cache = crate::virtual_members::active_resolved_class_cache();
    let merged =
        crate::virtual_members::resolve_class_fully_maybe_cached(class, class_loader, cache);
    let mut named = merged
        .properties
        .iter()
        .filter(|p| p.name == prop_name && !p.is_static);
    if named.clone().next().is_none()
        && let Some(scope) = private_member_scope(class, current_class, class_loader, |scope| {
            scope
                .properties
                .iter()
                .any(|p| p.name == prop_name && !p.is_static && p.visibility == Visibility::Private)
        })
    {
        let hint = resolve_property_type_hint(scope, prop_name, class_loader)?;
        return Some(bind_ancestor_templates(hint, class, scope, class_loader));
    }
    if let Some(property) = named.clone().find(|p| !p.is_virtual)
        && property.visibility != Visibility::Public
        && merged.get_method_ci("__get").is_some()
        && !crate::diagnostics::member_visibility::access_site_reaches_property(
            &merged,
            prop_name,
            property.visibility,
            current_class,
            class_loader,
        )
    {
        // A virtual property of the same name (a `@property` tag, an
        // Eloquent relation) describes what `__get` hands back for it.
        if let Some(described) = named.find(|p| p.is_virtual && !p.is_write_only) {
            return described
                .type_hint
                .clone()
                .map(|hint| replace_self_in_property_type(hint, class));
        }
        return resolve_magic_get_return_type(class, prop_name)
            .or_else(|| resolve_magic_get_return_type(&merged, prop_name));
    }
    property_type_hint_in(class, &merged, prop_name)
}

/// `current_class`, when it is an ancestor of `class` and `declares` finds
/// the accessed private member on it.
///
/// PHP looks a private member up in the class the access is written in, so
/// code of a parent class reaches its own private members on an instance of
/// a subclass, whose assembled form does not carry them.
pub(crate) fn private_member_scope<'a>(
    class: &ClassInfo,
    current_class: Option<&'a ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
    declares: impl Fn(&ClassInfo) -> bool,
) -> Option<&'a ClassInfo> {
    current_class.filter(|scope| {
        declares(scope)
            && scope.fqn() != class.fqn()
            && is_subtype_of(class, &scope.fqn(), class_loader)
    })
}

/// Put what `class` binds the templates of its ancestor `ancestor` to in
/// place of them in `ty`, a type `ancestor` declares.
fn bind_ancestor_templates(
    ty: PhpType,
    class: &ClassInfo,
    ancestor: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    if ancestor.template_params.is_empty() {
        return ty;
    }
    let args = extract_generic_args_from_ancestor(
        &PhpType::named(class.fqn()),
        &ancestor.fqn(),
        class_loader,
    )
    .unwrap_or_default();
    let mut subs = build_generic_subs(ancestor, &args);
    fill_template_bounds(ancestor, &mut subs);
    ty.substitute(&subs)
}

/// Replace `self`/`static`/`$this` references in a property type with
/// the owning class's fully qualified name.
///
/// Skips replacement for synthetic classes (like `__object_shape`) where
/// `self` refers to the caller's context, not the synthetic class itself.
fn replace_self_in_property_type(ty: PhpType, class: &ClassInfo) -> PhpType {
    if ty.contains_self_ref() && !class.name.starts_with("__") {
        ty.replace_self(&class.fqn())
    } else {
        ty
    }
}

/// Resolve the return type of a property access through a `__get` magic
/// method whose return type indexes a shape by the accessed property name.
///
/// For example, given `@return array{a: int, b: string}[K]` on `__get`
/// with a method-level `@template K`, accessing `$obj->a` infers `K = 'a'`
/// from the property name and evaluates the index access to `int`.
fn resolve_magic_get_return_type(class: &ClassInfo, prop_name: &str) -> Option<PhpType> {
    let get_method = class
        .methods
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case("__get"))?;

    let return_type = get_method.return_type.as_ref()?;

    // When __get has no template params, return the declared return type
    // directly (with self/static resolved to the owning class).
    if get_method.template_params().is_empty() {
        let resolved = if return_type.contains_self_ref() {
            return_type.replace_self(&class.fqn())
        } else {
            return_type.clone()
        };
        return Some(resolved);
    }

    // Build a substitution map: for each method-level template parameter,
    // try to infer its value from the property name being accessed.
    let mut method_subs = std::collections::HashMap::new();
    for tparam in get_method.template_params() {
        // The template param is typically bounded by key-of<SomeShape>.
        // After class-level substitution the bound is already concrete
        // (e.g. key-of<array{a: int, b: string}> → 'a'|'b').
        // We infer the template value as a literal string matching the
        // property name.
        method_subs.insert(tparam.to_string(), PhpType::literal_string_value(prop_name));
    }

    let resolved = return_type.substitute(&method_subs);

    // Only return if the substitution actually resolved to something
    // concrete (not still an IndexAccess with an unresolved key).
    if matches!(&resolved.kind(), TypeKind::IndexAccess(_, _)) {
        return None;
    }

    Some(resolved)
}
