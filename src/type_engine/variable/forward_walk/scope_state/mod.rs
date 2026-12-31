mod class_unions;
mod invalidation;
mod keys;
mod locals;
mod merge;
mod object_aliases;
mod proof_map;
mod proofs;
mod references;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
mod trie;

pub(crate) use class_unions::*;
pub(crate) use invalidation::{ArrayRewrite, KeptMembers, MemberInvalidation};
pub(crate) use keys::KeyFacts;
pub(crate) use locals::Locals;
pub(crate) use merge::{resolved_types_differ, same_types};
pub(crate) use object_aliases::{ObjectAliases, is_aliasable_key};
pub(crate) use proof_map::ProofMap;
pub(crate) use proofs::*;
pub(crate) use references::{RefLinks, RefTarget};
pub(crate) use trie::AtomTrie;

use crate::atom::{Atom, AtomMap, atom, existing_atom};
use crate::php_type::PhpType;
use crate::type_engine::call_resolution::static_writes::BodyStatics;
use crate::types::ResolvedType;
use std::sync::Arc;

// ─── Core data structures ───────────────────────────────────────────────────

/// An `instanceof`-style check that a boolean variable stands for.
///
/// `$isHtml = $raw instanceof HtmlString;` records `subject = "$raw"`
/// under `$isHtml`, so a later truthy test on `$isHtml` narrows `$raw`
/// exactly as the original expression does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VarAssertion {
    /// Scope key the check narrows (`"$raw"`, `"$this->node"`, …).
    pub subject: Atom,
    /// The type checked against.
    pub class_type: PhpType,
    /// The further types the check allows, when the boolean was assigned
    /// an `||` chain over one subject
    /// (`$isNode = $n instanceof Stmt || $n instanceof Expr`).  The
    /// subject is one of `class_type` and these, not all of them.
    pub alternatives: Vec<PhpType>,
    /// The check was written negated (`$notHtml = !$raw instanceof …`).
    pub negated: bool,
    /// Exact class identity (`get_class($raw) === …`) rather than a
    /// subtype check.
    pub exact: bool,
    /// The check was `is_a($raw, Foo::class, true)` — a string
    /// alternative on the subject must survive narrowing.
    pub allow_string: bool,
}

/// The `preg_match` outcome a variable holds the result of.
///
/// `$ok = preg_match('/(\d+)/', $s, $m);` records `$m` and the shape a
/// successful match leaves in it under `$ok`, so a later test on `$ok`
/// narrows `$m` exactly as testing the call itself does. The shape is
/// stored rather than the call, because the condition that tests it is
/// somewhere else entirely and has no view of the pattern.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PregOutcome {
    /// Scope key the outcome narrows (`"$m"`).
    pub matches_var: Atom,
    /// The shape a successful match leaves in it.
    pub matched: PhpType,
    /// The call was `preg_match_all`, whose failed match is shaped
    /// differently from `preg_match`'s.
    pub matches_all: bool,
}

/// One thing invoking a closure literal does to a capture, worked out once
/// when the closure is assigned to a variable rather than re-derived from
/// its body at every call site.
///
/// `$cb = function () { $this->stop(); }; call_user_func($cb);` invalidates
/// `$this` exactly as if `$this->stop()` were written inline at the
/// `call_user_func` call, but by the time that call is walked the closure's
/// body is gone from view — only the variable that named it is left. See
/// [`ScopeState::closure_capture_effects`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ClosureCaptureEffect {
    /// Scope key the effect targets (e.g. `"$this"`, `"$counter"`).
    pub subject: Atom,
    /// Key of the call doing the invalidating, whose own proof survives.
    pub made: Option<Atom>,
    /// Whether property paths through the subject go too, not just call
    /// results.
    pub members: bool,
    /// The method called on the subject, when it is the receiver.
    pub method: Option<Atom>,
    /// The subject is a property path the closure writes, rather than an
    /// object a call in it may change.
    pub written: bool,
}

/// What invoking a closure literal a variable holds does.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ClosureEffects {
    pub captures: Vec<ClosureCaptureEffect>,
    /// The static properties its body writes and the calls it makes, which
    /// are only followed once a call runs it while one is narrowed.
    pub statics: BodyStatics,
    /// Where the closure literal starts in the file, to find it again for
    /// the calls it makes on objects.
    pub offset: u32,
}

