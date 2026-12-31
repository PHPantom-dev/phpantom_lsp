use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::Arc;

use super::proofs::{
    implied_narrowings_within, join_implied_narrowings, join_non_null_implications, join_ruled_out,
    same_implied_narrowings,
};
use super::*;
use crate::php_type::ShapeEntry;
use crate::type_engine::variable::forward_walk::{UsedVariables, is_synthetic_key};

impl ScopeState {
    /// Whether two scopes say the same thing about every name they hold.
    ///
    /// A cheap stand-in for a full structural comparison: the two sides of
    /// the check that matters are clones of one another, so a shared
    /// `class_info` compares by pointer and never walks a class.
    fn describes_same_state_as(&self, other: &ScopeState) -> bool {
        self.agrees_with(other, same_types, false)
    }

    /// [`Self::describes_same_state_as`], with `same` deciding whether two
    /// entries of [`Self::locals`] agree.  With `within`, the proofs need
    /// not be the same as long as every one `other` holds is true of `self`
    /// too (see [`implied_narrowings_within`]), and `same` decides whether
    /// the types they are about agree.
    fn agrees_with(
        &self,
        other: &ScopeState,
        same: fn(&[ResolvedType], &[ResolvedType]) -> bool,
        within: bool,
    ) -> bool {
        if self.locals.len() != other.locals.len()
            || self.locals.maybe_undefined() != other.locals.maybe_undefined()
            || self.unresolved != other.unresolved
            || self.native_bounds != other.native_bounds
            || self.unproven_offsets != other.unproven_offsets
            || self.assertions != other.assertions
            || self.non_null_implications != other.non_null_implications
            || self.preg_outcomes != other.preg_outcomes
            || self.closure_captures != other.closure_captures
            || self.closure_literals != other.closure_literals
            || self.key_facts != other.key_facts
            || self.ref_links != other.ref_links
            || self.object_aliases != other.object_aliases
        {
            return false;
        }
        self.locals
            .diff(&other.locals, |_, mine, theirs| match (mine, theirs) {
                (Some(mine), Some(theirs)) if same(mine, theirs) => ControlFlow::Continue(()),
                _ => ControlFlow::Break(()),
            })
            .is_continue()
            && if within {
                implied_narrowings_within(self, other, same)
            } else {
                same_implied_narrowings(&self.implied_narrowings, &other.implied_narrowings)
            }
    }

    /// Whether a walk starting from `self` would come out exactly as one
    /// starting from `other` did.
    ///
    /// Unlike [`Self::describes_same_state_as`], everything a walk reads
    /// counts, the exclusions and reachability included.  A class rebuilt
    /// with the same members counts as the same class: a walk resolves the
    /// classes it assigns afresh, so comparing by pointer alone would
    /// rarely find two walks' entries equal.
    pub(crate) fn walks_the_same_as(&self, other: &ScopeState) -> bool {
        self.unreachable == other.unreachable
            && self.rebound_this == other.rebound_this
            && self.without_this == other.without_this
            && self.ruled_out == other.ruled_out
            && self.agrees_with(other, same_resolved_types, false)
    }

    /// Whether a walk starting from `self` can find nothing a walk starting
    /// from `other` did not: [`Self::walks_the_same_as`], except that a
    /// local may hold fewer integers or strings than it held in `other`.
    ///
    /// A loop entry widened on one pass comes back from the next spelled
    /// differently (`10|int<100, max>` after `int<10, max>`) without holding
    /// anything new, and the walks would never compare equal.
    pub(crate) fn walks_within(&self, other: &ScopeState) -> bool {
        self.unreachable == other.unreachable
            && self.rebound_this == other.rebound_this
            && self.without_this == other.without_this
            && self.ruled_out == other.ruled_out
            && self.agrees_with(other, covered_resolved_types, true)
    }

