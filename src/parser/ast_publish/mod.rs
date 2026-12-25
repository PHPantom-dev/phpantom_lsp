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
use crate::names::OwnedResolvedNames;
use crate::reference_index::ReferenceEntries;
use crate::symbol_map::SymbolMap;
use crate::types::{ClassInfo, DefineInfo, FunctionInfo, NamespaceSpan};

use super::ast_update::TemplateLowering;
use super::index_update::AstIndexUpdate;

mod globals;
mod invalidation;

/// An [`AstIndexUpdate`] alongside what the same file contributed on its
/// previous parse, which the publication replaces.
pub(crate) struct PreparedAstIndexUpdate {
    pub(crate) uri: String,
    parse_errors: Vec<ParseErrorEntry>,
    pub(crate) old_classes: Vec<Arc<ClassInfo>>,
    pub(crate) old_fqns: Vec<String>,
    pub(crate) new_fqns: Vec<String>,
    /// The anonymous classes this file declared on its *previous*
    /// parse, which `old_fqns` deliberately leaves out because they
    /// never reach the declaration index.  They do occupy the
    /// resolved-class cache, so they still have to be evicted from it.
    /// Empty on a first parse, where nothing can be cached yet.
    old_anon_fqns: Vec<String>,
    classes: Vec<Arc<ClassInfo>>,
    /// Still declared, though the parse lacks them (see
    /// [`AstIndexUpdate::held_classes`]).
    held_classes: Vec<Arc<ClassInfo>>,
    use_map: HashMap<String, String>,
    symbol_imports: crate::types::SymbolImports,
    resolved_names: Arc<OwnedResolvedNames>,
    pest_uses: Option<Arc<[String]>>,
    namespace_spans: Vec<NamespaceSpan>,
    functions: Vec<FunctionInfo>,
    defines: Vec<(String, DefineInfo)>,
    pub(crate) symbol_map: Arc<SymbolMap>,
    /// Built by the parse worker, or `None` when the publication has to
    /// build them (see [`AstIndexUpdate::reference_entries`]).
    pub(crate) reference_entries: Option<ReferenceEntries>,
    template: Option<TemplateLowering>,
    pub(crate) old_function_fqns: Vec<String>,
    old_define_names: Vec<String>,
    pub(crate) new_function_fqns: Vec<String>,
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

        #[cfg(feature = "doctrine")]
        let mut connections_changed = false;
        #[cfg(not(feature = "doctrine"))]
        let connections_changed = false;
        for update in &updates {
            self.note_tempest_php_change(&update.uri);
            #[cfg(feature = "doctrine")]
            {
                connections_changed |= crate::doctrine::connection::record(
                    &self.doctrine_connections,
                    &update.uri,
                    update.doctrine_connections.clone(),
                );
            }
        }

        let old_classes_by_update: Vec<Vec<Arc<ClassInfo>>> = updates
            .iter()
            .map(|update| self.symbols.classes_declared_by(&update.uri))
            .collect();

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
        let mut class_aliases = Vec::new();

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
            let classes: Vec<Arc<ClassInfo>> = update.classes;
            let new_fqns: Vec<String> = classes
                .iter()
                .chain(&update.held_classes)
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
            class_aliases.push((update.uri.clone(), update.class_aliases));

            prepared.push(PreparedAstIndexUpdate {
                uri: update.uri,
                parse_errors: update.parse_errors,
                old_classes,
                old_fqns,
                new_fqns,
                old_anon_fqns,
                classes,
                held_classes: update.held_classes,
                use_map: update.use_map,
                symbol_imports: update.symbol_imports,
                resolved_names: update.resolved_names,
                pest_uses: update.pest_uses,
                namespace_spans: update.namespace_spans,
                functions: update.functions,
                defines: update.defines,
                symbol_map: update.symbol_map,
                reference_entries: update.reference_entries,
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
                for class in update.classes.iter().chain(&update.held_classes) {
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
        // The names a lookup missed before this batch declared them.
        let mut appeared: Vec<Atom> = Vec::new();
        {
            let nf_cache = self.symbols.class_not_found_cache.read();
            if !nf_cache.is_empty() {
                drop(nf_cache);
                let mut nf_cache = self.symbols.class_not_found_cache.write();
                for fqn in &all_new_fqns {
                    if nf_cache.remove(fqn) {
                        appeared.push(crate::resolution_deps::dep_key(fqn));
                    }
                }
            }
        }

        for (uri, aliases) in class_aliases {
            self.publish_class_aliases(&uri, aliases);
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
        let any_function_changed =
            self.publish_batch_globals(&mut prepared, &mut changed_names, &mut appeared);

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
            let mut held = self.symbols.held_classes.write();
            let mut parsed_uris = self.parsed_uris.write();
            for update in &mut prepared {
                if !update.held_classes.is_empty() {
                    held.insert(update.uri.clone(), std::mem::take(&mut update.held_classes));
                } else if !held.is_empty() {
                    held.remove(&update.uri);
                }
                uri_classes.insert(update.uri.clone(), std::mem::take(&mut update.classes));
                parsed_uris.insert(update.uri.clone());
            }
        }

        // The batch's own symbol maps have their prospective Laravel spans
        // activated against the declarations published above before they
        // go out with the rest of each file's state.
        let refreshed_existing =
            self.refresh_batch_laravel_candidates(&mut prepared, &all_old_fqns, &all_new_fqns);
        let reference_items: Vec<(String, Arc<SymbolMap>, Option<ReferenceEntries>)> = prepared
            .iter_mut()
            .map(|update| {
                (
                    update.uri.clone(),
                    Arc::clone(&update.symbol_map),
                    update.reference_entries.take(),
                )
            })
            .chain(
                refreshed_existing
                    .iter()
                    .map(|(uri, map)| (uri.clone(), Arc::clone(map), None)),
            )
            .collect();
        self.publish_file_states(&mut prepared);
        self.forget_laravel_keys_read_before(&prepared, &evicted_fqns);
        self.publish_symbol_maps(refreshed_existing.iter().cloned());

        self.repopulate_resolved_classes(&evicted_fqns);

        let structural_changed = any_signature_changed || any_function_changed;
        if any_signature_changed {
            self.symbols.note_subtype_change();
            self.forget_laravel_class_catalogs();
        }
        if structural_changed {
            self.invalidate_signature_dependents(&changed_names);
        } else {
            for update in &prepared {
                self.evict_typed_receiver_spans(&update.uri);
                self.evict_morph_column_spans(&update.uri);
            }
        }

        self.evict_batch_static_writes(&prepared, &appeared);

        // What a query's DQL selects is fetched as the connection's driver
        // gives it, in every file.
        if connections_changed {
            self.clear_resolved_class_cache();
        }
        let changed = structural_changed || connections_changed || !refreshed_existing.is_empty();

        self.reindex_references_with_entries(reference_items);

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
            self.note_declarations(&update.uri, &update.symbol_map);
            self.note_wordpress_hooks(&update.uri, &update.symbol_map);
            self.note_wordpress_template_renders(&update.uri, &update.symbol_map);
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
        // Still under the file lock: a file put to sleep between the two
        // steps would be taken out of both.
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
            self.note_declarations(&uri, &map);
            self.note_wordpress_hooks(&uri, &map);
            self.note_wordpress_template_renders(&uri, &map);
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
}
