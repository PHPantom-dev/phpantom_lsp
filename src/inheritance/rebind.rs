//! Rebinding the generics a class fixes only through its parent.
//!
//! A class with no `@template` of its own can still stand in for a generic
//! ancestor (`class UserBuilder extends Builder {}`, a collection whose
//! `@extends Collection<int, Item>` fixes the types, or a factory that
//! implements a generic `FactoryInterface`), and a caller that knows better
//! type arguments has to be able to bind them.

use std::collections::HashMap;
use std::sync::Arc;

use crate::atom::{Atom, atom};
use crate::class_lookup::{Fqn, ResolvedClassLoader, reload_class};
use crate::php_type::{PhpType, TypeKind};
use crate::types::ClassInfo;

use super::generics::{bind_template_args, fill_template_bounds};
use super::resolve_class_with_inheritance;

/// Whether `class` declares no `@template` of its own but still takes
/// `new_arg_count` type arguments through its parent, or the one generic
/// interface it implements — the shape
/// [`rebind_extends_only_generics`] needs.
pub(crate) fn is_extends_only_generic_rebindable(
    class: &ClassInfo,
    new_arg_count: usize,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    rebindable_parent(class, new_arg_count, class_loader).is_some()
}

/// The ancestor whose `@extends` binding [`rebind_extends_only_generics`]
/// would override, together with the classes between it and the class
/// being rebound.
struct RebindTarget {
    /// The generic ancestor whose template parameters the rebind fills.
    ancestor: Atom,
    /// The ancestors between the class and `ancestor`, nearest first.
    /// Empty when `ancestor` is the direct parent.
    intermediates: Vec<Atom>,
    /// Whether `ancestor` is an interface the class implements, rather
    /// than a class it extends.
    implemented: bool,
}