/// A by-reference capturing closure literal a variable holds, so calling
/// the variable can run its body.  See [`ScopeState::held_closure`].
#[derive(Clone, Debug)]
pub(crate) struct HeldClosure {
    /// Where the closure literal starts in the file.
    pub offset: u32,
    /// The scope entries for the by-value captures, and the paths read
    /// through them, as they stood where the closure was written.  A
    /// by-value capture is copied at the definition, so a call made after
    /// the variable was reassigned still sees the old value.
    pub by_value: Vec<(Atom, Vec<ResolvedType>)>,
    /// The by-reference captures, which follow from `offset`.
    pub by_ref: Vec<Atom>,
    /// The by-reference captures whose name has since been bound to
    /// another value by reference (`$x = &$y`, `foreach ($a as &$x)`),
    /// each with what the closure's own slot held at that point.  Running
    /// the closure writes that slot, which the name no longer reads.
    pub detached: Vec<(Atom, Vec<ResolvedType>)>,
}

impl PartialEq for HeldClosure {
    fn eq(&self, other: &Self) -> bool {
        self.offset == other.offset
            && self.detached.len() == other.detached.len()
            && self
                .detached
                .iter()
                .zip(&other.detached)
                .all(|((a, at), (b, bt))| a == b && merge::same_types(at, bt))
            && self.by_value.len() == other.by_value.len()
            && self
                .by_value
                .iter()
                .zip(&other.by_value)
                .all(|((a, at), (b, bt))| a == b && merge::same_types(at, bt))
    }
}

/// What has to be shown about a proof's holder before the proof applies.
#[derive(Clone, Debug)]
pub(crate) enum ProofTrigger {
    /// The holder's `null` is gone.
    ///
    /// The idiom below a join usually spells this out
    /// (`if ($original !== null)`), and it is the one trigger that needs
    /// no types of its own.
    NonNull,
    /// The holder is one of these — the value the path that recorded the
    /// proof left it as.
    ///
    /// Every branch condition other than a null check proves a *type*:
    /// `count($args) > 0` proves `$args` is a `non-empty-array`, so
    /// re-testing that condition below the join is recognised by the type
    /// it re-establishes.
    Within(ProofTypes),
    /// The holder is none of these — the value the *other* path left it
    /// as.
    ///
    /// The complement of [`Self::Within`], and the only reading available
    /// when the path that proved something left the holder exactly as it
    /// found it: a value that contradicts what the other path left is
    /// proof that path did not run, and the two paths of a join are
    /// exhaustive, so this one did.  `if (!$isI && !$isJ) { return; }` is
    /// the shape that needs it — past the guard, `$isI` being `false` is
    /// the only thing that says `$isJ` held, and the path that proved
    /// `$isJ` never tested `$isI` at all.
    Outside(ProofTypes),
}

/// The types a proof names, shared between the proofs of a scope and the
/// scopes that hold them: a join records what one path left in a key once
/// for every key that tells the two paths apart.
pub(crate) type ProofTypes = Arc<[ResolvedType]>;

/// What a branch proved about one value, to be re-applied wherever its
/// holder is shown to have taken that branch.
#[derive(Clone, Debug)]
pub(crate) struct ImpliedNarrowing {
    /// What the holder has to be shown to be before the proof applies.
    pub trigger: ProofTrigger,
    /// The key the proof is about.
    pub key: Atom,
    /// The types it held on the path that proved it.
    pub types: ProofTypes,
}

/// The proofs a scope holds about values other than their own types,
/// borrowed from the scope that recorded them.
///
/// A condition is narrowed against a `ScopeState` built for the occasion
/// in [`condition_arm_narrowing`](super::condition_arm_narrowing), which
/// only knows the types of the subjects the condition names.  A boolean
/// standing for a check, a `preg_match` result, and a pair of variables
/// filled together are all proofs the condition never names outright, so
/// they have to travel with the resolution context to reach it.
#[derive(Clone, Copy)]
pub(crate) struct ScopeProofs<'a> {
    pub assertions: &'a ProofMap<Vec<VarAssertion>>,
    pub non_null_implications: &'a ProofMap<Vec<Atom>>,
    pub implied_narrowings: &'a ProofMap<Vec<ImpliedNarrowing>>,
    pub preg_outcomes: &'a ProofMap<PregOutcome>,
    /// The variables some path into this point never assigned; see
    /// [`Locals::maybe_undefined`].  Not a proof a condition reads, so
    /// [`ScopeState::adopt_proofs`] leaves it behind.
    pub maybe_undefined: &'a AtomTrie<()>,
    /// What PHP guarantees about the values only a docblock types; see
    /// [`ScopeState::native_bounds`].
    pub native_bounds: &'a AtomTrie<PhpType>,
    /// Every variable in scope, for the reads that list them
    /// (`get_defined_vars()`) rather than look one up.
    pub locals: &'a Locals,
    /// The body has no `$this`; see [`ScopeState::without_this`].
    pub without_this: bool,
    /// What a callee binds the closure being walked to; see
    /// [`ScopeState::bound_scope`].
    pub bound_scope: Option<&'a [ResolvedType]>,
}

