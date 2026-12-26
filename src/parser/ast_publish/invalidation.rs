//! Retiring what the backend cached about the classes a batch changed: the
//! resolved-class cache entries, which are repopulated straight away, and
//! the per-file caches that depend on the changed signatures.

use crate::Backend;
use crate::atom::{Atom, AtomSet, atom};
use crate::class_lookup::Fqn;
use crate::resolution_deps::dep_key;
use crate::types::ClassInfo;
use std::sync::Arc;

use super::{PreparedAstIndexUpdate, class_info_fqn};

impl Backend {
    /// Evict the classes a batch changed from the resolved-class cache,
    /// with signature-level granularity.  Full indexing usually hits the
    /// first-parse fast path (`old_fqns` is empty), so this stays cheap
    /// during background indexing while preserving edit-time semantics.
    ///
    /// Adds every changed and evicted name to `changed_names`.  Returns
    /// whether any class signature changed, and the evicted names, sorted.
    pub(super) fn evict_batch_resolved_classes(
        &self,
        prepared: &[PreparedAstIndexUpdate],
        reowned_fqns: &[String],
        changed_names: &mut Vec<Atom>,
    ) -> (bool, Vec<String>) {
        let mut any_signature_changed = false;
        let mut evicted_fqns = Vec::new();
        // The classes whose parent, interfaces, or traits changed, which
        // the Drupal fields of an entity class are read through.
        let mut reparented: Vec<&str> = Vec::new();
        {
            let mut cache = self.resolved_class_cache.write();
            // A name this batch took over was resolved from the other file's
            // declaration, even when this is the taking file's first parse.
            for fqn in reowned_fqns {
                changed_names.push(dep_key(fqn));
                evicted_fqns.extend(crate::virtual_members::evict_fqn(&mut cache, fqn));
                any_signature_changed = true;
            }
            for update in prepared {
                // An anonymous class keeps its FQN across an edit that leaves
                // its opening brace where it was, so a cache entry from the
                // previous parse would keep answering for a body that has
                // since changed.  Comparing signatures is not worth it here:
                // the name is already offset-specific, so an edit that reaches
                // one at all has almost certainly changed it.
                // So does the name a multi-file Livewire component's class
                // is known by beyond its file.
                let named = if update.old_anon_fqns.is_empty() {
                    Vec::new()
                } else {
                    self.multi_file_class_names_in(&update.uri)
                };
                for fqn in update.old_anon_fqns.iter().chain(&named) {
                    changed_names.push(dep_key(fqn));
                    evicted_fqns.extend(crate::virtual_members::evict_fqn(&mut cache, fqn));
                    any_signature_changed = true;
                }

                if update.old_fqns.is_empty() {
                    reparented.extend(update.new_fqns.iter().map(String::as_str));
                    continue;
                }

                for fqn in &update.old_fqns {
                    let old_cls = update
                        .old_classes
                        .iter()
                        .find(|class| class_info_fqn(class) == *fqn);
                    let new_cls = update
                        .classes
                        .iter()
                        .chain(&update.held_classes)
                        .find(|class| class.fqn().as_str() == fqn);

                    match (old_cls, new_cls) {
                        (Some(old), Some(new)) if old.signature_eq(new) => {}
                        _ => {
                            if old_cls.zip(new_cls).is_none_or(|(old, new)| {
                                old.parent_class != new.parent_class
                                    || old.interfaces != new.interfaces
                                    || old.used_traits != new.used_traits
                            }) {
                                reparented.push(fqn);
                            }
                            changed_names.push(dep_key(fqn));
                            evicted_fqns.extend(crate::virtual_members::evict_fqn(&mut cache, fqn));
                            any_signature_changed = true;
                        }
                    }
                }

                for fqn in &update.new_fqns {
                    if !update.old_fqns.contains(fqn) {
                        reparented.push(fqn);
                        changed_names.push(dep_key(fqn));
                        evicted_fqns.extend(crate::virtual_members::evict_fqn(&mut cache, fqn));
                        any_signature_changed = true;
                    }
                }
            }
        }
        self.note_drupal_class_graph_changes(&reparented);
        evicted_fqns.sort();
        evicted_fqns.dedup();
        // A class whose own resolution was cached read its parents, traits,
        // and mixins from that cache rather than loading them, so it records
        // no dependency on the one that just changed.  The eviction above
        // already walked the cache's reverse-dependency graph to find every
        // such class; carrying its result into the changed set is what makes
        // the dependency-keyed invalidation of other files sound for
        // inheritance.
        changed_names.extend(evicted_fqns.iter().map(|fqn| dep_key(fqn)));
        changed_names.sort_unstable();
        changed_names.dedup();

        (any_signature_changed, evicted_fqns)
    }

