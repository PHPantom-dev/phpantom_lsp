//! Publishing parsed files into the backend's indexes.
//!
//! [`super::index_update`] builds an [`AstIndexUpdate`] from a file's
//! parse; this module publishes a batch of them in one pass: class
//! declarations,
//! standalone functions and `define()` constants, the reverse-inheritance
//! index, the resolved-class cache, each file's imports and namespaces,
//! and its symbol map, with the string-key spans whose meaning depends
//! on what the workspace declares refreshed against the result.

use std::collections::HashMap;
use std::sync::Arc;

use crate::Backend;
use crate::ParseErrorEntry;
use crate::atom::Atom;
use crate::class_lookup::Fqn;
use crate::names::OwnedResolvedNames;
use crate::symbol_map::SymbolMap;
use crate::types::{ClassInfo, DefineInfo, FunctionInfo, NamespaceSpan};

use super::ast_update::TemplateLowering;
use super::index_update::AstIndexUpdate;

mod globals;
mod laravel_candidates;

/// An [`AstIndexUpdate`] alongside what the same file contributed on its
/// previous parse, which the publication replaces.
struct PreparedAstIndexUpdate {
    uri: String,
    parse_errors: Vec<ParseErrorEntry>,
    old_classes: Vec<Arc<ClassInfo>>,
    old_fqns: Vec<String>,
    new_fqns: Vec<String>,
    /// The anonymous classes this file declared on its *previous*
    /// parse, which `old_fqns` deliberately leaves out because they
    /// never reach the declaration index.  They do occupy the
    /// resolved-class cache, so they still have to be evicted from it.
    /// Empty on a first parse, where nothing can be cached yet.
    old_anon_fqns: Vec<String>,
    classes: Vec<Arc<ClassInfo>>,
    use_map: HashMap<String, String>,
    symbol_imports: crate::types::SymbolImports,
    resolved_names: Arc<OwnedResolvedNames>,
    pest_uses: Option<Arc<[String]>>,
    namespace_spans: Vec<NamespaceSpan>,
    functions: Vec<FunctionInfo>,
    defines: Vec<(String, DefineInfo)>,
    symbol_map: Arc<SymbolMap>,
    template: Option<TemplateLowering>,
    old_function_fqns: Vec<String>,
    old_define_names: Vec<String>,
    new_function_fqns: Vec<String>,
    new_define_names: Vec<String>,
}

fn class_info_fqn(class: &ClassInfo) -> String {
    match &class.file_namespace {
        Some(ns) if !ns.is_empty() => format!("{}\\{}", ns, class.name),
        _ => class.name.to_string(),
    }
}

