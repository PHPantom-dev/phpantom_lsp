//! Walking a class's inheritance chain.
//!
//! Every feature that asks "which ancestor declares this member?" or
//! "does any parent carry this attribute?" used to write its own bounded
//! `parent_class` loop, most of them copying the whole `ClassInfo` on
//! every hop. These helpers walk the chain once, hand out the cached
//! `Arc` the loader already holds, and apply the same depth cap so a
//! mid-edit cycle cannot spin.

use std::collections::HashSet;
use std::sync::Arc;

use crate::atom::Atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::types::{ClassInfo, ClassLikeKind, MAX_INHERITANCE_DEPTH, MAX_TRAIT_DEPTH};

/// A class loader, as every hierarchy walk receives it.
pub(crate) type ClassLoader<'a> = &'a ResolvedClassLoader<'a>;

/// The parents of `class`, nearest first, each with the name it was loaded
/// by.
///
/// Lazy on purpose: most callers stop at the first level that answers,
/// and the walk runs on hot paths (every member access the assembled
/// class does not carry), so materialising the chain would allocate a
/// vector to read one entry of it. The walk ends at the first parent the
/// loader cannot produce.
pub(crate) fn ancestors<'a>(
    class: &ClassInfo,
    class_loader: ClassLoader<'a>,
) -> impl Iterator<Item = (Atom, Arc<ClassInfo>)> + use<'a> {
    let mut next = class.parent_class;
    let mut depth = 0u32;
    std::iter::from_fn(move || {
        let name = next?;
        depth += 1;
        if depth > MAX_INHERITANCE_DEPTH {
            return None;
        }
        let ancestor = class_loader(Fqn::new(&name))?;
        next = ancestor.parent_class;
        Some((name, ancestor))
    })
}

/// The ancestor of `class` for which `declares` holds, with the name it
/// was loaded by, in PHP's member precedence order: the class's own traits
/// (and the traits they use), then each parent together with its traits,
/// then the interfaces the class and its parents implement, each followed
/// up its own extends chain.
///
/// `class` itself is not tested; a caller that wants the class's own
/// declaration to win checks it first.
pub(crate) fn find_declaring_ancestor(
    class: &ClassInfo,
    class_loader: ClassLoader<'_>,
    declares: &dyn Fn(&ClassInfo) -> bool,
) -> Option<(Atom, Arc<ClassInfo>)> {
    if let Some(found) = find_declaring_trait(&class.used_traits, class_loader, declares) {
        return Some(found);
    }

    // The interfaces of every level are checked only after the whole
    // class chain has been searched, since a concrete declaration
    // anywhere up the chain wins over an interface's.
    let mut interfaces: Vec<Atom> = class.interfaces.clone();
    for (name, parent) in ancestors(class, class_loader) {
        if declares(&parent) {
            return Some((name, parent));
        }
        if let Some(found) = find_declaring_trait(&parent.used_traits, class_loader, declares) {
            return Some(found);
        }
        for iface in &parent.interfaces {
            if !interfaces.contains(iface) {
                interfaces.push(*iface);
            }
        }
    }

    let mut visited: HashSet<Atom> = HashSet::new();
    interfaces
        .iter()
        .find_map(|iface| find_declaring_interface(*iface, class_loader, declares, &mut visited, 0))
}

