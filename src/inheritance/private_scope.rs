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

use std::cell::OnceCell;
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

/// The class code runs in the scope of, which decides the non-public members
/// it reaches: the ones a call binds the closure around it to
/// (`@param-closure-this`, `Closure::call()`, `Closure::bind()`), else the
/// class it is written in.
pub(crate) struct CallingScope<'a> {
    written_in: Option<&'a ClassInfo>,
    /// Finds the classes the closure is bound to.  That resolves the
    /// binding call, so they are asked for only once they can matter.
    find_bound: Option<&'a dyn Fn() -> Vec<Arc<ClassInfo>>>,
    bound: OnceCell<Vec<Arc<ClassInfo>>>,
}

impl<'a> CallingScope<'a> {
    pub(crate) fn new(
        written_in: Option<&'a ClassInfo>,
        find_bound: &'a dyn Fn() -> Vec<Arc<ClassInfo>>,
    ) -> Self {
        Self {
            written_in,
            find_bound: Some(find_bound),
            bound: OnceCell::new(),
        }
    }

    /// The scope of code written in `written_in` and known to be bound to
    /// `bound`, or to nothing when that is empty.
    pub(crate) fn known(written_in: Option<&'a ClassInfo>, bound: Vec<Arc<ClassInfo>>) -> Self {
        Self {
            written_in,
            find_bound: None,
            bound: OnceCell::from(bound),
        }
    }

    /// The scope of code written in `written_in`, in a closure known to be
    /// bound to `bound` or, when that is `None`, known not to be bound.
    pub(crate) fn bound_to(written_in: &'a ClassInfo, bound: Option<&[ResolvedType]>) -> Self {
        let bound = bound.unwrap_or_default();
        Self::known(
            Some(written_in),
            bound
                .iter()
                .filter_map(|rt| rt.class_info.clone())
                .collect(),
        )
    }

    /// The scope of code no call rebinds, written in `written_in`.
    pub(crate) fn unbound(written_in: Option<&'a ClassInfo>) -> Self {
        Self::known(written_in, Vec::new())
    }

    /// The class the code is written in, whatever it is bound to.
    pub(crate) fn written_in(&self) -> Option<&'a ClassInfo> {
        self.written_in
    }

    fn bound(&self) -> &[Arc<ClassInfo>] {
        self.bound
            .get_or_init(|| self.find_bound.map(|find| find()).unwrap_or_default())
    }

    /// The classes whose scope the code runs in, one for each alternative
    /// of a union binding.
    pub(crate) fn classes(&self) -> Vec<&ClassInfo> {
        let bound = self.bound();
        if bound.is_empty() {
            self.written_in.into_iter().collect()
        } else {
            bound.iter().map(Arc::as_ref).collect()
        }
    }

    /// Whether the code is known, without looking for a binding, to run in
    /// the scope of `class`.
    pub(super) fn is_settled_in(&self, class: &ClassInfo) -> bool {
        self.bound.get().is_some_and(Vec::is_empty) && self.is_written_in(class)
    }

    pub(super) fn is_written_in(&self, class: &ClassInfo) -> bool {
        self.written_in.is_some_and(|c| c.fqn() == class.fqn())
    }

    /// The parent of `class` whose private `member` an access from this
    /// scope reaches (see [`private_member_scope`]).
    pub(crate) fn private_member_scope(
        &self,
        class: &ClassInfo,
        member: AccessedMember<'_>,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<ClassRef<'_>> {
        let written_in = private_member_scope(class, member, self.written_in, class_loader);
        // A bound class reaches nothing but a private member of a parent of
        // `class`, so without one there is no need to look for a binding.
        if self.bound.get().is_none()
            && written_in.is_none()
            && !ancestor_declares_private_member(class, member, class_loader)
        {
            return None;
        }
        let bound = self.bound();
        if bound.is_empty() {
            return written_in;
        }
        bound
            .iter()
            .find_map(|scope| private_member_scope(class, member, Some(scope), class_loader))
    }

    /// [`Self::private_member_scope`] as the type to look the member up on:
    /// the declaring class, assembled, with the type arguments `class` hands
    /// it.
    pub(crate) fn private_member_owner(
        &self,
        class: &ClassInfo,
        member: AccessedMember<'_>,
        class_loader: &ResolvedClassLoader<'_>,
        cache: Option<&ResolvedClassCache>,
    ) -> Option<ResolvedType> {
        let scope = self.private_member_scope(class, member, class_loader)?;
        Some(assembled_owner(class, &scope, class_loader, cache))
    }
}

/// The parent of `class` whose private `member` an access written in
/// `current_class` reaches, or `None` when the access goes by what `class`
/// itself carries.
fn private_member_scope<'a>(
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

/// Whether a parent of `class` declares `member` as private, which is what
/// [`CallingScope::private_member_scope`] takes to answer for any calling class other
/// than a trait.
pub(crate) fn ancestor_declares_private_member(
    class: &ClassInfo,
    member: AccessedMember<'_>,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    class.parent_class.is_some()
        && ancestors(class, class_loader).any(|(_, ancestor)| member.is_private_in(&ancestor))
}

/// `scope`, a parent of `class`, assembled with the type arguments `class`
/// hands it.
fn assembled_owner(
    class: &ClassInfo,
    scope: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> ResolvedType {
    let fqn = scope.fqn();
    if scope.template_params.is_empty() {
        let owner = resolve_class_fully_with_type_args(scope, class_loader, cache, &[]);
        return ResolvedType::from_both_arc(PhpType::named(fqn), owner);
    }
    let mut subs: HashMap<String, PhpType> = generic_args_of_ancestor(class, &fqn, class_loader)
        .map(|args| super::build_generic_subs(scope, &args))
        .unwrap_or_default();
    super::fill_template_bounds(scope, &mut subs);
    let args: Vec<PhpType> = scope
        .template_params
        .iter()
        .zip(default_type_args(scope))
        .map(|(param, default)| subs.remove(param.as_str()).unwrap_or(default))
        .collect();
    let owner = resolve_class_fully_with_type_args(scope, class_loader, cache, &args);
    ResolvedType::from_both_arc(PhpType::generic_atom(fqn, args), owner)
}
