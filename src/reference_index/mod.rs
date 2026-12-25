//! Cross-file reference candidate index.
//!
//! The precise find-references logic still lives in `references`: it resolves
//! aliases, class hierarchies, `self/static/parent`, and Laravel declarations.
//! This index is intentionally a coarse candidate index keyed by symbol name so
//! those scanners can skip files that cannot contain a match once the workspace
//! has been fully parsed.

mod entries;
mod resolved_members;

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use parking_lot::RwLock;

use crate::Backend;
use crate::atom::{AtomMap, AtomSet, atom};
use crate::php_type::FxHasher;
use crate::symbol_map::{StringKeyKind, SymbolMap};

pub(crate) use resolved_members::ResolvedMemberFile;

/// The maps of the reference index.  The whole workspace index publishes
/// into them, and SipHash over the `Arc<str>` and key strings was a
/// quarter of that serial merge; nothing here needs a DoS-resistant hash.
pub(crate) type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

/// The pairs a file contributes to the index, each a distinct key and how
/// many of the file's spans count as a reference to it (see
/// [`Backend::reference_entries_for_symbol_map`]).
pub(crate) type ReferenceEntries = Vec<(ReferenceIndexKey, u32)>;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ReferenceIndexKey {
    /// A class/interface/trait/enum name, ASCII-lowercased.  PHP resolves
    /// class names case-insensitively, so `new WIDGET()` and `new Widget()`
    /// name the same class and have to land on the same key; build one with
    /// [`class`](ReferenceIndexKey::class) or
    /// [`class_owned`](ReferenceIndexKey::class_owned) rather than by hand.
    Class(String),
    /// A function name, ASCII-lowercased.  PHP resolves function names
    /// case-insensitively, so `HELPER()` and `helper()` are the same
    /// function and have to land on the same key; build one with
    /// [`function`](ReferenceIndexKey::function) or
    /// [`function_owned`](ReferenceIndexKey::function_owned) rather than
    /// by hand.
    Function(String),
    Constant(String),
    /// Files with a queue-name candidate, for prefix completion before the name is known.
    QueueNameSites,
    Member {
        name: String,
        is_static: bool,
    },
    StringKey {
        kind: StringKeyKind,
        key: String,
    },
}

/// Build the one index identity shared by a string-key usage and its
/// config-backed aliases.
///
/// Resource spans deliberately retain their short source text (for example,
/// `redis`), while the reference index stores the canonical config address
/// (`cache.stores.redis`). This keeps one entry per semantic identity without
/// changing the exact source range consumers return.
pub(crate) fn string_key_reference_key(kind: StringKeyKind, key: &str) -> ReferenceIndexKey {
    match kind {
        // The same view has different spellings relative to its callers.
        // Index Tempest callers together; the path resolver compares the
        // actual targets after this inexpensive candidate selection.
        StringKeyKind::TempestView { .. } => ReferenceIndexKey::StringKey {
            kind: StringKeyKind::TempestView { relative: false },
            key: String::new(),
        },
        StringKeyKind::ConfigResource(resource)
            if !crate::laravel::is_implicit_resource_name(resource, key) =>
        {
            ReferenceIndexKey::StringKey {
                kind: StringKeyKind::Config,
                key: crate::laravel::resource_config_key(resource, key),
            }
        }
        // A config object's `get()` holds the key alone, its object's name
        // coming with the receiver's type, so a key is filed and found
        // without the name.
        StringKeyKind::DrupalConfigKey => ReferenceIndexKey::StringKey {
            kind,
            key: crate::drupal::config_keys::split_config_key(key)
                .1
                .to_string(),
        },
        // Likewise a fieldable entity's call holds the field name alone.
        StringKeyKind::DrupalFieldName => ReferenceIndexKey::StringKey {
            kind,
            key: crate::drupal::fields::split_field_key(key).1.to_string(),
        },
        // Likewise a plugin manager's lookup holds the plugin ID alone.
        StringKeyKind::DrupalPlugin => ReferenceIndexKey::StringKey {
            kind,
            key: crate::drupal::plugins::split_plugin_key(key).1.to_string(),
        },
        // The object manager drops the `\` a class name may be written with.
        StringKeyKind::MagentoObjectType => ReferenceIndexKey::StringKey {
            kind,
            key: key.trim_start_matches('\\').to_string(),
        },
        _ => ReferenceIndexKey::StringKey {
            kind,
            key: key.to_string(),
        },
    }
}