    /// Whether a local `used` accepts holds what it held in `before` inside
    /// an array, where `may_nest` says the loop can put it there, or a type
    /// that contains itself, which it did not hold then.
    pub(crate) fn nests_values_of(
        &self,
        before: &ScopeState,
        may_nest: impl Fn(&Atom) -> bool,
        used: impl Fn(&Atom) -> bool,
    ) -> bool {
        before
            .locals
            .diff(&self.locals, |key, before, now| {
                let mut types = now.into_iter().flatten();
                let held = before.map(|types| ResolvedType::types_joined(types));
                let nests = |ty: &PhpType| match &held {
                    Some(held) if may_nest(key) => ty.nests_value_of(held),
                    _ => ty.contains_recursion(),
                };
                if types.any(|rt| nests(&rt.type_string)) && used(key) {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
            .is_break()
    }

    /// Whether every state `self` describes is one `other` does too, so
    /// that a loop entered from `other` passes through everything it does
    /// when entered from `self`.  What a variable the loop does not `use`
    /// holds makes no difference to it.
    ///
    /// Stricter than it has to be: most of what is not a type has to be the
    /// same in both.
    pub(crate) fn starts_within(&self, other: &ScopeState, uses: &UsedVariables) -> bool {
        if self.unreachable != other.unreachable
            || self.rebound_this != other.rebound_this
            || self.without_this != other.without_this
            || self.ruled_out != other.ruled_out
            || self.unresolved != other.unresolved
            || !bounds_within(&self.native_bounds, &other.native_bounds)
            || self.unproven_offsets != other.unproven_offsets
            || self.assertions != other.assertions
            || self.non_null_implications != other.non_null_implications
            || self.preg_outcomes != other.preg_outcomes
            || self.closure_captures != other.closure_captures
            || self.closure_literals != other.closure_literals
            || !facts_within(self.key_facts.as_deref(), other.key_facts.as_deref())
            || self.ref_links != other.ref_links
            || self.object_aliases != other.object_aliases
        {
            return false;
        }
        let unused = |key: &Atom| !self.may_use(uses, key);
        let may_be_missing = other.locals.maybe_undefined();
        self.locals
            .diff(&other.locals, |key, before, now| {
                let grew = match (before, now) {
                    // What the loop makes of a literal can spell it out in
                    // turn (`$rows["row $i"]`), and stays one key of its own
                    // once the value could be any.
                    (Some(before), Some(now)) if spells_out_values(before) => {
                        same_resolved_types(before, now)
                    }
                    (Some(before), Some(now)) => grew_into(before, now),
                    // A variable the loop could not read before.
                    (None, Some(_)) => may_be_missing.contains_key(key),
                    // A path is read afresh where nothing is known about it.
                    (Some(_), None) => is_synthetic_key(key),
                    (None, None) => true,
                };
                if grew || unused(key) {
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                }
            })
            .is_continue()
            && self
                .locals
                .maybe_undefined()
                .keys()
                .all(|key| may_be_missing.contains_key(key) || unused(key))
            && implied_narrowings_within(self, other, grew_into)
    }

    /// Whether code that uses the variables `uses` may read or write `key`
    /// when it runs from here.  A write through a reference, an alias or a
    /// closure reaches a variable the code does not name.
    pub(crate) fn may_use(&self, uses: &UsedVariables, key: &Atom) -> bool {
        self.ref_links.is_some()
            || self.object_aliases.is_some()
            || !self.closure_captures.is_empty()
            || !self.closure_literals.is_empty()
            || uses.may_use(key)
    }

    /// The keys whose entries the two scopes do not share: written on
    /// one path and not the other, written separately on both, or
    /// flagged [`unresolved`](Self::unresolved) on only one side.  A key
    /// outside this list holds the same entry on both paths, which a join
    /// leaves exactly as it is.
    fn differing_keys(&self, other: &ScopeState) -> Vec<Atom> {
        let mut keys = Vec::new();
        let _ = self.locals.diff::<()>(&other.locals, |key, _, _| {
            keys.push(*key);
            ControlFlow::Continue(())
        });
        let mut flagged = Vec::new();
        let _ = self
            .unresolved
            .diff::<()>(&other.unresolved, |key, mine, theirs| {
                if mine.is_some() != theirs.is_some() {
                    flagged.push(*key);
                }
                ControlFlow::Continue(())
            });
        if !flagged.is_empty() {
            let seen: crate::atom::AtomSet = keys.iter().copied().collect();
            keys.extend(flagged.into_iter().filter(|key| !seen.contains(key)));
        }
        keys
    }

    /// Merge another scope into `self`.
    ///
    /// For each variable:
    /// - Present in both, both typed: union the type sets (variable was
    ///   assigned in both branches).
    /// - Present in both, either side untyped: untyped, because an entry
    ///   with no types stands for a value that exists and could be
    ///   anything.  Unknown is the *top* of the type lattice, not the
    ///   bottom, so joining it with a type yields unknown again — this is
    ///   what stops a branch-local proof about an untyped subject
    ///   (`if ($version instanceof Foo)` on a `stdClass` property) from
    ///   escaping the join.
    /// - Present in both, one side [`unresolved`](Self::unresolved): the
    ///   other side's types, because that path did not *observe* a value
    ///   that could be anything, it failed to work one out.  The failure
    ///   is reported where it happened, and the join has no more reason
    ///   to spread it than an unreachable path has to contribute types.
    /// - Present in only one: keep it with the existing types (variable
    ///   was assigned in only one branch — it *might* have those types),
    ///   and mark it [maybe undefined](Locals::maybe_undefined).
    ///
    /// After merging, subsumed entries are removed.  When one entry's
    /// type is a subset of another (e.g. `string|null` ⊆
    /// `int|string|null`, or `Foo` ⊆ `mixed`), the subset entry is
    /// dropped because the superset already covers it.  Without this,
    /// narrowed types from non-exiting if-branches leak into the
    /// post-merge scope and pollute subsequent narrowing operations.
    ///
    /// An unreachable scope is the identity of the join: it describes a
    /// run that cannot happen, so it neither contributes types nor
    /// swallows the other side's.
    pub fn merge_branch(&mut self, other: &ScopeState) {
        if other.unreachable {
            return;
        }
        if self.unreachable {
            self.clone_from(other);
            return;
        }
        self.join_native_bounds(other);
        self.join_unproven_offsets(other);
        // Two paths that agree on everything join to what they already
        // say.  This is the common shape for a loop or `switch` exit
        // edge — the trailing `break;` of an arm leaves with exactly the
        // state the arm ends with — and skipping the union keeps a
        // token-dispatch `switch` with fifty arms from re-unioning the
        // whole scope once per arm.
        if self.describes_same_state_as(other) {
            // The exclusions are still joined: two paths can leave the
            // same types behind while only one of them ruled a class out,
            // and keeping that one's word for it would let a later join
            // read a proof off a check the other path never made.  They
            // are deliberately not part of `describes_same_state_as`,
            // because re-running the union over identical locals is not a
            // no-op — `mixed` absorbs its siblings there — and a scope
            // that says the same thing must come out saying it.
            self.ruled_out = join_ruled_out(self, other);
            return;
        }

        // A boolean only still stands for a check if every incoming path
        // agrees on it.  A check one branch established (or reassigned
        // out from under) says nothing about the joined program point.
        for key in disagreeing(&self.assertions, &other.assertions) {
            self.assertions.remove(&key);
        }

        // Which non-null proofs the join keeps, and which ones it learns
        // from the two paths disagreeing.  Computed before the locals are
        // unioned below, because both answers read the per-path types.
        let differing = self.differing_keys(other);
        let implications = join_non_null_implications(self, other, &differing);
        let narrowings = join_implied_narrowings(self, other, &differing);
        let exclusions = join_ruled_out(self, other);
        let maybe_undefined = self
            .locals
            .joined_maybe_undefined(&other.locals, &differing);

        // Likewise for a stored match outcome: a path that never ran the
        // call, or reassigned either half of it, leaves the boolean
        // standing for nothing at the joined point.
        for key in disagreeing(&self.preg_outcomes, &other.preg_outcomes) {
            self.preg_outcomes.remove(&key);
        }

        // Likewise: a variable only counts as still naming the closure it
        // was assigned when every incoming path assigned it the same one.
        for key in disagreeing(&self.closure_captures, &other.closure_captures) {
            self.closure_captures.remove(&key);
        }
        if !self.closure_literals.is_empty() {
            self.closure_literals
                .retain(|name, held| other.closure_literals.get(name) == Some(held));
        }

        // A key fact holds past the join only where every path left it
        // standing.
        if let Some(facts) = self.key_facts.as_mut() {
            match other.key_facts.as_deref() {
                Some(theirs) => {
                    facts
                        .existing_keys
                        .retain(|fact| theirs.existing_keys.contains(fact));
                    facts
                        .key_set_aliases
                        .retain(|alias| theirs.key_set_aliases.contains(alias));
                    facts
                        .built_entries
                        .retain(|entry| theirs.built_entries.contains(entry));
                    if facts.is_empty() {
                        self.key_facts = None;
                    }
                }
                None => self.key_facts = None,
            }
        }

        self.join_reference_links(other);
        self.join_object_aliases(other);

        for name in &differing {
            if let Some(other_types) = other.locals.get(name) {
                self.merge_local(name, other_types, other);
            }
        }

        self.locals.set_maybe_undefined(maybe_undefined);
        self.non_null_implications = implications;
        self.implied_narrowings = narrowings;
        self.ruled_out = exclusions;
    }

    /// Join the two paths' [`unproven_offsets`](Self::unproven_offsets): a
    /// key either path has not shown is there may be missing past the join.
    fn join_unproven_offsets(&mut self, other: &ScopeState) {
        if other.unproven_offsets.is_empty() {
            return;
        }
        let mut added: Vec<Atom> = Vec::new();
        let _ = self
            .unproven_offsets
            .diff::<()>(&other.unproven_offsets, |key, mine, _| {
                if mine.is_none() {
                    added.push(*key);
                }
                ControlFlow::Continue(())
            });
        for key in added {
            self.unproven_offsets.insert(key, ());
        }
    }

    /// Join the two paths' [`native_bounds`](Self::native_bounds), before
    /// either path's locals are merged.
    ///
    /// A value only one path took from a docblock is still unchecked past
    /// the join, and PHP guarantees no more about it than what the other
    /// path holds or that path's bound allows.
    fn join_native_bounds(&mut self, other: &ScopeState) {
        if self.native_bounds.is_empty() && other.native_bounds.is_empty() {
            return;
        }
        // Nothing widens a bound that allows everything, unlike one a check
        // has ruled some values out of.
        let is_top = |bound: &PhpType| bound.is_mixed() && bound.subtracted_part().is_none();
        let widened = |bound: &PhpType, types: Option<&Vec<ResolvedType>>| match types {
            Some(types) if !types.is_empty() && !is_top(bound) => {
                let mut members = Vec::with_capacity(types.len() + 1);
                members.push(bound.clone());
                members.extend(types.iter().map(|rt| rt.type_string.clone()));
                PhpType::union(members).simplified()
            }
            _ => bound.clone(),
        };
        let mut joined: Vec<(Atom, PhpType)> = Vec::new();
        let _ = self
            .native_bounds
            .diff::<()>(&other.native_bounds, |key, mine, theirs| {
                let bound = match (mine, theirs) {
                    (Some(mine), Some(theirs)) if mine == theirs => {
                        return ControlFlow::Continue(());
                    }
                    // Writing back a bound that is already there would
                    // cost the two tries the nodes they share.
                    (Some(mine), _) if is_top(mine) => return ControlFlow::Continue(()),
                    (Some(_), Some(theirs)) if is_top(theirs) => theirs.clone(),
                    (Some(mine), Some(theirs)) => {
                        PhpType::union(vec![mine.clone(), theirs.clone()]).simplified()
                    }
                    (Some(mine), None) => widened(mine, other.locals.get(key)),
                    (None, Some(theirs)) => widened(theirs, self.locals.get(key)),
                    (None, None) => return ControlFlow::Continue(()),
                };
                joined.push((*key, bound));
                ControlFlow::Continue(())
            });
        for (key, bound) in joined {
            self.native_bounds.insert(key, bound);
        }
    }

    /// [`Self::merge_branch`], then forget every member path, offset or
    /// call key only one of the two scopes holds.
    ///
    /// A variable only one path assigned is a value the other path lacks,
    /// but such a key is not: the other path holds whatever reading it
    /// afresh gives (`$a['k']` from `$a`, `$this->p` from its declaration),
    /// so the join reads it that way too rather than taking one path's word
    /// for it. A key the scope before a loop held and the loop body wrote
    /// through (or one the body narrowed or wrote that was not there
    /// before) is the case that matters: kept from one side, the next pass
    /// of the body would start from a value only that side had.
    pub(crate) fn merge_branch_rereading_one_sided_keys(&mut self, other: &ScopeState) {
        if self.unreachable || other.unreachable {
            self.merge_branch(other);
            return;
        }
        let one_sided: Vec<Atom> = self
            .locals
            .compound_keys()
            .filter(|key| !other.locals.contains_key(key))
            .chain(
                other
                    .locals
                    .compound_keys()
                    .filter(|key| !self.locals.contains_key(key)),
            )
            .filter(|key| is_synthetic_key(key))
            .copied()
            .collect();
        self.merge_branch(other);
        for key in &one_sided {
            // A call is made again on the next pass, so what a branch
            // paired with its last result (`$c` is 1 where `isFinished()`
            // was true) says nothing about the next one.
            if crate::type_engine::type_ops::condition_facts::is_call_key(key) {
                self.remove(key.as_str());
            } else {
                self.forget_compound_key(key);
            }
        }
    }

    /// Join every scope in `scopes`, as folding
    /// [`merge_branch`](Self::merge_branch) over them left to right would,
    /// or `None` when there are none.
    ///
    /// Neighbours are joined pairwise, then the results pairwise again, so
    /// that the alternatives stay in the order the paths came in.  Folding
    /// one path at a time into an accumulator instead would rebuild the
    /// accumulator's growing types at every step: a `switch` that assigns a
    /// different literal in each of thousands of cases costs the square of
    /// its length that way, and only a logarithmic factor more than its
    /// length this way.
    pub fn join_all(mut scopes: Vec<ScopeState>) -> Option<ScopeState> {
        while scopes.len() > 1 {
            let mut joined = Vec::with_capacity(scopes.len().div_ceil(2));
            let mut paths = scopes.into_iter();
            while let Some(mut left) = paths.next() {
                if let Some(right) = paths.next() {
                    left.merge_branch(&right);
                }
                joined.push(left);
            }
            scopes = joined;
        }
        scopes.pop()
    }

    /// Join `other`'s entry for one local into `self`, as one step of
    /// [`merge_branch`](Self::merge_branch).
    fn merge_local(&mut self, name: &Atom, other_types: &[ResolvedType], other: &ScopeState) {
        // A path that failed to resolve the value says nothing about
        // it, so it leaves what this side carries alone.  Only a name
        // this side has never seen picks the failure up, so that a
        // later join still knows the entry stands for a gap rather
        // than for a value that could be anything.
        let self_lost = self.unresolved.contains_key(name) && self.locals.contains_key(name);
        let other_lost = other.unresolved.contains_key(name);
        if other_lost && !(self_lost && !other_types.is_empty()) {
            if !self.locals.contains_key(name) {
                self.locals.insert(*name, other_types.to_vec());
                self.unresolved.insert(*name, ());
            }
            return;
        }

        // The same, the other way round: whatever this side lost, the
        // other path's answer stands for.  An `other_types` that is
        // empty here is a value that could be anything, which is the
        // top of the lattice and so the answer either way.
        // Two paths that both hold a gap's types join them, and the result
        // is a gap still.
        if self_lost {
            if !other_lost {
                self.unresolved.remove(name);
                self.locals.insert(*name, Vec::new());
            }
        } else if let Some(existing) = self.locals.get(name)
            && (existing.is_empty() || other_types.is_empty())
        {
            // An entry both paths carry but at least one of them has
            // no type for is unknown at the join.  Only a name the
            // other path never bound at all is adopted wholesale:
            // that is a branch-local assignment, which the walker
            // reports as a possible type rather than dropping.
            self.locals.insert(*name, Vec::new());
            return;
        }

        // Whether the two paths already say the same thing about this
        // key, which decides how far the subsumption pass below may
        // go.
        let agreed = self
            .locals
            .get(name)
            .is_some_and(|existing| same_type_strings(existing, other_types));

        let entry = self.locals.get_or_insert_default(*name);

        // `Foo|array` is one entry, whose array the joins below cannot
        // reach: they take entries that are nothing but arrays. Where both
        // paths hold an array, each gets an entry of its own, or every join
        // would leave both spellings of the whole union behind.
        let mut other_types = std::borrow::Cow::Borrowed(other_types);
        if !agreed
            && (ResolvedType::any_array_beside_other(entry)
                || ResolvedType::any_array_beside_other(&other_types))
            && ResolvedType::any_array(entry)
            && ResolvedType::any_array(&other_types)
        {
            ResolvedType::split_arrays_apart(entry);
            ResolvedType::split_arrays_apart(other_types.to_mut());
        }

        // Merge other_types into entry.  When an incoming entry
        // shares a class name with an existing entry but has a
        // broader type_string (e.g. `?A` vs `A`), widen the
        // existing entry's type_string instead of discarding
        // the incoming one.  This prevents post-loop merges from
        // losing nullable information.
        for rt in other_types.iter() {
            let mut merged_into_existing = false;
            // Set when an existing entry names the same class but
            // neither spelling covers the other, so the incoming
            // type has to be kept beside it rather than folded in.
            let mut keep_beside_same_class = false;
            if let Some(ref rt_cls) = rt.class_info {
                for existing in entry.iter_mut() {
                    if let Some(ref ex_cls) = existing.class_info
                        && ex_cls.fqn() == rt_cls.fqn()
                    {
                        // Same class.  If the incoming type is
                        // broader, adopt it.  If neither spelling
                        // covers the other (`?A` against the `A&B`
                        // an `instanceof` proved on the other path),
                        // there is nothing to fold into: keep
                        // looking, and let the incoming type be
                        // added as its own alternative below rather
                        // than be swallowed by whichever path the
                        // join happened to start from.
                        if existing.type_string != rt.type_string {
                            if existing.type_string.is_subset_of(&rt.type_string) {
                                existing.type_string = rt.type_string.clone();
                            } else if !rt.type_string.is_subset_of(&existing.type_string) {
                                keep_beside_same_class = true;
                                continue;
                            }
                        }
                        // A virtual member that only one branch's
                        // class_info carries (e.g. a member injected by
                        // `property_exists` / `method_exists` narrowing
                        // inside a guarded branch) must not survive the
                        // merge: the member is only proven where the
                        // guard held.  Drop any virtual member missing
                        // from the incoming branch.
                        drop_branch_local_virtual_members(existing, rt);
                        // A factory is only known to build one model
                        // (or a collection) at the join when every
                        // incoming path built the same thing.
                        existing.factory_count = existing.factory_count.join(rt.factory_count);
                        merged_into_existing = true;
                        break;
                    }
                }
            }
            if merged_into_existing {
                continue;
            }
            if keep_beside_same_class {
                // `push_unique` keys on the class name alone, so it
                // would drop this as a duplicate of the entry the
                // fold above just declined.  The subsumption pass
                // below is what decides which spelling survives.
                entry.push(rt.clone());
            } else {
                ResolvedType::push_unique(entry, rt.clone());
            }
        }

        // The shapes the two paths hold join the way PHPStan joins them,
        // which keeps a tagged union apart. A variable written key by key
        // across hundreds of conditionals still folds into one shape, since
        // each write leaves a shape holding one key more than the path that
        // skipped it.
        ResolvedType::join_shape_entries(entry);

        // Two generic arrays join into one: a loop that writes a different
        // value on each path would otherwise leave one alternative per
        // path, growing at every join.
        ResolvedType::join_generic_array_entries(entry);

        // Scalar literals are exact within each branch, but a broader
        // sibling branch already covers them after control-flow rejoins.
        // Preserve class-backed alternatives (and their completion
        // metadata) while collapsing only redundant non-class values.
        ResolvedType::widen_truthy_mixed_entries(entry);
        *entry = ResolvedType::collapse_redundant_runtime_literals(std::mem::take(entry));
        ResolvedType::join_complete_enum_entries(entry);
        ResolvedType::join_emptied_arrays(entry);

        // Remove entries whose type is subsumed by a broader entry
        // (e.g. `string|null` ⊆ `int|string|null`). `mixed_absorbs_siblings:
        // true` — unlike a ternary's arms, a non-exiting `if`'s
        // narrowing must not survive past the merge: `if ($mixed
        // instanceof Foo) { … }` with no `else` must leave plain
        // `mixed` behind, not `Foo|mixed`.
        //
        // That is a decision about what the *join* brought together,
        // so it is off for a key both paths already agreed about.
        // There the `mixed` and the class beside it are one value the
        // scope has been carrying all along — `$a = f() ?? $arg;` on a
        // `mixed`-returning `f()` — and absorbing the class would turn
        // a receiver every member lookup resolves through into one
        // that resolves to nothing, without any branch having narrowed
        // anything.
        ResolvedType::drop_subsumed_entries(entry, !agreed);
    }
}

/// The entries of `mine` that `theirs` does not hold the same value for: a
/// proof only holds past a join when every incoming path carries it.
fn disagreeing<V: PartialEq>(mine: &AtomTrie<V>, theirs: &AtomTrie<V>) -> Vec<Atom> {
    let mut gone = Vec::new();
    if mine.is_empty() {
        return gone;
    }
    let _ = mine.diff::<()>(theirs, |key, kept, other| {
        if kept.is_some() && kept != other {
            gone.push(*key);
        }
        ControlFlow::Continue(())
    });
    gone
}

/// Whether two type lists say the same thing, comparing a shared
/// `class_info` by pointer rather than walking the class.
///
/// This is what tells whether a narrowing pass changed a variable's
/// resolved type.  Both halves of a `ResolvedType` matter there: the type
/// string carries most narrowings, but a member-existence guard
/// (`property_exists($x, 'p')`) leaves it untouched and only swaps in a
/// `ClassInfo` carrying the proven member, and every narrowing that
/// rebuilds a `ClassInfo` yields a fresh allocation.
///
/// This is deliberately stricter than [`resolved_types_differ`], which
/// compares classes by FQN: that one drives loop fix-point iteration, where
/// treating a re-allocated but equal `ClassInfo` as a change would stop it
/// converging.
pub(crate) fn same_types(a: &[ResolvedType], b: &[ResolvedType]) -> bool {
    std::ptr::eq(a, b)
        || a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| {
                x.type_string == y.type_string
                    && match (&x.class_info, &y.class_info) {
                        (Some(p), Some(q)) => Arc::ptr_eq(p, q),
                        (None, None) => true,
                        _ => false,
                    }
            })
}

/// Compare two `ResolvedType` slices by their observable identity
/// (type string + class FQN).  `ResolvedType` intentionally does not
/// implement `PartialEq` because `ClassInfo` is a large struct where
/// field-by-field equality is too expensive and semantically wrong.
/// This lightweight comparison detects when narrowing changed the
/// resolved type (e.g. replaced `BaseCatalogFeature` with `self`).
pub(crate) fn resolved_types_differ(a: &[ResolvedType], b: &[ResolvedType]) -> bool {
    if a.len() != b.len() {
        return true;
    }
    for (ra, rb) in a.iter().zip(b.iter()) {
        if ra.type_string != rb.type_string {
            return true;
        }
        match (&ra.class_info, &rb.class_info) {
            (Some(ca), Some(cb)) => {
                if ca.fqn() != cb.fqn() {
                    return true;
                }
            }
            (None, None) => {}
            _ => return true,
        }
    }
    false
}

/// Whether two type lists say the same thing, comparing two separately
/// built `class_info`s by what they declare.
fn same_resolved_types(a: &[ResolvedType], b: &[ResolvedType]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.type_string == y.type_string
                && x.factory_count == y.factory_count
                && match (&x.class_info, &y.class_info) {
                    (Some(p), Some(q)) => Arc::ptr_eq(p, q) || p.signature_eq(q),
                    (None, None) => true,
                    _ => false,
                }
        })
}