impl ScopeProofs<'_> {
    /// Whether nothing is recorded at all, which is the common case and
    /// lets callers skip the seeding work entirely.
    pub fn is_empty(&self) -> bool {
        self.assertions.is_empty()
            && self.non_null_implications.is_empty()
            && self.implied_narrowings.is_empty()
            && self.preg_outcomes.is_empty()
    }

    /// The keys the proofs recorded under `holder` are about.
    ///
    /// Reading a proof back needs the subject's own type in scope: an
    /// `instanceof` recorded under `$isFoo` narrows `$node`, so a
    /// condition that only names `$isFoo` still has to have `$node`
    /// seeded before the narrowing has anything to act on.
    pub fn subjects_of(&self, holder: &Atom, out: &mut Vec<String>) {
        let mut push = |key: &Atom| {
            let key = key.to_string();
            if !out.contains(&key) {
                out.push(key);
            }
        };
        if let Some(checks) = self.assertions.get(holder) {
            for check in checks {
                push(&check.subject);
            }
        }
        if let Some(implied) = self.non_null_implications.get(holder) {
            for key in implied {
                push(key);
            }
        }
        if let Some(narrowed) = self.implied_narrowings.get(holder) {
            for proof in narrowed {
                push(&proof.key);
            }
        }
        if let Some(outcome) = self.preg_outcomes.get(holder) {
            push(&outcome.matches_var);
        }
    }
}

/// The type-state of all variables at a single program point.
///
/// This is the equivalent of PHPStan's `expressionTypes` map and Mago's
/// `BlockContext.locals`.  It is created once at the start of a function
/// body analysis, seeded with parameter types, and passed as `&mut` through
/// the forward walk.
#[derive(Clone, Debug)]
pub(crate) struct ScopeState {
    /// Variable name (with `$` prefix, e.g. `"$foo"`) → resolved types.
    ///
    /// This is the single source of truth for all variable types at the
    /// current program point.  Every variable that has been assigned,
    /// declared as a parameter, or bound by a foreach/catch before the
    /// current statement has an entry here.
    pub locals: Locals,

    /// Boolean variable name → the checks its value stands for.
    ///
    /// PHPStan calls these conditional expressions: the boolean carries
    /// the assertion from the expression it was assigned, so testing it
    /// narrows the original subject.
    pub assertions: ProofMap<Vec<VarAssertion>>,

    /// Scope key → the keys that proving it non-null also proves non-null.
    ///
    /// Two sources feed this.  A `?->` chain records its receivers under
    /// the key it was stored in: `$period = $agreement?->latestPeriod();`
    /// records `$agreement` under `$period`, because the chain yields
    /// `null` for a null receiver, so a guard that later rules out
    /// `$period`'s null rules out `$agreement`'s with it.  A branch join
    /// records the variables it saw flip from `null` to a value together
    /// (see [`ScopeState::merge_branch`]), which is what lets a later
    /// check on one of them recover what it implies about the others.
    ///
    /// Either way the proof is one the guard's own condition never names.
    pub non_null_implications: ProofMap<Vec<Atom>>,

    /// Scope key → the types other keys held on the path that left it
    /// holding a value.
    ///
    /// What [`Self::non_null_implications`] is to `null`, for every other
    /// narrowing a branch made.  A branch that narrows a subject and
    /// fills a variable in the same step makes the variable stand for the
    /// narrowing, so a test on the variable anywhere below is a test of
    /// whether the branch ran:
    ///
    /// ```php
    /// $original = null;
    /// if ($stmt->valueVar instanceof Variable) {
    ///     $original = new OriginalValue($stmt->valueVar->name);
    /// }
    /// // … 60 lines on …
    /// if ($original !== null) { $stmt->valueVar->name; }  // still a Variable
    /// ```
    pub implied_narrowings: ProofMap<Vec<ImpliedNarrowing>>,