impl ReferenceIndexKey {
    /// The key a class is indexed under, case-folded to match PHP's
    /// case-insensitive class resolution.
    pub(crate) fn class(name: &str) -> Self {
        Self::Class(crate::ci_map::fold(name).into_owned())
    }

    /// [`class`](Self::class) for a name that is already owned, folding it
    /// in place rather than allocating a second copy.  Every file the
    /// workspace index publishes goes through here.
    pub(crate) fn class_owned(mut name: String) -> Self {
        name.make_ascii_lowercase();
        Self::Class(name)
    }

    /// The key a function is indexed under, case-folded to match PHP's
    /// case-insensitive function resolution.
    pub(crate) fn function(name: &str) -> Self {
        Self::Function(crate::ci_map::fold(name).into_owned())
    }

    /// [`function`](Self::function) for a name that is already owned,
    /// folding it in place rather than allocating a second copy.  Every
    /// file the workspace index publishes goes through here.
    pub(crate) fn function_owned(mut name: String) -> Self {
        name.make_ascii_lowercase();
        Self::Function(name)
    }

    fn is_view(&self) -> bool {
        matches!(
            self,
            Self::StringKey {
                kind: StringKeyKind::View,
                ..
            }
        )
    }

    /// Memory-audit tooling: heap bytes held by the key's name string.
    #[cfg(feature = "mem-audit")]
    pub(crate) fn audit_heap(&self) -> usize {
        match self {
            Self::Class(s) | Self::Function(s) | Self::Constant(s) => s.capacity(),
            Self::Member { name, .. } => name.capacity(),
            Self::StringKey { key, .. } => key.capacity(),
            Self::QueueNameSites => 0,
        }
    }
}

/// The candidate index plus a reverse map of which keys each URI has
/// entries under.
///
/// Per key, only the distinct contributing URIs are kept (as the shared
/// per-file `Arc<str>`) mapped to the number of spans in that URI that
/// reference the key's name — the two facts consumers actually read
/// (`reference_candidate_uris_for_keys` needs the URI set,
/// `indexed_reference_count` needs the count). Declarations and the
/// alias keys a reference is merely searchable under contribute a URI
/// but no count, so a class is never credited with the references to a
/// namesake in another namespace. The per-span `start`/`end` offsets and
/// the raw span multiplicity are never read anywhere, so they are not
/// stored.
///
/// The reverse map keeps per-file eviction proportional to that file's
/// own contributions.  Without it, evicting a URI means scanning every
/// entry of every key in the index — an O(whole-index) pass under the
/// write lock that serialises the parallel indexing workers (each file
/// they publish evicts itself first) and grows with workspace size on
/// every keystroke.
#[derive(Default)]
pub(crate) struct ReferenceIndexInner {
    by_key: FxMap<ReferenceIndexKey, FxMap<Arc<str>, u32>>,
    uri_keys: FxMap<Arc<str>, Vec<ReferenceIndexKey>>,
    resolved_members: FxMap<Arc<str>, Arc<ResolvedMemberFile>>,
}

impl ReferenceIndexInner {
    pub(crate) fn get(&self, key: &ReferenceIndexKey) -> Option<&FxMap<Arc<str>, u32>> {
        self.by_key.get(key)
    }

    #[cfg(feature = "laravel")]
    fn method_candidate_uris(&self, names: &[&str]) -> HashSet<Arc<str>> {
        self.by_key
            .iter()
            .filter(|(key, _)| {
                matches!(key, ReferenceIndexKey::Member { name, .. }
                if names.iter().any(|wanted| name.eq_ignore_ascii_case(wanted)))
            })
            .flat_map(|(_, entries)| entries.keys().cloned())
            .collect()
    }

