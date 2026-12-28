//! What a write, a call, or an in-place rewrite makes stale: the keys read
//! through the changed value, and the proofs recorded about it.

use crate::atom::{Atom, atom};
use crate::type_engine::call_resolution::static_writes::ThisWrites;
use crate::type_engine::type_ops::condition_facts::{
    is_call_key, key_reads_variable, sole_call_argument,
};

use super::ScopeState;

/// What rewriting an array in place leaves of the facts remembered about
/// it beside its new type.
///
/// See [`ScopeState::forget_array_reads`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArrayRewrite {
    /// The entries moved under the keys they had (`asort()`, `ksort()`): a
    /// read of one entry, the count, and which keys and values it holds
    /// stay.
    Reordered,
    /// The values were renumbered from `0` (`sort()`, `shuffle()`): the
    /// count and the values it holds stay.
    Renumbered,
    /// Entries were added or written beside the others (`$a[] = …`,
    /// `array_push()`): a read of one of those stays.
    Extended,
    /// The values may have changed under the keys they had
    /// (`array_walk()`): the count and which keys it holds stay.
    Revalued,
    /// Anything may have changed (`array_splice()`, `array_pop()`).
    Replaced,
}

impl ArrayRewrite {
    /// Whether `key`, which reads the array `var_name`, still holds after
    /// the rewrite.
    fn keeps(self, key: &str, var_name: &str) -> bool {
        use ArrayRewrite::*;
        if let Some(rest) = key.strip_prefix(var_name)
            && rest.starts_with('[')
        {
            // An index computed from the array itself (`$a[count($a) - 1]`)
            // may name another entry now.
            return matches!(self, Reordered | Extended) && !rest.contains(var_name);
        }
        let Some((function, position)) = sole_call_argument(key, var_name) else {
            return false;
        };
        match (function, position) {
            ("count" | "sizeof", 0) => matches!(self, Reordered | Renumbered | Revalued),
            ("in_array", 1) => matches!(self, Reordered | Renumbered),
            ("array_key_exists" | "key_exists", 1) => matches!(self, Reordered | Revalued),
            _ => false,
        }
    }
}

/// Which of the keys read through an object a call on it invalidates.
///
/// See [`ScopeState::invalidate_receiver_state`].
pub(crate) enum MemberInvalidation {
    /// Only the recorded results of calls on it.
    Calls,
    /// Every key read through it, except the ones [`KeptMembers`] keeps.
    Members { kept: KeptMembers },
}

/// The keys read through an object that a call known to change it leaves
/// standing.
#[derive(Default)]
pub(crate) struct KeptMembers {
    /// Keys the call cannot have changed (a readonly property).
    pub(crate) keys: Vec<String>,
    /// The properties the call may change, when the bodies it runs say
    /// which.  A property not among them keeps what was proved about it
    /// and about everything read through it.  One only read keeps its own
    /// value, but what is read through it goes: the object it holds may
    /// have been changed.
    pub(crate) writes: Option<ThisWrites>,
}

impl KeptMembers {
    /// Whether `key`, which reads `receiver`, survives the call.
    pub(crate) fn keeps(&self, receiver: &str, key: &str) -> bool {
        if self.keys.iter().any(|k| k == key) {
            return true;
        }
        let Some(writes) = self.writes.as_deref() else {
            return false;
        };
        let Some(rest) = key
            .strip_prefix(receiver)
            .and_then(|rest| rest.strip_prefix("->"))
        else {
            return false;
        };
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || !c.is_ascii()))
            .unwrap_or(rest.len());
        let (prop, tail) = rest.split_at(end);
        // What a method returns may read any property.
        if prop.is_empty() || tail.starts_with('(') {
            return false;
        }
        let write = writes.get(prop);
        if write.assigned || write.appended {
            return false;
        }
        if writes.writes_through(receiver, prop, key) {
            return false;
        }
        if write.reached {
            return tail.is_empty();
        }
        // An index or an argument may read a property the call changed
        // (`$this->items[$this->pos]`).
        !tail.contains(receiver)
            || !writes.changes_other_than(prop)
            || (!writes.unlisted()
                && !writes
                    .changed()
                    .any(|written| key_reads_variable(key, &format!("{receiver}->{written}"))))
    }
}

