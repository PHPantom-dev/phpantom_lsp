//! Access checks for `private` and `protected` class members.
//!
//! A member that exists is not automatically a member you may touch.
//! PHP resolves `$obj->name` to a declaration first and enforces the
//! declaration's visibility second, so a private property reached from
//! outside its class is a fatal `Error` at runtime:
//!
//! ```php
//! class Account {
//!     private string $pin = '0000';
//! }
//!
//! $account = new Account();
//! echo $account->pin; // Cannot access private property Account::$pin
//! ```
//!
//! The check runs inside the unknown-member pass rather than in a pass
//! of its own: that walk has already resolved the subject expression to
//! a class, which is the expensive half of the work.
//!
//! ## Where the effective member comes from
//!
//! The visibility that counts is the one the member has *after* the
//! class is assembled, not the one the original declaration was written
//! with.  A trait `use` clause can rewrite it — `use T { run as private; }`
//! makes a public trait method private in its host, an alias gives one
//! method two visibilities, and `insteadof` decides which of two
//! competing declarations survives at all.  The inheritance merge in
//! [`crate::inheritance`] already applies every one of those rules, so
//! this check reads the merged class and inherits that correctness
//! rather than re-deriving it.
//!
//! ## Why the merged class is not enough on its own
//!
//! The merged class records what a class *has*.  It does not record who
//! declared it, and the two come apart further than they look: the merge
//! folds an *ancestor's* traits straight into the descendant, so even a
//! private member sitting on the merged class may have been written in a
//! trait a parent uses.  Reasoning backwards from "the member is on this
//! class, so it belongs to this class" is therefore wrong, and wrong in
//! both directions — it lets a scope in that should be kept out and
//! keeps one out that PHP lets in.
//!
//! So the declaring class is *computed*, by [`declaring_class`], and
//! only when it is actually needed.  It is not needed for a public
//! member, and not for any member reached from outside every class:
//! there no scope could qualify, whoever wrote the declaration.  What is
//! left — a non-public member reached from inside some class — is the
//! rare case that pays for a walk over the raw hierarchy.
//!
//! ## What that buys on the hot path
//!
//! A public member, which is the overwhelming majority of accesses, is
//! answered by the merged lookup the surrounding pass has already paid
//! for, with no hierarchy walk at all.
//!
//! ## Reads and writes
//!
//! What the code does with a property decides twice over.  It picks the
//! magic method that answers for one the scope cannot reach (`__get` for a
//! read, `__set` for a write), and it picks which visibility counts, since
//! a `public private(set)` property is readable everywhere and writable
//! only in its own class.  `isset()`, `empty()` and `??` never fail: an
//! unreachable property simply counts as unset there.
//!
//! ## Silence is the default
//!
//! Nothing is reported unless a declaration is positively found and
//! positively out of reach.  An ancestor the loader cannot produce, a
//! provenance walk that comes up empty, a virtual member, a trait body
//! whose host class is unknown, a trait as the subject, and a union with
//! one branch that permits the access all end in `None`.
//!
//! One promise this module cannot make is silence over a union whose
//! branches did not all resolve: the resolver hands over the branches it
//! could load and drops the rest, so a branch that names an unindexed
//! class is not visible here at all.

use std::cell::OnceCell;
use std::sync::Arc;

use super::member_lookup::{MemberKind, declared_member, declared_property, display_class_name};
use super::readonly_writes::holds_an_array;
use crate::atom::Atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader, is_subtype_of};
use crate::inheritance::ancestors;
use crate::symbol_map::PropertyUse;
use crate::types::{ClassInfo, ClassLikeKind, PropertyInfo, Visibility};

/// Diagnostic code for an access to a member the calling scope may not see.
pub(crate) const INVALID_MEMBER_ACCESS_CODE: &str = "inaccessible_member";