impl Backend {
    /// Publish a batch of parsed files into every index.
    ///
    /// Returns whether anything other files depend on changed: a class or
    /// function signature, or the meaning of another file's string-key
    /// spans.
    pub(crate) fn apply_ast_index_updates_batch(&self, updates: Vec<AstIndexUpdate>) -> bool {
        if updates.is_empty() {
            return false;
        }

        // Held until every index below is written, so that a slow pass
        // running alongside never keeps a result read partly before this
        // publication and partly after it.
        let _publication = self
            .diag
            .epoch
            .begin_publication(updates.iter().map(|update| update.uri.as_str()));

        let mut connections_changed = false;
        for update in &updates {
            self.note_tempest_php_change(&update.uri);
            connections_changed |= crate::doctrine::connection::record(
                &self.doctrine_connections,
                &update.uri,
                update.doctrine_connections.clone(),
            );
        }

        let old_classes_by_update: Vec<Vec<Arc<ClassInfo>>> = {
            let uri_classes = self.symbols.uri_classes_index.read();
            updates
                .iter()
                .map(|update| uri_classes.get(&update.uri).cloned().unwrap_or_default())
                .collect()
        };

        // Recall the standalone functions and defines each file contributed
        // on its previous parse so that symbols an edit deleted or renamed
        // can be evicted from the global maps.  Without this, deleting or
        // renaming a `function foo()` or `define('X', …)` leaves the old
        // entry behind for the whole session (stale completion, hover, and
        // go-to-definition).
        let old_globals_by_update: Vec<(Vec<String>, Vec<String>)> = {
            let uri_globals = self.symbols.uri_globals_index.read();
            updates
                .iter()
                .map(|update| uri_globals.get(&update.uri).cloned().unwrap_or_default())
                .collect()
        };

        let mut prepared = Vec::with_capacity(updates.len());
        let mut all_old_fqns = Vec::new();
        let mut all_new_fqns = Vec::new();
        let mut all_classes = Vec::new();

        for ((update, old_classes), (old_function_fqns, old_define_names)) in updates
            .into_iter()
            .zip(old_classes_by_update)
            .zip(old_globals_by_update)
        {
            let old_fqns: Vec<String> = old_classes
                .iter()
                .filter(|class| !class.name.starts_with("__anonymous@"))
                .map(|class| class_info_fqn(class))
                .collect();
            let classes: Vec<Arc<ClassInfo>> = crate::types::into_arcs(update.classes);
            let new_fqns: Vec<String> = classes
                .iter()
                .filter(|class| !class.name.starts_with("__anonymous@"))
                .map(|class| class.fqn().to_string())
                .collect();
            let old_anon_fqns: Vec<String> = old_classes
                .iter()
                .filter(|class| class.name.starts_with("__anonymous@"))
                .map(|class| class.fqn().to_string())
                .collect();

            all_old_fqns.extend(old_fqns.iter().cloned());
            all_new_fqns.extend(new_fqns.iter().cloned());
            all_classes.extend(classes.iter().cloned());

            prepared.push(PreparedAstIndexUpdate {
                uri: update.uri,
                parse_errors: update.parse_errors,
                old_classes,
                old_fqns,
                new_fqns,
                old_anon_fqns,
                classes,
                use_map: update.use_map,
                symbol_imports: update.symbol_imports,
                resolved_names: update.resolved_names,
                pest_uses: update.pest_uses,
                namespace_spans: update.namespace_spans,
                functions: update.functions,
                defines: update.defines,
                symbol_map: update.symbol_map,
                template: update.template,
                old_function_fqns,
                old_define_names,
                new_function_fqns: Vec::new(),
                new_define_names: Vec::new(),
            });
        }

        all_old_fqns.sort();
        all_old_fqns.dedup();
        all_new_fqns.sort();
        all_new_fqns.dedup();

        // Names this batch took over from a file that previously won them.
        // Their entries in the fqn-keyed derived indexes below belong to the
        // old owner and have to be cleared; every other name this batch
        // declares either had no owner (nothing to clear) or kept the one it
        // had.  Collecting them keeps first-parse indexing off the per-fqn
        // full-map scan that eviction costs.
        let mut reowned_fqns: Vec<String> = Vec::new();

        self.symbols.with_class_declarations(|decls| {
            // Withdraw the declarations this parse no longer makes.  A name
            // another file also declares is handed to that file rather than
            // disappearing with this one; `all_old_fqns` mixes together
            // every URI's prior declarations, so dropping by fqn alone would
            // also delete a different file's still-valid entry whenever a
            // losing duplicate gets reparsed on its own.
            for update in &prepared {
                for old_fqn in &update.old_fqns {
                    if update.new_fqns.contains(old_fqn) {
                        continue;
                    }
                    decls.withdraw(old_fqn, &update.uri);
                }
            }

            // A package may declare the same class in more than one file
            // behind a `class_exists` guard — Carbon ships an empty
            // `DatePeriodBase` alongside one that carries the pre-8.2
            // properties.  Both get declared, and the lowest-sorting URI
            // wins, instead of whichever parse worker happened to finish
            // last deciding the members the name resolves to (and the
            // diagnostics that follow) anew on every run.
            for update in &prepared {
                for class in &update.classes {
                    if class.name.starts_with("__anonymous@") {
                        continue;
                    }
                    let fqn = class.fqn();
                    if decls.declare(&fqn, &update.uri, class).reowned {
                        reowned_fqns.push(fqn.to_string());
                    }
                }
            }
        });
        {
            let nf_cache = self.symbols.class_not_found_cache.read();
            if !nf_cache.is_empty() {
                drop(nf_cache);
                let mut nf_cache = self.symbols.class_not_found_cache.write();
                for fqn in &all_new_fqns {
                    nf_cache.remove(fqn);
                }
            }
        }

        // Retire memoised lookups: this parse repointed every FQN the file
        // declares, dropped the ones it no longer does, and un-cached their
        // negatives.  It has to come after all three, or a lookup that read
        // the new generation could still see a negative about to be cleared
        // and memoise it as fresh.
        self.symbols.note_class_lookup_change();

        // The names whose declarations this batch changed, for the caches
        // that can be invalidated by dependency rather than wholesale.
        let mut changed_names: Vec<Atom> = Vec::new();
        let any_function_changed = self.publish_batch_globals(&mut prepared, &mut changed_names);

        // These two indexes are keyed by fqn, so they have to be refilled
        // from whichever declaration won the tie-break above rather than
        // from this batch's classes.  When a batch reparses (or drops) the
        // losing copy of a duplicated name, the winner is not in
        // `all_classes`, and populating from the batch would leave
        // go-to-implementation disagreeing with the class index about which
        // declaration the name refers to.
        let evict_fqns = if reowned_fqns.is_empty() {
            all_old_fqns.clone()
        } else {
            let mut fqns = all_old_fqns.clone();
            fqns.extend(reowned_fqns.iter().cloned());
            fqns.sort();
            fqns.dedup();
            fqns
        };

        let winning_classes: Vec<Arc<ClassInfo>> = {
            let fqn_idx = self.symbols.fqn_class_index.read();
            all_new_fqns
                .iter()
                .chain(
                    evict_fqns
                        .iter()
                        .filter(|fqn| all_new_fqns.binary_search(fqn).is_err()),
                )
                .filter_map(|fqn| fqn_idx.get(fqn).map(Arc::clone))
                .chain(
                    all_classes
                        .iter()
                        .filter(|class| class.name.starts_with("__anonymous@"))
                        .map(Arc::clone),
                )
                .collect()
        };

        self.symbols.withdraw_inheritance(&evict_fqns);
        self.symbols.index_inheritance(&winning_classes);

        let (any_signature_changed, evicted_fqns) =
            self.evict_batch_resolved_classes(&prepared, &reowned_fqns, &mut changed_names);

        {
            let mut uri_classes = self.symbols.uri_classes_index.write();
            let mut parsed_uris = self.parsed_uris.write();
            for update in &mut prepared {
                uri_classes.insert(update.uri.clone(), std::mem::take(&mut update.classes));
                parsed_uris.insert(update.uri.clone());
            }
        }

        // The batch's own symbol maps have their prospective Laravel spans
        // activated against the declarations published above before they
        // go out with the rest of each file's state.
        let refreshed_existing =
            self.refresh_batch_laravel_candidates(&mut prepared, &all_old_fqns, &all_new_fqns);
        let reference_items: Vec<(String, Arc<SymbolMap>)> = prepared
            .iter()
            .map(|update| (update.uri.clone(), Arc::clone(&update.symbol_map)))
            .chain(refreshed_existing.iter().cloned())
            .collect();
        self.publish_file_states(&mut prepared);
        self.publish_symbol_maps(refreshed_existing.iter().cloned());

        self.repopulate_resolved_classes(&evicted_fqns);

        let structural_changed = any_signature_changed || any_function_changed;
        if any_signature_changed {
            // A class can become a model or validation rule through an
            // ancestor, even if it was not part of the previous catalog.
            let mut cache = self.laravel.string_key_cache.write();
            cache.validation_rules = None;
            // A newly resolvable provider may delegate registrations to helpers.
            cache.rate_limiters = None;
        }
        if structural_changed {
            self.invalidate_signature_dependents(&changed_names);
        } else {
            for update in &prepared {
                self.evict_typed_receiver_spans(&update.uri);
                self.evict_morph_column_spans(&update.uri);
            }
        }

        // What a query's DQL selects is fetched as the connection's driver
        // gives it, in every file.
        if connections_changed {
            self.clear_resolved_class_cache();
        }
        let changed = structural_changed || connections_changed || !refreshed_existing.is_empty();

        self.reindex_references_for_symbol_maps_batch(reference_items);

        // Runtime writes follow every published map, including unedited
        // files whose facade alias was shadowed or restored by this batch.
        self.refresh_laravel_config_writes(
            prepared
                .iter()
                .map(|update| (update.uri.as_str(), update.symbol_map.as_ref()))
                .chain(
                    refreshed_existing
                        .iter()
                        .map(|(uri, map)| (uri.as_str(), map.as_ref())),
                ),
        );

        changed
    }