/// [`find_declaring_ancestor`] for the method `method_name`, which `declares`
/// tests for: when the declaration found first is an abstract method of a
/// trait, the concrete method another trait or a parent supplies is the
/// one PHP runs, so that one is returned instead. An `insteadof` that
/// names the abstract trait's method keeps it.
pub(crate) fn find_implementing_ancestor(
    class: &ClassInfo,
    class_loader: ClassLoader<'_>,
    method_name: &str,
    declares: &dyn Fn(&ClassInfo) -> bool,
) -> Option<(Atom, Arc<ClassInfo>)> {
    let found = find_declaring_ancestor(class, class_loader, declares)?;
    let (trait_name, declaring) = &found;
    if declaring.kind != ClassLikeKind::Trait
        || !declaring
            .get_method(method_name)
            .is_some_and(|m| m.is_abstract)
    {
        return Some(found);
    }
    let chosen_by_insteadof = |c: &ClassInfo| {
        c.trait_precedences.iter().any(|p| {
            p.method_name.eq_ignore_ascii_case(method_name)
                && p.trait_name.eq_ignore_ascii_case(trait_name)
        })
    };
    if chosen_by_insteadof(class)
        || ancestors(class, class_loader).any(|(_, parent)| chosen_by_insteadof(&parent))
    {
        return Some(found);
    }
    let concrete = |c: &ClassInfo| {
        c.kind != ClassLikeKind::Interface
            && c.get_method(method_name).is_some_and(|m| !m.is_abstract)
            && declares(c)
    };
    find_declaring_ancestor(class, class_loader, &concrete).or(Some(found))
}

/// The class whose declaration of the magic method `magic` (`__call`,
/// `__callStatic`, `__get`, …) a call on `class` runs: its own, else the
/// nearest one it inherits.  `class` may be a merged class; the lookup
/// starts from the declaration the loader holds under its name.  `None`
/// when nothing declares the method, or `class` does not load.
#[cfg(any(feature = "doctrine", feature = "magento"))]
pub(crate) fn magic_method_declarer(
    class: &ClassInfo,
    magic: &str,
    class_loader: ClassLoader<'_>,
) -> Option<Arc<ClassInfo>> {
    let declares = |c: &ClassInfo| {
        c.methods
            .iter()
            .any(|m| !m.is_virtual && m.name.eq_ignore_ascii_case(magic))
    };
    let raw = class_loader(Fqn::new(&class.fqn()))?;
    if declares(&raw) {
        return Some(raw);
    }
    find_declaring_ancestor(&raw, class_loader, &declares).map(|(_, ancestor)| ancestor)
}

/// The first of `trait_names`, or of the traits they use, for which
/// `declares` holds, with the name it was loaded by.
pub(crate) fn find_declaring_trait(
    trait_names: &[Atom],
    class_loader: ClassLoader<'_>,
    declares: &dyn Fn(&ClassInfo) -> bool,
) -> Option<(Atom, Arc<ClassInfo>)> {
    find_declaring_trait_at(trait_names, class_loader, declares, 0)
}

fn find_declaring_trait_at(
    trait_names: &[Atom],
    class_loader: ClassLoader<'_>,
    declares: &dyn Fn(&ClassInfo) -> bool,
    depth: u32,
) -> Option<(Atom, Arc<ClassInfo>)> {
    if depth > MAX_TRAIT_DEPTH {
        return None;
    }
    for name in trait_names {
        let Some(used) = class_loader(Fqn::new(name)) else {
            continue;
        };
        if declares(&used) {
            return Some((*name, used));
        }
        if let Some(found) =
            find_declaring_trait_at(&used.used_traits, class_loader, declares, depth + 1)
        {
            return Some(found);
        }
    }
    None
}

/// Every trait `trait_names` names and every trait those use in turn, each
/// once, with the name it was loaded by: a trait comes before the traits it
/// uses, so a caller reading the result in order meets the nearer
/// declaration first. A trait the loader cannot produce is left out, along
/// with whatever only it would have led to.
pub(crate) fn used_traits_deep(
    trait_names: &[Atom],
    class_loader: ClassLoader<'_>,
) -> Vec<(Atom, Arc<ClassInfo>)> {
    let mut visited: HashSet<Atom> = HashSet::new();
    let mut out = Vec::new();
    collect_used_traits(trait_names, class_loader, &mut visited, &mut out, 0);
    out
}

fn collect_used_traits(
    trait_names: &[Atom],
    class_loader: ClassLoader<'_>,
    visited: &mut HashSet<Atom>,
    out: &mut Vec<(Atom, Arc<ClassInfo>)>,
    depth: u32,
) {
    if depth > MAX_TRAIT_DEPTH {
        return;
    }
    for name in trait_names {
        if !visited.insert(*name) {
            continue;
        }
        let Some(used) = class_loader(Fqn::new(name)) else {
            continue;
        };
        out.push((*name, Arc::clone(&used)));
        collect_used_traits(&used.used_traits, class_loader, visited, out, depth + 1);
    }
}

