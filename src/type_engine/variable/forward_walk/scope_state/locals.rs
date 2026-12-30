//! The variable map a [`ScopeState`](super::ScopeState) carries.

use std::ops::ControlFlow;

use super::trie::{AtomTrie, Iter};
use crate::atom::{Atom, existing_atom};
use crate::types::ResolvedType;

/// Scope key → resolved types, shared structurally between copies.
///
/// Besides the map itself, this keeps an index of the keys that are not
/// a bare variable name (`$a->b`, `$a["k"]`, `f($a)`, `self::$b`). Every
/// key a reassignment or a call invalidates is one of those, so the
/// invalidation passes visit the index instead of every variable the
/// scope holds.
///
/// It also keeps the bare variables some path into this point never
/// assigned: a variable written on only one side of an `if` is held with
/// that side's types, but `compact()` and `isset()` see that it may not
/// exist at all.  Any write to the key clears the mark.
#[derive(Clone, Debug, Default)]
pub(crate) struct Locals {
    map: AtomTrie<Vec<ResolvedType>>,
    compound: AtomTrie<()>,
    maybe_undefined: AtomTrie<()>,
}

/// Whether `key` is anything other than a bare variable name.
fn is_compound(key: &str) -> bool {
    key.bytes()
        .any(|b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80))
}

/// Whether `index`, the text between the outer brackets of `$a[…]`, keeps
/// its brackets balanced throughout, so the brackets around it are one
/// group rather than the first and last of `$a[1][2]`.
fn is_single_bracket_group(index: &str) -> bool {
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for b in index.bytes() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'"' => quote = Some(b),
            b'[' => depth += 1,
            b']' => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return false,
            },
            _ => {}
        }
    }
    depth == 0 && quote.is_none()
}

impl Locals {
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn get(&self, key: &Atom) -> Option<&Vec<ResolvedType>> {
        self.map.get(key)
    }

    pub fn get_mut(&mut self, key: &Atom) -> Option<&mut Vec<ResolvedType>> {
        self.map.get_mut(key)
    }

    pub fn contains_key(&self, key: &Atom) -> bool {
        self.map.contains_key(key)
    }

    /// The types of the variable or path `name`, looked up without
    /// interning it.  A name never interned is in no scope, and a resolver
    /// asked about every prefix of a long chain would otherwise keep each
    /// one in the process-wide table for good.
    pub fn get_named(&self, name: &str) -> Option<&Vec<ResolvedType>> {
        self.map.get(&existing_atom(name)?)
    }

    /// Whether the variable or path `name` is bound, looked up without
    /// interning it (see [`Self::get_named`]).
    pub fn contains_named(&self, name: &str) -> bool {
        existing_atom(name).is_some_and(|key| self.map.contains_key(&key))
    }

    pub fn insert(&mut self, key: Atom, types: Vec<ResolvedType>) {
        if is_compound(&key) && !self.compound.contains_key(&key) {
            self.compound.insert(key, ());
        }
        if !self.maybe_undefined.is_empty() {
            self.maybe_undefined.remove(&key);
        }
        self.map.insert(key, types);
    }

    /// The entry for `key`, created empty when there is none.
    pub fn get_or_insert_default(&mut self, key: Atom) -> &mut Vec<ResolvedType> {
        if !self.map.contains_key(&key) {
            self.insert(key, Vec::new());
        }
        self.map.get_mut(&key).expect("entry was just inserted")
    }

    pub fn remove(&mut self, key: &Atom) {
        if self.map.remove(key) {
            self.compound.remove(key);
            if !self.maybe_undefined.is_empty() {
                self.maybe_undefined.remove(key);
            }
        }
    }

    /// The bare variables held here that some path into this point never
    /// assigned.
    pub fn maybe_undefined(&self) -> &AtomTrie<()> {
        &self.maybe_undefined
    }

    /// The [`Self::maybe_undefined`] marks a join of this map and `other`
    /// carries: every mark either side has, and every bare variable only
    /// one side holds.  `differing` lists the keys the two maps do not
    /// share an entry for, which is where any variable held on only one
    /// side is found.
    pub fn joined_maybe_undefined(&self, other: &Locals, differing: &[Atom]) -> AtomTrie<()> {
        let mut marks = self.maybe_undefined.clone();
        for key in other.maybe_undefined.keys() {
            if !marks.contains_key(key) {
                marks.insert(*key, ());
            }
        }
        for key in differing {
            if !is_compound(key)
                && self.map.contains_key(key) != other.map.contains_key(key)
                && !marks.contains_key(key)
            {
                marks.insert(*key, ());
            }
        }
        marks
    }