    /// Replace each batch file's [`FileState`](crate::file_state::FileState)
    /// with what its parse produced, all of it at once.
    ///
    /// A parse that lowered no template keeps the lowering the file already
    /// had.
    fn publish_file_states(&self, prepared: &mut [PreparedAstIndexUpdate]) {
        // The Drupal fields the batch changed go once, after the lock.
        let _fields = self.drupal_field_flush();
        let mut files = self.files.write();
        for update in prepared.iter_mut() {
            let template = match update.template.take() {
                Some(blade) => Some(crate::file_state::TemplateFileState {
                    virtual_php: blade.virtual_php,
                    source_map: Arc::new(blade.source_map),
                }),
                None => files.get(&update.uri).and_then(|old| old.template.clone()),
            };
            self.note_symfony_declarations(&update.uri, &update.symbol_map);
            self.note_wordpress_hooks(&update.uri, &update.symbol_map);
            let state = crate::file_state::FileState {
                symbol_map: Some(Arc::clone(&update.symbol_map)),
                parse_errors: std::mem::take(&mut update.parse_errors),
                use_map: std::mem::take(&mut update.use_map),
                symbol_imports: std::mem::take(&mut update.symbol_imports),
                resolved_names: Some(Arc::clone(&update.resolved_names)),
                namespaces: std::mem::take(&mut update.namespace_spans),
                pest_uses: update.pest_uses.take(),
                template,
                // Stamped by `update_ast` once the whole batch is published,
                // so a request that finds the stamp also finds the classes.
                parsed_buffer: None,
            };
            files.insert(update.uri.clone(), Arc::new(state));
        }
        drop(files);
        if !self.dormant_files.read().is_empty() {
            let mut dormant = self.dormant_files.write();
            for update in prepared.iter() {
                dormant.remove(&update.uri);
            }
        }
    }

