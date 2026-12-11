//! AST update orchestration.
//!
//! This module contains the `update_ast` method that parses a PHP file
//! into an [`AstIndexUpdate`](super::index_update::AstIndexUpdate) and
//! publishes it through [`super::ast_publish`], then refreshes the
//! framework indexes the file feeds.  It also lowers templates to the
//! virtual PHP they are parsed as, and filters a background batch's
//! results before they publish.
use std::sync::Arc;

use crate::blade::call_site_inference::BladeScope;
use crate::names::OwnedResolvedNames;

use crate::Backend;

use super::index_update::{AstIndexParseResult, parse_with_errors, with_reusable_arena};

/// A template lowered to the virtual PHP everything else reads it as,
/// with the source map that carries positions back to the template.
pub(crate) struct TemplateLowering {
    pub(super) virtual_php: Arc<String>,
    pub(super) source_map: crate::template::source_map::TemplateSourceMap,
    /// The scope this lowering was seeded from, so a batch that outlives a
    /// newer scope written by call-site re-inference can be told apart from
    /// one still describing the current scope (see
    /// [`Backend::apply_ast_index_parse_results_batch`]).
    scope: Option<BladeScope>,
    tempest_scope: Option<Arc<crate::tempest::inference::Scope>>,
}

impl Backend {
    /// Update the uri_classes_index, use_map, and namespace_map for a given file URI
    /// by parsing its content.
    ///
    /// Returns `true` when at least one class signature in this file
    /// changed (or a class was added/removed), meaning other open files
    /// that reference those classes may have stale diagnostics.
    pub fn update_ast(&self, uri: &str, content: &str) -> bool {
        // The open buffer this parse reads, when `content` is its text,
        // which is what the state this parse publishes is stamped with.
        let buffer = self
            .open_files
            .read()
            .get(uri)
            .filter(|buffer| {
                (buffer.as_ptr() == content.as_ptr() && buffer.len() == content.len())
                    || buffer.as_str() == content
            })
            .map(Arc::downgrade);
        let template = self.lower_template(uri, content);
        let content_to_parse = template.as_ref().map_or_else(
            || Arc::new(content.to_string()),
            |lowering| Arc::clone(&lowering.virtual_php),
        );

        self.invalidate_laravel_string_keys(uri, content);
        self.refresh_blade_discovery(uri);
        self.refresh_blade_block_index(uri, content);

        // The mago-syntax parser contains `unreachable!()` and `.expect()`
        // calls that can panic on malformed PHP (e.g. partially-written
        // heredocs/nowdocs, which are common while editing).  Wrap the
        // entire parse + extraction in `catch_unwind` so a parser panic
        // doesn't crash the LSP server and produce a zombie process.
        //
        // On panic the file is simply skipped — no maps are updated, and
        // the user gets stale (but not missing) completions until the
        // file is saved in a parseable state.
        let content_owned = content_to_parse;
        let uri_owned = uri.to_string();

        let result = crate::util::catch_panic_unwind_safe("parse", uri, None, || {
            self.update_ast_inner(&uri_owned, content_owned, template, buffer)
        });

        // The refreshes below that rebuild from the registered provider list
        // share one read of it.
        let providers = crate::backend::laravel::ProvidersOnce::new(self);

        // Keep the Laravel macro index coherent with edits to files that
        // register macros.  Cheap no-op for files without a `macro(` call.
        self.refresh_laravel_macros(uri, content, &providers);

        // Keep the filesystem disk type coherent with edits to `config/` and
        // to files that register a `Storage::extend()` driver.
        self.refresh_laravel_storage_drivers(uri, content);

        // Keep the classes Drupal service providers give services, and the
        // services PHP code may define, coherent with edits to the files
        // that do.
        self.refresh_drupal_service_provider(uri, content);
        self.refresh_drupal_service_definitions(uri, content);

        // Keep the reverse pivot index coherent with edits to files that
        // declare (or previously declared) a many-to-many relationship.
        self.refresh_laravel_pivots(uri, content);

        // Keep the Artisan command index coherent with edits to command
        // files.  Cheap no-op for files that are not (and were not) commands.
        self.refresh_laravel_command_index(uri);

        // Keep the Eloquent morph map coherent with edits to the provider that
        // registers it.  Cheap no-op for files without a `morphMap(` call.
        self.refresh_laravel_morph_map(uri, content);

        // Keep the authorization gate index coherent with edits to the
        // provider that registers abilities and policies.  Cheap no-op for
        // files that mention neither `Gate` nor `$policies`.
        self.refresh_laravel_gates(uri, content);

        // Keep the listener and observer registrations coherent with edits
        // to the providers that register them.  Cheap no-op for files that
        // mention neither `listen` nor `observe`.
        self.refresh_laravel_events(uri, content);

        // Keep the middleware aliases and groups coherent with edits to the
        // files that register them.  Cheap no-op for files that spell none
        // of the registration methods or properties.
        self.refresh_laravel_middleware(uri, content);

        // Keep the container bindings, package config files, view and
        // translation directories, route files, and component namespaces
        // coherent with edits to the providers that register them.  Cheap
        // no-op for every file that is not a registered service provider.
        self.refresh_laravel_provider_resources(uri, content, &providers);

        // Keep the templates a Magento block names for itself coherent with
        // edits to it.  Cheap no-op outside a `Block` folder.
        self.note_magento_block_source(uri, content);

        match result {
            Some(changed) => changed,
            None => {
                // Parser panicked — store a single "could not parse" error
                // so the syntax-error diagnostic collector can report it.
                self.publish_parse_failure(
                    uri,
                    vec![("PHPantom could not parse this file".to_string(), 0, 0)],
                );
                false
            }
        }
    }

