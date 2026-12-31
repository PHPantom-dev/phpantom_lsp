//! Docblock enrichment: propagating type information from ancestors.
//!
//! When a child class lacks docblock-provided type information (return types,
//! parameter types, descriptions), this module propagates richer type information
//! from ancestors through inheritance chains.

use std::sync::Arc;

use super::ancestry::ClassLoader;
use super::generics::{method_references_params, rename_captured_templates};
use crate::php_type::{PhpType, TypeKind};
use crate::types::{MethodInfo, ParameterInfo, PropertyInfo};

/// Whether a child's effective type equals its native type, meaning no
/// docblock override was applied.
///
/// Returns `true` when the child wrote no `@return` / `@var` / `@param`
/// tag (so the effective type is just the native hint).  Returns `false`
/// when the child provided its own docblock type — in that case the
/// child's type is an intentional override and should not be replaced.
fn lacks_docblock_override(effective: &Option<PhpType>, native: &Option<PhpType>) -> bool {
    match (effective, native) {
        // No effective type at all — nothing to override.
        (None, _) => true,
        // Effective type present but no native type — the child wrote
        // a docblock-only type (e.g. `@return list<Pen>` with no native
        // hint).  That is an intentional override.
        (Some(_), None) => false,
        // Both present — if they are equivalent, the child didn't write
        // a docblock (the effective type is just the native hint echoed).
        (Some(eff), Some(nat)) => eff.equivalent(nat),
    }
}

/// Whether an ancestor's type is richer than the child's native type.
///
/// Returns `true` when the ancestor has an effective type that differs
/// from its own native type (meaning the ancestor wrote a docblock).
fn ancestor_has_richer_type(effective: &Option<PhpType>, native: &Option<PhpType>) -> bool {
    match (effective, native) {
        // Ancestor has an effective type but no native type — it came
        // from a docblock (e.g. interface method with `@return list<Pen>`
        // and no native hint).
        (Some(_), None) => true,
        // Both present — richer if they differ (docblock overrides native).
        (Some(eff), Some(nat)) => !eff.equivalent(nat),
        // No effective type — nothing richer to offer.
        _ => false,
    }
}

/// The return type `existing` should take from `ancestor`, or `None` when
/// it keeps its own.
///
/// The ancestor's docblock applies when (a) the child has no return type at
/// all, or (b) the child's effective type equals its native type (no
/// docblock override of its own) and the ancestor has a richer docblock
/// type. The child's *native* hint still has the last word: an override
/// declaring `: array` cannot return the `string` half of an interface's
/// `@return array|string`, so the inherited union is restricted to what the
/// override's own declaration allows. A native `never` allows nothing to be
/// returned, so there is nothing an ancestor's docblock could refine.
fn inherited_return_type(
    existing: &MethodInfo,
    ancestor: &MethodInfo,
    class_loader: ClassLoader<'_>,
) -> Option<PhpType> {
    if existing
        .native_return_type
        .as_ref()
        .is_some_and(PhpType::is_never)
    {
        return None;
    }
    if !(existing.return_type.is_none() && ancestor.return_type.is_some()
        || lacks_docblock_override(&existing.return_type, &existing.native_return_type)
            && ancestor_has_richer_type(&ancestor.return_type, &ancestor.native_return_type))
    {
        return None;
    }

    let inherited = in_override_param_names(ancestor.return_type.as_ref()?, existing, ancestor);
    let Some(ref native) = existing.native_return_type else {
        return Some(inherited);
    };
    // A union with `mixed` in it is `mixed`, which says nothing the native
    // hint doesn't. This is what an ancestor's `@return TValue|null` becomes
    // when the subclass leaves `TValue` unbound.
    if inherited.union_members().iter().any(|m| m.is_mixed()) {
        return None;
    }
    // An override that declares a value (`: self`) of a method documented
    // `@return void` returns that value, not nothing.
    if inherited.is_void() && !native.is_void() {
        return None;
    }
    let inherited = within_native_class(inherited, existing, ancestor, class_loader)?;
    let inherited = inherited.without_alternatives_the_native_type_forbids(native)?;
    narrowed_to_native(inherited, native, ancestor, class_loader)
}