    /// Variable name → the `preg_match` outcome its value is.
    ///
    /// The same idea as `assertions`, for the one check whose subject is
    /// an out-parameter rather than the tested expression itself.
    pub preg_outcomes: ProofMap<PregOutcome>,

    /// The names whose empty [`Self::locals`] entry stands for a value
    /// the engine failed to work out, rather than one that could be
    /// anything.
    ///
    /// The two are the same thing to a reader — nothing is known either
    /// way — but they are opposites at a join.  A value that could be
    /// anything is the top of the lattice and swallows what the other
    /// path proved; a value we simply could not compute is a gap in our
    /// own analysis, reported where it happened, and has no business
    /// erasing anything.  See [`ScopeState::merge_branch`].
    ///
    /// An entry that does hold a type is flagged where a check found its
    /// docblock wrong and PHP declares nothing better: the `mixed` it holds
    /// is as much of a gap.
    pub unresolved: AtomTrie<()>,

    /// Scope key → the classes this path has shown the value is *not*.
    ///
    /// The failing side of an `instanceof` is the one narrowing PHP's type
    /// language cannot spell: the else of `if ($id instanceof B)` on an
    /// `A` leaves `A` behind, because "an `A` that is not a `B`" has no
    /// notation.  So the two paths of that `if` describe values that
    /// cannot both be the one in hand, while the types they leave say they
    /// overlap.  Recording the class the check ruled out is what tells
    /// [`Self::merge_branch`] otherwise, and so lets a later re-test of
    /// the same check recover what the branch it guarded wrote.
    ///
    /// Only the join reads this, so it does not travel with
    /// [`ScopeProofs`]: below the join the exclusion holds only where both
    /// incoming paths made it, which is exactly what the join leaves
    /// behind.
    pub ruled_out: ProofMap<Vec<PhpType>>,

    /// Scope key → what PHP itself guarantees about a value whose type in
    /// [`Self::locals`] only a docblock declares (`mixed` when nothing
    /// does).
    ///
    /// PHP does not check a `@param`, `@return` or `@var` tag or an array's
    /// documented element type, so a check that contradicts one is how the code guards
    /// against the docblock being wrong, not dead code.  A check that
    /// rules out every alternative the docblock allows only proves the
    /// path unreachable when it rules out this type too.
    ///
    /// Cleared by every write to the key (see [`Self::invalidate_proofs`]),
    /// and kept through narrowing: narrowing a declared type does not make
    /// the declaration any more certain.  A check that rules values out by
    /// itself (truthiness, `=== null`, a type guard) rules them out here
    /// too, so two checks no value passes still prove a path dead.
    pub native_bounds: AtomTrie<PhpType>,

    /// The array offsets in [`Self::locals`] that hold what the array
    /// declares for its entries while nothing has shown the key is there.
    ///
    /// Reading a missing key gives `null`, which no declared entry type
    /// mentions, so a check `null` passes does not contradict such an
    /// offset however little its type leaves.  A check `null` cannot pass
    /// proves the key ([`Self::prove_offset`]), and so does a write to it.
    pub unproven_offsets: AtomTrie<()>,

    /// Variable name → what invoking the closure literal it was last
    /// assigned does to its captures, precomputed at the assignment so a
    /// later call through the variable can apply it without the closure's
    /// body in view.
    ///
    /// Cleared whenever the variable is reassigned or removed (see
    /// [`Self::invalidate_proofs`]), the same as every other proof keyed on
    /// a variable's identity.
    pub closure_captures: AtomTrie<ClosureEffects>,

    /// Variable name → the closure literal it was last assigned, for a
    /// closure that captures by reference, so calling the variable
    /// (`$write()`) can run that closure's body right there.
    ///
    /// Dropped by every write to the variable, not just an assignment: a
    /// stale entry would make a call run a closure the variable no longer
    /// holds.  Shared behind an `Arc` because scopes are cloned far more
    /// often than closures are assigned.
    pub closure_literals: AtomMap<std::sync::Arc<HeldClosure>>,