/// What one branch of a union type says about the access.
enum BranchVerdict {
    /// The scope may reach the member, or nothing here can be judged —
    /// either way the access must not be reported.
    Permitted,
    /// The member exists on this branch and the scope may not reach it.
    Rejected(Rejection),
    /// This branch declares no such member.  The unknown-member check
    /// owns that case.
    Missing,
}

/// A rejected access, carrying what the message needs to name it.
struct Rejection {
    /// The class whose scope the reader has to enter for the access to
    /// become legal.
    owner: Arc<ClassInfo>,
    restriction: Restriction,
    kind: MemberKind,
    /// The write that is rejected, when the scope may read the property
    /// and only its `private(set)` or `protected(set)` stands in the way.
    write: Option<PropertyUse>,
}

/// The two visibilities that can bar an access.
///
/// `Visibility` has a third, `Public`, which no rejection can ever
/// carry: the check settles a public member before a `Rejection` is
/// built.  Spelling the pair that remains lets the compiler hold that
/// invariant, instead of leaving every `match` on a rejection with an
/// arm for a state that cannot arise.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Restriction {
    Private,
    Protected,
}

impl Restriction {
    /// `None` for a public member, which nothing can make unreachable.
    fn from_visibility(visibility: Visibility) -> Option<Self> {
        match visibility {
            Visibility::Private => Some(Self::Private),
            Visibility::Protected => Some(Self::Protected),
            Visibility::Public => None,
        }
    }
}

/// The classes an access counts as written inside, which are the ones
/// whose non-public members it may reach.
pub(crate) struct AccessScope<'a> {
    /// The class the access is written in.
    current_class: Option<&'a ClassInfo>,
    /// Whether the subject is written as `$this`, `self`, or `static`: the
    /// forms that name whatever class the code is *bound* to.  It stands
    /// in for a binding `bound` cannot see, such as a callback registered
    /// with Laravel's `Macroable`: the receiver is then the class the code
    /// runs in, so it counts as a scope too.  `parent::` is deliberately
    /// not included: it names a class to look the member up in, while the
    /// scope stays the class doing the looking.
    subject_binds_scope: bool,
    /// Finds the classes a call binds the closure around the access to
    /// (`@param-closure-this`, `Closure::call()`).  The closure runs in
    /// their scope, and no longer in the one of the class it is written in.
    ///
    /// Finding them resolves the binding call, so they are asked for only
    /// once a non-public member is in question.
    find_bound: &'a dyn Fn() -> Vec<Arc<ClassInfo>>,
    bound: OnceCell<Vec<Arc<ClassInfo>>>,
}

impl<'a> AccessScope<'a> {
    pub(crate) fn new(
        current_class: Option<&'a ClassInfo>,
        subject_binds_scope: bool,
        find_bound: &'a dyn Fn() -> Vec<Arc<ClassInfo>>,
    ) -> Self {
        Self {
            current_class,
            subject_binds_scope,
            find_bound,
            bound: OnceCell::new(),
        }
    }

    /// The scope of code no call rebinds, written in `current_class`.
    pub(crate) fn written_in(current_class: Option<&'a ClassInfo>) -> Self {
        Self::new(current_class, false, &Vec::new)
    }

    /// The classes whose scope the access runs in, whatever its subject:
    /// the bound ones, else the one it is written in.
    fn classes(&self) -> Vec<&ClassInfo> {
        let bound = self.bound.get_or_init(self.find_bound);
        if bound.is_empty() {
            self.current_class.into_iter().collect()
        } else {
            bound.iter().map(Arc::as_ref).collect()
        }
    }
}

