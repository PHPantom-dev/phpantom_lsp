//! Refreshing the dormant Laravel string-key spans whose meaning depends
//! on what the workspace declares.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::Backend;
use crate::symbol_map::{StringKeyDependency, SymbolMap};

use crate::parser::ast_publish::PreparedAstIndexUpdate;

impl Backend {
    /// Whether the workspace declares the symbol that keeps a dormant Laravel
    /// span from meaning what Laravel would make of it.
    fn string_key_dependency_exists(&self, dependency: StringKeyDependency) -> bool {
        match dependency {
            StringKeyDependency::Function(name) => self.has_indexed_function(name.as_str()),
            StringKeyDependency::Class(name) => self.has_indexed_class(name.as_str()),
        }
    }

    /// Clone and reconcile only published maps whose dormant Laravel spans
    /// depend on one of `affected`. Passing `None` is reserved for rare
    /// workspace purges where several declaration indexes changed together.
    fn refreshed_laravel_candidate_maps(
        &self,
        affected: Option<&HashSet<StringKeyDependency>>,
        excluded_uris: &HashSet<&str>,
    ) -> Vec<(String, Arc<SymbolMap>)> {
        let candidates: Vec<(String, Arc<SymbolMap>)> = self
            .files
            .read()
            .iter()
            .filter(|(uri, _)| !excluded_uris.contains(uri.as_str()))
            .filter_map(|(uri, state)| Some((uri, state.symbol_map.as_ref()?)))
            .filter(|(_, map)| map.has_conditional_string_key_dependency(affected))
            .map(|(uri, map)| (uri.clone(), Arc::clone(map)))
            .collect();
        let mut dependency_presence = HashMap::new();
        candidates
            .into_iter()
            .filter_map(|(uri, map)| {
                let mut dependency_exists = |dependency| {
                    *dependency_presence
                        .entry(dependency)
                        .or_insert_with(|| self.string_key_dependency_exists(dependency))
                };
                if !map.conditional_string_key_spans_need_refresh(affected, &mut dependency_exists)
                {
                    return None;
                }
                let mut refreshed = map.as_ref().clone();
                let changed =
                    refreshed.refresh_conditional_string_key_spans(affected, dependency_exists);
                debug_assert!(changed);
                Some((uri, Arc::new(refreshed)))
            })
            .collect()
    }

    /// Publish refreshed conditional maps and keep their reference-index
    /// entries in the same generation. Used after discovery-index rebuilds;
    /// normal AST batches fold refreshed maps into their existing reindex.
    pub(crate) fn refresh_all_published_laravel_candidates(&self) -> bool {
        self.laravel.string_key_cache.write().routes = None;
        let refreshed = self.refreshed_laravel_candidate_maps(None, &HashSet::new());
        if refreshed.is_empty() {
            return false;
        }
        self.reindex_references_for_symbol_maps_batch(refreshed.clone());
        self.refresh_laravel_config_writes(
            refreshed
                .iter()
                .map(|(uri, map)| (uri.as_str(), map.as_ref())),
        );
        self.publish_symbol_maps(refreshed);
        // The refreshed maps decide which string keys those files check.
        self.diag.epoch.note_change();
        true
    }

    /// Activate a batch's prospective Laravel spans against the declarations
    /// it published, and refresh the published maps of other files whose
    /// dormant spans depend on a name the batch declared or dropped.
    ///
    /// Returns those other files' refreshed maps, still to be reindexed and
    /// published.
    pub(crate) fn refresh_batch_laravel_candidates(
        &self,
        prepared: &mut [PreparedAstIndexUpdate],
        all_old_fqns: &[String],
        all_new_fqns: &[String],
    ) -> Vec<(String, Arc<SymbolMap>)> {
        // The batch declarations are now visible. Activate its prospective
        // Laravel spans against that final state, not the incomplete index
        // that happened to exist while parallel workers parsed the files.
        {
            let mut dependency_presence = HashMap::new();
            for update in prepared.iter_mut() {
                let changed = Arc::make_mut(&mut update.symbol_map)
                    .refresh_conditional_string_key_spans(None, |dependency| {
                        *dependency_presence
                            .entry(dependency)
                            .or_insert_with(|| self.string_key_dependency_exists(dependency))
                    });
                // The worker built the file's reference entries from the
                // spans as they stood before this refresh.
                if changed {
                    update.reference_entries = None;
                }
            }
        }

        // Only declaration names that can gate a candidate trigger a scan of
        // the published maps. Function signatures and ordinary class edits
        // therefore retain the existing O(batch) publication cost.
        let mut affected_laravel_dependencies = HashSet::new();
        for fqn in all_old_fqns.iter().chain(all_new_fqns) {
            // A global declaration can shadow a facade in an unchanged route file.
            if fqn.eq_ignore_ascii_case("Route") || fqn.eq_ignore_ascii_case("Auth") {
                self.laravel.string_key_cache.write().routes = None;
            }
            if let Some(dependency) = StringKeyDependency::root_facade(fqn) {
                affected_laravel_dependencies.insert(dependency);
            }
        }
        for update in prepared.iter() {
            for fqn in update
                .old_function_fqns
                .iter()
                .chain(&update.new_function_fqns)
            {
                if let Some(dependency) = StringKeyDependency::namespaced_auth(fqn) {
                    affected_laravel_dependencies.insert(dependency);
                }
            }
        }
        if affected_laravel_dependencies.is_empty() {
            return Vec::new();
        }
        let prepared_uris: HashSet<&str> =
            prepared.iter().map(|update| update.uri.as_str()).collect();
        self.refreshed_laravel_candidate_maps(Some(&affected_laravel_dependencies), &prepared_uris)
    }
}