/// Whether every class `class` extends and every trait it or they use
/// loads, so that its members are all known.
pub(crate) fn ancestors_load(class: &ClassInfo, class_loader: ClassLoader<'_>) -> bool {
    let mut pending: Vec<Atom> = class
        .parent_class
        .iter()
        .chain(&class.used_traits)
        .copied()
        .collect();
    let mut seen: HashSet<Atom> = HashSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name) {
            continue;
        }
        let Some(ancestor) = class_loader(Fqn::new(&name)) else {
            return false;
        };
        pending.extend(
            ancestor
                .parent_class
                .iter()
                .chain(&ancestor.used_traits)
                .copied(),
        );
    }
    true
}

/// `iface_name` or the first interface it extends for which `declares`
/// holds. An interface's parents are recorded both in `interfaces` and,
/// for a single `extends`, in `parent_class`.
///
/// `visited` holds every interface already searched without a match, so
/// that the parent both fields name, or one reached along two extends
/// paths, is loaded once rather than once per path to it.
fn find_declaring_interface(
    iface_name: Atom,
    class_loader: ClassLoader<'_>,
    declares: &dyn Fn(&ClassInfo) -> bool,
    visited: &mut HashSet<Atom>,
    depth: u32,
) -> Option<(Atom, Arc<ClassInfo>)> {
    if depth > MAX_INHERITANCE_DEPTH || !visited.insert(iface_name) {
        return None;
    }
    let iface = class_loader(Fqn::new(&iface_name))?;
    if declares(&iface) {
        return Some((iface_name, iface));
    }
    iface
        .interfaces
        .iter()
        .chain(iface.parent_class.as_ref())
        .find_map(|parent| {
            find_declaring_interface(*parent, class_loader, declares, visited, depth + 1)
        })
}

/// Every class and interface an instance of `class` also is: its parent
/// chain, every interface it or a parent implements, and every interface
/// those extend. `class` itself is not included, and traits are not
/// followed, since using a trait does not make a class an instance of it.
///
/// Each supertype comes once, with the name it was loaded by: a class's
/// interfaces (each followed up its extends chain) before its parent, so a
/// caller reading the result in order meets a class's own contracts before
/// its parent's. A supertype the loader cannot produce is left out, along
/// with whatever only it would have led to.
pub(crate) fn supertypes(
    class: &ClassInfo,
    class_loader: ClassLoader<'_>,
) -> Vec<(Atom, Arc<ClassInfo>)> {
    let mut visited: HashSet<String> = HashSet::new();
    visited.insert(class.fqn().to_ascii_lowercase());
    let mut out = Vec::new();
    collect_supertypes(class, class_loader, &mut visited, &mut out, 0);
    out
}

fn collect_supertypes(
    class: &ClassInfo,
    class_loader: ClassLoader<'_>,
    visited: &mut HashSet<String>,
    out: &mut Vec<(Atom, Arc<ClassInfo>)>,
    depth: u32,
) {
    if depth > MAX_INHERITANCE_DEPTH {
        return;
    }
    // An interface's first `extends` is recorded as its `parent_class`, and
    // it is one of its contracts like any other; a class's parent comes
    // after the interfaces it implements.
    let (first, then): (&[Atom], &[Atom]) = if class.kind == ClassLikeKind::Interface {
        (class.parent_class.as_slice(), &class.interfaces)
    } else {
        (&class.interfaces, class.parent_class.as_slice())
    };
    for name in first.iter().chain(then) {
        let Some(loaded) = class_loader(Fqn::new(name)) else {
            continue;
        };
        if !visited.insert(loaded.fqn().to_ascii_lowercase()) {
            continue;
        }
        out.push((*name, Arc::clone(&loaded)));
        collect_supertypes(&loaded, class_loader, visited, out, depth + 1);
    }
}
