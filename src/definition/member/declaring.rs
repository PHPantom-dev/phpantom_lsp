//! Declaration walk helpers for member definition resolution.
//!
//! These functions walk the class inheritance chain (parent classes,
//! traits, interfaces, mixins) to find the class that actually declares
//! a given member.  They are used by `resolve_member_definition_with`
//! to locate the source file and position of the member's declaration.

use crate::Backend;
use crate::atom::{Atom, atom};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::inheritance::{ancestors, find_declaring_ancestor, find_implementing_ancestor};
use crate::types::*;
use std::sync::Arc;

use super::MemberAccessHint;

impl Backend {
    /// Resolve a trait `as` alias on a class.
    ///
    /// If `member_name` matches a trait alias declared on the class, returns
    /// the original method name and (optionally) the source trait name.
    /// Otherwise returns `member_name` unchanged with no trait hint.
    pub(in crate::definition) fn resolve_trait_alias(
        class: &ClassInfo,
        member_name: &str,
    ) -> (String, Option<String>) {
        for alias in &class.trait_aliases {
            if alias.alias.as_deref() == Some(member_name) {
                return (
                    alias.method_name.to_string(),
                    alias.trait_name.map(|a| a.to_string()),
                );
            }
        }
        (member_name.to_string(), None)
    }

