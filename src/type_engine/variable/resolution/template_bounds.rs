//! Reading the `@template` bounds and the `@param` and `@return` docblocks
//! of the declaration a body belongs to.

use std::sync::Arc;

use crate::class_lookup::ResolvedClassLoader;
use crate::docblock;
use crate::parser::preceding_docblock_text;
use crate::php_type::{PhpType, TypeKind, is_keyword_type};
use crate::type_engine::resolver::WrittenNames;
use crate::type_engine::variable::forward_walk::docblock_above;
use crate::types::ClassInfo;

/// Mark the method/function-level template parameters a type names with
/// the upper bounds their `@template T of Bound` annotations give them.
///
/// This handles the general case where a parameter type IS a template
/// parameter (e.g. `@param T $query` where `@template T of Builder`).
/// A bare `T` is an unresolvable named type, so member access on `$query`
/// would fail with "subject type 'T' could not be resolved".  Each bounded
/// `T` becomes a [`TemplateParam`](crate::php_type::TypeKind::TemplateParam)
/// instead, which is still displayed and substituted as `T` but resolves
/// as its bound, wherever the value travels.
///
/// Works on any `PhpType` structure — bare names, unions, intersections,
/// nullable wrappers, generics, etc. — via `PhpType::substitute`.
pub(in crate::type_engine::variable) fn substitute_template_param_bounds(
    ty: PhpType,
    content: &str,
    method_start_offset: usize,
    names: &WrittenNames<'_>,
) -> PhpType {
    // Quick check: only act when the type contains at least one bare
    // identifier that could be a template parameter.  This avoids the
    // docblock parse for the common case where the type is a concrete
    // class name or scalar.
    if !type_may_contain_template_param(&ty) {
        return ty;
    }

    let Some(docblock) = docblock_above(content, method_start_offset) else {
        return ty;
    };

    let bounds = docblock::extract_template_params_with_bounds(docblock);
    if bounds.is_empty() {
        return ty;
    }

    let subs = bounded_template_markers(bounds, names);
    if subs.is_empty() {
        return ty;
    }

    ty.substitute(&subs)
}

/// The markers of every bounded template in scope inside the declaration
/// starting at `decl_start`, a member of `class`: the class's own (see
/// [`class_template_markers`]) and the ones the declaration introduces,
/// which shadow the class's of the same name.  `None` when there are none.
pub(in crate::type_engine) fn declaration_template_markers(
    class: &ClassInfo,
    content: &str,
    decl_start: usize,
    names: &WrittenNames<'_>,
) -> Option<std::sync::Arc<std::collections::HashMap<String, PhpType>>> {
    let mut markers = class_template_markers(class);
    if let Some(docblock) = docblock_above(content, decl_start) {
        let own = docblock::extract_template_params_with_bounds(docblock);
        for (name, _) in &own {
            markers.remove(name.as_str());
        }
        markers.extend(bounded_template_markers(own, names));
    }
    (!markers.is_empty()).then(|| std::sync::Arc::new(markers))
}

/// The [`TemplateParam`](crate::php_type::TypeKind::TemplateParam) each
/// bounded template in `bounds` stands for, keyed by its name (see
/// [`template_markers`]).
///
/// The bounds are read from the docblock as written, so each one goes
/// through [`WrittenNames::resolve_type`] before it stands for a class.
fn bounded_template_markers(
    bounds: Vec<(String, Option<PhpType>)>,
    names: &WrittenNames<'_>,
) -> std::collections::HashMap<String, PhpType> {
    template_markers(bounds.into_iter().filter_map(|(name, bound)| {
        let bound = names.resolve_type(&bound?);
        Some((crate::atom::atom(&name), bound))
    }))
}

/// The [`TemplateParam`](crate::php_type::TypeKind::TemplateParam) each
/// bounded `@template` of `class` stands for inside the class's own body,
/// keyed by its name: what a member typed by one of them holds when it is
/// read through `$this`, where the template is the one the instance at hand
/// was created with rather than its bound.
///
/// A template bounded by `mixed` is left out: its bound says nothing the
/// bare name does not.
pub(in crate::type_engine) fn class_template_markers(
    class: &ClassInfo,
) -> std::collections::HashMap<String, PhpType> {
    template_markers(class.template_params.iter().filter_map(|name| {
        let bound = class.template_param_bounds.get(name)?;
        (!bound.is_mixed()).then(|| (*name, bound.clone()))
    }))
}

