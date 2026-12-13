//! What a template receives from the call sites that render it.
//!
//! Every template language that lowers to PHP (Blade, Twig, Tempest, Yii's
//! PHP views) infers the variables a template is handed from the calls that
//! render it: the data argument's shape, unioned across every caller, with
//! class names qualified since the template has no imports of its own.

#[cfg(any(feature = "laravel", feature = "twig"))]
use mago_syntax::cst::*;

#[cfg(any(feature = "laravel", feature = "twig", feature = "yii"))]
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::PhpType;
#[cfg(any(feature = "laravel", feature = "twig"))]
use crate::php_type::TypeKind;
#[cfg(any(feature = "laravel", feature = "twig"))]
use crate::type_engine::resolver::VarResolutionCtx;

/// Deduplicate and union one variable's types across every call site that
/// passed it. Sorts the deduplicated members by their rendered form first,
/// so the result does not depend on the order the call sites were visited
/// in (the snapshot they come from is built from a `HashMap`, whose
/// iteration order varies across runs).
#[cfg(any(feature = "laravel", feature = "tempest", feature = "twig"))]
pub(crate) fn join_call_site_types(types: Vec<PhpType>) -> PhpType {
    let mut unique: Vec<PhpType> = Vec::new();
    for ty in types {
        if !unique.iter().any(|u| u.equivalent(&ty)) {
            unique.push(ty);
        }
    }
    unique.sort_by_key(|a| a.to_string());
    if unique.len() == 1 {
        unique.pop().unwrap()
    } else {
        PhpType::union(unique)
    }
}

/// Render the class names a resolved type mentions as FQNs.
///
/// A call site's types are resolved in the caller's import context, while
/// the template that receives them has neither those imports nor a
/// namespace: an injected `@var User $user` in a template's prologue means
/// the global `\User`, and a template's contract is qualified the same way
/// before a call site is judged against it.
#[cfg(any(feature = "laravel", feature = "twig", feature = "yii"))]
pub(crate) fn qualify_class_names(ty: PhpType, class_loader: &ResolvedClassLoader<'_>) -> PhpType {
    ty.resolve_names(&|name: &str| match class_loader(Fqn::new(name)) {
        Some(cls) => format!("\\{}", cls.fqn()),
        None => name.to_string(),
    })
}

/// The interface Laravel's view factory accepts in place of a data array,
/// converting it with `toArray()` before rendering.
#[cfg(any(feature = "laravel", feature = "twig"))]
const ARRAYABLE: &str = "Illuminate\\Contracts\\Support\\Arrayable";

/// The variables a data argument hands the template when only its type
/// names them.
///
/// The argument is resolved through the shared pipeline and read as a
/// single constant array shape, which is what Bladestan reads off
/// `$scope->getType()`. Optional keys (`array{user?: User}`) are dropped:
/// the caller may or may not pass them, so they stay reportable as missing
/// while the guaranteed keys are still type-checked.
///
/// `None` when the type is not one shape, which leaves the call site
/// incomplete and stands the missing and unknown checks down as before.
#[cfg(any(feature = "laravel", feature = "twig"))]
pub(crate) fn data_shape_entries(
    expr: &Expression<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<(String, PhpType)>> {
    let ty = crate::type_engine::variable::iterable_elements::resolve_expression_type(expr, ctx)?;
    array_shape_entries(&ty).or_else(|| arrayable_shape_entries(&ty, ctx))
}

/// The guaranteed entries of an array shape, under the names Blade's
/// `extract()` would bind them to.
///
/// A positional entry, or one keyed by anything that is not a variable
/// name, is dropped rather than counted against the shape: `extract()`
/// skips it too, so it hides nothing the caller passes.
#[cfg(any(feature = "laravel", feature = "twig"))]
fn array_shape_entries(ty: &PhpType) -> Option<Vec<(String, PhpType)>> {
    let TypeKind::ArrayShape(entries, _) = ty.kind() else {
        return None;
    };
    Some(
        entries
            .iter()
            .filter(|entry| !entry.optional)
            .filter_map(|entry| {
                let key = entry.key.as_deref().filter(|key| is_variable_name(key))?;
                Some((key.to_string(), entry.value_type.clone()))
            })
            .collect(),
    )
}

/// The entries an `Arrayable` hands over: the factory calls `toArray()` on
/// one before rendering, so its return type describes the data exactly as
/// an array argument's own type does.
#[cfg(any(feature = "laravel", feature = "twig"))]
fn arrayable_shape_entries(
    ty: &PhpType,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<(String, PhpType)>> {
    let class = (ctx.file.class_loader)(Fqn::new(ty.base_name()?))?;
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        &class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    if !crate::class_lookup::is_subtype_of(&merged, ARRAYABLE, ctx.file.class_loader) {
        return None;
    }
    array_shape_entries(merged.get_method_ci("toArray")?.return_type.as_ref()?)
}

/// Whether a key can name a PHP variable, and so survive the `extract()`
/// Blade hands a template's data through.
#[cfg(any(feature = "laravel", feature = "twig"))]
pub(crate) fn is_variable_name(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !value.starts_with(|c: char| c.is_ascii_digit())
}

#[cfg(all(test, any(feature = "laravel", feature = "tempest", feature = "twig")))]
mod tests {
    use super::join_call_site_types;
    use crate::atom::atom;
    use crate::php_type::PhpType;

    /// The joined union's member order must not depend on the order the
    /// call sites were visited in, since that order comes from a
    /// `HashMap` snapshot and varies across runs.
    #[test]
    fn union_order_is_independent_of_visit_order() {
        let a = PhpType::named(atom("App\\Item"));
        let b = PhpType::literal_string_raw("fallback");

        let forward = join_call_site_types(vec![a.clone(), b.clone()]).to_string();
        let backward = join_call_site_types(vec![b, a]).to_string();

        assert_eq!(
            forward, backward,
            "joining the same types in reverse order must produce the same union string"
        );
    }
}