    /// Walk up the inheritance chain to find the class that actually declares
    /// the given member and the FQN (or best-known name) used to load it.
    ///
    /// Returns `Some((ClassInfo, fqn))` of the declaring class, or `None` if
    /// the member cannot be found in any ancestor. Keep the class's exact
    /// FQN, including the file identity an anonymous class carries.
    ///
    /// Interfaces are searched too, since one can declare `@method` /
    /// `@property` tags worth jumping to; `@mixin` classes come last, on
    /// the class itself and then on each ancestor.
    pub(crate) fn find_declaring_class(
        class: &ClassInfo,
        member_name: &str,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<(ClassInfo, String)> {
        Self::find_declaring_class_of(class, member_name, class_loader, true)
    }

    /// [`find_declaring_class`](Self::find_declaring_class), matching class
    /// constants only when `with_constants` is set.  A `@mixin` forwards
    /// methods and properties through `__call`, `__callStatic` and `__get`,
    /// none of which can reach a constant, so the mixin walk leaves them out.
    fn find_declaring_class_of(
        class: &ClassInfo,
        member_name: &str,
        class_loader: &ResolvedClassLoader<'_>,
        with_constants: bool,
    ) -> Option<(ClassInfo, String)> {
        // A real declaration anywhere in the hierarchy is what PHP reads or
        // calls; a `@property` / `@method` tag only describes what `__get`
        // or `__call` supplies when there is none.  So the tags are
        // searched only once no class, trait or parent declares the member.
        let declares_real = |candidate: &ClassInfo| {
            candidate
                .get_method(member_name)
                .is_some_and(|m| !m.is_virtual)
                || candidate
                    .properties
                    .iter()
                    .any(|p| !p.is_virtual && p.name == member_name)
                || (with_constants
                    && candidate
                        .constants
                        .iter()
                        .any(|c| !c.is_virtual && c.name == member_name))
        };
        let declares = |candidate: &ClassInfo| {
            if with_constants {
                return Self::classify_member(candidate, member_name, MemberAccessHint::Unknown)
                    .is_some();
            }
            let (has_virtual_method, has_virtual_property) =
                Self::has_docblock_virtual_member(candidate, member_name);
            has_virtual_method
                || has_virtual_property
                || candidate.has_method(member_name)
                || candidate.properties.iter().any(|p| p.name == member_name)
        };

        for declares in [&declares_real as &dyn Fn(&ClassInfo) -> bool, &declares] {
            if declares(class) {
                let fqn = class.fqn().to_string();
                return Some((class.clone(), fqn));
            }
            if let Some((name, declaring)) =
                find_implementing_ancestor(class, class_loader, member_name, declares)
            {
                return Some((Arc::unwrap_or_clone(declaring), name.to_string()));
            }
        }

        Self::find_declaring_in_hierarchy_mixins(class, member_name, class_loader)
    }

    /// Find the class that supplies the virtual member `member_name` of
    /// `class`, whatever real member of that name stands beside it: the one
    /// whose docblock has the `@method` / `@property` tag, nearest first,
    /// else the `@mixin` class that declares it.
    pub(crate) fn find_virtual_member_declarer(
        class: &ClassInfo,
        member_name: &str,
        is_method: bool,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<(ClassInfo, String)> {
        let has_tag = |candidate: &ClassInfo| {
            let (method, property) = Self::has_docblock_virtual_member(candidate, member_name);
            if is_method { method } else { property }
        };
        if has_tag(class) {
            return Some((class.clone(), class.fqn().to_string()));
        }
        find_declaring_ancestor(class, class_loader, &has_tag)
            .map(|(name, declaring)| (Arc::unwrap_or_clone(declaring), name.to_string()))
            .or_else(|| Self::find_declaring_in_hierarchy_mixins(class, member_name, class_loader))
    }

    /// Search the `@mixin` classes of `class`, then those of each ancestor.
    fn find_declaring_in_hierarchy_mixins(
        class: &ClassInfo,
        member_name: &str,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<(ClassInfo, String)> {
        if let Some(found) =
            Self::find_declaring_in_mixins(&class.mixins, member_name, class_loader, 0)
        {
            return Some(found);
        }

        // The type engine gives a Laravel contract its concrete class's
        // members, which the contract's own declaration does not mention.
        if let Some(concrete) = crate::laravel::contract_concrete_mixin(class.fqn().as_str())
            && let Some(found) =
                Self::find_declaring_in_mixins(&[atom(concrete)], member_name, class_loader, 0)
        {
            return Some(found);
        }

        // e.g. `User extends Model` where `Model` has `@mixin Builder`.
        ancestors(class, class_loader).find_map(|(_, parent)| {
            if parent.mixins.is_empty() {
                return None;
            }
            Self::find_declaring_in_mixins(&parent.mixins, member_name, class_loader, 0)
        })
    }

    /// Find the trait method an `as` alias stands for: the method
    /// `method_name` as one of `trait_names` provides it.
    ///
    /// A trait provides the methods of the traits it uses as well as its
    /// own, and can itself have renamed the one asked for, so this follows
    /// its `use` clauses to the declaration.
    ///
    /// Returns the declaring trait, the name it was loaded by, and the name
    /// the method is declared under.
    pub(in crate::definition) fn find_aliased_trait_method(
        trait_names: &[Atom],
        method_name: &str,
        class_loader: &ResolvedClassLoader<'_>,
        depth: u32,
    ) -> Option<(Arc<ClassInfo>, Atom, String)> {
        if depth > MAX_TRAIT_DEPTH {
            return None;
        }
        trait_names.iter().find_map(|name| {
            let used = class_loader(Fqn::new(name))?;
            if Self::classify_member(&used, method_name, MemberAccessHint::MethodCall).is_some() {
                return Some((used, *name, method_name.to_string()));
            }
            let (source_name, source_trait) = Self::resolve_trait_alias(&used, method_name);
            let source_trait = source_trait.map(|t| atom(&t));
            let sources = source_trait
                .as_ref()
                .map_or(used.used_traits.as_slice(), std::slice::from_ref);
            Self::find_aliased_trait_method(sources, &source_name, class_loader, depth + 1)
        })
    }

    /// Search through `@mixin` class names for one that declares `member_name`.
    ///
    /// Mixin classes are resolved with their full inheritance chain (parent
    /// classes, traits) so that inherited members are found.  Mixin classes
    /// can themselves declare `@mixin`, so this recurses up to a depth
    /// limit.
    ///
    /// Returns `(ClassInfo, fqn)` where `fqn` is the fully-qualified name
    /// that was used to load the declaring class from `class_loader`.
    pub(in crate::definition) fn find_declaring_in_mixins(
        mixin_names: &[Atom],
        member_name: &str,
        class_loader: &ResolvedClassLoader<'_>,
        depth: usize,
    ) -> Option<(ClassInfo, String)> {
        if depth > MAX_MIXIN_DEPTH as usize {
            return None;
        }

        for mixin_name in mixin_names {
            let Some(mixin_class) = class_loader(Fqn::new(mixin_name)) else {
                continue;
            };

            // Try to find the declaring class within the mixin's own
            // hierarchy (itself, its traits, its parents).
            if let Some(found) =
                Self::find_declaring_class_of(&mixin_class, member_name, class_loader, false)
            {
                return Some(found);
            }

            // Recurse into mixins declared by this mixin class.
            if !mixin_class.mixins.is_empty()
                && let Some(found) = Self::find_declaring_in_mixins(
                    &mixin_class.mixins,
                    member_name,
                    class_loader,
                    depth + 1,
                )
            {
                return Some(found);
            }
        }

        None
    }
}