/// Build the diagnostic message for an access PHP would reject, or
/// `None` when the access is fine — or cannot be judged.
///
/// `merged_classes` are the fully-resolved branches of the subject's
/// type, as the surrounding pass produced them.
///
/// The union verdict follows the conservative rule the neighbouring
/// checks already use: a message is produced only when every branch
/// rejects the access.  One permitted branch and one branch with a magic
/// handler each silence it, because the value may legally be that branch
/// at runtime.  A branch that could not be resolved cannot silence it,
/// because the resolver has already dropped it by the time the branches
/// arrive here.
///
/// A union that mixes a rejected branch with a branch that declares no
/// such member is silent too, even though PHP would fail on either.
/// That is a known hole rather than a decision: closing it means
/// reporting across two checks that each stay silent on their own.
///
/// `scope` says which classes the access counts as written inside (see
/// [`AccessScope`]).
pub(crate) fn inaccessible_member_message(
    merged_classes: &[Arc<ClassInfo>],
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    usage: PropertyUse,
    scope: &AccessScope<'_>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<String> {
    let current_class = scope.current_class;
    // Inside a trait the host class that supplies `$this` is unknown,
    // so every visibility answer would be a guess.
    if current_class.is_some_and(|c| c.kind == ClassLikeKind::Trait) {
        return None;
    }
    // Asking whether an unreachable property is set is no error, and
    // `??=` asks first: it fails only when the answer leaves it to write.
    if matches!(usage, PropertyUse::Isset | PropertyUse::WriteIfNull) {
        return None;
    }

    let mut rejected: Option<Rejection> = None;
    for class in merged_classes {
        match judge_branch(
            class,
            member_name,
            is_static,
            is_method_call,
            usage,
            scope,
            class_loader,
        ) {
            BranchVerdict::Permitted => return None,
            BranchVerdict::Missing => return None,
            BranchVerdict::Rejected(rejection) => {
                if rejected.is_none() {
                    rejected = Some(rejection);
                }
            }
        }
    }

    let rejection = rejected?;
    Some(build_message(&rejection, member_name))
}

/// Judge the access against one branch of the union.
fn judge_branch(
    merged: &Arc<ClassInfo>,
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    usage: PropertyUse,
    scope: &AccessScope<'_>,
    class_loader: &ResolvedClassLoader<'_>,
) -> BranchVerdict {
    // A trait naming the member is never a call PHP resolves.  The
    // spans that carry one are the identifiers in a `use` adaptation
    // (`use T { run as public; }`, `A::run insteadof B;`), which symbol
    // extraction records as `Trait::run()` so go-to-definition and
    // rename land on them — they select and re-scope a declaration
    // rather than reaching for one.  The only other way a trait becomes
    // the subject is a literal `T::run()`, which PHP deprecated in 8.1
    // and removed in 8.2, so it is not a visibility question either.
    if merged.kind == ClassLikeKind::Trait {
        return BranchVerdict::Permitted;
    }

    let Some((visibility, kind)) = declared_member(merged, member_name, is_static, is_method_call)
    else {
        // A class that answers for members the caller cannot see
        // directly turns the access into a magic-method call rather
        // than an error.
        if handles_inaccessible_access(merged, is_static, is_method_call, usage) {
            return BranchVerdict::Permitted;
        }
        // Not on the assembled class.  The one member PHP has and the
        // merge does not is a parent's private one.
        return match private_ancestor_declaration(
            merged,
            member_name,
            is_static,
            is_method_call,
            class_loader,
        ) {
            Some(rejection)
                if !scope
                    .classes()
                    .into_iter()
                    .any(|class| is_accessible(&rejection, class, class_loader)) =>
            {
                BranchVerdict::Rejected(rejection)
            }
            Some(_) => BranchVerdict::Permitted,
            None => BranchVerdict::Missing,
        };
    };

    // A public member is the overwhelming majority of accesses, and
    // nothing about the class can make one unreachable — so it is
    // settled before the scan for a magic handler, which is the only
    // work here proportional to the class's size.
    if let Some(restriction) = Restriction::from_visibility(visibility) {
        // A class that answers for members the caller cannot see directly
        // turns the access into a magic-method call rather than an error.
        if handles_inaccessible_access(merged, is_static, is_method_call, usage) {
            return BranchVerdict::Permitted;
        }
        let verdict = judge_scope(
            merged,
            member_name,
            is_static,
            is_method_call,
            restriction,
            kind,
            scope,
            class_loader,
        );
        if !matches!(verdict, BranchVerdict::Permitted) {
            return verdict;
        }
    }

    // What is left is a member the scope may read.  A magic method does not
    // answer for a write its set-visibility rejects: PHP only falls back on
    // one for a property it cannot see at all.
    if is_method_call || !usage.is_write() {
        return BranchVerdict::Permitted;
    }
    let Some(property) = declared_property(merged, member_name, is_static) else {
        return BranchVerdict::Permitted;
    };
    let Some(restriction) = property
        .set_visibility
        .and_then(Restriction::from_visibility)
        .filter(|_| write_reaches_property(property, usage))
    else {
        return BranchVerdict::Permitted;
    };
    // The readonly check owns every write to a readonly property, its
    // set-visibility included.
    if property.is_readonly || (merged.is_readonly && !is_static) {
        return BranchVerdict::Permitted;
    }
    match judge_scope(
        merged,
        member_name,
        is_static,
        is_method_call,
        restriction,
        if is_static {
            MemberKind::StaticProperty
        } else {
            MemberKind::Property
        },
        scope,
        class_loader,
    ) {
        BranchVerdict::Rejected(rejection) => BranchVerdict::Rejected(Rejection {
            write: Some(usage),
            ..rejection
        }),
        verdict => verdict,
    }
}