/// Whether PHP guarantees at least as much about each value under the
/// [`native_bounds`](ScopeState::native_bounds) `before` as under `now`. A
/// value without one is what its type says.
fn bounds_within(before: &AtomTrie<PhpType>, now: &AtomTrie<PhpType>) -> bool {
    before
        .diff(now, |_, before, now| match (before, now) {
            (Some(before), Some(now)) if before == now || before.is_subtype_of(now) => {
                ControlFlow::Continue(())
            }
            (None, _) => ControlFlow::Continue(()),
            _ => ControlFlow::Break(()),
        })
        .is_continue()
}

/// Whether everything `now` knows about which keys arrays hold was known
/// `before` too.
fn facts_within(before: Option<&KeyFacts>, now: Option<&KeyFacts>) -> bool {
    let Some(now) = now else { return true };
    let Some(before) = before else {
        return now.is_empty();
    };
    now.existing_keys
        .iter()
        .all(|fact| before.existing_keys.contains(fact))
        && now
            .key_set_aliases
            .iter()
            .all(|alias| before.key_set_aliases.contains(alias))
        && now
            .built_entries
            .iter()
            .all(|entry| before.built_entries.contains(entry))
}

/// Whether `types` are literals alone, `null` and booleans aside.
fn spells_out_values(types: &[ResolvedType]) -> bool {
    let mut literals = false;
    types
        .iter()
        .flat_map(|rt| rt.type_string.union_members())
        .all(|ty| {
            literals |= ty.as_literal().is_some();
            ty.as_literal().is_some() || ty.is_null() || ty.is_bool()
        })
        && literals
}

