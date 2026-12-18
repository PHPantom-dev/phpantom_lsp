//! Which keys arrays are known to hold on a path.

use crate::atom::{Atom, atom};
use crate::type_engine::type_ops::condition_facts::key_reads_variable;

use super::ScopeState;

/// Which keys arrays are known to hold on one path, for writing through
/// a key PHP already has.
///
/// A write through such a key lands on an entry that is already there, so
/// it keeps the array's key type, its list promise, and whatever it said
/// about being empty. PHPStan calls this a write to an existing offset.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeyFacts {
    /// (array subject key, key variable) pairs: the key variable holds a
    /// key the array has, because a `foreach` over the array bound it and
    /// nothing since has removed an entry.
    pub existing_keys: Vec<(Atom, Atom)>,
    /// Pairs of subject keys known to hold the same keys: the value
    /// variable a keyed `foreach` binds and the element it was read from
    /// (`$inner` and `$convert[$outerKey]`). A key a nested `foreach` over
    /// one of them binds is then an existing key of the other as well.
    pub key_set_aliases: Vec<(Atom, Atom)>,
    /// The offsets a write on this path went through under a dynamic key
    /// (`$rows[$id]` of `$rows[$id]['name'] = …`). A later write through
    /// the same offset (`$rows[$id]['email'] = …`) completes the entry the
    /// first one built, rather than landing beside it.
    pub built_entries: Vec<Atom>,
}

impl KeyFacts {
    pub(super) fn is_empty(&self) -> bool {
        self.existing_keys.is_empty()
            && self.key_set_aliases.is_empty()
            && self.built_entries.is_empty()
    }
}

impl ScopeState {
    /// Whether `key_var` holds a key the array `subject` is known to have.
    pub fn is_existing_key(&self, subject: &str, key_var: &str) -> bool {
        self.key_facts.as_ref().is_some_and(|facts| {
            facts
                .existing_keys
                .iter()
                .any(|(s, k)| s.as_str() == subject && k.as_str() == key_var)
        })
    }

    /// Whether `a` and `b` are known to hold the same keys, as the value
    /// variable a keyed `foreach` binds and the entry it was read from do
    /// until either is written.
    pub fn holds_same_keys(&self, a: &str, b: &str) -> bool {
        self.key_facts.as_ref().is_some_and(|facts| {
            facts.key_set_aliases.iter().any(|(x, y)| {
                (x.as_str() == a && y.as_str() == b) || (x.as_str() == b && y.as_str() == a)
            })
        })
    }

    /// Record that a `foreach` over `subject` just bound `key_var` to one of
    /// its keys, and `value_var` (when there is one) to the entry there.
    ///
    /// Whatever the two variables stood for on the previous iteration is
    /// dropped first. A key of `subject` is also a key of every subject
    /// known to hold the same keys, and the entry there holds the same keys
    /// as the value variable does.
    pub fn record_foreach_keys(&mut self, subject: &str, key_var: &str, value_var: Option<&str>) {
        let key = atom(key_var);
        let names_a_bound_var = |side: &Atom| {
            let reads = |var: &str| side.as_str() == var || key_reads_variable(side, var);
            reads(key_var) || value_var.is_some_and(reads)
        };
        self.retain_key_facts(
            |s, k| *k != key && !names_a_bound_var(s),
            |side| !names_a_bound_var(side),
            |entry| !names_a_bound_var(entry),
        );
        let facts = self.key_facts.get_or_insert_with(Box::default);
        let subject_atom = atom(subject);
        let mut subjects = vec![subject_atom];
        for (a, b) in &facts.key_set_aliases {
            if *a == subject_atom {
                subjects.push(*b);
            } else if *b == subject_atom {
                subjects.push(*a);
            }
        }
        for s in &subjects {
            facts.existing_keys.push((*s, key));
        }
        if let Some(value_var) = value_var {
            let value = atom(value_var);
            for s in subjects {
                facts
                    .key_set_aliases
                    .push((value, atom(&format!("{s}[{key_var}]"))));
            }
        }
    }

    /// Record that `key_var` holds a key the array `subject` has, as
    /// `array_key_exists($key_var, $subject)` proves, so a write through it
    /// replaces an entry. A key of `subject` is a key of every subject known
    /// to hold the same keys too.
    pub fn record_existing_key(&mut self, subject: &str, key_var: &str) {
        let facts = self.key_facts.get_or_insert_with(Box::default);
        let subject = atom(subject);
        let key = atom(key_var);
        let aliases = facts.key_set_aliases.iter().filter_map(|(a, b)| {
            if *a == subject {
                Some(*b)
            } else if *b == subject {
                Some(*a)
            } else {
                None
            }
        });
        let facts_to_add: Vec<(Atom, Atom)> = std::iter::once(subject)
            .chain(aliases)
            .map(|s| (s, key))
            .collect();
        for fact in facts_to_add {
            if !facts.existing_keys.contains(&fact) {
                facts.existing_keys.push(fact);
            }
        }
    }

    /// Drop what an element write or removal on the array `subject` may
    /// have invalidated.
    ///
    /// `keys_lost` marks a write that replaced the value at `subject`, or an
    /// `unset()` that removed one of its entries: every key fact about
    /// `subject` and what is read through it goes. Otherwise the write only
    /// added a key to it, which keeps the keys every subject is known to
    /// have but ends any claim that another subject holds the same ones.
    pub fn note_element_write(&mut self, subject: &str, keys_lost: bool) {
        if self.key_facts.is_none() {
            return;
        }
        let at_or_below =
            |side: &Atom| side.as_str() == subject || key_reads_variable(side, subject);
        if keys_lost {
            self.retain_key_facts(
                |s, _| !at_or_below(s),
                |side| !at_or_below(side),
                |entry| !at_or_below(entry),
            );
        } else {
            self.retain_key_facts(|_, _| true, |side| side.as_str() != subject, |_| true);
        }
    }

    /// Keep the existing-key facts `keep_key` accepts, the aliases whose
    /// both sides `keep_side` accepts, and the built entries `keep_built`
    /// accepts, going back to `None` once nothing is left.
    pub(super) fn retain_key_facts(
        &mut self,
        keep_key: impl Fn(&Atom, &Atom) -> bool,
        keep_side: impl Fn(&Atom) -> bool,
        keep_built: impl Fn(&Atom) -> bool,
    ) {
        let Some(facts) = self.key_facts.as_mut() else {
            return;
        };
        facts.existing_keys.retain(|(s, k)| keep_key(s, k));
        facts
            .key_set_aliases
            .retain(|(a, b)| keep_side(a) && keep_side(b));
        facts.built_entries.retain(|entry| keep_built(entry));
        if facts.is_empty() {
            self.key_facts = None;
        }
    }

    /// Record that a write on this path went through the offset `subject`
    /// (see [`KeyFacts::built_entries`]).
    pub fn record_built_entry(&mut self, subject: &str) {
        let subject = atom(subject);
        let facts = self.key_facts.get_or_insert_with(Box::default);
        if !facts.built_entries.contains(&subject) {
            facts.built_entries.push(subject);
        }
    }

    /// Whether a write on this path went through the offset `subject`, which
    /// the scope still holds.
    pub fn is_built_entry(&self, subject: &str) -> bool {
        self.key_facts.as_ref().is_some_and(|facts| {
            facts
                .built_entries
                .iter()
                .any(|entry| entry.as_str() == subject)
        }) && self.contains(subject)
    }
}