/// Whether a write used as `usage` is one PHP checks the set-visibility of
/// `property` for, going by the property's type.
///
/// An object the property holds takes an offset write itself, and a
/// reference to it cannot replace it, so PHP lets both through.
fn write_reaches_property(property: &PropertyInfo, usage: PropertyUse) -> bool {
    match usage {
        PropertyUse::Offset | PropertyUse::OffsetFetch => holds_an_array(property),
        PropertyUse::Reference => property
            .type_hint
            .as_ref()
            .is_some_and(|ty| ty.all_members_primitive_scalar()),
        _ => true,
    }
}

/// Whether a call written in `current_class` reaches the non-public
/// method `method_name` on `merged` directly, rather than being routed to
/// `__call` / `__callStatic` (or rejected) because it cannot see it.
///
/// Answers `true` whenever the access cannot be judged, the way the
/// visibility diagnostic stays silent, so a call is only taken away from
/// the method's own signature when it positively cannot reach it.
pub(crate) fn call_site_reaches_method(
    merged: &Arc<ClassInfo>,
    method_name: &str,
    visibility: Visibility,
    is_static: bool,
    current_class: Option<&ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    access_site_reaches_member(
        merged,
        method_name,
        visibility,
        is_static,
        true,
        current_class,
        class_loader,
    )
}

/// Whether an instance property read written in `current_class` reaches
/// the non-public property `property_name` on `merged` directly, rather
/// than being routed to `__get` (or rejected) because it cannot see it.
///
/// Answers `true` whenever the access cannot be judged, as
/// [`call_site_reaches_method`] does.
pub(crate) fn access_site_reaches_property(
    merged: &Arc<ClassInfo>,
    property_name: &str,
    visibility: Visibility,
    current_class: Option<&ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    access_site_reaches_member(
        merged,
        property_name,
        visibility,
        false,
        false,
        current_class,
        class_loader,
    )
}

fn access_site_reaches_member(
    merged: &Arc<ClassInfo>,
    member_name: &str,
    visibility: Visibility,
    is_static: bool,
    is_method_call: bool,
    current_class: Option<&ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    let Some(restriction) = Restriction::from_visibility(visibility) else {
        return true;
    };
    if current_class.is_some_and(|c| c.kind == ClassLikeKind::Trait)
        || merged.kind == ClassLikeKind::Trait
    {
        return true;
    }
    let kind = if is_method_call {
        MemberKind::Method
    } else {
        MemberKind::Property
    };
    !matches!(
        judge_scope(
            merged,
            member_name,
            is_static,
            is_method_call,
            restriction,
            kind,
            &AccessScope::written_in(current_class),
            class_loader,
        ),
        BranchVerdict::Rejected(_)
    )
}

