//! Private members PHP takes from the class the code is written in.
//!
//! A private member belongs to the class that declares it, and PHP looks
//! for one there first: code of a parent class reaches its own private
//! members on an instance of a subclass.  The assembled subclass does not
//! say so, because the inheritance merge leaves a parent's private members
//! out of it, and what it carries under the same name is a different
//! member.
//!
//! What decides depends on how the access is written:
//!
//! - Through an instance (`$child->secret`, `$child->load()`), the private
//!   member of the calling class wins even over one the subclass declares.
//! - Through a class (`Child::$secret`, `Child::make()`), PHP reads the
//!   subclass's own table, which holds the parent's private member only
//!   until a class in between declares its own.
//! - A private constant is never found on a subclass.
//!
//! Code in a trait runs in the class using the trait, so it reaches the
//! private members of whichever parent of the receiver uses it.

use std::collections::HashMap;
use std::sync::Arc;

use crate::class_lookup::ResolvedClassLoader;
use crate::php_type::PhpType;
use crate::types::{ClassInfo, ClassLikeKind, ResolvedType, Visibility};
use crate::virtual_members::{ResolvedClassCache, resolve_class_fully_with_type_args};

use super::ancestor_generics::generic_args_of_ancestor;
use super::ancestry::{ancestors, find_declaring_trait};
use super::{ClassRef, default_type_args};

/// A method or property as an access names it.
#[derive(Clone, Copy)]
pub(crate) struct AccessedMember<'a> {
    name: &'a str,
    is_method: bool,
    /// Whether the access is written `Foo::member` rather than
    /// `$foo->member`.
    through_class: bool,
}

impl<'a> AccessedMember<'a> {
    pub(crate) fn of(name: &'a str, is_method: bool, through_class: bool) -> Self {
        if is_method {
            Self::method(name, through_class)
        } else {
            Self::property(name, through_class)
        }
    }

    pub(crate) fn method(name: &'a str, through_class: bool) -> Self {
        Self {
            name,
            is_method: true,
            through_class,
        }
    }

    /// A property, named with or without its `$`.
    pub(crate) fn property(name: &'a str, through_class: bool) -> Self {
        Self {
            name: name.strip_prefix('$').unwrap_or(name),
            is_method: false,
            through_class,
        }
    }

    /// The member's kind, as a completion item spells it, and its name.
    pub(crate) fn kind_and_name(self) -> (&'static str, &'a str) {
        let kind = if self.is_method { "method" } else { "property" };
        (kind, self.name)
    }

    /// The visibility `class` itself declares the member with.
    fn declared_in(self, class: &ClassInfo) -> Option<Visibility> {
        if self.is_method {
            return class
                .get_method(self.name)
                .filter(|m| !m.is_virtual)
                .map(|m| m.visibility);
        }
        class
            .properties
            .iter()
            .find(|p| p.name == self.name && p.is_static == self.through_class && !p.is_virtual)
            .map(|p| p.visibility)
    }

    fn is_private_in(self, class: &ClassInfo) -> bool {
        self.declared_in(class) == Some(Visibility::Private)
    }

    /// Whether `class` declares the member, itself or through a trait.
    fn is_supplied_by(self, class: &ClassInfo, class_loader: &ResolvedClassLoader<'_>) -> bool {
        self.declared_in(class).is_some()
            || find_declaring_trait(&class.used_traits, class_loader, &|used| {
                self.declared_in(used).is_some()
            })
            .is_some()
    }
}

/// The parent of `class` whose private `member` an access written in
/// `current_class` reaches, or `None` when the access goes by what `class`
/// itself carries.
pub(crate) fn private_member_scope<'a>(
    class: &ClassInfo,
    member: AccessedMember<'_>,
    current_class: Option<&'a ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<ClassRef<'a>> {
    let current = current_class?;
    let current_fqn = current.fqn();
    // Nearly every access ends here: on the class itself, or on a name the
    // enclosing class declares no private member under.
    if current_fqn == class.fqn() {
        return None;
    }
    let in_trait = current.kind == ClassLikeKind::Trait;
    if !in_trait && !member.is_private_in(current) {
        return None;
    }

    // Which class a trait's code runs in is not known, so a member the
    // receiver declares itself is taken to be the one meant.
    let nearest_wins = member.through_class || in_trait;
    if nearest_wins && member.is_supplied_by(class, class_loader) {
        return None;
    }
    for (_, ancestor) in ancestors(class, class_loader) {
        if in_trait {
            let runs_here = find_declaring_trait(&ancestor.used_traits, class_loader, &|used| {
                used.fqn() == current_fqn
            })
            .is_some();
            if runs_here && member.is_private_in(&ancestor) {
                return Some(ClassRef::Owned(ancestor));
            }
        } else if ancestor.fqn() == current_fqn {
            return Some(ClassRef::Borrowed(current));
        }
        if nearest_wins && member.is_supplied_by(&ancestor, class_loader) {
            return None;
        }
    }
    None
}

/// [`private_member_scope`] as the type to look the member up on: the
/// declaring class, assembled, with the type arguments `class` hands it.
pub(crate) fn private_member_owner(
    class: &ClassInfo,
    member: AccessedMember<'_>,
    current_class: Option<&ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> Option<ResolvedType> {
    let scope = private_member_scope(class, member, current_class, class_loader)?;
    let fqn = scope.fqn();
    if scope.template_params.is_empty() {
        let owner = resolve_class_fully_with_type_args(&scope, class_loader, cache, &[]);
        return Some(ResolvedType::from_both_arc(PhpType::named(fqn), owner));
    }
    let mut subs: HashMap<String, PhpType> = generic_args_of_ancestor(class, &fqn, class_loader)
        .map(|args| super::build_generic_subs(&scope, &args))
        .unwrap_or_default();
    super::fill_template_bounds(&scope, &mut subs);
    let args: Vec<PhpType> = scope
        .template_params
        .iter()
        .zip(default_type_args(&scope))
        .map(|(param, default)| subs.remove(param.as_str()).unwrap_or(default))
        .collect();
    let owner = resolve_class_fully_with_type_args(&scope, class_loader, cache, &args);
    Some(ResolvedType::from_both_arc(
        PhpType::generic_atom(fqn, args),
        owner,
    ))
}

/// `classes`, the ones an access to `member` can be made on, with each one
/// replaced by the class PHP takes the member from when that is the calling
/// class (see [`private_member_scope`]).
pub(crate) fn with_private_member_owners(
    mut classes: Vec<Arc<ClassInfo>>,
    member: AccessedMember<'_>,
    current_class: Option<&ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> Vec<Arc<ClassInfo>> {
    for class in &mut classes {
        if let Some(owner) = private_member_owner(class, member, current_class, class_loader, cache)
            .and_then(|owner| owner.class_info)
        {
            *class = owner;
        }
    }
    classes
}
