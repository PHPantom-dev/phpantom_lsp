//! What `$this` is inside a trait method body.
//!
//! PHP never runs a trait's methods on the trait itself: the trait is
//! flattened into every class that uses it, so `$this` is always an
//! instance of one of those classes.  PHPStan models this by analysing a
//! trait body once per using class and never on its own; we analyse traits
//! standalone, so `$this` has to stand in for "whichever class uses this
//! trait" instead.
//!
//! With a single using class there is nothing to stand in for: the trait's
//! body only ever runs as part of that class, so `self`, `static`, `$this`
//! and `parent` in it mean what they mean in the class itself.
//!
//! With several, taking the trait as the stand-in is what produces the
//! classic false positive: `return $this;` from a method declared `: Type`
//! reads as "returning the trait where a `Type` is wanted", even though
//! every class using the trait implements `Type`.  Rather than the trait
//! alone, this module answers with everything all of its users are
//! guaranteed to satisfy, and intersects that with the trait so the
//! trait's own members stay reachable.

use std::sync::Arc;

use crate::atom::{Atom, atom};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ClassLikeKind, ResolvedType};

/// How many using classes are worth reading before the shared-ancestor
/// search gives up.
///
/// The set of shared ancestors only ever shrinks as more users are folded
/// in, so stopping early would report ancestors that some unread user does
/// not have — a guarantee we cannot make.  A trait with more users than
/// this (framework mixins like `Macroable`) therefore falls back to the
/// trait on its own rather than to a partial answer, which is what the
/// resolver did before any of this.  Traits written to be `$this`-typed
/// have a handful of users, not hundreds.
const MAX_TRAIT_USERS: usize = 24;

/// The bounds `$this` satisfies inside `trait_cls`'s method bodies, beyond
/// the trait's own members.
///
/// Two sources, in order of authority:
///
///  1. `@phpstan-require-extends` / `@phpstan-require-implements`, which
///     state the bound outright.  A class that uses the trait without
///     satisfying them is itself an error, so the tags can be trusted.
///  2. Failing a tag, the classes and interfaces every using class in the
///     project has in common.  `$this` is one of those users, so whatever
///     they all are, it is.
///
/// Returns an empty vector for a non-trait, and for a trait whose users
/// share nothing (or are too numerous to read — see [`MAX_TRAIT_USERS`]).
pub(crate) fn trait_this_bounds(
    trait_cls: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) -> Vec<Arc<ClassInfo>> {
    if trait_cls.kind != ClassLikeKind::Trait {
        return Vec::new();
    }
    let bounds = trait_required_classes(trait_cls, all_classes, class_loader);
    if !bounds.is_empty() {
        return bounds;
    }
    let hosts = trait_host_classes(trait_cls, all_classes, class_loader, backend);
    shared_host_ancestors(&hosts, all_classes, class_loader)
}