    /// Inner implementation of [`update_ast`] that performs the actual parse
    /// and publishes the resulting single-file update.
    ///
    /// An open file's parse is kept for the diagnostic pass this edit
    /// schedules and the requests that follow it (see
    /// [`Backend::kept_parse`]).
    ///
    /// `buffer` is the open buffer `content` is (or lowers from), stamped on
    /// the published state once everything the parse publishes is in place.
    fn update_ast_inner(
        &self,
        uri: &str,
        content: Arc<String>,
        template: Option<TemplateLowering>,
        buffer: Option<std::sync::Weak<String>>,
    ) -> bool {
        let (mut update, parsed) = if self.open_files.read().contains_key(uri) {
            let mut parse_errors = Vec::new();
            let parsed = super::ParsedFile::new(content, |arena, text| {
                let (errors, program) = parse_with_errors(arena, text);
                parse_errors = errors;
                program
            });
            let update = with_reusable_arena(parsed.content().len(), |arena| {
                self.ast_index_update_from(
                    arena,
                    uri,
                    parsed.content(),
                    parse_errors,
                    parsed.program(),
                )
            });
            (update, Some(parsed))
        } else {
            (self.build_ast_index_update(uri, &content), None)
        };
        update.template = template;
        // The resolved names go out with the state untouched (the symbol
        // map may be copied on the way), so they identify this parse's state.
        let published = buffer.is_some().then(|| Arc::clone(&update.resolved_names));
        let changed = self.apply_ast_index_updates_batch(vec![update]);
        if let Some(parsed) = parsed {
            self.keep_parse(uri, parsed);
        }
        if let (Some(buffer), Some(published)) = (buffer, published) {
            self.stamp_parsed_buffer(uri, &published, buffer);
        }
        changed
    }

    /// Record that the state `uri` holds was parsed from `buffer`, unless a
    /// parse of other text has replaced the state this parse published
    /// (identified by its `resolved_names`) since: two parses of one file
    /// can publish in either order, and the stamp must name the text the
    /// published state was built from.
    fn stamp_parsed_buffer(
        &self,
        uri: &str,
        resolved_names: &Arc<OwnedResolvedNames>,
        buffer: std::sync::Weak<String>,
    ) {
        let mut files = self.files.write();
        let Some(state) = files.get_mut(uri) else {
            return;
        };
        if !state
            .resolved_names
            .as_ref()
            .is_some_and(|published| Arc::ptr_eq(published, resolved_names))
        {
            return;
        }
        Arc::make_mut(state).parsed_buffer = Some(buffer);
    }