/// The ancestor whose `@extends` binding [`rebind_extends_only_generics`]
/// would override, for a class that declares no `@template` of its own.
///
/// Two shapes qualify: the class fixes exactly one ancestor's generics
/// via `@extends`, or it names no generics at all and simply extends a
/// generic ancestor. The latter is how nearly every custom Eloquent
/// builder is written (`class UserBuilder extends Builder {}`): PHP has
/// no generics, so the subclass silently stands in for `Builder<TModel>`
/// and a caller that knows the model (`UserBuilder<User>`) has to be
/// able to bind it.
///
/// The generic ancestor need not be the direct parent: a project that
/// gives its builders a shared base (`class AdminUserBuilder extends
/// UserBuilder`, `class UserBuilder extends Builder`) stands in for
/// `Builder<TModel>` just as much, so the walk carries on up through
/// ancestors that declare neither templates nor a binding of their own.
/// One that does declare a binding has already fixed the generics, and
/// overriding it is not this function's business.
///
/// With no generic ancestor class, one generic interface the class
/// implements with no binding stands in the same way: a factory that
/// `implements FactoryInterface` creates whatever `FactoryInterface<T>`
/// it is used as.  With more than one, which one the arguments are for
/// cannot be told.
fn rebindable_parent(
    class: &ClassInfo,
    new_arg_count: usize,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<RebindTarget> {
    if !class.template_params.is_empty() {
        return None;
    }
    match class.extends_generics.as_slice() {
        // A binding written short (`@extends Collection<Item>`) is
        // rebound by a full argument list too.
        [(parent, args)]
            if args.len() == new_arg_count
                || class_loader(Fqn::new(parent.strip_prefix('\\').unwrap_or(parent)))
                    .is_some_and(|parent| parent.template_params.len() == new_arg_count) =>
        {
            Some(RebindTarget {
                ancestor: *parent,
                intermediates: Vec::new(),
                implemented: false,
            })
        }
        [] => match unbound_generic_ancestor(class, class_loader) {
            Some((parent, ancestor, intermediates)) => {
                (parent.template_params.len() == new_arg_count).then_some(RebindTarget {
                    ancestor,
                    intermediates,
                    implemented: false,
                })
            }
            None => unbound_generic_interface(class, new_arg_count, class_loader),
        },
        _ => None,
    }
}

/// The one generic interface a class with no generic ancestor class
/// implements with no binding, when it takes `new_arg_count` arguments.
fn unbound_generic_interface(
    class: &ClassInfo,
    new_arg_count: usize,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<RebindTarget> {
    if !class.implements_generics.is_empty() || class.parent_class.is_some() {
        return None;
    }
    let mut generic = class.interfaces.iter().filter_map(|name| {
        let name = name.strip_prefix('\\').unwrap_or(name);
        class_loader(Fqn::new(name))
            .filter(|iface| !iface.template_params.is_empty())
            .map(|iface| (iface.fqn(), iface.template_params.len()))
    });
    let (ancestor, count) = generic.next()?;
    (generic.next().is_none() && count == new_arg_count).then_some(RebindTarget {
        ancestor,
        intermediates: Vec::new(),
        implemented: true,
    })
}

/// The nearest generic ancestor of a class that binds none through
/// `@extends`, reached through ancestors that declare neither templates nor
/// a binding of their own, with its name and the classes between, nearest
/// first.
fn unbound_generic_ancestor(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<(Arc<ClassInfo>, Atom, Vec<Atom>)> {
    let mut intermediates: Vec<Atom> = Vec::new();
    let mut ancestor = atom(class.parent_class.as_deref()?);
    loop {
        let parent = class_loader(Fqn::new(&ancestor))?;
        if !parent.template_params.is_empty() {
            return Some((parent, ancestor, intermediates));
        }
        if !parent.extends_generics.is_empty() {
            return None;
        }
        // A parent chain that loops back on itself is not valid PHP,
        // but an editor sees it while it is being written.
        if intermediates.contains(&ancestor) {
            return None;
        }
        intermediates.push(ancestor);
        ancestor = atom(parent.parent_class.as_deref()?);
    }
}

/// How a late-bound `static<…>` that a class `declaring` writes for its own
/// template parameters names a subclass that declares no templates but
/// stands in for a generic ancestor, through its one `@extends` binding or
/// by extending it with none (`class UserBuilder extends Builder {}`).
///
/// `final class PriceCollection extends Collection` with `@extends
/// Collection<int, Price>` is typed by that binding, yet `keyBy()`'s
/// `static<TNewKey, TValue>` is a `PriceCollection` keyed by `TNewKey`.
/// The arguments are re-expressed as arguments for the bound ancestor,
/// which [`rebind_extends_only_generics`] then puts in place of the
/// binding.  `declaring` is the ancestor itself, or any class, interface or
/// trait the ancestor hands its templates on to through a chain of
/// `@extends`, `@implements` and `@use` (`@implements Enumerable<TKey,
/// TValue>`).
pub(crate) struct LateBoundRebind {
    /// The arguments the binding gives the ancestor, in its template order.
    binding: Vec<PhpType>,
    /// For each of `declaring`'s templates, the ancestor template it stands
    /// for.
    positions: Vec<Option<usize>>,
}

impl LateBoundRebind {
    /// The ancestor's arguments for a `static<…>` written with `args`, or
    /// `None` when they are the binding the subclass already has.
    pub(crate) fn rebound_args(&self, args: &[PhpType]) -> Option<Vec<PhpType>> {
        if args.len() != self.positions.len() {
            return None;
        }
        let mut rebound = self.binding.clone();
        for (arg, position) in args.iter().zip(&self.positions) {
            if let Some(at) = *position {
                rebound[at] = arg.clone();
            }
        }
        (rebound != self.binding).then_some(rebound)
    }

    /// Fold the mapping into a transform fingerprint's context.
    pub(crate) fn write_key(&self, key: &mut String) {
        key.push_str("rebind:");
        for arg in &self.binding {
            key.push_str(&arg.to_string());
            key.push(',');
        }
        for position in &self.positions {
            match position {
                Some(at) => key.push_str(&at.to_string()),
                None => key.push('_'),
            }
            key.push(',');
        }
        key.push(';');
    }
}

/// The generic ancestor a class that declares no templates stands in for,
/// and the arguments it gives it, in the ancestor's template order: those of
/// its one `@extends` binding with a short list filled in, or with no
/// binding, what each template reads as unbound.
fn stand_in_binding(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<(Arc<ClassInfo>, Vec<PhpType>)> {
    if !class.template_params.is_empty() {
        return None;
    }
    let (ancestor, bound) = match class.extends_generics.as_slice() {
        [(ancestor_name, _)] => {
            let ancestor = class_loader(Fqn::new(
                ancestor_name.strip_prefix('\\').unwrap_or(ancestor_name),
            ))?;
            let bound = bind_template_args(&ancestor, &class.extends_generics, &HashMap::new())?;
            (ancestor, bound)
        }
        [] => {
            let (ancestor, _, _) = unbound_generic_ancestor(class, class_loader)?;
            let mut bound = HashMap::new();
            fill_template_bounds(&ancestor, &mut bound);
            (ancestor, bound)
        }
        _ => return None,
    };
    let binding = ancestor
        .template_params
        .iter()
        .map(|param| bound.get(param.as_str()).cloned())
        .collect::<Option<Vec<_>>>()?;
    Some((ancestor, binding))
}

/// `ty` with each `Foo<…>` that gives a class declaring no templates the
/// very arguments it already stands in for its ancestor with written as
/// plain `Foo`, which is the same class.  A rebound `static<…>` meets its subclass's binding
/// again once a call decides what its arguments are.
pub(crate) fn without_restated_bindings(
    ty: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    let restated = |name: &str, args: &[PhpType]| {
        class_loader(Fqn::new(name.strip_prefix('\\').unwrap_or(name)))
            .and_then(|class| stand_in_binding(&class, class_loader))
            .is_some_and(|(_, binding)| binding == args)
    };
    match ty.raw_kind() {
        TypeKind::Generic(_) => {
            let mapped = ty.map_children(&|child| without_restated_bindings(child, class_loader));
            match mapped.raw_kind() {
                TypeKind::Generic(g) if restated(&g.name, &g.args) => PhpType::named(g.name),
                _ => mapped,
            }
        }
        TypeKind::StaticType(_, Some(class)) => {
            PhpType::static_of(&without_restated_bindings(class, class_loader))
        }
        TypeKind::ThisType(_, Some(class)) => {
            PhpType::this_of(&without_restated_bindings(class, class_loader))
        }
        _ => ty.map_children(&|child| without_restated_bindings(child, class_loader)),
    }
}

/// The [`LateBoundRebind`] for a `static<…>` that `declaring` writes, as
/// `child` inherits it, or `None` when `child` declares templates of its
/// own, stands in for no generic ancestor, or the ancestor hands `declaring`
/// none of its templates.
pub(crate) fn late_bound_rebind(
    child: &ClassInfo,
    declaring: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<LateBoundRebind> {
    if declaring.template_params.is_empty() {
        return None;
    }
    let (ancestor, binding) = stand_in_binding(child, class_loader)?;
    let positions = handed_on_templates(ancestor, declaring, class_loader)?;
    positions
        .iter()
        .any(Option::is_some)
        .then_some(LateBoundRebind { binding, positions })
}

/// For each of `declaring`'s templates, the template of `ancestor` it is
/// handed, following `@extends`, `@implements` and `@use` from `ancestor`
/// up to `declaring` and composing each step's arguments, or `None` when no
/// such chain hands `declaring` any of them.
fn handed_on_templates(
    ancestor: Arc<ClassInfo>,
    declaring: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Vec<Option<usize>>> {
    let declaring_fqn = declaring.fqn();
    if ancestor.fqn().eq_ignore_ascii_case(&declaring_fqn) {
        return Some((0..ancestor.template_params.len()).map(Some).collect());
    }
    let mut visited: Vec<String> = vec![ancestor.fqn().to_ascii_lowercase()];
    let identity = (0..ancestor.template_params.len()).map(Some).collect();
    let mut pending: Vec<(Arc<ClassInfo>, Vec<Option<usize>>)> = vec![(ancestor, identity)];
    while let Some((node, node_positions)) = pending.pop() {
        for (name, args) in node
            .extends_generics
            .iter()
            .chain(&node.implements_generics)
            .chain(&node.use_generics)
        {
            let name = name.strip_prefix('\\').unwrap_or(name);
            let is_declaring = name.eq_ignore_ascii_case(&declaring_fqn);
            let lowered = name.to_ascii_lowercase();
            if !is_declaring && visited.contains(&lowered) {
                continue;
            }
            let loaded = if is_declaring {
                None
            } else {
                visited.push(lowered);
                let Some(found) = class_loader(Fqn::new(name)) else {
                    continue;
                };
                Some(found)
            };
            let target = loaded.as_deref().unwrap_or(declaring);
            // A short argument list binds the trailing templates.
            let Some(offset) = target.template_params.len().checked_sub(args.len()) else {
                continue;
            };
            let positions: Vec<Option<usize>> = (0..target.template_params.len())
                .map(|i| {
                    let arg = args.get(i.checked_sub(offset)?)?;
                    let at = node
                        .template_params
                        .iter()
                        .position(|param| arg.is_named(param))?;
                    node_positions.get(at).copied().flatten()
                })
                .collect();
            if !positions.iter().any(Option::is_some) {
                continue;
            }
            match loaded {
                None => return Some(positions),
                Some(loaded) => pending.push((loaded, positions)),
            }
        }
    }
    None
}

/// Re-derive `class` with its `@extends` generic binding replaced by
/// `new_args`, returning the overridden raw class alongside the class
/// re-merged through the parent chain under that binding.
///
/// A concrete collection subclass that only fixes its key/value types
/// through `@extends` (`final class Sub extends Collection {}` with
/// `@extends Collection<int, Item>`) has no `@template` of its own for
/// [`apply_generic_args`] to substitute against. Neither has a custom
/// Eloquent builder, which usually names no generics at all. Overriding
/// the binding and re-running the parent chain merge reproduces the same
/// baking the original binding went through, just with the new args in
/// place of the old ones.
///
/// Returns `None` when `class` is not shaped like [`is_extends_only_generic_rebindable`]
/// describes.
///
/// The caller is responsible for layering virtual members, interface
/// members, and framework patches back on — that is what the returned
/// raw class is for.
///
/// `class` may be a raw (unmerged) or already fully-resolved `ClassInfo`
/// — `extends_generics` passes through inheritance merge unchanged either
/// way. The merge base always starts from the raw class reloaded through
/// `class_loader` (the same reload the fully-resolved cache does before
/// merging), so a merged `class` (whose inherited members already bear
/// the *old* binding) is never used as the starting point — that would
/// fold the old members in as if they were the class's own and enrich
/// them from the parent instead of the override replacing them outright.
pub(crate) fn rebind_extends_only_generics(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    new_args: &[PhpType],
) -> Option<(ClassInfo, ClassInfo)> {
    // The ancestor is picked from the reloaded class too: the caller may
    // still hold a copy from before an edit that gave it another parent.
    let raw = reload_class(class, class_loader);
    let class = raw.as_deref().unwrap_or(class);
    let RebindTarget {
        ancestor,
        intermediates,
        implemented,
    } = rebindable_parent(class, new_args.len(), class_loader)?;
    let mut overridden = class.clone();
    if implemented {
        overridden.implements_generics = vec![(ancestor, new_args.to_vec())];
        let merged = resolve_class_with_inheritance(&overridden, class_loader);
        return Some((overridden, merged));
    }
    overridden.extends_generics = vec![(ancestor, new_args.to_vec())];

    let merged = if intermediates.is_empty() {
        resolve_class_with_inheritance(&overridden, class_loader)
    } else {
        // The chain merge only reads the `@extends` binding of the class
        // whose own parent it is loading, so a binding that names an
        // ancestor further up is never seen at the level it belongs to.
        // Each intermediate is loaded carrying the same binding, which is
        // what the generic-free stand-in it is means anyway.
        let carry_binding = |fqn: Fqn<'_>| -> Option<Arc<ClassInfo>> {
            let loaded = class_loader(fqn)?;
            if !intermediates
                .iter()
                .any(|between| between.eq_ignore_ascii_case(&fqn))
            {
                return Some(loaded);
            }
            let mut carrying = (*loaded).clone();
            carrying.extends_generics = vec![(ancestor, new_args.to_vec())];
            Some(Arc::new(carrying))
        };
        resolve_class_with_inheritance(&overridden, &carry_binding)
    };
    Some((overridden, merged))
}