/// [`trait_this_bounds`] for a trait whose [`trait_host_classes`] are
/// already loaded.
fn bounds_of_hosts(
    trait_cls: &ClassInfo,
    hosts: &[Arc<ClassInfo>],
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<Arc<ClassInfo>> {
    let bounds = trait_required_classes(trait_cls, all_classes, class_loader);
    if !bounds.is_empty() {
        return bounds;
    }
    shared_host_ancestors(hosts, all_classes, class_loader)
}

/// The classes `trait_cls`'s `@phpstan-require-extends` and
/// `@phpstan-require-implements` tags name, loaded.
///
/// No value is ever an instance of a trait itself, only of a class using
/// it, and a class using it without satisfying the tags is an error of its
/// own.  So any instance a type naming the trait describes is also one of
/// these.  Unlike [`trait_this_bounds`], this reads only the tags, never
/// the project's using classes, so it is cheap enough to consult wherever
/// a type naming a trait is resolved.
///
/// An interface's `@phpstan-require-extends` works the same way: only a
/// subclass of the named class may implement it, so an instance of the
/// interface is one of that class too.  The tag carries over to the
/// interfaces extending it, since their implementors implement it as well.
///
/// Returns an empty vector for a class or enum, and for a trait or
/// interface without tags.
pub(crate) fn trait_required_classes(
    trait_cls: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<Arc<ClassInfo>> {
    let mut bounds: Vec<Arc<ClassInfo>> = Vec::new();
    match trait_cls.kind {
        ClassLikeKind::Trait => {
            for required in trait_cls
                .require_extends
                .iter()
                .chain(&trait_cls.require_implements)
            {
                if let Some(cls) = load_class(required, all_classes, class_loader) {
                    ClassInfo::push_unique_arc(&mut bounds, cls);
                }
            }
        }
        ClassLikeKind::Interface => {
            let add = |iface: &ClassInfo, bounds: &mut Vec<Arc<ClassInfo>>| {
                if let Some(required) = &iface.require_extends
                    && let Some(cls) = load_class(required, all_classes, class_loader)
                {
                    ClassInfo::push_unique_arc(bounds, cls);
                }
            };
            add(trait_cls, &mut bounds);
            let mut seen: Vec<Atom> = Vec::new();
            let mut pending: Vec<Atom> = trait_cls.interfaces.to_vec();
            while let Some(name) = pending.pop() {
                if seen.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                seen.push(name);
                if let Some(parent) = load_class(&name, all_classes, class_loader) {
                    add(&parent, &mut bounds);
                    pending.extend(parent.interfaces.iter().copied());
                }
            }
        }
        _ => {}
    }
    bounds
}

fn load_class(
    name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Arc<ClassInfo>> {
    crate::class_lookup::find_class_by_name(all_classes, name)
        .map(Arc::clone)
        .or_else(|| class_loader(Fqn::new(name)))
}

/// The classes that use `trait_cls`, loaded.
///
/// Where [`trait_this_bounds`] answers "what is every host guaranteed to
/// be" — a single set of bounds all of them satisfy — this answers with
/// the hosts themselves.  A context that can hold a union wants this
/// one: `$x instanceof self` inside a trait proves `$x` is one of the
/// hosts, and each host's own members are reachable from that union
/// even when the hosts share no ancestor that declares them.
///
/// Returns an empty vector for a non-trait, for a trait with no host in
/// the project, and for one with more hosts than [`MAX_TRAIT_USERS`].
pub(crate) fn trait_host_classes(
    trait_cls: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) -> Vec<Arc<ClassInfo>> {
    if trait_cls.kind != ClassLikeKind::Trait {
        return Vec::new();
    }
    let mut hosts: Vec<Arc<ClassInfo>> = Vec::new();
    for name in trait_users(trait_cls, all_classes, class_loader, backend) {
        let loaded = crate::class_lookup::find_class_by_name(all_classes, &name)
            .map(Arc::clone)
            .or_else(|| class_loader(Fqn::new(&name)));
        // A host we cannot read leaves the union describing fewer classes
        // than it should, which would rule out members the missing one
        // declares.  Answering with nothing keeps the caller on the
        // trait itself rather than on a union that is wrong.
        let Some(cls) = loaded else {
            return Vec::new();
        };
        ClassInfo::push_unique_arc(&mut hosts, cls);
    }
    hosts
}

/// The classes that use `trait_cls`, when every one of them declares a
/// typed `prop_name`.
///
/// A trait can read a property it leaves to its users to declare.  What
/// the read gives is whatever the host it runs in declares, so the users'
/// declarations together are the property's type.  That holds only when
/// all of them declare it: a user that does not leaves the property
/// untyped whenever the trait runs there, so a partial answer would claim
/// more than is known.  An assignment in the trait's own body is no
/// substitute, since it says nothing about what another method reads after
/// a user overwrites it.
///
/// A host's own private property counts, because the trait's code runs as
/// part of that class; one private to the host's parent does not, and
/// inheritance already leaves it out.
///
/// `receivers` are the classes the read's object was resolved to.  The
/// hosts stand in only when the object is the trait itself (`$this`, along
/// with whatever its users are all guaranteed to be) and none of those
/// declares a typed `prop_name`; otherwise the receivers already answer.
///
/// Returns an empty vector otherwise, when some user does not declare the
/// property, and whenever [`trait_host_classes`] does.
pub(crate) fn trait_hosts_declaring_property<'a>(
    trait_cls: &ClassInfo,
    receivers: impl IntoIterator<Item = &'a ClassInfo>,
    prop_name: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) -> Vec<Arc<ClassInfo>> {
    if trait_cls.kind != ClassLikeKind::Trait {
        return Vec::new();
    }
    let trait_fqn = trait_cls.fqn();
    let mut reads_the_trait = false;
    for receiver in receivers {
        if crate::inheritance::resolve_property_type_hint(receiver, prop_name, class_loader)
            .is_some()
        {
            return Vec::new();
        }
        reads_the_trait |= receiver.fqn() == trait_fqn;
    }
    if !reads_the_trait {
        return Vec::new();
    }
    let hosts = trait_host_classes(trait_cls, all_classes, class_loader, backend);
    let all_declare = hosts.iter().all(|host| {
        crate::inheritance::resolve_property_type_hint(host, prop_name, class_loader).is_some()
    });
    if all_declare { hosts } else { Vec::new() }
}

/// The classes and interfaces every one of `hosts` is an instance of,
/// loaded.
///
/// A host counts as an instance of itself, so a single host reports itself
/// and its ancestors; with several, only what they share survives the
/// intersection.  Traits are left out: a second trait says nothing about
/// `$this`'s class, and the trait we started from is already the other half
/// of the intersection.
fn shared_host_ancestors(
    hosts: &[Arc<ClassInfo>],
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Vec<Arc<ClassInfo>> {
    let mut shared: Option<Vec<String>> = None;
    for host in hosts {
        let names = instance_of(host, class_loader);
        shared = Some(match shared {
            None => names,
            Some(prev) => prev
                .into_iter()
                .filter(|p| names.iter().any(|n| n.eq_ignore_ascii_case(p)))
                .collect(),
        });
        if shared.as_ref().is_some_and(|s| s.is_empty()) {
            return Vec::new();
        }
    }
    let mut bounds: Vec<Arc<ClassInfo>> = Vec::new();
    for name in shared.unwrap_or_default() {
        if let Some(cls) = load_class(&name, all_classes, class_loader) {
            ClassInfo::push_unique_arc(&mut bounds, cls);
        }
    }
    bounds
}

/// Every class and interface FQN that an instance of `cls` also is, `cls`
/// itself included.
fn instance_of(cls: &ClassInfo, class_loader: &ResolvedClassLoader<'_>) -> Vec<String> {
    if cls.kind == ClassLikeKind::Trait {
        return Vec::new();
    }
    std::iter::once(cls.fqn().to_string())
        .chain(
            crate::inheritance::ancestry::supertypes(cls, class_loader)
                .into_iter()
                .map(|(_, supertype)| supertype.fqn().to_string()),
        )
        .collect()
}

/// The FQNs of the classes that `use` this trait, directly or through
/// another trait.
///
/// A trait that uses this one is not itself a possible class for `$this`;
/// it passes the requirement on to whatever uses *it*, so the walk follows
/// through and reports only real classes.
///
/// Returns an empty vector once the set passes [`MAX_TRAIT_USERS`] — see
/// there for why a partial answer is worse than none.
fn trait_users(
    trait_cls: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) -> Vec<String> {
    let mut users: Vec<String> = Vec::new();
    let mut queue: Vec<Atom> = vec![trait_cls.fqn()];
    let mut seen: Vec<Atom> = queue.clone();

    while let Some(trait_fqn) = queue.pop() {
        let mut candidates: Vec<String> = Vec::new();
        for cls in all_classes {
            if cls
                .used_traits
                .iter()
                .any(|t| t.eq_ignore_ascii_case(trait_fqn.as_str()))
            {
                candidates.push(cls.fqn().to_string());
            }
        }
        // The reverse inheritance index answers project-wide; the current
        // file's own classes are read above as well, because a file being
        // edited is re-indexed asynchronously and may not be in the index
        // yet.
        if let Some(backend) = backend {
            let gti = backend.symbols.gti_index.read();
            if let Some(children) = gti.get(trait_fqn.as_str()) {
                candidates.extend(children.iter().cloned());
            }
        }

        for candidate in candidates {
            let is_trait = class_loader(Fqn::new(&candidate))
                .is_some_and(|cls| cls.kind == ClassLikeKind::Trait)
                || all_classes.iter().any(|c| {
                    c.kind == ClassLikeKind::Trait && c.fqn().eq_ignore_ascii_case(&candidate)
                });
            let key = atom(&candidate);
            if seen.iter().any(|s| s.eq_ignore_ascii_case(key.as_str())) {
                continue;
            }
            seen.push(key);
            if is_trait {
                queue.push(key);
                continue;
            }
            users.push(candidate);
            if users.len() > MAX_TRAIT_USERS {
                return Vec::new();
            }
        }
    }

    users
}

/// The one class that uses `trait_cls`, when exactly one does.
///
/// PHP flattens a trait into its user, so with a single user the trait's
/// body only ever runs as part of that class: `self`, `static`, `$this`
/// and `parent` in it all mean what they would in the class itself.
pub(crate) fn trait_sole_host(
    trait_cls: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) -> Option<Arc<ClassInfo>> {
    let mut hosts = trait_host_classes(trait_cls, all_classes, class_loader, backend);
    if hosts.len() == 1 { hosts.pop() } else { None }
}

/// The FQN `parent` names inside `trait_cls`'s method bodies: the parent
/// class every class using the trait extends directly.
///
/// Returns `None` for a non-trait, for a trait without users, and when the
/// users' parents differ (or one has none), since `parent` then names a
/// different class depending on which user the code runs in.
pub(crate) fn trait_users_parent(
    trait_cls: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) -> Option<Atom> {
    let hosts = trait_host_classes(trait_cls, all_classes, class_loader, backend);
    let (first, rest) = hosts.split_first()?;
    let parent = first.parent_class?;
    rest.iter()
        .all(|host| {
            host.parent_class
                .is_some_and(|p| p.eq_ignore_ascii_case(parent.as_str()))
        })
        .then_some(parent)
}

/// The FQN a `self`, `static`, `$this` or `parent` keyword names inside
/// `current_class`.
///
/// Outside a trait this is [`crate::class_lookup::resolve_class_keyword`].
/// Inside one, the keywords name the class using the trait: `self` and
/// `static` its [`trait_sole_host`] (the trait itself when there is none
/// to stand in), and `parent` the [`trait_users_parent`].
pub(crate) fn resolve_class_keyword_in(
    keyword: &str,
    current_class: Option<&ClassInfo>,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) -> Option<String> {
    let resolved = crate::class_lookup::resolve_class_keyword(keyword, current_class);
    let Some(cc) = current_class.filter(|cc| cc.kind == ClassLikeKind::Trait) else {
        return resolved;
    };
    if crate::class_lookup::is_self_or_static(keyword) {
        trait_sole_host(cc, all_classes, class_loader, backend)
            .map(|host| host.fqn().to_string())
            .or(resolved)
    } else if keyword.eq_ignore_ascii_case("parent") {
        trait_users_parent(cc, all_classes, class_loader, backend).map(|p| p.to_string())
    } else {
        None
    }
}

/// Settle a `$this` resolution inside `trait_cls` on the classes using it.
///
/// With a single user `$this` *is* that user, and `this_types` is replaced
/// by it: its members, including the trait's own as merged into it, are
/// exactly what the code can reach.  A `$this(Trait)` stays the instance at
/// hand, `$this(User)`.
///
/// Otherwise there is no one class for `$this` to be bound late over, so a
/// `$this(Trait)` reads as the trait, and the trait's [`trait_this_bounds`]
/// are added as further entries so member lookup reaches them.  The whole
/// set is tagged as an intersection: `$this` is the trait's members *and*
/// every bound simultaneously, not a choice between them. A union would
/// make a compatibility check against one bound answer for the trait as
/// well, which is the false positive this exists to avoid.
pub(crate) fn settle_this_on_trait_users(
    this_types: &mut Vec<ResolvedType>,
    trait_cls: &ClassInfo,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
) {
    if trait_cls.kind != ClassLikeKind::Trait {
        return;
    }
    let trait_fqn = trait_cls.fqn();
    let hosts = trait_host_classes(trait_cls, all_classes, class_loader, backend);
    if let [host] = hosts.as_slice() {
        // Anything other than the trait itself is a narrowing the scope
        // already made on top of the host.
        if this_types.iter().all(|rt| {
            rt.class_info
                .as_ref()
                .is_none_or(|ci| ci.fqn() == trait_fqn)
        }) {
            let instance = this_types.iter().any(|rt| {
                rt.type_string
                    .late_bound_form_of(&trait_fqn)
                    .is_some_and(|ty| matches!(ty.kind(), TypeKind::ThisType(..)))
            });
            let host = Arc::clone(host);
            *this_types = vec![if instance {
                ResolvedType::from_both_arc(PhpType::this_type(host.fqn()), host)
            } else {
                ResolvedType::from_arc(host)
            }];
        }
        return;
    }
    for rt in this_types.iter_mut() {
        if matches!(rt.type_string.kind(), TypeKind::ThisType(bound, _) if *bound == trait_fqn) {
            rt.type_string = PhpType::named(trait_fqn);
        }
    }
    let bounds = bounds_of_hosts(trait_cls, &hosts, all_classes, class_loader);
    if bounds.is_empty() {
        return;
    }
    ResolvedType::extend_unique(
        this_types,
        bounds.into_iter().map(ResolvedType::from_arc).collect(),
    );
    ResolvedType::tag_as_intersection(this_types);
}