/// `inherited` with each alternative the override's native hint holds only
/// part of narrowed to the native alternatives inside it, and its `null`
/// dropped when the native hint does not take one, or `None` when nothing
/// is left.
///
/// An interface's `@return object|iterable<object>|null` under an override
/// declaring `: iterable|Output` is `Output|iterable<object>`: the `object`
/// it may return is an `Output`.  An alternative whose relation to the
/// native hint cannot be decided (a template, `static`, a class that does
/// not load) is kept as it is.
fn narrowed_to_native(
    inherited: PhpType,
    native: &PhpType,
    ancestor: &MethodInfo,
    class_loader: ClassLoader<'_>,
) -> Option<PhpType> {
    if inherited.contains_conditional() {
        return Some(inherited);
    }
    let holds = |value: &PhpType, within: &PhpType| {
        crate::type_engine::type_ops::conditional::condition_holds_for_type(
            value,
            within,
            class_loader,
        )
    };
    let native_members = native.union_members();
    let undecidable = |member: &PhpType| {
        member.is_self_like()
            || member.is_mixed()
            || member.base_name().is_some_and(|name| {
                ancestor
                    .template_params()
                    .iter()
                    .any(|t| t.as_str() == name)
            })
    };
    let mut narrowed = false;
    let mut kept: Vec<PhpType> = Vec::new();
    let drops_null = !native.accepts_null();
    for member in inherited.union_members() {
        if drops_null && member.is_null() {
            narrowed = true;
            continue;
        }
        let inside: Vec<&PhpType> = if undecidable(member)
            || native_members
                .iter()
                .any(|n| holds(member, n) == Some(true))
        {
            Vec::new()
        } else {
            native_members
                .iter()
                .filter(|n| !n.is_null() && holds(n, member) == Some(true))
                .copied()
                .collect()
        };
        if inside.is_empty() {
            kept.push(member.clone());
            continue;
        }
        // No native alternative holds this one whole, but some lie inside
        // it, and those are what the override can return of it.
        narrowed = true;
        kept.extend(inside.into_iter().cloned());
    }
    if !narrowed {
        return Some(inherited);
    }
    if kept.iter().all(PhpType::is_null) {
        return None;
    }
    Some(PhpType::union(kept))
}

/// The conditional return type `existing` should take from `ancestor`, or
/// `None` when it has its own or the override's native return hint rules
/// out every branch.
fn inherited_conditional_return(
    existing: &MethodInfo,
    ancestor: &MethodInfo,
    class_loader: ClassLoader<'_>,
) -> Option<PhpType> {
    if existing.conditional_return().is_some() {
        return None;
    }
    let conditional = in_override_param_names(ancestor.conditional_return()?, existing, ancestor);
    if existing.native_return_type.is_none() {
        return Some(conditional);
    }
    within_native_class(conditional, existing, ancestor, class_loader)
}