    /// Preprocess a Blade template into the virtual PHP everything else
    /// reads it as, and the source map the position translation rides on.
    ///
    /// Nothing is published here: the lowering travels with the parse of
    /// its virtual PHP and is published alongside the symbol map in
    /// [`Self::apply_ast_index_updates_batch`], so the two always describe
    /// the same text.
    ///
    /// Returns `None` for a file that is not a template, which is parsed
    /// as it stands.
    ///
    /// Seeds the template scope with the set cached by the refresh passes
    /// (post-index refresh, Blade did_open, caller save): the members of
    /// the component class backing the view, then the types its call sites
    /// imply, plus the class the view's `$this` is bound to.  Both variable
    /// sources sit below the template's own declarations, which the
    /// preprocessor gives priority.
    ///
    /// Neither is computed here: this runs on the parallel index/analyse
    /// workers, where scanning call sites is wasted (callers may not be
    /// parsed yet) and resolving their expression types from many threads
    /// at once has deadlocked against the batch-publish locks.  The serial
    /// refresh passes own the cache; this path only reads it.
    pub(crate) fn lower_template(&self, uri: &str, content: &str) -> Option<TemplateLowering> {
        if self.is_tempest_view(uri) {
            self.tempest
                .has_views
                .store(true, std::sync::atomic::Ordering::Relaxed);
            let scope = self.tempest.scopes.read().get(uri).cloned();
            let (virtual_php, source_map) = match scope.as_deref() {
                Some(scope) => {
                    crate::tempest::preprocessor::preprocess_with_scope(content, Some(scope))
                }
                None => crate::tempest::preprocessor::preprocess(content),
            };
            return Some(TemplateLowering {
                virtual_php: Arc::new(virtual_php),
                source_map,
                scope: None,
                tempest_scope: scope,
            });
        }
        if !self.is_blade_file(uri) {
            return None;
        }

        let injected = self
            .blade
            .injected_vars
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        let components = self.blade_component_resolver(&injected.components);
        // Read under the guard rather than cloned: the set is small but
        // this runs on every keystroke in a template, and nothing the
        // preprocessor does can write it back.
        let directives = self.blade.directives.read();
        let own_class = crate::blade::template_component_class(uri, content);
        let (virtual_php, source_map) = crate::blade::preprocessor::preprocess_template(
            content,
            &injected.vars,
            crate::blade::template_kind(uri, content),
            injected.this_class.as_deref(),
            own_class.as_deref(),
            Some(&components),
            &directives,
        );
        Some(TemplateLowering {
            virtual_php: Arc::new(virtual_php),
            source_map,
            scope: Some(injected),
            tempest_scope: None,
        })
    }

    pub(crate) fn parse_ast_index_update_for_index(
        &self,
        uri: &str,
        content: &str,
    ) -> AstIndexParseResult {
        let uri_owned = uri.to_string();
        // A template is indexed as the virtual PHP it lowers to, the same
        // way an open one is.  Parsing its own bytes leaves everything
        // Blade-specific as inline HTML, so the symbol map holds none of
        // the class references the template makes and rename, references,
        // and diagnostics all read it as empty.
        //
        // An open buffer is left alone: this batch reads the file from
        // disk, and `apply_ast_index_parse_results_batch` drops its result
        // for that reason.  Publishing virtual content from disk here
        // would leave it describing different text than the symbol map
        // `did_change` published, which is exactly what the rename's
        // `matches_source` check refuses to plan against.
        let template = if self.is_php_template(uri) && !self.open_files.read().contains_key(uri) {
            self.lower_template(uri, content)
        } else {
            None
        };
        let content = template
            .as_ref()
            .map_or(content, |lowering| lowering.virtual_php.as_str());

        match crate::util::catch_panic_unwind_safe("parse", uri, None, || {
            self.build_ast_index_update(uri, content)
        }) {
            Some(mut update) => {
                update.template = template;
                // Built here, on the parse worker, rather than at the
                // publication, which runs on one thread for the whole batch.
                if !self.skip_reference_index {
                    update.reference_entries = Some(
                        self.reference_entries_for_symbol_map(update.view(), &update.symbol_map),
                    );
                }
                AstIndexParseResult::Update(Box::new(update))
            }
            None => AstIndexParseResult::ParseFailed {
                uri: uri_owned,
                errors: vec![("PHPantom could not parse this file".to_string(), 0, 0)],
            },
        }
    }

