//! Refreshing the dormant Laravel string-key spans whose meaning depends
//! on what the workspace declares.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::Backend;
use crate::class_lookup::{Fqn, is_subtype_of};
use crate::php_type::PhpType;
use crate::symbol_map::{StringKeyDependency, SymbolMap};

use crate::parser::ast_publish::PreparedAstIndexUpdate;

impl Backend {
    /// Whether the workspace declares the symbol that keeps a dormant Laravel
    /// span from meaning what Laravel would make of it.
    fn string_key_dependency_exists(&self, dependency: StringKeyDependency) -> bool {
        match dependency {
            StringKeyDependency::Function(name) => self.has_indexed_function(name.as_str()),
            StringKeyDependency::Class(name) => self.facade_alias_shadowed(name.as_str()),
        }
    }

    /// Whether a global class of the project's own takes over `facade`, the
    /// root alias of the facade of that name, spelled as Laravel does.
    ///
    /// Laravel's alias is only registered when nothing by that name exists,
    /// so such a class is what a bare `Route::` reaches. One that extends the
    /// facade (laravel-ide-helper writes these) still forwards every static
    /// call to it, so it shadows nothing. An indexed class that cannot be
    /// read is taken to shadow the alias.
    pub(crate) fn facade_alias_shadowed(&self, facade: &str) -> bool {
        if !self.has_indexed_class(facade) {
            return false;
        }
        // The declarations alone answer this. Going through the framework
        // load hooks would rebuild their indexes in the middle of a
        // publication.
        let loader = |name: Fqn<'_>| self.find_indexed_class(&PhpType::parse(&name));
        let Some(class) = loader(Fqn::new(facade)) else {
            // A class only another Composer project has shadows nothing here.
            let scope = crate::resolution::project_scope::active();
            return scope.is_none_or(|scope| {
                let uris = self.symbols.fqn_uri_index.read();
                uris.get(facade).is_some_and(|uri| scope.sees(uri))
            });
        };
        !is_subtype_of(
            &class,
            &format!("Illuminate\\Support\\Facades\\{facade}"),
            &loader,
        )
    }

    /// The root facade aliases whose global class reaches one of `changed`
    /// through its parents, so that editing a base class settles again
    /// whether the class below it still extends the facade.
    ///
    /// Reads only parsed classes: one nobody has parsed has not been asked
    /// about yet.
    fn facade_aliases_below(&self, changed: &[&String]) -> Vec<StringKeyDependency> {
        let classes = self.symbols.fqn_class_index.read();
        StringKeyDependency::root_facade_names()
            .filter(|facade| {
                let mut seen = HashSet::new();
                let mut parent = classes.get(facade).and_then(|class| class.parent_class);
                while let Some(name) = parent {
                    if changed.iter().any(|fqn| fqn.eq_ignore_ascii_case(&name)) {
                        return true;
                    }
                    if !seen.insert(name) {
                        break;
                    }
                    parent = classes.get(&name).and_then(|class| class.parent_class);
                }
                false
            })
            .filter_map(StringKeyDependency::root_facade)
            .collect()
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
        self.laravel.string_key_cache.write().forget_routes();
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
        let changed_classes: Vec<&String> = all_old_fqns.iter().chain(all_new_fqns).collect();
        affected_laravel_dependencies.extend(
            changed_classes
                .iter()
                .filter_map(|fqn| StringKeyDependency::root_facade(fqn)),
        );
        affected_laravel_dependencies.extend(self.facade_aliases_below(&changed_classes));
        // A global declaration can shadow a facade in an unchanged route file.
        if ["Route", "Auth"].into_iter().any(|facade| {
            StringKeyDependency::root_facade(facade)
                .is_some_and(|dependency| affected_laravel_dependencies.contains(&dependency))
        }) {
            self.laravel.string_key_cache.write().forget_routes();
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