/// `inherited` without the classes the override's own native return hint
/// rules out, or `None` when nothing but `null` is left.
///
/// An override declaring `: View` can only return a `View`, so a parent's
/// `@return View|Htmlable|\Closure` keeps just `View`, and an interface's
/// `@return Factory<Meta>` over an override narrowing to `: OrmFactory` (a
/// `Factory` subclass) offers nothing the override can use, so the native
/// hint wins outright, as it does in PHPStan. An alternative naming the
/// override's class or one of its subclasses still refines it, and one
/// that cannot be classified (a template, `static`, a class that does not
/// load) is kept, since dropping it could not be proved right.
///
/// The ancestor's class-level templates are already substituted (or
/// bound-filled) by the caller, but its method-level ones reach here as
/// bare names, so those are checked against `ancestor` before the loader
/// gets a chance to mistake `T` for an unrelated global class `T`.
fn within_native_class(
    inherited: PhpType,
    existing: &MethodInfo,
    ancestor: &MethodInfo,
    class_loader: ClassLoader<'_>,
) -> Option<PhpType> {
    // With no docblock of its own, the effective return type is the native
    // hint with its class name already resolved to a FQN.
    let Some(own) = existing.return_type.as_ref() else {
        return Some(inherited);
    };
    let own = own.non_null_type().unwrap_or_else(|| own.clone());
    // The override may declare one class or a union of them. `mixed` is not
    // in the scalar keyword list, so `class_name` lets it by. A `static`
    // names the override's own class, or a subclass of it, so an ancestor's
    // `@return self` (bound to the ancestor) is wider and refines nothing.
    let mut own_classes = Vec::new();
    for member in own.union_members() {
        if member.is_self_like() {
            continue;
        }
        match member.class_name().filter(|_| !member.is_mixed()) {
            Some(class) => own_classes.push(class),
            None => return Some(inherited),
        }
    }
    let admits = |member: &PhpType| {
        if !matches!(member.kind(), TypeKind::Named(_) | TypeKind::Generic(_))
            || member.is_self_like()
        {
            return true;
        }
        let Some(class) = member.base_name() else {
            return true;
        };
        if ancestor
            .template_params()
            .iter()
            .any(|t| t.as_str() == class)
        {
            return true;
        }
        match class_loader(crate::class_lookup::Fqn::new(class)) {
            Some(info) => own_classes.iter().any(|own_class| {
                crate::class_lookup::is_subtype_of(&info, own_class, class_loader)
            }),
            None => true,
        }
    };

    // A conditional cannot lose single alternatives, so it is kept whole
    // while any branch fits the override, and dropped when none does.
    if inherited.contains_conditional() {
        let branches = inherited.conditionals_as_branch_unions();
        let fits = branches
            .union_members()
            .into_iter()
            .any(|member| !member.is_null() && admits(member));
        return fits.then_some(inherited);
    }

    let members = inherited.union_members();
    if members.iter().all(|member| admits(member)) {
        return Some(inherited);
    }
    let kept: Vec<PhpType> = members
        .into_iter()
        .filter(|member| admits(member))
        .cloned()
        .collect();
    if kept.iter().all(PhpType::is_null) {
        return None;
    }
    Some(PhpType::union(kept))
}

/// `ty`, written in `ancestor`'s docblock, with each conditional that names
/// one of `ancestor`'s parameters renamed to the parameter `existing`
/// declares in the same position.
fn in_override_param_names(ty: &PhpType, existing: &MethodInfo, ancestor: &MethodInfo) -> PhpType {
    if !ty.contains_conditional() {
        return ty.clone();
    }
    ty.rename_conditional_params(&|name| {
        let position = ancestor.parameters.iter().position(|p| p.name == name)?;
        let renamed = existing.parameters.get(position)?.name;
        (renamed != name).then_some(renamed)
    })
}

/// Copy-on-write wrapper around [`enrich_method_from_ancestor`].
///
/// Most class/ancestor method overlaps have nothing to propagate (the
/// child already carries its own docblock types, or the ancestor has
/// nothing richer to offer).  Checking first means the shared
/// `Arc<MethodInfo>` is only deep-cloned when the enrichment actually
/// changes a field, instead of once per overlap per class.
pub(crate) fn enrich_method_arc_from_ancestor(
    existing: &mut Arc<MethodInfo>,
    ancestor: &MethodInfo,
    class_loader: ClassLoader<'_>,
) {
    if method_enrichment_would_change(existing, ancestor, class_loader) {
        enrich_method_from_ancestor(Arc::make_mut(existing), ancestor, class_loader);
    }
}