    pub(crate) fn apply_ast_index_parse_results_batch(
        &self,
        results: Vec<AstIndexParseResult>,
    ) -> bool {
        if results.is_empty() {
            return false;
        }

        // Drop any result whose file is currently open in the editor. This
        // batch comes from a background/workspace parse that read the file
        // straight from disk (or from a pre-edit buffer snapshot); the open
        // buffer's own `did_change` -> `update_ast` has already published
        // newer state for it. Publishing the stale batch result here would
        // clobber that state and leave hover, diagnostics, and references
        // computed from pre-edit content until the next keystroke. Open
        // buffers are always kept fresh by `did_change`, so skipping them
        // here loses nothing.
        let open_uris = self.open_files.read();
        // A template's lowering carries the scope it was built from. If
        // call-site re-inference has since written a newer scope for the
        // same uri (`reinfer_and_reparse_blade_with`, which re-lowers and
        // re-parses against it right away), this batch result is describing
        // variables the template no longer has -- drop it rather than
        // publish a lowering that is internally consistent but pinned to a
        // scope nothing points at anymore. The template stays on whatever
        // was last published (the fresh re-inference pass, if one already
        // landed) until its own next parse computes a lowering against the
        // current scope.
        let injected_vars = self.blade.injected_vars.read();

        let mut updates = Vec::new();
        let mut failures = Vec::new();
        for result in results {
            match result {
                AstIndexParseResult::Update(update) => {
                    if open_uris.contains_key(&update.uri) {
                        continue;
                    }
                    if self.is_tempest_view(&update.uri)
                        && update
                            .template
                            .as_ref()
                            .and_then(|t| t.tempest_scope.as_ref())
                            != self.tempest.scopes.read().get(&update.uri)
                    {
                        continue;
                    }
                    if let Some(scope) = update.template.as_ref().and_then(|t| t.scope.as_ref()) {
                        let current = injected_vars.get(&update.uri);
                        let stale = match current {
                            Some(current) => current != scope,
                            None => *scope != BladeScope::default(),
                        };
                        if stale {
                            continue;
                        }
                    }
                    updates.push(*update);
                }
                AstIndexParseResult::ParseFailed { uri, errors } => {
                    if open_uris.contains_key(&uri) {
                        continue;
                    }
                    failures.push((uri, errors));
                }
            }
        }
        drop(open_uris);
        drop(injected_vars);

        for (uri, errors) in failures {
            self.publish_parse_failure(&uri, errors);
        }

        // Invalidate the reverse pivot index when a background-indexed file
        // declares a many-to-many relationship, so its target models pick up
        // its pivot accessors on the next class load.
        if !self.laravel.pivots.is_dirty()
            && updates.iter().any(|u| {
                u.classes.iter().any(|class| {
                    crate::virtual_members::laravel::class_declares_pivot_relationship(class)
                })
            })
        {
            self.laravel.pivots.mark_dirty();
            self.clear_resolved_member_files();
        }

        self.apply_ast_index_updates_batch(updates)
    }
}

#[cfg(test)]
#[path = "ast_update_tests.rs"]
mod tests;