    /// Resolve the classes [`Self::evict_batch_resolved_classes`] evicted
    /// again, dependencies first, so the next request finds them cached.
    pub(super) fn repopulate_resolved_classes(&self, evicted_fqns: &[String]) {
        if evicted_fqns.is_empty() {
            return;
        }

        // Population loads each class through `find_or_load_class`, so
        // the declarations lookups resolve to are the ones whose
        // dependencies decide the order.
        let sorted = {
            let fqn_idx = self.symbols.fqn_class_index.read();
            let iter = evicted_fqns
                .iter()
                .filter_map(|fqn| fqn_idx.get(fqn))
                .map(|class| (class.fqn().to_string(), class.as_ref()));
            crate::toposort::toposort_classes(iter)
        };

        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_class(&name) };
        crate::virtual_members::populate_from_sorted(
            &sorted,
            &self.resolved_class_cache,
            &class_loader,
        );
    }

    /// Drop the static property writes read from the bodies of a batch, or
    /// that looked for one of the names it is the first to declare, which
    /// no signature change reports.
    ///
    /// A file parsed for the first time with none of those is one a lookup
    /// led to, which read it the same way then.
    pub(super) fn evict_batch_static_writes(
        &self,
        prepared: &[PreparedAstIndexUpdate],
        appeared: &[Atom],
    ) {
        let reparsed: AtomSet = prepared
            .iter()
            .filter(|update| {
                !(update.old_classes.is_empty()
                    && update.old_function_fqns.is_empty()
                    && update.old_define_names.is_empty())
            })
            .map(|update| atom(&update.uri))
            .collect();
        if reparsed.is_empty() && appeared.is_empty() {
            return;
        }
        // The value of a constant can decide what a body calls, and its
        // lookup is not recorded.
        if prepared
            .iter()
            .any(|update| !update.old_define_names.is_empty())
        {
            self.static_writes.clear();
            return;
        }
        self.static_writes
            .evict(&reparsed, &appeared.iter().copied().collect());
    }

    /// Drop what other files cached about the signatures a batch changed.
    pub(super) fn invalidate_signature_dependents(&self, changed_names: &[Atom]) {
        self.member_completion_cache.lock().clear();
        // Exact member targets in other files may depend on the return or
        // property type that changed here, but only in the files whose
        // resolution consulted one of the names this parse changed.  A
        // signature keystroke in a controller would otherwise throw away
        // the receiver layer for every candidate file in the workspace
        // and make the next search rebuild all of it.  The edited file
        // itself is evicted when the batch's references are reindexed.
        self.retain_resolved_member_files(changed_names);
        // For the same reason an access in a file nothing touched can
        // start belonging to a different declaration, which the
        // per-file invalidation the reindex does cannot see.
        if !self.member_ref_counts.is_empty() {
            self.member_ref_counts.invalidate_locations_all();
        }
        // A receiver's type is settled against the classes of the whole
        // workspace, so a signature change anywhere can turn a call that
        // was not a render into one, or the other way round.
        // Retired here because `invalidate_container_index` only retires
        // them when a configurator's typed calls make the index depend on
        // signatures.
        self.retire_typed_receiver_spans();
        self.invalidate_container_index(true);
        self.clear_morph_column_spans();
    }
}