/// Whether [`enrich_method_from_ancestor`] would change any field of
/// `existing`.
///
/// Mirrors the apply function's conditions exactly (keep the two in
/// sync), with one refinement: a copy that would overwrite a field with
/// an equal value counts as "no change".  A `false` here guarantees the
/// enrichment is semantically a no-op, so the caller can skip the
/// copy-on-write clone.
fn method_enrichment_would_change(
    existing: &MethodInfo,
    ancestor: &MethodInfo,
    class_loader: ClassLoader<'_>,
) -> bool {
    // Return type.
    if let Some(inherited) = inherited_return_type(existing, ancestor, class_loader)
        && existing.return_type.as_ref() != Some(&inherited)
    {
        return true;
    }

    // Template parameters (copies bounds, defaults and bindings alongside).
    if existing.template_params().is_empty() && !ancestor.template_params().is_empty() {
        return true;
    }

    // Conditional return type.
    if inherited_conditional_return(existing, ancestor, class_loader).is_some() {
        return true;
    }

    // Type assertions.
    if existing.declared_type_assertions().is_empty()
        && !ancestor.declared_type_assertions().is_empty()
    {
        return true;
    }

    // Parameters (constructors match by name, everything else by position).
    let params_would_change = if existing.name == "__construct" {
        constructor_parameters_would_change(&existing.parameters, &ancestor.parameters)
    } else {
        positional_parameters_would_change(&existing.parameters, &ancestor.parameters)
    };
    if params_would_change {
        return true;
    }

    // Deprecation (an override with no docblock of its own inherits the
    // ancestor's `@deprecated` tag, matching PHPStan's phpDoc-inheritance
    // resolver).
    if !existing.not_deprecated()
        && existing.deprecation_message().is_none()
        && ancestor.deprecation_message().is_some()
    {
        return true;
    }

    // `@no-named-arguments` holds for every override.
    if !existing.no_named_arguments() && ancestor.no_named_arguments() {
        return true;
    }

    // Descriptions.
    (existing.description.is_none() && ancestor.description.is_some())
        || (existing.return_description().is_none() && ancestor.return_description().is_some())
}

/// Whether [`enrich_constructor_parameters_by_name`] would change any
/// parameter.
fn constructor_parameters_would_change(
    existing_params: &[ParameterInfo],
    ancestor_params: &[ParameterInfo],
) -> bool {
    existing_params.iter().any(|ep| {
        ancestor_params
            .iter()
            .find(|ap| ap.name == ep.name)
            .is_some_and(|ap| parameter_enrichment_would_change(ep, ap))
    })
}

/// Whether [`enrich_parameters_from_ancestor`] would change any
/// parameter.
fn positional_parameters_would_change(
    existing_params: &[ParameterInfo],
    ancestor_params: &[ParameterInfo],
) -> bool {
    existing_params.iter().zip(ancestor_params).any(|(ep, ap)| {
        describes_same_arguments(ep, ap) && parameter_enrichment_would_change(ep, ap)
    })
}

/// Whether `ancestor_param`, in the same position as `existing_param`, says
/// something about it.  An override's `...$args` collects every argument from
/// there on, and a single parameter of the ancestor describes only the first.
fn describes_same_arguments(
    existing_param: &ParameterInfo,
    ancestor_param: &ParameterInfo,
) -> bool {
    !existing_param.is_variadic || ancestor_param.is_variadic
}

/// Whether the child's own native parameter hint supersedes the
/// ancestor's docblock type.
///
/// PHP requires an override to restate every parameter's type hint, so a
/// child that repeats the ancestor's hint verbatim has declared nothing
/// new: the ancestor's `@param` docblock (with template substitutions
/// from `@extends`/`@implements` already applied) still describes the
/// value that reaches the body.  That is what narrows a
/// `@implements Rule<CallLike>` implementation's `Node $node` parameter
/// to `CallLike`, matching how PHPStan inherits PHPDoc.
///
/// A child that names a *different* specific type has made a deliberate
/// declaration — parameters are contravariant, so it may legitimately be
/// wider than the ancestor's — and keeps it.
fn child_native_hint_overrides(
    existing_param: &ParameterInfo,
    ancestor_param: &ParameterInfo,
) -> bool {
    existing_param.native_type_hint != ancestor_param.native_type_hint
        && existing_param.native_type_hint.as_ref().is_some_and(|nt| {
            !nt.is_object() && !nt.is_mixed() && !nt.is_array_like() && !nt.is_iterable()
        })
}