/// Whether every value `before` holds is one `now` holds, and whatever is
/// read out of one of them is something the same read of `now` gives.
fn grew_into(before: &[ResolvedType], now: &[ResolvedType]) -> bool {
    // No types at all stand for a value that could be anything.
    if now.is_empty() || same_resolved_types(before, now) {
        return true;
    }
    if before.is_empty() {
        return false;
    }
    // A read joins the types first, and the join can take an array in that
    // the list still names (`[]` next to an `array<string, Foo>`).
    let joined = std::cell::OnceCell::new();
    let joined = || joined.get_or_init(|| ResolvedType::types_joined(now));
    let one = std::slice::from_ref::<ResolvedType>;
    before.iter().all(|rt| {
        if rt.class_info.is_some() {
            return now
                .iter()
                .any(|other| same_resolved_types(one(rt), one(other)));
        }
        type_grew_into(&rt.type_string, joined())
    })
}

/// [`grew_into`] for one type.
///
/// Being a subtype is not enough for an array. `[]` is an `array<string,
/// Foo>`, but reading a key of it gives `null`, which reading one of the
/// other does not: a sealed shape only grows into another sealed shape.
fn type_grew_into(before: &PhpType, now: &PhpType) -> bool {
    if before == now || now.is_mixed() {
        return true;
    }
    let now = now.union_members();
    before
        .union_members()
        .iter()
        .all(|before| now.iter().any(|now| alternative_grew_into(before, now)))
}