/// What `$this` is inside `class` once a `@phpstan-self-out` method called
/// on it has left it a `self_out` that names `static` or `$this`.
///
/// The object is still the instance the method runs on, so the late-bound
/// `$this`, carrying the templates it was created with, stays beside the
/// new type: a member typed by one of them still reads as that template,
/// while one typed by the self-out type's arguments reads as those.
pub(in crate::type_engine::variable) fn this_after_self_out(
    class: &ClassInfo,
    self_out: PhpType,
) -> PhpType {
    let bound = if class.template_params.is_empty() {
        PhpType::named(class.fqn())
    } else {
        let markers = class_template_markers(class);
        PhpType::generic_atom(
            class.fqn(),
            class
                .template_params
                .iter()
                .map(|name| {
                    markers
                        .get(name.as_str())
                        .cloned()
                        .unwrap_or_else(|| PhpType::named(*name))
                })
                .collect(),
        )
    };
    let this = PhpType::this_of(&bound);
    if self_out == this {
        return self_out;
    }
    PhpType::intersection(vec![this, self_out])
}

/// Mark the bounded `@template`s of `class` that `ty` names, as
/// [`class_template_markers`] does for a member read through `$this`: a
/// parameter typed by one, inside the class's own body, holds the template
/// the instance at hand was created with, known only by its bound.
///
/// A template the declaration starting at `decl_start` introduces itself
/// shadows the class's of the same name, so it is left alone.
pub(in crate::type_engine::variable) fn substitute_class_template_bounds(
    ty: PhpType,
    class: &ClassInfo,
    content: &str,
    decl_start: usize,
) -> PhpType {
    if class.template_params.is_empty() || !ty.references_any_name(&class.template_params) {
        return ty;
    }
    let mut markers = class_template_markers(class);
    if !markers.is_empty()
        && let Some(docblock) = docblock_above(content, decl_start)
        && docblock.contains("template")
    {
        for own in docblock::extract_template_params(docblock) {
            markers.remove(&own);
        }
    }
    if markers.is_empty() {
        return ty;
    }
    ty.substitute(&markers)
}

/// A [`TemplateParam`](crate::php_type::TypeKind::TemplateParam) for each
/// template in `bounds` with its bound, keyed by its name.
///
/// A bound naming another of the templates (`@template U of T`) reads
/// through to that template's own bound, so `U` still resolves to a class.
fn template_markers(
    bounds: impl Iterator<Item = (crate::atom::Atom, PhpType)>,
) -> std::collections::HashMap<String, PhpType> {
    let mut subs: std::collections::HashMap<String, PhpType> = bounds
        .map(|(name, bound)| (name.to_string(), PhpType::template_param(name, bound)))
        .collect();
    let chained: Vec<(String, PhpType)> = subs
        .iter()
        .filter_map(|(name, marker)| {
            let (tpl, bound) = marker.as_template_param()?;
            let substituted = bound.substitute(&subs);
            (substituted != *bound)
                .then(|| (name.clone(), PhpType::template_param(tpl, substituted)))
        })
        .collect();
    subs.extend(chained);
    subs
}

/// Whether `ty` names one of the `@template` parameters the declaration
/// starting at `method_start_offset` introduces.
pub(in crate::type_engine::variable) fn references_method_template(
    ty: &PhpType,
    content: &str,
    method_start_offset: usize,
) -> bool {
    if !type_may_contain_template_param(ty) {
        return false;
    }
    docblock_above(content, method_start_offset).is_some_and(|docblock| {
        ty.references_any_template_param(&docblock::extract_template_params(docblock))
    })
}

/// What the body of a declaration sees of a parameter whose docblock settled
/// on `settled` over its native hint; see [`param_docblock_in_body`].
pub(in crate::type_engine::variable) enum ParamDocVerdict {
    /// The docblock type stands as it settled.
    Keep,
    /// The docblock type, read again with the class hierarchy known.
    Reread(PhpType),
    /// The native hint, which a class the docblock names does not narrow.
    Native,
}