/// Whether [`enrich_single_parameter`] would change `existing_param`.
///
/// Mirrors the apply function's conditions (keep the two in sync).
fn parameter_enrichment_would_change(
    existing_param: &ParameterInfo,
    ancestor_param: &ParameterInfo,
) -> bool {
    if !child_native_hint_overrides(existing_param, ancestor_param)
        && lacks_docblock_override(&existing_param.type_hint, &existing_param.native_type_hint)
        && ancestor_has_richer_type(&ancestor_param.type_hint, &ancestor_param.native_type_hint)
        && existing_param.type_hint != ancestor_param.type_hint
    {
        return true;
    }
    existing_param.callable_invocation.is_none() && ancestor_param.callable_invocation.is_some()
        || existing_param.param_out_type.is_none() && ancestor_param.param_out_type.is_some()
        || existing_param.closure_this_type.is_none() && ancestor_param.closure_this_type.is_some()
        || existing_param.description.is_none() && ancestor_param.description.is_some()
}

/// Enrich a child method with docblock information from an ancestor method.
///
/// Propagates return types, parameter types, descriptions, template
/// parameters, conditional return types, and type assertions from the
/// ancestor when the child lacks its own docblock overrides.
///
/// **Return type rule:** If the child's `return_type` equals its
/// `native_return_type` (no docblock), and the ancestor's `return_type`
/// differs from its `native_return_type` (has docblock), copy the
/// ancestor's `return_type` to the child.  If the child has no
/// `return_type` at all, always inherit the ancestor's.
///
/// **Parameter rule:** Match by position (not by name, since the child
/// may rename parameters).  Same effective-vs-native comparison as
/// return types.
///
/// **Description rule:** Inherit `description` and `return_description`
/// when the child has `None`.
pub(crate) fn enrich_method_from_ancestor(
    existing: &mut MethodInfo,
    ancestor: &MethodInfo,
    class_loader: ClassLoader<'_>,
) {
    // A template the ancestor's signature names without declaring it is a
    // class's, which one the override declares under that name must not
    // capture. The ancestor's own template of that name was renamed the same
    // way when the class's was put beside it, so the two still match by name.
    if !existing.template_params().is_empty() {
        let names_class_template =
            |name: &str| method_references_params(ancestor, &[name.to_string()]);
        rename_captured_templates(
            existing,
            |_, name| names_class_template(name),
            names_class_template,
        );
    }

    // ── Return type ─────────────────────────────────────────────
    if let Some(inherited) = inherited_return_type(existing, ancestor, class_loader) {
        existing.return_type = Some(inherited);
    }

    // ── Template parameters ─────────────────────────────────────
    let templates_inherited =
        existing.template_params().is_empty() && !ancestor.template_params().is_empty();
    if templates_inherited {
        let extras = existing.extras_mut();
        extras.template_params = ancestor.template_params().to_vec();
        extras.template_param_bounds = ancestor.template_param_bounds().clone();
        extras.template_param_defaults = ancestor.template_param_defaults().into();
        // Template return types like `T` only make sense when the
        // template params are present — inherit the return type too
        // if we haven't already set it.
        if existing.return_type.is_none() {
            existing.return_type = ancestor.return_type.clone();
        }
    }

    // ── Conditional return type ─────────────────────────────────
    if let Some(conditional) = inherited_conditional_return(existing, ancestor, class_loader) {
        existing.extras_mut().conditional_return = Some(conditional);
    }

    // ── Type assertions ─────────────────────────────────────────
    if existing.declared_type_assertions().is_empty()
        && !ancestor.declared_type_assertions().is_empty()
    {
        existing.extras_mut().type_assertions = ancestor.declared_type_assertions().to_vec();
    }

    // ── Parameters ──────────────────────────────────────────────
    // For constructors, use **name-based** matching instead of
    // positional.  PHP constructors don't follow Liskov substitution
    // — a child constructor can have a completely different signature
    // (different parameter count, order, types).  Positional
    // enrichment would incorrectly map ancestor param types onto
    // unrelated child params (e.g. Exception's `$code` type `int`
    // onto a child's `$message` param at position 1).
    //
    // This follows PHPStan's `PhpDocInheritanceResolver`: for
    // `__construct` the positional parameter name list falls back to
    // the child's own names, so only same-named parameters inherit.
    // The would-change pre-check keeps the shared parameter list intact
    // (no copy-on-write) when there is nothing to propagate.
    if existing.name == "__construct" {
        if constructor_parameters_would_change(&existing.parameters, &ancestor.parameters) {
            enrich_constructor_parameters_by_name(
                existing.parameters.make_mut(),
                &ancestor.parameters,
            );
        }
    } else if positional_parameters_would_change(&existing.parameters, &ancestor.parameters) {
        enrich_parameters_from_ancestor(existing.parameters.make_mut(), &ancestor.parameters);
    }
    let bindings = merged_template_bindings(existing, ancestor, templates_inherited);
    if let Some(bindings) = bindings {
        existing.extras_mut().template_bindings = bindings;
    }
    // An inherited conditional `@param-closure-this` names the ancestor's
    // parameters, which the override may have renamed.
    let renamed: Vec<(usize, PhpType)> = existing
        .parameters
        .iter()
        .enumerate()
        .filter_map(|(idx, param)| {
            let ty = param.closure_this_type.as_ref()?;
            if !ty.contains_conditional()
                || ancestor.parameters.get(idx)?.closure_this_type.as_ref() != Some(ty)
            {
                return None;
            }
            let renamed = in_override_param_names(ty, existing, ancestor);
            (renamed != *ty).then_some((idx, renamed))
        })
        .collect();
    if !renamed.is_empty() {
        let params = existing.parameters.make_mut();
        for (idx, ty) in renamed {
            params[idx].closure_this_type = Some(ty);
        }
    }

    // ── Deprecation ─────────────────────────────────────────────
    if !existing.not_deprecated()
        && existing.deprecation_message().is_none()
        && ancestor.deprecation_message().is_some()
    {
        let extras = existing.extras_mut();
        extras.deprecation_message = ancestor.deprecation_message().map(str::to_owned);
        extras.deprecated_replacement = ancestor.deprecated_replacement().map(str::to_owned);
    }

    // ── Named arguments ─────────────────────────────────────────
    // An override cannot start accepting named arguments its prototype
    // refuses (PHPStan's phpDoc inheritance does the same).
    if !existing.no_named_arguments() && ancestor.no_named_arguments() {
        existing.extras_mut().no_named_arguments = true;
    }

    // ── Descriptions ────────────────────────────────────────────
    if existing.description.is_none() && ancestor.description.is_some() {
        existing.description = ancestor.description.clone();
    }
    if existing.return_description().is_none() && ancestor.return_description().is_some() {
        existing.extras_mut().return_description = ancestor.return_description().map(str::to_owned);
    }
}