fn alternative_grew_into(before: &PhpType, now: &PhpType) -> bool {
    if before == now {
        return true;
    }
    if before.as_recursive().is_some() || now.as_recursive().is_some() {
        return false;
    }
    if before.is_array_like() != now.is_array_like() || !before.is_subtype_of(now) {
        return false;
    }
    if !before.is_array_like() {
        return true;
    }
    let sealed_entries = |ty: &PhpType| -> Option<Vec<ShapeEntry>> {
        match ty.as_unsealed_shape() {
            Some(_) => None,
            None => ty.shape_entries().map(<[ShapeEntry]>::to_vec),
        }
    };
    match (sealed_entries(before), sealed_entries(now)) {
        (Some(entries), Some(_)) => entries.iter().enumerate().all(|(index, entry)| {
            let position = || index.to_string();
            now.shape_value_type(&entry.key.clone().unwrap_or_else(position))
                .is_some_and(|now| type_grew_into(&entry.value_type, now))
        }),
        (None, None) => match (before.iterable_element_type(), now.iterable_element_type()) {
            (Some(before), Some(now)) => type_grew_into(&before, &now),
            (_, None) => true,
            (None, Some(_)) => false,
        },
        _ => false,
    }
}

/// Whether every value `a` holds is one `b` holds: [`same_resolved_types`],
/// or `a` differs from `b` only in integers and strings that `b` already
/// covers, and in arrays spelled another way (`array{x: A}|array{x: B}` and
/// `array{x: A|B}`). An array that holds less than `b`'s is a difference:
/// the walk from it may leave less too.
fn covered_resolved_types(a: &[ResolvedType], b: &[ResolvedType]) -> bool {
    if same_resolved_types(a, b) {
        return true;
    }
    let scalar = |ty: &PhpType| ty.is_int_subtype() || ty.is_string_subtype();
    let held: Vec<&PhpType> = b
        .iter()
        .filter(|rt| rt.class_info.is_none())
        .flat_map(|rt| rt.type_string.union_members())
        .collect();
    let same_arrays = std::cell::OnceCell::new();
    let same_arrays = || {
        *same_arrays.get_or_init(|| {
            let holds: Vec<&PhpType> = a
                .iter()
                .filter(|rt| rt.class_info.is_none())
                .flat_map(|rt| rt.type_string.union_members())
                .collect();
            let all_within = |inner: &[&PhpType], outer: &[&PhpType]| {
                inner.iter().filter(|ty| ty.is_array_like()).all(|ty| {
                    outer
                        .iter()
                        .any(|other| other.is_array_like() && ty.is_subtype_of(other))
                })
            };
            all_within(&holds, &held) && all_within(&held, &holds)
        })
    };
    a.iter().all(|rt| {
        if b.iter()
            .any(|other| same_resolved_types(std::slice::from_ref(rt), std::slice::from_ref(other)))
        {
            return true;
        }
        rt.class_info.is_none()
            && rt.type_string.union_members().iter().all(|member| {
                held.contains(member)
                    || (member.is_array_like() && same_arrays())
                    || (scalar(member)
                        && held.iter().any(|other| {
                            scalar(other)
                                && member.is_int_subtype() == other.is_int_subtype()
                                && member.is_subtype_of(other)
                        }))
            })
    })
}

