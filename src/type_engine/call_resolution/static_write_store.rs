//! What each body writes and calls, kept for the whole project.
//!
//! Following a call for the static properties it writes
//! ([`static_writes`](super::static_writes)) reaches the same bodies from
//! every file that makes one, and finding the classes of the objects a body
//! calls methods on takes a walk of it.  Each answer is therefore kept on
//! the `Backend` with what it was read from, and goes when an edit changes
//! one of those things:
//!
//! - the bodies read for it, the one it describes included
//!   ([`body_reads`]), when the file they are in is parsed again;
//! - the classes and functions looked up for it ([`resolution_deps`]), when
//!   the signature of one changes.
//!
//! An edit whose effect cannot be named empties the store.
//!
//! [`body_reads`]: crate::type_engine::body_reads
//! [`resolution_deps`]: crate::resolution_deps

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::{Mutex, RwLock};

use crate::atom::{Atom, AtomSet, atom};
use crate::type_engine::body_reads;

use super::static_writes::{DeclarationSite, ReadBody, ReadFile, StaticCallee};

/// An answer and what it was read from.
struct Entry<V> {
    value: V,
    /// The bodies read for it.
    bodies: Box<[DeclarationSite]>,
    /// The classes and functions looked up for it, as
    /// [`dep_key`](crate::resolution_deps::dep_key) keys them.
    consulted: Box<[Atom]>,
}

/// Answers by what they describe.
pub(super) struct Answers<K, V>(RwLock<HashMap<K, Entry<V>>>);

impl<K, V> Default for Answers<K, V> {
    fn default() -> Self {
        Self(RwLock::default())
    }
}

impl<K: Eq + Hash, V: Clone> Answers<K, V> {
    /// The answer for `key`, reported to whoever is recording what
    /// inference reads as if it had just been computed.
    pub(super) fn get(&self, key: &K) -> Option<V> {
        let entries = self.0.read();
        let entry = entries.get(key)?;
        body_reads::record_all(&entry.bodies);
        crate::resolution_deps::record_keys(&entry.consulted);
        Some(entry.value.clone())
    }

    fn retain(&self, keep: impl Fn(&Entry<V>) -> bool) {
        let mut entries = self.0.write();
        if !entries.is_empty() {
            entries.retain(|_, entry| keep(entry));
        }
    }
}

/// A body being walked; see [`StaticWriteStore::note_walking`].
pub(super) struct Walking<'s> {
    store: &'s StaticWriteStore,
    site: DeclarationSite,
}

impl Drop for Walking<'_> {
    fn drop(&mut self) {
        self.store.walking.lock().remove(&self.site);
    }
}

/// See the module documentation.
#[derive(Default)]
pub(crate) struct StaticWriteStore {
    /// The body each callee runs, `None` for one without a body to read.
    pub(super) bodies: Answers<StaticCallee, Option<Arc<ReadBody>>>,
    /// The methods each body calls on objects other than `$this`.
    pub(super) object_calls: Answers<DeclarationSite, Arc<[StaticCallee]>>,
    /// The bodies each file declares, collected from one parse of it.  A
    /// method inherited by many classes is a callee for each of them, and
    /// reading it again for each would parse its file again.
    files: RwLock<HashMap<Atom, Option<Arc<ReadFile>>>>,
    /// The bodies being walked for their [`object_calls`](Self::object_calls).
    walking: Mutex<HashSet<DeclarationSite>>,
    /// Moved before every removal, so that an answer whose computation
    /// overlapped one is not kept: part of it may predate the edit.
    generation: AtomicU64,
}

impl StaticWriteStore {
    /// The answer `answers` has for `key`, from `compute` when it has none.
    ///
    /// No lock is held while `compute` runs, which loads classes.  Threads
    /// that ask at the same time each compute the same answer.
    pub(super) fn get_or_compute<K: Eq + Hash, V: Clone>(
        &self,
        answers: &Answers<K, V>,
        key: K,
        compute: impl FnOnce() -> V,
    ) -> V {
        if let Some(value) = answers.get(&key) {
            return value;
        }
        let generation = self.generation.load(Ordering::Acquire);
        let names = crate::resolution_deps::record_consulted_names();
        let bodies = body_reads::record_body_reads();
        let value = compute();
        let entry = Entry {
            value: value.clone(),
            bodies: bodies
                .all()
                .into_iter()
                .map(|(uri, offset)| (atom(&uri), offset))
                .collect(),
            consulted: names.consulted().into(),
        };
        let mut entries = answers.0.write();
        if self.generation.load(Ordering::Acquire) == generation {
            entries.insert(key, entry);
        }
        value
    }

    /// The bodies `uri` declares, from `read` when they have not been read
    /// since the file was last parsed.
    pub(super) fn file(
        &self,
        uri: Atom,
        read: impl FnOnce() -> Option<Arc<ReadFile>>,
    ) -> Option<Arc<ReadFile>> {
        if let Some(file) = self.files.read().get(&uri) {
            return file.clone();
        }
        let generation = self.generation.load(Ordering::Acquire);
        let file = read();
        let mut files = self.files.write();
        if self.generation.load(Ordering::Acquire) == generation {
            files.insert(uri, file.clone());
        }
        file
    }

    /// Take from `sites` the body to walk next for the calls it makes on
    /// objects.
    ///
    /// The threads of a diagnostic pass reach the same bodies at the same
    /// time, so one no other thread is walking comes first, and by the time
    /// only the others are left most of them are answered.  A thread never
    /// waits for another: the walk it waited for may need a class this one
    /// is resolving.
    pub(super) fn next_to_walk(&self, sites: &mut Vec<DeclarationSite>) -> Option<DeclarationSite> {
        let free = {
            let walking = self.walking.lock();
            sites.iter().rposition(|site| !walking.contains(site))
        };
        match free {
            Some(index) => Some(sites.swap_remove(index)),
            None => sites.pop(),
        }
    }

    /// Note that this thread is walking the body at `site`, until the guard
    /// is dropped.
    pub(super) fn note_walking(&self, site: DeclarationSite) -> Walking<'_> {
        self.walking.lock().insert(site);
        Walking { store: self, site }
    }

    /// Drop the answers read from a body in one of the files `uris`, or that
    /// looked up one of the `changed` names.
    pub(crate) fn evict(&self, uris: &AtomSet, changed: &AtomSet) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        fn untouched<V>(entry: &Entry<V>, uris: &AtomSet, changed: &AtomSet) -> bool {
            !entry.bodies.iter().any(|(uri, _)| uris.contains(uri))
                && !entry.consulted.iter().any(|name| changed.contains(name))
        }
        self.bodies.retain(|entry| untouched(entry, uris, changed));
        self.object_calls
            .retain(|entry| untouched(entry, uris, changed));
        if !uris.is_empty() {
            self.files.write().retain(|uri, _| !uris.contains(uri));
        }
    }

    /// Drop every answer.
    pub(crate) fn clear(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.bodies.retain(|_| false);
        self.object_calls.retain(|_| false);
        self.files.write().clear();
    }
}