    /// What this path knows about which keys arrays hold; see
    /// [`KeyFacts`]. Boxed and `None` while there is nothing to say, which
    /// is almost always: scopes are cloned and cached by the thousand.
    pub key_facts: Option<Box<KeyFacts>>,

    /// The `=&` bindings this path made, so a write to one side reaches
    /// the other; see [`RefLink`]. `None` while there are none, which is
    /// almost always.
    pub ref_links: Option<Box<RefLinks>>,

    /// The names this path knows, or suspects, hold the same object, so a
    /// write or a call through one reaches the others; see
    /// [`ObjectAliases`]. `None` while there are none.
    pub object_aliases: Option<Box<ObjectAliases>>,

    /// No value can reach this program point.
    ///
    /// Set when a condition narrows some variable down to nothing — the
    /// implicit else of `if ($v instanceof AbstractNode)` where `$v` is
    /// already an `AbstractNode`, for instance.  Such a path contributes
    /// nothing to a join: the types it carries describe a run of the
    /// program that cannot happen, and merging them widens the result
    /// back to the pre-branch type the branch was supposed to replace.
    pub unreachable: bool,

    /// `$this` is not the instance the enclosing method runs on but the
    /// object a callee binds the closure being walked to
    /// (`Closure::call()`, `@param-closure-this`).
    ///
    /// The `$this` entry in [`Self::locals`] then names that object's
    /// class, and a call on `$this` is looked up there rather than on the
    /// class the walk is inside.
    pub rebound_this: bool,

    /// What that callee binds the closure to, whose classes are the scope
    /// its body runs in: they decide what `self` names and which private
    /// members the body sees.
    ///
    /// Unlike the `$this` entry in [`Self::locals`], no check narrows it,
    /// and a static closure written in the bound one keeps it.
    pub bound_scope: Option<Arc<[ResolvedType]>>,

    /// The body being walked has no `$this`: a static method, a static
    /// closure or arrow function, or a closure written in one of those that
    /// no callee binds.
    ///
    /// [`Self::locals`] then holds no `$this` entry, but so does a scope
    /// a walk seeded only partly, which leaves `$this` to the enclosing
    /// class.  This tells the two apart, so a member read through `$this`
    /// here has no class to be looked up on.
    pub without_this: bool,
}

/// Whether `types` leave open what the value is: one of them is a `mixed`,
/// whatever values it rules out.
pub(crate) fn describes_nothing(types: &[ResolvedType]) -> bool {
    types
        .iter()
        .any(|rt| rt.type_string.contains_mixed() || rt.type_string.is_named("non-empty-mixed"))
}

impl ScopeState {
    /// A variable resolver that answers from a snapshot of this scope.
    ///
    /// Taking a copy is what lets the resolver be handed to the RHS
    /// pipeline while the walker still holds the scope mutably:
    /// resolution cannot see, or be disturbed by, writes made after the
    /// snapshot was taken.
    pub(crate) fn snapshot_resolver(&self) -> impl Fn(&str) -> Vec<ResolvedType> + use<> {
        let locals = self.locals.clone();
        move |var_name: &str| locals.get_named(var_name).cloned().unwrap_or_default()
    }

    pub fn new() -> Self {
        Self {
            locals: Locals::default(),
            assertions: ProofMap::default(),
            non_null_implications: ProofMap::default(),
            implied_narrowings: ProofMap::default(),
            preg_outcomes: ProofMap::default(),
            unresolved: AtomTrie::default(),
            ruled_out: ProofMap::default(),
            native_bounds: AtomTrie::default(),
            unproven_offsets: AtomTrie::default(),
            closure_captures: AtomTrie::default(),
            closure_literals: AtomMap::default(),
            key_facts: None,
            ref_links: None,
            object_aliases: None,
            unreachable: false,
            rebound_this: false,
            bound_scope: None,
            without_this: false,
        }
    }

    /// What invoking the closure literal `var_name` last held does to its
    /// captures, or `&[]` when it never held one (or the closure's body has
    /// no state-changing effect worth recording).
    pub fn closure_capture_effects(&self, var_name: &str) -> &[ClosureCaptureEffect] {
        existing_atom(var_name)
            .and_then(|key| self.closure_captures.get(&key))
            .map_or(&[], |v| v.captures.as_slice())
    }