impl ScopeState {
    /// Remove synthetic keys that read `var_name` — a path rooted at it
    /// (`$s->cache`, `$s["k"]`) or a call that takes it as an argument
    /// (`findPos($s, $marker)`).  Called when the variable is reassigned:
    /// the value the key was recorded against is gone, so whatever was
    /// tracked for it describes the old one.
    pub fn invalidate_dependent_keys(&mut self, var_name: &str) {
        self.locals
            .retain_compound(|key| !key_reads_variable(key, var_name));
        self.retain_key_facts(
            |_, _| true,
            |_| true,
            |entry| !key_reads_variable(entry, var_name),
        );
        self.unbind_paths_through(var_name);
    }

    /// Remove the synthetic keys that read the array `var_name` and that
    /// `rewrite` may have changed: a read of one of its entries
    /// (`$a["k"]`), or a call it is passed to (`array_key_exists(1, $a)`).
    /// Called when a write or a by-reference builtin rewrites the array in
    /// place, which gives it a new type but leaves the keys alone.
    pub fn forget_array_reads(&mut self, var_name: &str, rewrite: ArrayRewrite) {
        if rewrite == ArrayRewrite::Replaced {
            self.invalidate_dependent_keys(var_name);
            return;
        }
        self.locals.retain_compound(|key| {
            !key_reads_variable(key, var_name) || rewrite.keeps(key, var_name)
        });
    }

    /// Drop what a call on `receiver` could have changed.
    ///
    /// The receiver keeps its own type — a call does not replace the
    /// object the variable holds.  What goes depends on `members`:
    ///
    /// - [`MemberInvalidation::Calls`] drops every recorded call read
    ///   through it (`$stmt->fetch('id')`), and every check whose subject
    ///   is one.  Proving `$stmt->fetch('id') !== false` says nothing about
    ///   what the same call returns once `$stmt->execute()` has run.  A
    ///   property path (`$stmt->row`) or an element (`$stmt["id"]`) read
    ///   through it stays: this is what a call we cannot classify, or a
    ///   write to one of the object's properties, costs.
    /// - [`MemberInvalidation::Members`] also drops the property paths and
    ///   elements, except the ones [`KeptMembers`] keeps (a readonly
    ///   property cannot have been written).  This is for a call known to change
    ///   state: one that returns nothing, returns `$this`, or is declared
    ///   impure.  A call that computes a value keeps them all, which is
    ///   what keeps guard, call, use (`if (!$p->id) { throw; } $o =
    ///   $p->load(); f($p->id);`) working; PHPStan draws the line in the
    ///   same place.
    ///
    /// `made` is the key of the call doing the invalidating, when it has
    /// one, and is kept. A proof about `$s->getClassReflection()` is a
    /// proof about what that call returns, so evaluating it is the thing
    /// the proof is about rather than an event that invalidates it —
    /// dropping it would make the guard-then-use idiom hold for exactly
    /// one use, which is not what a `@phpstan-assert` tag promises.  The
    /// same goes for a proof read through what it returns: evaluating
    /// `$s->getClassReflection()` on the way to
    /// `$s->getClassReflection()->getParentClass()` leaves a guard on the
    /// whole chain standing.
    pub fn invalidate_receiver_state(
        &mut self,
        receiver: &str,
        made: Option<&str>,
        members: &MemberInvalidation,
    ) {
        let reads_receiver = |key: &str| {
            key != receiver
                && Some(key) != made
                && !made.is_some_and(|made| key_reads_variable(key, made))
                && key_reads_variable(key, receiver)
                && match members {
                    MemberInvalidation::Calls => is_call_key(key),
                    MemberInvalidation::Members { kept } => !kept.keeps(receiver, key),
                }
        };
        self.locals.retain_compound(|key| !reads_receiver(key));
        self.non_null_implications
            .retain_mentioning(receiver, |_, implied| {
                !implied.iter().any(|k| reads_receiver(k))
            });
        self.implied_narrowings
            .retain_mentioning(receiver, |_, narrowed| {
                !narrowed.iter().any(|proof| reads_receiver(&proof.key))
            });
        self.assertions
            .retain_items_mentioning(receiver, |c| !reads_receiver(&c.subject));
    }