    /// Replace the [`Self::maybe_undefined`] marks with `marks`.
    pub fn set_maybe_undefined(&mut self, marks: AtomTrie<()>) {
        self.maybe_undefined = marks;
    }

    /// Keep only the compound keys `keep` accepts, and return the others;
    /// bare variables are kept without being looked at.
    pub fn retain_compound(&mut self, mut keep: impl FnMut(&Atom) -> bool) -> Vec<Atom> {
        if self.compound.is_empty() {
            return Vec::new();
        }
        let doomed: Vec<Atom> = self
            .compound
            .keys()
            .filter(|key| !keep(key))
            .copied()
            .collect();
        for key in &doomed {
            self.remove(key);
        }
        doomed
    }

    /// The keys that are not a bare variable name.
    pub fn compound_keys(&self) -> impl Iterator<Item = &Atom> {
        self.compound.keys()
    }

    /// How many keys are not a bare variable name.
    pub fn compound_len(&self) -> usize {
        self.compound.len()
    }

    /// The types held for reads of one element of `array` (`$a[17]`,
    /// `$a['k']`), each a value the array is known to hold. Reads nested
    /// deeper (`$a[1][2]`) are not elements of `array` itself.
    pub fn element_reads<'a>(
        &'a self,
        array: &'a str,
    ) -> impl Iterator<Item = &'a Vec<ResolvedType>> + 'a {
        self.compound.keys().filter_map(move |key| {
            let index = key
                .strip_prefix(array)?
                .strip_prefix('[')?
                .strip_suffix(']')?;
            if !is_single_bracket_group(index) {
                return None;
            }
            self.map.get(key)
        })
    }

    pub fn keys(&self) -> impl Iterator<Item = &Atom> {
        self.map.keys()
    }

    /// The entries for bare variable names.
    pub fn variables(&self) -> impl Iterator<Item = (&Atom, &Vec<ResolvedType>)> {
        self.map.iter().filter(|(key, _)| !is_compound(key))
    }

    /// The bare variables holding a different entry here than in
    /// `other`, compared by identity as in [`Self::differs_from`].  A
    /// variable `other` has and this map lacks is not one of them.
    pub fn variables_changed_from<'a>(
        &'a self,
        other: &'a Locals,
    ) -> Vec<(&'a Atom, &'a Vec<ResolvedType>)> {
        let mut changed = Vec::new();
        let _ = self.diff::<()>(other, |key, here, _| {
            if let Some(types) = here
                && !is_compound(key)
            {
                changed.push((key, types));
            }
            ControlFlow::Continue(())
        });
        changed
    }

    /// Whether any key holds a different entry here than in `other`.
    ///
    /// Entries are compared by identity, so this is cheap between a scope
    /// and a copy of it: only the paths a write has since replaced are
    /// visited.
    pub fn differs_from(&self, other: &Locals) -> bool {
        self.map
            .diff::<()>(&other.map, |_, _, _| ControlFlow::Break(()))
            .is_break()
    }

    /// Visit the keys the two maps do not share an entry for; see
    /// [`AtomTrie::diff`].
    pub fn diff<'a, B>(
        &'a self,
        other: &'a Self,
        visit: impl FnMut(
            &'a Atom,
            Option<&'a Vec<ResolvedType>>,
            Option<&'a Vec<ResolvedType>>,
        ) -> ControlFlow<B>,
    ) -> ControlFlow<B> {
        self.map.diff(&other.map, visit)
    }
}

impl FromIterator<(Atom, Vec<ResolvedType>)> for Locals {
    fn from_iter<I: IntoIterator<Item = (Atom, Vec<ResolvedType>)>>(iter: I) -> Self {
        let mut locals = Locals::default();
        for (key, types) in iter {
            locals.insert(key, types);
        }
        locals
    }
}

impl<'a> IntoIterator for &'a Locals {
    type Item = (&'a Atom, &'a Vec<ResolvedType>);
    type IntoIter = Iter<'a, Vec<ResolvedType>>;

    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
    }
}

impl IntoIterator for Locals {
    type Item = (Atom, Vec<ResolvedType>);
    type IntoIter = std::vec::IntoIter<(Atom, Vec<ResolvedType>)>;

    fn into_iter(self) -> Self::IntoIter {
        self.map.into_iter()
    }
}