    /// Swap refreshed symbol maps into the states of files that were not
    /// re-parsed, leaving the rest of each state as it was.
    pub(crate) fn publish_symbol_maps(
        &self,
        maps: impl IntoIterator<Item = (String, Arc<SymbolMap>)>,
    ) {
        let _fields = self.drupal_field_flush();
        let mut files = self.files.write();
        for (uri, map) in maps {
            self.note_symfony_declarations(&uri, &map);
            self.note_wordpress_hooks(&uri, &map);
            let state = match files.get(&uri) {
                Some(state) => state.with_symbol_map(map),
                None => crate::file_state::FileState {
                    symbol_map: Some(map),
                    ..Default::default()
                },
            };
            files.insert(uri, Arc::new(state));
        }
    }

    /// Record a parse that failed before it produced anything but `errors`.
    ///
    /// Whatever an earlier parse of the file published stays, so features
    /// keep answering from it until a parse succeeds.
    pub(crate) fn publish_parse_failure(&self, uri: &str, errors: Vec<ParseErrorEntry>) {
        let mut files = self.files.write();
        let state = match files.get(uri) {
            Some(old) => crate::file_state::FileState {
                parse_errors: errors,
                ..old.as_ref().clone()
            },
            None => crate::file_state::FileState {
                parse_errors: errors,
                ..Default::default()
            },
        };
        files.insert(uri.to_string(), Arc::new(state));
    }

    /// Evict the classes a batch changed from the resolved-class cache,
    /// with signature-level granularity.  Full indexing usually hits the
    /// first-parse fast path (`old_fqns` is empty), so this stays cheap
    /// during background indexing while preserving edit-time semantics.
    ///
    /// Adds every changed and evicted name to `changed_names`.  Returns
    /// whether any class signature changed, and the evicted names, sorted.
    fn evict_batch_resolved_classes(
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
                changed_names.push(crate::resolution_deps::dep_key(fqn));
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
                for fqn in &update.old_anon_fqns {
                    changed_names.push(crate::resolution_deps::dep_key(fqn));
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
                            changed_names.push(crate::resolution_deps::dep_key(fqn));
                            evicted_fqns.extend(crate::virtual_members::evict_fqn(&mut cache, fqn));
                            any_signature_changed = true;
                        }
                    }
                }

                for fqn in &update.new_fqns {
                    if !update.old_fqns.contains(fqn) {
                        reparented.push(fqn);
                        changed_names.push(crate::resolution_deps::dep_key(fqn));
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
        changed_names.extend(
            evicted_fqns
                .iter()
                .map(|fqn| crate::resolution_deps::dep_key(fqn)),
        );
        changed_names.sort_unstable();
        changed_names.dedup();

        (any_signature_changed, evicted_fqns)
    }

    /// Resolve the classes [`Self::evict_batch_resolved_classes`] evicted
    /// again, dependencies first, so the next request finds them cached.
    fn repopulate_resolved_classes(&self, evicted_fqns: &[String]) {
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

    /// Drop what other files cached about the signatures a batch changed.
    fn invalidate_signature_dependents(&self, changed_names: &[Atom]) {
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
        self.laravel.morph_column_spans_cache.write().clear();
    }
}