/// The ancestor parameter `param` (at `idx` in `existing`) is matched
/// with: by name for a constructor, by position otherwise.
fn matching_ancestor_param<'a>(
    existing: &MethodInfo,
    ancestor: &'a MethodInfo,
    idx: usize,
    param: &ParameterInfo,
) -> Option<&'a ParameterInfo> {
    if existing.name == "__construct" {
        ancestor.parameters.iter().find(|ap| ap.name == param.name)
    } else {
        ancestor
            .parameters
            .get(idx)
            .filter(|ap| describes_same_arguments(param, ap))
    }
}

/// The template bindings `existing` should have once its parameters have
/// been merged with `ancestor`'s, or `None` when its own stand.
///
/// A parameter whose `@param` type came from the ancestor binds the
/// templates that type names, and one the override documents itself binds
/// only what its own type names.  So an override documenting one of two
/// parameters still infers its template from the other, and one that
/// retypes a parameter no longer infers the ancestor's template from it.
fn merged_template_bindings(
    existing: &MethodInfo,
    ancestor: &MethodInfo,
    templates_inherited: bool,
) -> Option<Vec<(crate::atom::Atom, crate::atom::Atom)>> {
    if ancestor.template_params().is_empty() || existing.template_params().is_empty() {
        return None;
    }
    // Which of `existing`'s parameters carry the ancestor's `@param` type,
    // paired with the name the ancestor gives them.
    let inherited: Vec<(crate::atom::Atom, crate::atom::Atom, &PhpType)> = existing
        .parameters
        .iter()
        .enumerate()
        .filter_map(|(idx, param)| {
            let ap = matching_ancestor_param(existing, ancestor, idx, param)?;
            let ty = ap.type_hint.as_ref()?;
            (param.type_hint.as_ref() == Some(ty)).then_some((param.name, ap.name, ty))
        })
        .collect();

    if templates_inherited {
        // The ancestor's own bindings, renamed to the override's
        // parameters and kept only where the override did not retype the
        // parameter.
        let renamed: Vec<_> = ancestor
            .template_bindings()
            .iter()
            .filter_map(|(template, ancestor_param)| {
                let (name, ..) = inherited.iter().find(|(_, a, _)| a == ancestor_param)?;
                Some((*template, *name))
            })
            .collect();
        return (renamed.as_slice() != existing.template_bindings()).then_some(renamed);
    }

    // The override declares its own templates: a parameter it left to the
    // ancestor binds those of them the inherited type names.
    let templates: Vec<String> = existing
        .template_params()
        .iter()
        .map(|t| t.to_string())
        .collect();
    let mut found = Vec::new();
    for (name, _, ty) in &inherited {
        crate::docblock::templates::collect_template_bindings(ty, &templates, name, &mut found);
    }
    let mut bindings = existing.template_bindings().to_vec();
    let before = bindings.len();
    for (template, param) in found {
        let binding = (crate::atom::atom(&template), crate::atom::atom(&param));
        if !bindings.contains(&binding) {
            bindings.push(binding);
        }
    }
    (bindings.len() != before).then_some(bindings)
}