/// Judge a non-public member that is present on the assembled class
/// against the scopes the access is written in.
#[allow(clippy::too_many_arguments)]
fn judge_scope(
    merged: &Arc<ClassInfo>,
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    restriction: Restriction,
    kind: MemberKind,
    scope: &AccessScope<'_>,
    class_loader: &ResolvedClassLoader<'_>,
) -> BranchVerdict {
    // Every class the access counts as being written inside.  A subject
    // that names its own binding adds the class it binds to.
    let mut scopes = scope.classes();
    if scope.subject_binds_scope {
        scopes.push(merged);
    }

    // With no scope at all nothing non-public can be reached, whichever
    // class declared it — the verdict needs no provenance here.  The
    // message does: `protected` is spelled in terms of the class that
    // introduced the member, and naming the receiver instead would state
    // a rule PHP does not follow, sending a reader looking for a subclass
    // of the wrong class.  A receiver is used only when the declaration
    // cannot be traced at all.
    if scopes.is_empty() {
        let owner = declaring_class(
            merged,
            member_name,
            is_static,
            is_method_call,
            restriction,
            class_loader,
        )
        .unwrap_or_else(|| Arc::clone(merged));
        return BranchVerdict::Rejected(Rejection {
            owner,
            restriction,
            kind,
            write: None,
        });
    }

    // Anything at or below the receiver is at or below whatever declared
    // a protected member, so this settles the common inside-the-hierarchy
    // case without looking for the declaring class.
    if restriction == Restriction::Protected
        && scopes.iter().any(|scope| {
            scope.fqn() == merged.fqn() || is_subtype_of(scope, merged.fqn().as_str(), class_loader)
        })
    {
        return BranchVerdict::Permitted;
    }

    // Everything left needs to know which class wrote the declaration.
    let Some(owner) = declaring_class(
        merged,
        member_name,
        is_static,
        is_method_call,
        restriction,
        class_loader,
    ) else {
        // The provenance walk came up empty, which means something in
        // the hierarchy could not be read.  Guessing here is what
        // produced wrong answers before; stay quiet instead.
        return BranchVerdict::Permitted;
    };

    let rejection = Rejection {
        owner,
        restriction,
        kind,
        write: None,
    };
    if scopes
        .iter()
        .any(|scope| is_accessible(&rejection, scope, class_loader))
    {
        BranchVerdict::Permitted
    } else {
        BranchVerdict::Rejected(rejection)
    }
}