/// What `settled`, the type a parameter's docblock settled over its native
/// hint `written` (as written, `None` when it has none), holds in the body.
///
/// It may stand in for the hint only when every class it names that the
/// hint does not narrows the hint, and a `Foo[]` it pairs with a
/// `Traversable` class says what the class holds; both take the class
/// hierarchy.  PHP enforces the hint, and loading the declaration makes the
/// same calls for its signature (see
/// [`docblock_narrowing`](crate::type_engine::type_ops::docblock_narrowing)),
/// so the body sees the parameter the way its callers do.  The hint is
/// resolved through `source_class_loader`, the way the docblock's names
/// were, so that one spelling is one class on both sides.  `decl_start` is
/// where the declaration starts, for the templates its docblock introduces.
pub(in crate::type_engine::variable) fn param_docblock_in_body(
    settled: &PhpType,
    written: Option<&PhpType>,
    decl_start: usize,
    current_class: &ClassInfo,
    content: &str,
    class_loader: &ResolvedClassLoader<'_>,
    source_class_loader: &dyn Fn(&str) -> Option<Arc<ClassInfo>>,
) -> ParamDocVerdict {
    use crate::type_engine::type_ops::docblock_narrowing;
    let names_classes = written.is_some_and(docblock_narrowing::hint_names_classes);
    if !names_classes
        && !docblock::pairs_element_array_with_class(settled)
        && !written.is_some_and(docblock::holds_no_object)
    {
        return ParamDocVerdict::Keep;
    }
    let native = match written {
        Some(written) if names_classes => {
            crate::names::resolve_php_type_names(written, source_class_loader, class_loader)
        }
        Some(written) => written.clone(),
        None => PhpType::mixed(),
    };
    let declared_templates = std::cell::OnceCell::new();
    let not_a_class = |name: &str| {
        current_class.template_params.iter().any(|t| t == name)
            || current_class.type_aliases.keys().any(|alias| alias == name)
            || declared_templates
                .get_or_init(|| {
                    docblock_above(content, decl_start)
                        .map(docblock::extract_template_params)
                        .unwrap_or_default()
                })
                .iter()
                .any(|t| t == name)
    };
    let reread =
        docblock_narrowing::read_with_class_hierarchy(settled, &native, &not_a_class, class_loader);
    let current = reread.as_ref().unwrap_or(settled);
    if !docblock_narrowing::narrows_native(current, &native, &not_a_class, class_loader) {
        return ParamDocVerdict::Native;
    }
    reread.map_or(ParamDocVerdict::Keep, ParamDocVerdict::Reread)
}

/// Check whether a `PhpType` tree may contain a bare template parameter
/// name — i.e. a `Named` variant whose value is not a well-known scalar
/// or pseudo-type.  This is a cheap pre-filter so that we only parse the
/// docblock when there is a realistic chance of finding a substitution.
fn type_may_contain_template_param(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Named(name) => {
            // Well-known scalars/pseudo-types are never template params.
            !is_keyword_type(name)
        }
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            members.iter().any(type_may_contain_template_param)
        }
        TypeKind::Nullable(inner) => type_may_contain_template_param(inner),
        TypeKind::Generic(g) => {
            !crate::php_type::is_keyword_type(&g.name)
                || g.args.iter().any(type_may_contain_template_param)
        }
        _ => false,
    }
}

/// Mark method-level template parameters inside `class-string<T>` types
/// with their upper bounds from `@template T of Bound` annotations.
///
/// This enables `$class::` static member access resolution when the
/// parameter is typed as `class-string<T>` and `T` is bounded by a
/// concrete class.  Without this substitution, `T` remains an
/// unresolvable named type and `$class::` yields no completions.
pub(in crate::type_engine::variable) fn substitute_class_string_template_bounds(
    ty: PhpType,
    content: &str,
    method_start_offset: usize,
    names: &WrittenNames<'_>,
) -> PhpType {
    // Only act on class-string<T> where the inner type is a simple name
    // (i.e. a potential template parameter).
    let inner_name = match &ty.kind() {
        TypeKind::ClassString(Some(inner)) => match inner.kind() {
            TypeKind::Named(name) => Some(*name),
            _ => None,
        },
        _ => None,
    };

    let Some(tpl_name) = inner_name else {
        return ty;
    };

    // The method's docblock gives the template parameter bounds.
    let Some(docblock) = docblock_above(content, method_start_offset) else {
        return ty;
    };

    let bounds = docblock::extract_template_params_with_bounds(docblock);
    match bounded_template_markers(bounds, names).remove(tpl_name.as_str()) {
        Some(marker) => PhpType::class_string(Some(marker)),
        None => ty,
    }
}

/// The `@param` type the declaration starting at `decl_start` gives
/// `pname`.
///
/// The declaration's own docblock is read first, through the tag parser,
/// so a vendor tag (`@phpstan-param`, `@psalm-param`) takes precedence
/// over a plain `@param` for the same parameter the way it does in the
/// signature.  A closure is also documented by the docblock above the
/// statement it is part of (`register(\n    'name',\n    function ($x) {…}`),
/// as long as no statement or block boundary separates the two.
pub(crate) fn declared_param_docblock_type(
    content: &str,
    decl_start: usize,
    pname: &str,
) -> Option<PhpType> {
    let param_in = |doc: &str| docblock::extract_param_raw_type(doc, pname);
    docblock_above(content, decl_start)
        .and_then(param_in)
        .or_else(|| preceding_docblock_text(content, decl_start).and_then(param_in))
}

/// The `@return` type the docblock of the declaration starting at
/// `decl_start` gives it, as written.
pub(in crate::type_engine) fn declared_return_docblock_type(
    content: &str,
    decl_start: usize,
) -> Option<PhpType> {
    docblock_above(content, decl_start).and_then(docblock::extract_return_type)
}