/// Whether two type lists spell out the same alternatives, in order.
///
/// Weaker than [`same_types`], which also requires a shared `class_info`
/// allocation.  Two paths can describe a value identically while having
/// rebuilt its class along the way, and for deciding whether a join
/// brought anything new together the spelling is what matters.
pub(super) fn same_type_strings(a: &[ResolvedType], b: &[ResolvedType]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.type_string == y.type_string)
}

/// Drop virtual members from `existing`'s class_info that the `incoming`
/// branch's same-class class_info does not carry.
///
/// Branch-local narrowing (notably `property_exists` / `method_exists`)
/// injects a virtual member into a *clone* of the variable's class_info
/// for the guarded branch only.  When that branch merges with a sibling
/// that never proved the member, the union no longer guarantees it, so
/// the injected member must not leak into the merged scope.
///
/// Only virtual members are reconciled — real declared members are
/// identical across branches (same class source) and never removed.  A
/// virtual member present in *both* branches (e.g. an `@property` tag or
/// a Laravel model column baked into the base class_info) is kept,
/// because both branches derive from the same pre-branch class_info, so
/// any base virtual member appears on both sides and only narrowing-added
/// members appear on one.
fn drop_branch_local_virtual_members(existing: &mut ResolvedType, incoming: &ResolvedType) {
    let (Some(ex_cls), Some(in_cls)) = (&existing.class_info, &incoming.class_info) else {
        return;
    };
    // Same Arc → identical member sets, nothing to reconcile.  This is
    // the common case (no branch narrowed the type), so the merge stays
    // cheap.
    if Arc::ptr_eq(ex_cls, in_cls) {
        return;
    }

    let incoming_virtual_props: HashSet<&str> = in_cls
        .properties
        .iter()
        .filter(|p| p.is_virtual)
        .map(|p| p.name.as_str())
        .collect();
    let incoming_virtual_methods: HashSet<String> = in_cls
        .methods
        .iter()
        .filter(|m| m.is_virtual)
        .map(|m| m.name.to_ascii_lowercase())
        .collect();

    let drop_prop = ex_cls
        .properties
        .iter()
        .any(|p| p.is_virtual && !incoming_virtual_props.contains(p.name.as_str()));
    let drop_method = ex_cls
        .methods
        .iter()
        .any(|m| m.is_virtual && !incoming_virtual_methods.contains(&m.name.to_ascii_lowercase()));
    if !drop_prop && !drop_method {
        return;
    }

    let mut narrowed = (**ex_cls).clone();
    if drop_prop {
        narrowed
            .properties
            .make_mut()
            .retain(|p| !p.is_virtual || incoming_virtual_props.contains(p.name.as_str()));
    }
    if drop_method {
        narrowed.methods.make_mut().retain(|m| {
            !m.is_virtual || incoming_virtual_methods.contains(&m.name.to_ascii_lowercase())
        });
    }
    existing.class_info = Some(Arc::new(narrowed));
}