/// Find the class that wrote the declaration of a non-public member that
/// is present on the assembled class.
///
/// The assembled class records what a class *has*, never who declared
/// it, and the two differ more than they look: the inheritance merge
/// folds an ancestor's traits straight into the descendant, so even a
/// private member sitting on the merged class may have been written in a
/// trait used by a parent.  Every rule below is therefore about where
/// the raw declaration lives, not about which merged class carries it.
///
/// Returns `None` when the hierarchy cannot be read far enough to be
/// sure, which the caller treats as "say nothing".
fn declaring_class(
    merged: &Arc<ClassInfo>,
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    restriction: Restriction,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Arc<ClassInfo>> {
    let raw = class_loader(Fqn::new(merged.fqn().as_str()))?;

    match restriction {
        // A private member is never inherited, so the merge can only
        // have taken it from the class itself or from a trait used
        // somewhere up the chain.  The nearest level that supplies it
        // is the scope it belongs to.  A `private(set)` property is
        // inherited when it can be read, and an ancestor that declares it
        // keeps the write to itself.
        Restriction::Private => {
            if declared_member(&raw, member_name, is_static, is_method_call).is_some()
                || declares_through_own_traits(
                    &raw,
                    member_name,
                    is_static,
                    is_method_call,
                    class_loader,
                )
            {
                return Some(raw);
            }
            ancestors(&raw, class_loader)
                .map(|(_, ancestor)| ancestor)
                .find(|ancestor| {
                    declared_member(ancestor, member_name, is_static, is_method_call)
                        .is_some_and(|(visibility, _)| visibility != Visibility::Private)
                        || declares_through_own_traits(
                            ancestor,
                            member_name,
                            is_static,
                            is_method_call,
                            class_loader,
                        )
                })
        }
        // A protected member is visible to everything below the class
        // that introduced it, so the owner is the *furthest* level that
        // declares it non-privately.  A private namesake further up is
        // a different member that the nearer declaration shadows, and
        // must not be mistaken for the introducer.
        Restriction::Protected => {
            let mut owner = None;
            if declares_non_privately(&raw, member_name, is_static, is_method_call, class_loader) {
                owner = Some(Arc::clone(&raw));
            }
            for (_, ancestor) in ancestors(&raw, class_loader) {
                if declares_non_privately(
                    &ancestor,
                    member_name,
                    is_static,
                    is_method_call,
                    class_loader,
                ) {
                    owner = Some(ancestor);
                }
            }
            owner
        }
    }
}

/// Whether one level of the hierarchy supplies the member through a
/// trait it uses.
fn declares_through_own_traits(
    class: &ClassInfo,
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    class.used_traits.iter().any(|trait_name| {
        trait_declares(
            trait_name,
            member_name,
            is_static,
            is_method_call,
            class_loader,
        )
        .is_some()
    })
}

/// Whether one level of the hierarchy declares the member — itself or
/// through a trait — with something other than `private`.
fn declares_non_privately(
    class: &ClassInfo,
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    if let Some((visibility, _)) = declared_member(class, member_name, is_static, is_method_call) {
        return visibility != Visibility::Private;
    }
    class.used_traits.iter().any(|trait_name| {
        trait_declares(
            trait_name,
            member_name,
            is_static,
            is_method_call,
            class_loader,
        )
        .is_some_and(|visibility| visibility != Visibility::Private)
    })
}

/// The visibility a trait supplies the member with, following the `use`
/// clauses of the trait itself.
///
/// A trait composes other traits the same way a class does, and PHP
/// counts a member reached that way as introduced by whichever class
/// uses the outermost trait.  Stopping at the first level would leave a
/// protected member of a nested trait untraceable, and the introducer
/// would then be read off a *nearer* redeclaration — which reports an
/// access PHP allows.
///
/// Adaptations are not followed: a `use` clause that renames or
/// re-scopes what it imports leaves no trace in the trait it imports
/// from, so such a member is simply not found here — which costs a
/// report rather than inventing one.
fn trait_declares(
    trait_name: &Atom,
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Visibility> {
    let declares = |class: &ClassInfo| {
        declared_member(class, member_name, is_static, is_method_call).is_some()
    };
    let (_, declaring) = crate::inheritance::ancestry::find_declaring_trait(
        std::slice::from_ref(trait_name),
        class_loader,
        &declares,
    )?;
    declared_member(&declaring, member_name, is_static, is_method_call)
        .map(|(visibility, _)| visibility)
}

/// Find a private member on an ancestor, which the inheritance merge
/// drops and which is therefore invisible on the assembled class.
///
/// Only ancestors are walked: the receiver's own declarations and its
/// traits' are already on the merged class, adaptations applied.
fn private_ancestor_declaration(
    merged: &Arc<ClassInfo>,
    member_name: &str,
    is_static: bool,
    is_method_call: bool,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Rejection> {
    for (_, ancestor) in ancestors(merged, class_loader) {
        let Some((visibility, kind)) =
            declared_member(&ancestor, member_name, is_static, is_method_call)
        else {
            continue;
        };
        // A public or protected ancestor member would have been merged
        // into the assembled class, so finding one here means the two
        // views disagree and nothing can be concluded.
        if visibility != Visibility::Private {
            return None;
        }
        return Some(Rejection {
            owner: ancestor,
            restriction: Restriction::Private,
            kind,
            write: None,
        });
    }
    None
}

/// Whether code in the scope of `current` may see the declaration.
///
/// - `private` — only from the declaring class itself.  Privacy in PHP
///   is per class, not per object, so reaching into another instance of
///   your own class is allowed.
/// - `protected` — from the declaring class, any class descending from
///   it, or any class it descends from.  That covers sibling access: a
///   member declared on a shared parent is visible to every branch below
///   it.
///
/// Scopes are compared by FQN, so two classes that share a short name
/// across namespaces are not mistaken for each other.
fn is_accessible(
    rejection: &Rejection,
    current: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    if current.fqn() == rejection.owner.fqn() {
        return true;
    }
    // PHP lets a protected member be reached from below the class that
    // introduced it and from above it: a class may touch the protected
    // members its subclasses add.
    rejection.restriction == Restriction::Protected
        && (is_subtype_of(current, rejection.owner.fqn().as_str(), class_loader)
            || is_subtype_of(&rejection.owner, current.fqn().as_str(), class_loader))
}

/// Whether the class turns an inaccessible member into a magic-method
/// call instead of an error.
///
/// PHP consults `__get`, `__set`, or `__unset` for a property the caller
/// cannot reach, whichever the use calls for, and `__call` / `__callStatic`
/// for a method, and fails when that handler is absent.  A write that goes
/// through the property's value needs `__get`, which is what fetches it.
///
/// This is deliberately not `has_magic_method_for_access` in the
/// unknown-member module, which answers a different question — whether a
/// member that exists *nowhere* is still handled — and gates `__get`
/// behind the
/// `magic-properties` setting.  That setting is about which
/// virtual property surface to trust; it has no bearing on whether PHP
/// dispatches to `__get` for a property that demonstrably exists.
fn handles_inaccessible_access(
    class: &ClassInfo,
    is_static: bool,
    is_method_call: bool,
    usage: PropertyUse,
) -> bool {
    let has = |handler: &str| {
        class
            .methods
            .iter()
            .any(|m| m.name.eq_ignore_ascii_case(handler))
    };
    match (is_method_call, is_static) {
        (true, true) => has("__callStatic"),
        (true, false) => has("__call"),
        // A `::` access that is not a call reaches a constant or a
        // static property, neither of which any magic method covers.
        (false, true) => false,
        (false, false) => match usage {
            // Never an error, handler or not.
            PropertyUse::Isset | PropertyUse::WriteIfNull => true,
            PropertyUse::Read
            | PropertyUse::OffsetFetch
            | PropertyUse::Offset
            | PropertyUse::Reference => has("__get"),
            PropertyUse::Write | PropertyUse::CloneWith => has("__set"),
            PropertyUse::ReadWrite => has("__get") && has("__set"),
            PropertyUse::Unset => has("__unset"),
        },
    }
}

/// Word the message after the shape of the access, naming the class that
/// declares the member rather than the one the access went through —
/// that is the class whose scope the reader has to enter to fix it.
fn build_message(rejection: &Rejection, member_name: &str) -> String {
    let visibility = match rejection.restriction {
        Restriction::Private => "private",
        Restriction::Protected => "protected",
    };

    let owner = display_class_name(&rejection.owner);
    let (verb, set) = match (rejection.write, rejection.kind) {
        (Some(usage), _) => (usage.write_verb(), "(set)"),
        (None, MemberKind::Method) => ("call", ""),
        (None, _) => ("access", ""),
    };
    let scope = match rejection.restriction {
        Restriction::Protected => format!("outside {} or its subclasses", owner),
        Restriction::Private => "outside its declaring class".to_string(),
    };

    format!(
        "Cannot {} {}{} {} {} from {}",
        verb,
        visibility,
        set,
        rejection.kind.label(),
        rejection.kind.qualify(&owner, member_name),
        scope,
    )
}