/// Enrich child parameters from ancestor parameters, matched by position.
///
/// When a child parameter's `type_hint` equals its `native_type_hint`
/// (no docblock override) and the ancestor parameter has a richer type,
/// copy the ancestor's `type_hint`.  Also inherit `description` when
/// the child parameter has none.
pub(crate) fn enrich_parameters_from_ancestor(
    existing_params: &mut [ParameterInfo],
    ancestor_params: &[ParameterInfo],
) {
    for (existing_param, ancestor_param) in existing_params.iter_mut().zip(ancestor_params) {
        if describes_same_arguments(existing_param, ancestor_param) {
            enrich_single_parameter(existing_param, ancestor_param);
        }
    }
}

/// Enrich constructor parameters from ancestor parameters, matched by name.
///
/// Unlike regular methods (which follow Liskov substitution and can
/// safely use positional matching), constructors can have completely
/// different signatures.  Only parameters with the **same name** in
/// both the child and ancestor are enriched.
pub(crate) fn enrich_constructor_parameters_by_name(
    existing_params: &mut [ParameterInfo],
    ancestor_params: &[ParameterInfo],
) {
    for existing_param in existing_params.iter_mut() {
        if let Some(ancestor_param) = ancestor_params
            .iter()
            .find(|ap| ap.name == existing_param.name)
        {
            enrich_single_parameter(existing_param, ancestor_param);
        }
    }
}