    /// Drop the proofs that writing to `var_name` invalidates: whatever
    /// the variable itself stood for, plus every proof whose subject
    /// reads it.  A boolean only describes the value its subject held
    /// when the check ran, a `?->` chain only describes the receiver it
    /// was evaluated against, and two variables a branch filled together
    /// stop being a pair the moment one of them is written on its own.
    pub fn invalidate_proofs(&mut self, var_name: &str) {
        let key = atom(var_name);
        if !self.native_bounds.is_empty() {
            self.native_bounds.remove(&key);
        }
        self.prove_offset(var_name);
        self.closure_captures.remove(&key);
        self.forget_closure_literal(&key);
        self.unlink_object_aliases(var_name);
        let stale = |subject: &Atom| *subject == key || key_reads_variable(subject, var_name);
        self.drop_proofs(key, var_name, stale);
        if !self.ruled_out.is_empty() {
            self.ruled_out
                .retain_mentioning(var_name, |subject, _| !stale(subject));
        }
        self.retain_key_facts(
            |subject, key_var| !stale(subject) && *key_var != key,
            |side| !stale(side),
            |entry| !stale(entry),
        );
    }

    /// Drop the proofs that sorting, removing from or renumbering the array
    /// `key` holds invalidates.
    ///
    /// The entries left are the ones it had, so a type only a docblock
    /// declares for them is no more certain than it was.
    pub fn invalidate_rearranged_array_proofs(&mut self, key: &str) {
        let bound = self.native_bound(key).cloned();
        self.invalidate_proofs(key);
        self.replace_native_bound(key, bound);
    }

    /// Drop the proofs that writing an element into `key` invalidates,
    /// where `key` is the array written into or one of the offsets on the
    /// way down to the element.
    ///
    /// The value `key` holds changes, so whatever it stood for goes, along
    /// with every proof about the value as a whole: a branch that proved
    /// `$data` was `array{a: int}` says nothing once `$data["b"]` has been
    /// added. A proof about one of its offsets (`$data["a"]`) is about a
    /// value the write left alone and stays; the offset the write replaces
    /// is [`Self::invalidate_proofs`]' business.
    pub fn invalidate_whole_value_proofs(&mut self, key: &str) {
        let atom_key = atom(key);
        let stale = |subject: &Atom| {
            *subject == atom_key
                || (key_reads_variable(subject, key)
                    && !subject
                        .as_str()
                        .strip_prefix(key)
                        .is_some_and(|rest| rest.starts_with('[') || rest.starts_with("->")))
        };
        self.drop_proofs(atom_key, key, stale);
    }

    /// Drop the proofs `key` stands for, and every proof whose holder or
    /// subject `stale` accepts. `stale` has to accept only keys that spell
    /// out `var_name`'s first `$name`.
    fn drop_proofs(&mut self, key: Atom, var_name: &str, stale: impl Fn(&Atom) -> bool) {
        if !self.assertions.is_empty() {
            self.assertions.remove(&key);
            self.assertions
                .retain_items_mentioning(var_name, |c| !stale(&c.subject));
        }
        // Each item of a holder's list is a proof of its own, so a stale
        // item goes alone: `$copy = $a` records proofs about `$copy` under
        // `$a`, and dropping `$copy` must leave what `$a` proves about
        // other values in place.
        if !self.non_null_implications.is_empty() {
            self.non_null_implications.remove(&key);
            self.non_null_implications
                .retain_mentioning(var_name, |holder, _| !stale(holder));
            self.non_null_implications
                .retain_items_mentioning(var_name, |implied| !stale(implied));
        }
        if !self.implied_narrowings.is_empty() {
            self.implied_narrowings.remove(&key);
            self.implied_narrowings
                .retain_mentioning(var_name, |holder, _| !stale(holder));
            self.implied_narrowings
                .retain_items_mentioning(var_name, |proof| !stale(&proof.key));
        }
        if !self.preg_outcomes.is_empty() {
            self.preg_outcomes.remove(&key);
            self.preg_outcomes
                .retain_mentioning(var_name, |holder, outcome| {
                    !stale(holder) && !stale(&outcome.matches_var)
                });
        }
    }
}