    /// What the body of the closure literal `var_name` last held does to
    /// static properties, and where that literal starts.
    pub fn closure_statics(&self, var_name: &str) -> Option<(&BodyStatics, u32)> {
        existing_atom(var_name)
            .and_then(|key| self.closure_captures.get(&key))
            .map(|v| (&v.statics, v.offset))
            .filter(|(statics, _)| !statics.is_empty())
    }

    /// Whether `var_name` holds the closure literal or arrow function it
    /// was last assigned, so what calling it does is known
    /// ([`Self::closure_capture_effects`], possibly nothing).
    pub fn holds_closure_literal(&self, var_name: &str) -> bool {
        existing_atom(var_name).is_some_and(|key| self.closure_captures.get(&key).is_some())
    }

    /// Record what invoking the closure literal just assigned to `var_name`
    /// does.  Empty effects are recorded too: they are what tells a
    /// closure known to change nothing from one the walk has not seen.
    pub fn set_closure_effects(&mut self, var_name: &str, effects: ClosureEffects) {
        self.closure_captures.insert(atom(var_name), effects);
    }

    /// The by-reference capturing closure literal `var_name` holds, if it
    /// holds one.
    pub fn held_closure(&self, var_name: &str) -> Option<std::sync::Arc<HeldClosure>> {
        self.closure_literals
            .get(&existing_atom(var_name)?)
            .cloned()
    }

    /// Record that `var_name` now holds `closure`.  Must follow the write
    /// that put it there, which drops whatever the variable held before.
    pub fn set_held_closure(&mut self, var_name: &str, closure: HeldClosure) {
        self.closure_literals
            .insert(atom(var_name), std::sync::Arc::new(closure));
    }

    /// Stop treating `var_name` as holding the closure it was assigned,
    /// for a write the scope does not otherwise see (a callee taking it by
    /// reference).
    pub fn forget_held_closure(&mut self, var_name: &str) {
        self.forget_closure_literal(&atom(var_name));
    }

    /// Record that `var_name` is about to be bound to another value by
    /// reference, so the closures it was captured into by reference keep
    /// writing the value it holds now, not the one it will read.
    pub fn detach_reference_captures(&mut self, var_name: &str) {
        if self.closure_literals.is_empty() {
            return;
        }
        let Some(key) = existing_atom(var_name) else {
            return;
        };
        let slot = self.get(var_name).to_vec();
        for held in self.closure_literals.values_mut() {
            if held.by_ref.contains(&key) && !held.detached.iter().any(|(name, _)| *name == key) {
                std::sync::Arc::make_mut(held)
                    .detached
                    .push((key, slot.clone()));
            }
        }
    }

    fn forget_closure_literal(&mut self, key: &Atom) {
        if !self.closure_literals.is_empty() {
            self.closure_literals.remove(key);
        }
    }