/// Enrich a single child parameter from an ancestor parameter.
///
/// Copies the ancestor's `type_hint` when the child lacks a docblock
/// override, the ancestor has a richer type, **and** the child's
/// native type is not a specific concrete type.
///
/// PHP allows contravariant parameter types: a concrete class may
/// declare `?int` where the interface says `int`, or Carbon's
/// `setTimezone(DateTimeZone|string|int)` may widen DateTime's
/// `setTimezone(DateTimeZone)`.  In those cases the child's native
/// type is an intentional widening and must not be narrowed.
///
/// However, when the child's native type is a placeholder like
/// `object` or `mixed` (common in `@implements`/`@extends` generic
/// patterns where the interface declares `object $entity` and the
/// `@implements` tag substitutes the template to a concrete type),
/// the ancestor's enriched type should flow through.
pub(crate) fn enrich_single_parameter(
    existing_param: &mut ParameterInfo,
    ancestor_param: &ParameterInfo,
) {
    // Type hint enrichment — the child must lack a docblock override
    // AND the ancestor must have a richer type (docblock that goes
    // beyond its native hint), AND the child must not have declared a
    // narrower/wider native hint of its own.
    if !child_native_hint_overrides(existing_param, ancestor_param)
        && lacks_docblock_override(&existing_param.type_hint, &existing_param.native_type_hint)
        && ancestor_has_richer_type(&ancestor_param.type_hint, &ancestor_param.native_type_hint)
    {
        existing_param.type_hint = ancestor_param.type_hint.clone();
    }
    // An override that does not say when it runs a callable runs it when
    // the method it overrides promised to, the way PHPStan inherits the
    // invocation tags.
    if existing_param.callable_invocation.is_none() {
        existing_param.callable_invocation = ancestor_param.callable_invocation;
    }
    // Likewise for what it writes through a by-reference parameter.
    if existing_param.param_out_type.is_none() {
        existing_param.param_out_type = ancestor_param.param_out_type.clone();
    }
    // And for what `$this` is inside a closure passed to it.
    if existing_param.closure_this_type.is_none() {
        existing_param.closure_this_type = ancestor_param.closure_this_type.clone();
    }
    // Description enrichment
    if existing_param.description.is_none() && ancestor_param.description.is_some() {
        existing_param.description = ancestor_param.description.clone();
    }
}

/// Copy-on-write wrapper around [`enrich_property_from_ancestor`].
///
/// The property analogue of [`enrich_method_arc_from_ancestor`]: the
/// shared `Arc<PropertyInfo>` is only deep-cloned when the enrichment
/// would actually change a field, which keeps inherited properties
/// sharing their allocation in the common no-op case.
pub(crate) fn enrich_property_arc_from_ancestor(
    existing: &mut Arc<PropertyInfo>,
    ancestor: &PropertyInfo,
) {
    if property_enrichment_would_change(existing, ancestor) {
        enrich_property_from_ancestor(Arc::make_mut(existing), ancestor);
    }
}

/// Whether [`enrich_property_from_ancestor`] would change any field of
/// `existing`.  Mirrors the apply function's conditions exactly (keep the
/// two in sync); an overwrite with an equal value counts as "no change".
fn property_enrichment_would_change(existing: &PropertyInfo, ancestor: &PropertyInfo) -> bool {
    // Type hint.
    if property_takes_type_from(existing, ancestor)
        && (existing.type_hint != ancestor.type_hint
            || existing.type_is_inferred != ancestor.type_is_inferred)
    {
        return true;
    }

    // Description.
    existing.description.is_none() && ancestor.description.is_some()
}

/// Whether a property redeclared as `existing` is typed by `ancestor`, the
/// declaration it overrides.
fn property_takes_type_from(existing: &PropertyInfo, ancestor: &PropertyInfo) -> bool {
    existing.type_hint.is_none() && ancestor.type_hint.is_some()
        || existing.type_is_inferred && ancestor.declared_type().is_some()
        || !ancestor.type_is_inferred
            && lacks_docblock_override(&existing.type_hint, &existing.native_type_hint)
            && ancestor_has_richer_type(&ancestor.type_hint, &ancestor.native_type_hint)
}

/// Enrich a child property with docblock information from an ancestor
/// property.
///
/// Propagates type hints and descriptions from the ancestor when the
/// child lacks its own docblock overrides.  The same
/// effective-vs-native comparison is used as for method return types.
pub(crate) fn enrich_property_from_ancestor(existing: &mut PropertyInfo, ancestor: &PropertyInfo) {
    // ── Type hint ───────────────────────────────────────────────
    // Same logic as method return types: propagate when the child
    // has no type or has only the native hint without a docblock
    // override, and the ancestor provides a richer type.  A type read
    // off the assignments gives way to one the ancestor declares.
    if property_takes_type_from(existing, ancestor) {
        existing.type_hint = ancestor.type_hint.clone();
        existing.type_is_inferred = ancestor.type_is_inferred;
        existing.accepted_type = ancestor.accepted_type.clone();
    }

    // ── Description ─────────────────────────────────────────────
    if existing.description.is_none() && ancestor.description.is_some() {
        existing.description = ancestor.description.clone();
    }
}