    /// Memory-audit tooling: expose the internal maps for deep-size
    /// accounting.
    #[allow(clippy::type_complexity)]
    #[cfg(feature = "mem-audit")]
    pub(crate) fn audit_maps(
        &self,
    ) -> (
        &FxMap<ReferenceIndexKey, FxMap<Arc<str>, u32>>,
        &FxMap<Arc<str>, Vec<ReferenceIndexKey>>,
        &FxMap<Arc<str>, Arc<ResolvedMemberFile>>,
    ) {
        (&self.by_key, &self.uri_keys, &self.resolved_members)
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

pub(crate) type ReferenceIndex = Arc<RwLock<ReferenceIndexInner>>;

pub(crate) fn new_reference_index() -> ReferenceIndex {
    Arc::new(RwLock::new(ReferenceIndexInner::default()))
}

impl Backend {
    pub(crate) fn evict_reference_index_uri(&self, uri: &str) {
        let track_members = !self.member_ref_counts.is_empty();
        let mut index = self.reference_index.write();
        let dropped = if track_members {
            member_contributions(&index, uri)
        } else {
            AtomMap::default()
        };
        evict_reference_index_uri_locked(&mut index, uri);
        drop(index);
        let evicted: HashSet<Arc<str>> = std::iter::once(Arc::from(uri)).collect();
        if track_members {
            self.member_ref_counts.invalidate_locations_in(&evicted);
        }
        for name in dropped.into_keys() {
            self.member_ref_counts.invalidate_member(name, &evicted);
        }
        self.forget_class_shape(uri);
    }

    /// The files that may name one of `keys`.
    ///
    /// `None` means the index cannot answer: the workspace is still being
    /// indexed, or this backend skips the index and `keys` asks for more
    /// than the view names it files regardless.  Those are complete for
    /// every file parsed so far, so they need no finished workspace index.
    pub(crate) fn reference_candidate_uris_for_keys(
        &self,
        keys: &[ReferenceIndexKey],
    ) -> Option<HashSet<Arc<str>>> {
        let answers = if self.skip_reference_index {
            cfg!(feature = "laravel") && keys.iter().all(ReferenceIndexKey::is_view)
        } else {
            self.workspace_index.indexed.load(Ordering::Acquire)
        };
        if !answers {
            return None;
        }

        let index = self.reference_index.read();
        let mut uris = HashSet::new();
        for key in keys {
            if let Some(entries) = index.get(key) {
                uris.extend(entries.keys().cloned());
            }
        }
        Some(uris)
    }

    /// Every key of a `kind` string key some file of the workspace names,
    /// in no particular order.
    ///
    /// `None` means the workspace index cannot answer yet.
    #[cfg(feature = "drupal")]
    pub(crate) fn indexed_string_keys(&self, kind: StringKeyKind) -> Option<Vec<String>> {
        if self.skip_reference_index || !self.workspace_index.indexed.load(Ordering::Acquire) {
            return None;
        }
        let index = self.reference_index.read();
        Some(
            index
                .by_key
                .iter()
                .filter_map(|(key, uris)| match key {
                    ReferenceIndexKey::StringKey { kind: found, key }
                        if *found == kind && !uris.is_empty() =>
                    {
                        Some(key.clone())
                    }
                    _ => None,
                })
                .collect(),
        )
    }

    /// Candidate files for method names, matching PHP's case-insensitive
    /// lookup across static and instance calls. Existing member keys retain
    /// their spelling because property and constant names are case-sensitive.
    #[cfg(feature = "laravel")]
    pub(crate) fn reference_candidate_uris_for_methods(
        &self,
        names: &[&str],
    ) -> Option<HashSet<Arc<str>>> {
        if self.skip_reference_index || !self.workspace_index.indexed.load(Ordering::Acquire) {
            return None;
        }
        Some(self.reference_index.read().method_candidate_uris(names))
    }

    /// Number of indexed reference occurrences for `key`.
    ///
    /// `None` means the workspace index cannot answer yet.  A returned zero
    /// is conclusive: semantic filtering can remove name matches, but it
    /// cannot create a reference that the symbol map did not index.
    pub(crate) fn indexed_reference_count(&self, key: &ReferenceIndexKey) -> Option<usize> {
        if self.skip_reference_index || !self.workspace_index.indexed.load(Ordering::Acquire) {
            return None;
        }

        let index = self.reference_index.read();
        Some(occurrences_for_key(&index, key))
    }

    /// Number of indexed occurrences of a member name, counting the instance
    /// and static access forms together.
    ///
    /// Both forms have to be summed for a zero to be conclusive.  A static
    /// access can reach an instance declaration (`parent::handle()`), and
    /// Laravel's model forwarding turns `User::active()` into a call to an
    /// instance method on a custom builder; the exact search searches both
    /// keys for exactly that reason (see `member_candidate_keys`).
    pub(crate) fn indexed_member_reference_count(&self, member: &str) -> Option<usize> {
        if self.skip_reference_index || !self.workspace_index.indexed.load(Ordering::Acquire) {
            return None;
        }

        let mut key = ReferenceIndexKey::Member {
            name: member.to_string(),
            is_static: false,
        };
        let index = self.reference_index.read();
        let mut total = occurrences_for_key(&index, &key);
        if let ReferenceIndexKey::Member { is_static, .. } = &mut key {
            *is_static = true;
        }
        total += occurrences_for_key(&index, &key);
        Some(total)
    }

    /// Narrow `uris` to the files that reference one of `keys`.
    ///
    /// A file the index does not track at all is kept: the index skips
    /// library code and stubs, and only records a file once it has been
    /// parsed, so an absent entry means "references unknown" rather than
    /// "references nothing".  Returns `false` without touching `uris` when
    /// the index cannot answer yet (the workspace is still being indexed).
    pub(crate) fn retain_reference_candidates(
        &self,
        keys: &[ReferenceIndexKey],
        uris: &mut Vec<String>,
    ) -> bool {
        if self.skip_reference_index || !self.workspace_index.indexed.load(Ordering::Acquire) {
            return false;
        }

        let index = self.reference_index.read();
        let mut candidates = HashSet::new();
        for key in keys {
            if let Some(entries) = index.get(key) {
                candidates.extend(entries.keys().map(Arc::as_ref));
            }
        }
        uris.retain(|uri| {
            candidates.contains(uri.as_str()) || !index.uri_keys.contains_key(uri.as_str())
        });
        true
    }

    pub(crate) fn reindex_references_for_symbol_maps_batch(
        &self,
        items: Vec<(String, Arc<SymbolMap>)>,
    ) {
        self.reindex_references_with_entries(
            items
                .into_iter()
                .map(|(uri, symbol_map)| (uri, symbol_map, None))
                .collect(),
        );
    }

    /// [`Self::reindex_references_for_symbol_maps_batch`] for files some of
    /// whose entries a parse worker already built from the same map.
    pub(crate) fn reindex_references_with_entries(
        &self,
        items: Vec<(String, Arc<SymbolMap>, Option<ReferenceEntries>)>,
    ) {
        if items.is_empty() {
            return;
        }
        if self.skip_reference_index {
            #[cfg(feature = "laravel")]
            self.reindex_view_names(&items);
            return;
        }

        // Nothing is cached until a declaration hint has been asked for,
        // and until then the invalidation bookkeeping below is pure cost:
        // the whole workspace index publishes through here.
        let track_members = !self.member_ref_counts.is_empty();

        let mut rebuilt = Vec::with_capacity(items.len());
        for (uri, symbol_map, entries) in items {
            if self.is_reference_indexable_uri(&uri) {
                // A class that gains a parent, an interface, or a trait
                // moves which accesses belong to which declaration, and
                // that is not visible in the per-file key deltas below.
                if track_members && self.class_shape_changed(&uri) {
                    self.member_ref_counts.invalidate_all();
                }
                let entries = entries.unwrap_or_else(|| {
                    self.reference_entries_for_symbol_map(
                        self.published_file(&uri).view(&uri),
                        &symbol_map,
                    )
                });
                rebuilt.push((uri, entries));
            } else {
                rebuilt.push((uri, Vec::new()));
            }
        }

        let mut keep = vec![true; rebuilt.len()];
        let mut seen_uris = HashSet::new();
        for (idx, (uri, _)) in rebuilt.iter().enumerate().rev() {
            if !seen_uris.insert(uri.clone()) {
                keep[idx] = false;
            }
        }
        crate::util::retain_by_mask(&mut rebuilt, &keep);

        // Only the files this pass reparsed can have moved an access, so a
        // cached result is rescanned in those files alone rather than being
        // thrown away and searched for across the workspace again.
        let reparsed: HashSet<Arc<str>> = if track_members {
            rebuilt
                .iter()
                .map(|(uri, _)| Arc::from(uri.as_str()))
                .collect()
        } else {
            HashSet::new()
        };
        if track_members {
            self.member_ref_counts.invalidate_locations_in(&reparsed);
        }

        // Which member names each file contributed a reference to, so the
        // counts cached for those members can be marked stale.  Only the
        // members whose contribution actually changed are invalidated:
        // editing a method body without touching an access leaves every
        // count valid, and recomputing one is expensive.
        let mut stale = AtomSet::default();

        let mut index = self.reference_index.write();
        let mut previous = Vec::with_capacity(if track_members { rebuilt.len() } else { 0 });
        for (uri, _) in &rebuilt {
            if track_members {
                previous.push(member_contributions(&index, uri));
            }
            evict_reference_index_uri_locked(&mut index, uri);
        }
        for (idx, (uri, entries)) in rebuilt.into_iter().enumerate() {
            if track_members {
                let old = &previous[idx];
                let new = member_contributions_of_entries(&entries);
                stale.extend(
                    old.iter()
                        .filter(|(name, count)| new.get(*name) != Some(count))
                        .map(|(name, _)| *name),
                );
                stale.extend(
                    new.iter()
                        .filter(|(name, count)| old.get(*name) != Some(count))
                        .map(|(name, _)| *name),
                );
            }

            insert_reference_entries_locked(&mut index, &uri, entries);
        }
        drop(index);

        for name in stale {
            self.member_ref_counts.invalidate_member(name, &reparsed);
        }
    }

    /// File the view names each file renders, for a backend that skips the
    /// rest of the index.
    #[cfg(feature = "laravel")]
    fn reindex_view_names(&self, items: &[(String, Arc<SymbolMap>, Option<ReferenceEntries>)]) {
        for (uri, symbol_map, _) in items {
            let entries = self.view_entries_for_symbol_map(uri, symbol_map);
            // Most files render nothing and never did, so parse workers
            // publishing them do not contend for the write lock.
            if entries.is_empty()
                && !self
                    .reference_index
                    .read()
                    .uri_keys
                    .contains_key(uri.as_str())
            {
                continue;
            }
            let mut index = self.reference_index.write();
            evict_reference_index_uri_locked(&mut index, uri);
            insert_reference_entries_locked(&mut index, uri, entries);
        }
    }
}

/// File `entries` under `uri`, whose previous entries were evicted.
fn insert_reference_entries_locked(
    index: &mut ReferenceIndexInner,
    uri: &str,
    entries: ReferenceEntries,
) {
    if entries.is_empty() {
        return;
    }
    let uri: Arc<str> = Arc::from(uri);
    // The file was evicted before and names each key once, so every entry
    // is a fresh (key, file) pair.  A key already in the index is moved
    // into the reverse map rather than cloned.
    let mut keys: Vec<ReferenceIndexKey> = Vec::with_capacity(entries.len());
    for (key, count) in entries {
        match index.by_key.get_mut(&key) {
            Some(per_uri) => {
                per_uri.insert(Arc::clone(&uri), count);
            }
            None => {
                let mut per_uri = FxMap::default();
                per_uri.insert(Arc::clone(&uri), count);
                index.by_key.insert(key.clone(), per_uri);
            }
        }
        keys.push(key);
    }
    index.uri_keys.insert(uri, keys);
}

/// How many references to each member name a file currently contributes.
fn member_contributions(index: &ReferenceIndexInner, uri: &str) -> AtomMap<u32> {
    let mut counts = AtomMap::default();
    let Some(keys) = index.uri_keys.get(uri) else {
        return counts;
    };
    for key in keys {
        let ReferenceIndexKey::Member { name, .. } = key else {
            continue;
        };
        let count = index
            .by_key
            .get(key)
            .and_then(|entries| entries.get(uri))
            .copied()
            .unwrap_or(0);
        *counts.entry(atom(name)).or_insert(0) += count;
    }
    counts
}

/// The same tally, taken from the entries a file is about to be indexed
/// under rather than from the index itself.
fn member_contributions_of_entries(entries: &[(ReferenceIndexKey, u32)]) -> AtomMap<u32> {
    let mut counts = AtomMap::default();
    for (key, count) in entries {
        let ReferenceIndexKey::Member { name, .. } = key else {
            continue;
        };
        *counts.entry(atom(name)).or_insert(0) += count;
    }
    counts
}

fn evict_reference_index_uri_locked(index: &mut ReferenceIndexInner, uri: &str) {
    index.resolved_members.remove(uri);
    let Some(keys) = index.uri_keys.remove(uri) else {
        return;
    };
    for key in keys {
        if let Some(entries) = index.by_key.get_mut(&key) {
            entries.remove(uri);
            if entries.is_empty() {
                index.by_key.remove(&key);
            }
        }
    }
}

fn occurrences_for_key(index: &ReferenceIndexInner, key: &ReferenceIndexKey) -> usize {
    index
        .get(key)
        .map(|entries| entries.values().map(|&count| count as usize).sum())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