    /// Borrow the proofs this scope holds that are not variable types.
    pub fn proofs(&self) -> ScopeProofs<'_> {
        ScopeProofs {
            assertions: &self.assertions,
            non_null_implications: &self.non_null_implications,
            implied_narrowings: &self.implied_narrowings,
            preg_outcomes: &self.preg_outcomes,
            maybe_undefined: self.locals.maybe_undefined(),
            native_bounds: &self.native_bounds,
            locals: &self.locals,
            without_this: self.without_this,
            bound_scope: self.bound_scope.as_deref(),
        }
    }

    /// Copy another scope's proofs into this one.
    pub fn adopt_proofs(&mut self, proofs: &ScopeProofs<'_>) {
        self.assertions = proofs.assertions.clone();
        self.non_null_implications = proofs.non_null_implications.clone();
        self.implied_narrowings = proofs.implied_narrowings.clone();
        self.preg_outcomes = proofs.preg_outcomes.clone();
    }

    /// Look up a variable's types.  Returns an empty slice when the
    /// variable has not been assigned.
    pub fn get(&self, var_name: &str) -> &[ResolvedType] {
        self.locals
            .get_named(var_name)
            .map_or(&[], |v| v.as_slice())
    }

    /// Check whether a variable exists in scope (even if its type list is empty).
    pub fn contains(&self, var_name: &str) -> bool {
        self.locals.contains_named(var_name)
    }

    /// Insert or overwrite a variable's types.  An empty type list is
    /// ignored, leaving any existing entry untouched; use
    /// [`Self::set_empty`] to record existence without types.
    pub fn set(&mut self, var_name: &str, types: Vec<ResolvedType>) {
        if types.is_empty() {
            return;
        }
        let key = atom(var_name);
        self.unresolved.remove(&key);
        self.forget_closure_literal(&key);
        self.locals.insert(key, types);
        self.propagate_reference_write(key);
    }

    /// [`Self::set`] for a write of `value` to the element of `var_name` at
    /// `keys`, which a variable bound to that element takes as it is (see
    /// [`Self::propagate_element_write`]).
    pub(crate) fn set_element_written(
        &mut self,
        var_name: &str,
        types: Vec<ResolvedType>,
        keys: &[crate::type_engine::variable::array_shape_writes::ArrayWriteKey],
        value: &[ResolvedType],
    ) {
        if types.is_empty() {
            return;
        }
        let key = atom(var_name);
        self.unresolved.remove(&key);
        self.forget_closure_literal(&key);
        self.locals.insert(key, types);
        self.propagate_element_write(key, keys, value);
    }

    /// Record that a variable exists in scope with an empty type list,
    /// so passes that iterate the scope's keys (e.g. condition
    /// narrowing) can see it even though no type is known yet.
    pub fn set_empty(&mut self, var_name: &str) {
        self.locals.get_or_insert_default(atom(var_name));
    }

    /// Replace whatever was known about a variable with "no type known".
    ///
    /// Unlike [`Self::set_empty`], this overwrites an existing entry: it
    /// is what an assignment whose right-hand side resolves to nothing
    /// records, since the old value is gone whether or not the new one
    /// could be typed.
    ///
    /// The entry is flagged in [`Self::unresolved`], which is what keeps
    /// it from erasing the other paths' types at the next join.
    pub fn set_unknown(&mut self, var_name: &str) {
        let key = atom(var_name);
        self.forget_closure_literal(&key);
        self.locals.insert(key, Vec::new());
        self.unresolved.insert(key, ());
        self.propagate_reference_write(key);
    }

    /// [`Self::set`] for what a check leaves of the types `var_name` held:
    /// ruling values out of a gap (see [`Self::unresolved`]) leaves a gap,
    /// until a check says what the value is.  An array flagged for the entry
    /// it holds stays flagged.
    pub fn set_narrowed(&mut self, var_name: &str, types: Vec<ResolvedType>) {
        let gap = !self.unresolved.is_empty()
            && self.unresolved.contains_key(&atom(var_name))
            && (describes_nothing(&types) || !describes_nothing(self.get(var_name)));
        self.set(var_name, types);
        if gap {
            self.mark_unresolved(var_name);
        }
    }

    /// Flag the types `var_name` holds as a gap; see [`Self::unresolved`].
    pub fn mark_unresolved(&mut self, var_name: &str) {
        let key = atom(var_name);
        if self.locals.contains_key(&key) {
            self.unresolved.insert(key, ());
        }
    }

    /// Replace whatever was known about a variable with "could be
    /// anything".
    ///
    /// The counterpart to [`Self::set_unknown`], for a narrowing that
    /// landed on a class the loader cannot supply
    /// (`assert($n instanceof SomeUnindexedClass)`).  The constraint the
    /// program states is real and it does bound the value; we just have
    /// nothing in scope that spells it out.  That is the top of the
    /// lattice, so it absorbs at a join instead of standing aside the
    /// way an unresolved entry does.
    pub fn set_untyped(&mut self, var_name: &str) {
        let key = atom(var_name);
        self.forget_closure_literal(&key);
        self.locals.insert(key, Vec::new());
        self.unresolved.remove(&key);
        self.propagate_reference_write(key);
    }

    /// Insert a variable's types from parameter seeding.
    pub fn seed(&mut self, var_name: &str, types: Vec<ResolvedType>) {
        if types.is_empty() {
            return;
        }
        let key = atom(var_name);
        self.unresolved.remove(&key);
        self.forget_closure_literal(&key);
        self.locals.insert(key, types);
    }

    /// What PHP guarantees about `var_name` when its type is one only a
    /// docblock declares; see [`Self::native_bounds`].
    pub fn native_bound(&self, var_name: &str) -> Option<&PhpType> {
        if self.native_bounds.is_empty() {
            return None;
        }
        self.native_bounds.get(&atom(var_name))
    }

    /// Record that `var_name`'s type is declared only by a docblock, and
    /// that PHP guarantees no more about it than `native`.
    pub fn set_native_bound(&mut self, var_name: &str, native: PhpType) {
        let key = atom(var_name);
        // The same bound again would only cost this scope the nodes it
        // shares with the ones it was cloned from.
        if self.native_bounds.get(&key) != Some(&native) {
            self.native_bounds.insert(key, native);
        }
    }

    /// Record what PHP guarantees about the value just written to
    /// `var_name`, or that its type is certain, dropping what was recorded
    /// about the value it held before.
    pub fn replace_native_bound(&mut self, var_name: &str, native: Option<PhpType>) {
        match native {
            Some(native) => self.set_native_bound(var_name, native),
            None if !self.native_bounds.is_empty() => {
                self.native_bounds.remove(&atom(var_name));
            }
            None => {}
        }
    }

    /// Carry over what `from` knows PHP guarantees about `var_name`, whose
    /// type was just copied from there.
    pub fn copy_native_bound(&mut self, var_name: &str, from: &ScopeState) {
        self.replace_native_bound(var_name, from.native_bound(var_name).cloned());
    }

    /// Record that `key` is an array offset nothing has shown is there; see
    /// [`Self::unproven_offsets`].
    pub fn note_unproven_offset(&mut self, key: &str) {
        self.unproven_offsets.insert(atom(key), ());
    }

    /// Record that a check `null` cannot pass held for `key`, so an offset
    /// it names is there.
    pub fn prove_offset(&mut self, key: &str) {
        if !self.unproven_offsets.is_empty() {
            self.unproven_offsets.remove(&atom(key));
        }
    }

    /// Give `var_name` the types a docblock declares for it that PHP does
    /// not check: a `@var` tag, or the documented element type of what a
    /// `foreach` iterates.
    pub fn set_documented(&mut self, var_name: &str, types: Vec<ResolvedType>) {
        self.note_documented(var_name, &types);
        self.set(var_name, types);
    }

    /// Record that `types`, about to be written to `var_name`, are ones
    /// only a docblock declares, so PHP guarantees nothing about the value.
    /// `mixed` already says as much.
    pub fn note_documented(&mut self, var_name: &str, types: &[ResolvedType]) {
        if types.iter().any(|rt| !rt.type_string.is_mixed()) {
            self.set_native_bound(var_name, PhpType::mixed());
        }
    }

    /// Keep only the member paths, offsets and calls `keep` accepts, so that
    /// the next read of any other takes its type afresh.
    pub fn retain_compound_keys(&mut self, keep: impl FnMut(&Atom) -> bool) {
        for key in self.locals.retain_compound(keep) {
            self.forget_how_certain(&key);
        }
    }

    /// Forget the type of the member path or offset `key`, so that the next
    /// read takes it afresh.
    pub fn forget_compound_key(&mut self, key: &Atom) {
        self.locals.remove(key);
        self.forget_how_certain(key);
    }

    /// Drop what is recorded about how certain the type of `key` is, once
    /// the type itself is gone.  Left behind, it would tell two scopes apart
    /// that say the same thing about every value.
    fn forget_how_certain(&mut self, key: &Atom) {
        if !self.native_bounds.is_empty() {
            self.native_bounds.remove(key);
        }
        if !self.unproven_offsets.is_empty() {
            self.unproven_offsets.remove(key);
        }
    }

    /// Remove a variable (e.g. after `unset($x)`).
    pub fn remove(&mut self, var_name: &str) {
        let key = atom(var_name);
        self.locals.remove(&key);
        self.unresolved.remove(&key);
        self.closure_captures.remove(&key);
        self.invalidate_proofs(var_name);
        self.unbind_reference(&key);
        self.unbind_paths_through(var_name);
    }

    /// Record that a check on this path ruled `excluded` out for
    /// `var_name`.
    ///
    /// See [`Self::ruled_out`] for why the exclusion has to be written
    /// down rather than left to the narrowed type to carry.
    pub fn record_exclusion(&mut self, var_name: &str, excluded: &PhpType) {
        self.ruled_out
            .push_unique(atom(var_name), excluded.clone(), |a, b| a == b);
    }

    /// Record that proving `holder` non-null proves each of `implied`
    /// non-null too.
    pub fn record_non_null_implication(&mut self, holder: &str, implied: Vec<Atom>) {
        if implied.is_empty() {
            return;
        }
        self.non_null_implications.insert(atom(holder), implied);
    }
}
