//! Watched-file change application.
//!
//! Applies a `workspace/didChangeWatchedFiles` batch to the symbol
//! indexes on a blocking thread. Also owns [`Backend::reload_config`] and
//! the background poller that watches the global config file, since the
//! client's file watcher only ever reports paths inside the workspace
//! (see [`Backend::global_config_watcher`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::diagnostics::cross_file::DeclarationChange;

/// How often [`Backend::global_config_watcher`] stats the global config
/// file. A single `stat` call is cheap enough that sub-second polling
/// would still be negligible, but there is no reason to notice an edit
/// faster than a human can plausibly switch back to their editor.
const GLOBAL_CONFIG_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// The `client/registerCapability` id used for the
/// `workspace/didChangeWatchedFiles` registration built by
/// [`Backend::build_watched_file_registration`], shared with
/// [`Backend::reregister_watched_files_if_changed`] so it can unregister
/// the same capability it is about to replace.
const WATCHED_FILES_REGISTRATION_ID: &str = "workspace/didChangeWatchedFiles";

/// A watched-file batch sorted by the work it calls for.
#[derive(Default)]
struct WatchedChangeBatch {
    /// The `composer.json` / `composer.lock` files the batch touched.
    composer_changes: Vec<PathBuf>,
    config_changed: bool,
    /// The translations, schema dumps and migrations the batch touched.
    laravel: crate::laravel::LaravelWatchedChanges,
    php_changes: Vec<(String, PathBuf, FileChangeType)>,
    resource_changes: Vec<(String, PathBuf, FileChangeType)>,
    /// The directories whose cached `Pest.php` lookup the batch made stale.
    pest_dirs: Vec<String>,
    /// Whether a file under a stub path changed.
    stubs_changed: bool,
    /// The PHP files left out of `php_changes` whose global variables
    /// (`@global` tags, imports and assignments) may still have changed.
    global_tag_changes: Vec<PathBuf>,
}

impl WatchedChangeBatch {
    /// Whether no event in the batch needs acting on.
    fn is_empty(&self) -> bool {
        self.php_changes.is_empty()
            && self.resource_changes.is_empty()
            && self.composer_changes.is_empty()
            && !self.config_changed
            && self.laravel.is_empty()
            && self.pest_dirs.is_empty()
            && self.global_tag_changes.is_empty()
            && !self.stubs_changed
    }

    /// Whether the batch changed something any file can depend on
    /// without naming a symbol it declares: settings, packages, stubs, the
    /// database schema, translations, `@global` tags, `Pest.php`, or a
    /// resource file other than a template (which
    /// [`Backend::rediagnose_template_namers`] follows by name).
    fn affects_every_file(&self) -> bool {
        !self.composer_changes.is_empty()
            || self.config_changed
            || !self.laravel.is_empty()
            || !self.pest_dirs.is_empty()
            || self.stubs_changed
            || !self.global_tag_changes.is_empty()
            || self
                .resource_changes
                .iter()
                .any(|(uri, ..)| !crate::twig::is_template_candidate_uri(uri))
    }
}

impl Backend {
    /// Apply a `workspace/didChangeWatchedFiles` batch to the indexes.
    ///
    /// Returns `true` if any PHP/resource file, composer file, or the
    /// project's own `.phpantom.toml` was acted on (so the caller can ask the
    /// editor to refresh affected features). Runs entirely on a blocking
    /// thread; it parses no files on the async runtime.
    ///
    /// Editors cannot watch the filesystem while the window is unfocused, so
    /// on refocus they resynchronise by reporting the *entire* workspace as
    /// "changed" in one notification (hundreds of KiB of events).  Almost
    /// none of those files actually changed, and most were never parsed:
    /// PHPantom loads class details lazily, holding only a name→file pointer
    /// in the discovery index until something resolves the class.  Re-reading
    /// and re-scanning every reported file from disk would do thousands of
    /// wasted syscalls on every refocus.
    ///
    /// So a plain content change is only acted on for files we have actually
    /// parsed (whose cached details would otherwise go stale).  Created and
    /// deleted files are always handled: a creation makes a new class
    /// discoverable, and a deletion must purge a now-dangling entry, both of
    /// which matter even for files we never loaded.
    pub(crate) fn apply_watched_file_changes(
        &self,
        params: &DidChangeWatchedFilesParams,
        root: &std::path::Path,
    ) -> bool {
        let changes = self.spell_changes_as_indexed(&params.changes);
        self.forget_package_files_under(
            changes
                .iter()
                .filter_map(|change| crate::util::url_to_path(&change.uri)),
        );
        if changes
            .iter()
            .any(|change| crate::stylesheets::is_stylesheet_path(Path::new(change.uri.path())))
        {
            self.forget_stylesheets();
        }
        let is_tempest = self.is_tempest_project();
        for change in changes.iter().filter(|_| is_tempest) {
            if change.kind != FileChangeType::Changed
                && (change.uri.as_str().ends_with(".config.php")
                    || change.uri.as_str().ends_with("/tempest")
                    || change.uri.as_str().ends_with("/public/index.php"))
            {
                self.invalidate_tempest_views();
            } else {
                self.note_tempest_php_change(change.uri.as_str());
            }
        }
        // Default configuration files are never indexed, and an open schema
        // file is skipped below, so both are followed before that.
        if self.is_drupal_project() {
            self.note_drupal_config_changes(&changes);
        }
        if is_tempest
            && changes.iter().any(|change| {
                let uri = change.uri.as_str();
                (crate::tempest::is_view(uri) && change.kind != FileChangeType::Changed)
                    || uri.ends_with("/composer.json")
                    || uri.ends_with("/composer.lock")
            })
        {
            self.invalidate_tempest_views();
        }
        if self.is_symfony_project()
            && changes.iter().any(|change| {
                crate::symfony::is_translation_setup_uri(
                    &self.symfony_config_uri(change.uri.as_str()),
                )
            })
        {
            self.forget_symfony_judged_translation_domains();
        }
        self.note_magento_component_changes(changes.iter().map(|change| change.uri.as_str()));
        let theme_hooks_changed = self.note_drupal_theme_watched_changes(&changes);
        let mut batch = self.classify_watched_changes(&changes, root);
        if batch.is_empty() {
            if theme_hooks_changed {
                self.rediagnose_all_files();
            }
            return theme_hooks_changed;
        }

        self.forget_watched_laravel_translations(&batch.laravel);

        if batch.config_changed {
            tracing::info!("PHPantom: .phpantom.toml changed, reloading configuration");
            self.reload_config(root);
            // Schema/migration settings live in the same file, and the
            // cheapest correct response to "something in here changed" is
            // the same full rebuild a config/database.php or schema file
            // change already triggers below.
            batch.laravel.rebuild_schema();
        }

        for dir in &batch.pest_dirs {
            self.forget_pest_dir(dir);
        }

        // What the changed PHP files declared before the batch, to diff
        // against afterwards for the files the change can reach.
        let php_uris: Vec<String> = batch
            .php_changes
            .iter()
            .flat_map(|(uri, path, _)| [uri.clone(), crate::util::path_to_uri(path)])
            .collect();
        let php_baseline = Arc::new(self.declarations_for_uris(&php_uris));

        if !batch.php_changes.is_empty() {
            self.reindex_watched_php_files(&batch.php_changes);
            // Read from the parsed classes, so only now as they are on disk.
            for (uri, ..) in &batch.php_changes {
                self.note_magento_webapi_php_change(uri);
            }
            // A kernel's `getConfigDir()` says where the configuration is.
            if batch
                .php_changes
                .iter()
                .any(|(uri, ..)| self.is_symfony_kernel_source(uri))
            {
                self.refresh_symfony_kernel_config();
            }
        }

        // After the re-index, so a provider whose class list changed
        // resolves the classes it now names.
        self.apply_watched_laravel_registry_changes(&batch.laravel);

        if !batch.global_tag_changes.is_empty() {
            self.symbols.rescan_global_tags(&batch.global_tag_changes);
        }

        if batch.stubs_changed {
            tracing::info!("PHPantom: stub files changed, rebuilding the stub index");
            self.refresh_stub_paths();
        }

        if !batch.composer_changes.is_empty() {
            tracing::info!("PHPantom: composer files changed, rescanning vendor");
            self.rescan_composer_indexes(root, &batch.composer_changes);
            self.forget_vendor_twig_callables();
            self.forget_symfony_bundle_declarations();
            self.forget_yii_package_definitions();
            self.forget_yii_package_listeners();
            self.forget_yii_package_groups();
            self.forget_yii_params();
            self.forget_yii_messages();
            self.forget_yii_schema();
            self.forget_vendor_form_classes();
            self.forget_wordpress_dependency_hooks();
            if self.is_magento_project() {
                self.rediscover_magento_components();
            }
        }

        if !batch.resource_changes.is_empty() {
            // A template created or deleted on disk changes whether the open
            // files naming it are reported.
            let template_names = batch
                .resource_changes
                .iter()
                .any(|(uri, ..)| crate::twig::is_template_candidate_uri(uri))
                .then(|| self.twig_template_names())
                .flatten();
            self.reindex_watched_resource_files(&batch.resource_changes);
            self.rediagnose_template_namers(template_names);
        }

        self.apply_watched_laravel_schema_changes(root, &batch.laravel);

        // Only PHP sources and the autoload roots can change view data.
        if !batch.php_changes.is_empty() || !batch.composer_changes.is_empty() {
            self.refresh_tempest_inference();
            self.forget_wordpress_template_variables();
        }

        // Files are diagnosed only when something queues them, and none of
        // the above did, so the client would otherwise keep being served
        // their sets from before the batch.
        if batch.affects_every_file() {
            self.rediagnose_all_files();
        } else if !batch.php_changes.is_empty() {
            let change = DeclarationChange {
                before: vec![php_baseline],
                after: Arc::new(self.declarations_for_uris(&php_uris)),
            };
            let changed: Vec<&str> = php_uris.iter().map(String::as_str).collect();
            self.rediagnose_open_files(self.open_files_affected_by_reindex(&changed, &change));
            self.queue_closed_files_affected_by(&changed, &change);
        }
        // The changed files themselves, whatever they declare.
        let resource_uris = batch
            .resource_changes
            .iter()
            .flat_map(|(uri, path, _)| [uri.clone(), crate::util::path_to_uri(path)]);
        let changed: Vec<String> = php_uris.into_iter().chain(resource_uris).collect();
        self.queue_changed_closed_files(&changed);
        true
    }

    /// Sort a watched-file batch into the work each event calls for,
    /// dropping the events that need none (see
    /// [`apply_watched_file_changes`](Self::apply_watched_file_changes)).
    fn classify_watched_changes(
        &self,
        changes: &[FileEvent],
        root: &std::path::Path,
    ) -> WatchedChangeBatch {
        let mut batch = WatchedChangeBatch::default();
        let mut laravel = crate::laravel::LaravelWatchClassifier::new(self, root);
        let config_path = root.join(crate::config::CONFIG_FILE_NAME);
        // The index guards are taken per check, not across the loop:
        // migration discovery walks directories.
        let is_open = |uri: &str| self.open_files.read().contains_key(uri);
        let is_twig = self.is_twig_project();
        let is_tempest = self.is_tempest_project();
        let filters = self.index_filters();
        let stubs = self.external_stubs();
        for change in changes {
            let path_str = change.uri.path();
            if path_str.ends_with("/composer.json") || path_str.ends_with("/composer.lock") {
                if let Some(path) = crate::util::url_to_path(&change.uri) {
                    batch.composer_changes.push(path);
                }
                continue;
            }
            if crate::util::url_to_path(&change.uri).is_some_and(|p| p == config_path) {
                batch.config_changed = true;
                continue;
            }
            // Test closures are typed from the `Pest.php` above them, read
            // once per directory.  Only one a lookup has read (or found
            // missing) has a cached answer to drop, which keeps the
            // whole-workspace report of a refocus from doing anything for
            // the rest.  The file still goes on to be indexed as PHP below.
            if path_str.ends_with("/Pest.php") {
                let uri_str = change.uri.to_string();
                let dir = self
                    .looked_up_pest_dir(&uri_str)
                    .map(str::to_owned)
                    .or_else(|| {
                        let canonical =
                            crate::util::path_to_uri(&crate::util::url_to_path(&change.uri)?);
                        self.looked_up_pest_dir(&canonical).map(str::to_owned)
                    });
                if let Some(dir) = dir {
                    batch.pest_dirs.push(dir);
                }
            }
            let uri_str = change.uri.to_string();
            if let Some(laravel) = &mut laravel
                && laravel.classify(change, is_open(&uri_str), &filters, &mut batch.laravel)
            {
                continue;
            }
            // A file that can be a template is followed even while it is
            // none, since what it references may make it one.
            let is_twig_candidate = is_twig && crate::twig::is_template_candidate_uri(path_str);
            if is_twig_candidate || self.is_resource_uri(&uri_str) {
                if is_open(&uri_str) {
                    continue;
                }
                let Some(file_path) = crate::util::url_to_path(&change.uri) else {
                    continue;
                };
                // An excluded path is invisible to the workspace walk,
                // so its events are dropped here too.
                if filters.is_excluded_path(&file_path, false) {
                    continue;
                }
                if change.kind == FileChangeType::Changed && !is_twig_candidate {
                    let canonical_uri = crate::util::path_to_uri(&file_path);
                    if self.published_symbol_map(&uri_str).is_none()
                        && self.published_symbol_map(&canonical_uri).is_none()
                    {
                        continue;
                    }
                }
                batch
                    .resource_changes
                    .push((uri_str, file_path, change.kind));
                continue;
            }
            // Tempest's CLI bootstrap is PHP without a filename extension.
            let is_php = (is_tempest && path_str.ends_with("/tempest"))
                || std::path::Path::new(path_str)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| filters.is_php_extension(ext));
            if !is_php {
                continue;
            }

            let Some(file_path) = crate::util::url_to_path(&change.uri) else {
                continue;
            };

            // Any change under a stub path can add or remove a name the
            // stub index holds, parsed or not, open or not.  Rebuilding the
            // index drops what was parsed from the stub files as well.
            if stubs.contains_path(&file_path) {
                batch.stubs_changed = true;
                continue;
            }

            self.note_yii_config_change(&uri_str);

            // Open files are already tracked via did_open/did_change, except
            // for the global variables discovery reads from disk.
            if is_open(&uri_str) {
                if change.kind == FileChangeType::Changed
                    && (self.symbols.global_tags.read().documents_any(&file_path) || {
                        let names = crate::classmap_scanner::scan_globals(&file_path);
                        self.symbols.global_tags.read().concerns(&names)
                    })
                {
                    batch.global_tag_changes.push(file_path);
                }
                continue;
            }

            // Excluded paths are invisible to indexing; skip their
            // events the way the workspace scanners skip the files.
            if filters.is_excluded_path(&file_path, false) {
                continue;
            }

            // Followed whether the file is loaded or not: re-indexing it
            // does not refresh the registries.
            if change.kind != FileChangeType::Deleted && laravel.is_some() {
                self.note_watched_laravel_registry_file(&uri_str, &file_path, &mut batch.laravel);
            }

            if change.kind == FileChangeType::Changed {
                // `parsed_uris` records the editor URI for open files and
                // the canonical `file://` URI for lazily loaded ones;
                // check both spellings.
                let canonical_uri = crate::util::path_to_uri(&file_path);
                // A file being parsed for the first time is not recorded
                // yet, but may have been read before it changed.  Checked
                // first, so that one published meanwhile is found recorded.
                let being_parsed = self.batch_reads.any_under_way()
                    || self.parse_inflight.is_claimed(&uri_str)
                    || self.parse_inflight.is_claimed(&canonical_uri);
                let parsed = self.parsed_uris.read();
                let loaded = being_parsed
                    || parsed.contains(&uri_str)
                    || parsed.contains(canonical_uri.as_str());
                drop(parsed);
                if !loaded {
                    // Only a file already known to name globals is read again,
                    // for the same reason the others are left alone.
                    if self.symbols.global_tags.read().documents_any(&file_path) {
                        batch.global_tag_changes.push(file_path);
                    }
                    continue;
                }
            }

            batch.php_changes.push((uri_str, file_path, change.kind));
        }
        batch
    }

    /// Re-index the PHP files of a watched batch and drop the
    /// class-derived caches they may have made stale.
    fn reindex_watched_php_files(&self, php_changes: &[(String, PathBuf, FileChangeType)]) {
        tracing::info!(
            "PHPantom: {} watched PHP file(s) changed on disk, refreshing indexes",
            php_changes.len()
        );
        // A class that was previously "not found" may now exist, and
        // resolved class info / member completions may be stale for a
        // class whose file changed.  A batch that touched no class
        // declaration at all (a generated artifact, a routes file)
        // cannot invalidate any of these class-derived caches, and
        // dropping them anyway makes the next completion re-resolve
        // the whole project: on a large one that is the difference
        // between an instant answer and a multi-second stall every
        // time something writes a PHP file the editor watches.
        //
        // Laravel config files are declaration-free but still feed
        // class resolution (`config/app.php` aliases, the auth model,
        // storage disks), so anything under a `config` directory
        // keeps the conservative full clear.
        let touches_config = php_changes.iter().any(|(_, path, _)| {
            path.components().any(|c| {
                c.as_os_str()
                    .to_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("config"))
            })
        });
        if self.reindex_files_batch(php_changes) || touches_config {
            self.clear_not_found_caches();
            self.clear_resolved_class_cache();
            self.clear_laravel_config_facts();
            self.member_completion_cache.lock().clear();
        }
    }

    /// Refresh the reference index for the YAML, XML, and Twig files of a
    /// watched batch.
    fn reindex_watched_resource_files(
        &self,
        resource_changes: &[(String, PathBuf, FileChangeType)],
    ) {
        tracing::info!(
            "PHPantom: {} watched resource file(s) changed on disk, refreshing references",
            resource_changes.len()
        );
        // Each is read as it is by now, which may be newer than the event:
        // deleted, created again, or opened.
        for (uri, ..) in resource_changes {
            self.refresh_resource_symbol_index(uri);
        }
    }

    /// Reload the merged project + global configuration from disk.
    ///
    /// Used both for a project's own `.phpantom.toml` (via
    /// [`apply_watched_file_changes`](Self::apply_watched_file_changes))
    /// and for the global config file (polled by the background watcher
    /// spawned in `initialized`), so either one takes effect immediately
    /// instead of requiring a restart. Always reloads both layers so the
    /// project one keeps overriding the global one no matter which file
    /// changed.
    ///
    /// `config` lives behind an `Arc` precisely so that a write made here
    /// on a cloned `Backend` (a blocking-task or background-worker clone)
    /// is visible to every other clone, including the long-lived one that
    /// answers LSP requests.
    pub(crate) fn reload_config(&self, root: &std::path::Path) {
        // Captured before the reload replaces them, so the reconciliation
        // below can tell which way the discovery inputs moved.
        let previous_inputs = self.discovery_inputs();
        let was_diagnosing = self.diagnostics_enabled();
        let previous_hint_kinds = self.inlay_hint_kinds();
        let previous_module_paths = self.laravel_module_paths();
        let previous_php_setting = self.workspace.config.lock().php.version.clone();
        let previous_diagnostic_excludes = self.workspace.config.lock().diagnostics.exclude.clone();

        match crate::config::load_config_with_warnings(
            root,
            self.workspace.global_config_path.as_deref(),
        ) {
            Ok(loaded) => {
                self.warn_config(&loaded.warnings);
                self.set_config(loaded.config);
            }
            Err(e) => {
                self.log_detached(
                    MessageType::Warning,
                    format!("Failed to reload .phpantom.toml: {}", e),
                );
                return;
            }
        }

        if self.inlay_hint_kinds() != previous_hint_kinds {
            self.request_inlay_hint_refresh_detached();
        }

        // A new `[php] version` takes effect at once, as the editor's does.
        if self.workspace.config.lock().php.version != previous_php_setting {
            self.refresh_php_version();
        }

        // Resolved classes and completions may depend on config-driven
        // behaviour (e.g. `magic-properties`), so both must be
        // recomputed against the new settings rather than served stale.
        self.clear_resolved_class_cache();
        self.member_completion_cache.lock().clear();

        // Switching workspace diagnostics on or off is the one setting
        // whose consumer has already run (or is still running) by the
        // time a reload lands, so both directions need handling here
        // rather than merely being read the next time something asks.
        self.start_workspace_diagnostics_on_reload();
        self.stop_workspace_diagnostics_on_reload();

        // Open files keep what they were last shown until something
        // re-diagnoses them, so switching diagnostics off has to clear
        // them now and switching them back on has to fill them in.
        let diagnostic_excludes_changed =
            self.workspace.config.lock().diagnostics.exclude != previous_diagnostic_excludes;
        if self.diagnostics_enabled() != was_diagnosing || diagnostic_excludes_changed {
            let open: Vec<String> = self.open_files.read().keys().cloned().collect();
            self.request_full_slow_pass(&open);
            for uri in open {
                self.schedule_diagnostics(uri);
            }
        }
        if diagnostic_excludes_changed {
            self.forget_newly_excluded_workspace_diagnostics();
        }

        // An `[indexing] extensions` entry (e.g. Drupal's `.module`)
        // added to the config after startup needs its own watcher
        // registered, or the client never reports its file events and
        // the index keeps serving the last full scan.
        self.reregister_watched_files_if_changed();

        // An edit to `[indexing] exclude`, `extensions` or `include`
        // changes what belongs in the index, not merely what the next scan
        // will see.
        self.reconcile_index_for_input_change(&previous_inputs);

        if self.laravel_module_paths() != previous_module_paths {
            self.rebuild_laravel_providers();
        }
    }

    /// Rewrite the paths in a watched-file batch into the spellings the
    /// index holds.
    ///
    /// A directory reached through a symlink is indexed under the link's
    /// spelling, but the watcher asking for its events is based at the link
    /// and a client is free to resolve that base before it starts watching.
    /// Such a client reports `/opt/kdhelp/Help.php` where the index holds
    /// `<root>/kdhelp/Help.php`, and every lookup below (open files, parsed
    /// URIs, the symbol maps, the exclude filters) would miss. Clients that
    /// do not resolve it report the link spelling already and pass through
    /// untouched.
    ///
    /// Borrows the batch unchanged when the project has no followed links,
    /// which is all but a handful of projects and every project before its
    /// first walk.
    fn spell_changes_as_indexed<'a>(
        &self,
        changes: &'a [FileEvent],
    ) -> std::borrow::Cow<'a, [FileEvent]> {
        let links = self.followed_links();
        if links.is_empty() {
            return std::borrow::Cow::Borrowed(changes);
        }
        let mut spelled = changes.to_vec();
        for change in &mut spelled {
            if let Some(path) = crate::util::url_to_path(&change.uri)
                && let Some(as_indexed) = links.to_link_spelling(&path)
                && let Some(uri) = crate::util::path_to_url(&as_indexed)
            {
                change.uri = uri;
            }
        }
        std::borrow::Cow::Owned(spelled)
    }

    /// Build the `workspace/didChangeWatchedFiles` registration for the
    /// current `[indexing] extensions` config, Laravel classification, and
    /// the directory symlinks the index has reached through.
    ///
    /// Shared by `initialized`'s first registration and
    /// [`Self::reregister_watched_files_if_changed`] so a live
    /// `.phpantom.toml` reload, or a walk that discovers a link, advertises
    /// the same watcher set a fresh session would have started with.
    /// Returns the registration alongside the inputs it was built from, so
    /// the caller can record what was actually registered.
    pub(crate) fn build_watched_file_registration(
        &self,
    ) -> (Registration, crate::WatchedFileInputs) {
        let index_filters = self.index_filters();
        let extra_extensions = index_filters.extra_extensions().to_vec();
        let is_laravel = self.resolved_class_cache.read().is_laravel_enabled();
        let is_symfony = self.is_symfony_project();
        let is_twig = self.is_twig_project();
        let is_tempest = self.is_tempest_project();
        let is_yii = self.is_yii_project();

        // Create, change, and delete: what every watcher but the two
        // Composer ones asks for.
        let watch_all = WatchKind::Create | WatchKind::Change | WatchKind::Delete;

        // Patterns the workspace folders are watched with. Each one is
        // repeated per followed link below, based at the link, because a
        // workspace-relative pattern never reaches through a symlink.
        // The scan takes a PHP extension in any case (`Early.PHP`), but a
        // client may match globs case-sensitively, so each one spells out
        // both cases of every letter.
        let mut patterns: Vec<(String, WatchKind)> = std::iter::once("php")
            .chain(extra_extensions.iter().map(String::as_str))
            .map(|ext| (any_case_extension_glob(ext), watch_all))
            .collect();
        patterns.extend([
            ("**/*.{yaml,yml,xml}".to_string(), watch_all),
            ("**/*.{yaml,yml,xml}.dist".to_string(), watch_all),
            ("**/*.graphqls".to_string(), watch_all),
            ("**/composer.json".to_string(), WatchKind::Change),
            ("**/composer.lock".to_string(), WatchKind::Change),
            ("**/.phpantom.toml".to_string(), watch_all),
        ]);
        if is_symfony {
            patterns.push(("**/*.{xlf,xliff}".to_string(), watch_all));
        }
        if is_twig {
            patterns.push(("**/*.{twig,html,htm}".to_string(), watch_all));
        }
        if is_tempest {
            // Tempest's CLI bootstrap is PHP without a filename extension.
            patterns.push(("**/tempest".to_string(), watch_all));
        }
        if is_yii {
            patterns.push(("**/*.{css,scss,less}".to_string(), watch_all));
        }
        if is_laravel {
            patterns.extend([
                ("**/*.json".to_string(), watch_all),
                ("**/*.sql".to_string(), watch_all),
                ("**/config/database.php".to_string(), watch_all),
            ]);
        }

        let mut watchers: Vec<FileSystemWatcher> = patterns
            .iter()
            .map(|(pattern, kind)| FileSystemWatcher {
                glob_pattern: GlobPattern::Pattern(pattern.clone()),
                kind: Some(*kind),
            })
            .collect();

        // A tree reached through a symlink is indexed under the link's
        // spelling but sits outside every workspace folder on disk, so the
        // patterns above never match a file in it. Asking for it by base
        // URI is the only way to hear about a `git pull` into a linked
        // framework, or a file created there by another tool.
        let followed_links = self.watchable_followed_links();
        for link in &followed_links {
            let Some(base) = crate::util::path_to_url(link) else {
                continue;
            };
            watchers.extend(patterns.iter().map(|(pattern, kind)| FileSystemWatcher {
                glob_pattern: GlobPattern::RelativePattern(RelativePattern {
                    base_uri: BaseUri::Uri(base.clone()),
                    pattern: pattern.clone(),
                }),
                kind: Some(*kind),
            }));
        }

        let registration = Registration {
            id: WATCHED_FILES_REGISTRATION_ID.to_string(),
            method: "workspace/didChangeWatchedFiles".to_string(),
            register_options: Some(
                serde_json::to_value(DidChangeWatchedFilesRegistrationOptions { watchers })
                    .unwrap(),
            ),
        };

        (
            registration,
            crate::WatchedFileInputs {
                extra_extensions,
                is_laravel,
                is_symfony,
                is_twig,
                is_tempest,
                is_yii,
                followed_links,
            },
        )
    }

    /// The `workspace/didChangeWatchedFiles` registration `initialized`
    /// sends, or `None` for a client that did not opt in to dynamic
    /// registration of watchers
    /// ([`Self::supports_watched_files_dynamic_registration`]).
    ///
    /// Records what it was built from, so
    /// [`Self::reregister_watched_files_if_changed`] knows what the client
    /// was last told.
    pub(crate) fn initial_watched_file_registration(&self) -> Option<Registration> {
        if !self.caps().watched_files_dynamic_registration {
            return None;
        }
        let (registration, inputs) = self.build_watched_file_registration();
        *self.registered_watcher_state.write() = Some(inputs);
        Some(registration)
    }

    /// The followed links worth putting in a registration: none unless the
    /// client said it can match a pattern against a base URI, since a
    /// client that cannot would either ignore the watcher or fail to parse
    /// the registration that carries it, taking the workspace watchers
    /// down with it.
    fn watchable_followed_links(&self) -> Vec<std::path::PathBuf> {
        if !self.caps().relative_pattern_watchers {
            return Vec::new();
        }
        self.followed_links().link_paths()
    }

    /// Re-push the `workspace/didChangeWatchedFiles` registration when
    /// `[indexing] extensions`, the framework classification, or the set of
    /// followed symlinks has changed since the last registration.
    ///
    /// Guarded on an actual change so an unrelated config edit does not
    /// churn the client's watcher list. Before `initialized` performs the
    /// first registration, this only records the desired state instead of
    /// racing that initial `register_capability` call.
    ///
    /// A client that did not opt in to dynamic registration of watchers
    /// has none to keep current, and is never sent one.
    pub(crate) fn reregister_watched_files_if_changed(&self) {
        if !self.caps().watched_files_dynamic_registration {
            return;
        }
        let (registration, inputs) = self.build_watched_file_registration();

        let mut state = self.registered_watcher_state.write();
        let Some(previous) = state.clone() else {
            *state = Some(inputs);
            return;
        };
        if previous == inputs {
            return;
        }
        *state = Some(inputs);
        drop(state);

        if self.client.is_none() {
            return;
        }
        // `reload_config` is synchronous, and runs on a blocking thread
        // for a watched-file batch and on the runtime for the global
        // config poller.  Both carry the runtime context; a unit test
        // calling it directly does not, and has nothing to (un)register.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let backend = self.clone_for_blocking();
        runtime.spawn(async move {
            let Some(client) = &backend.client else {
                return;
            };
            // Between the two requests nothing is watched, so a refresh of
            // the finished index walks again until the client accepts the
            // new set.
            backend.workspace_index.watchers_lost();
            if let Err(error) = client
                .unregister_capability(vec![Unregistration {
                    id: WATCHED_FILES_REGISTRATION_ID.to_string(),
                    method: "workspace/didChangeWatchedFiles".to_string(),
                }])
                .await
            {
                let message =
                    format!("PHPantom: the client refused to replace its file watchers: {error}");
                backend.log(MessageType::Warning, message).await;
            }
            match client.register_capability(vec![registration]).await {
                Ok(()) => backend.workspace_index.watchers_accepted(),
                Err(error) => {
                    let message = format!(
                        "PHPantom: the client refused to watch files, so changes on disk may \
                         go unnoticed: {error}"
                    );
                    backend.log(MessageType::Warning, message).await;
                }
            }
        });
    }

    /// Poll the global config file for changes and reload on edit.
    ///
    /// The global config lives outside every workspace, so it can never
    /// match a client-side `**/…` file watcher glob (workspace-relative by
    /// definition) and dynamic registration with an absolute
    /// [`RelativePattern`](tower_lsp_server::gen_lsp_types::RelativePattern) base is
    /// unevenly supported across editors. Polling one file's mtime is a
    /// single `stat` call, cheap enough to just always do ourselves rather
    /// than depend on client capabilities.
    ///
    /// Runs for the lifetime of the session; exits once
    /// [`shutdown_flag`](Self) is set, same as the other background
    /// workers spawned in `initialized`.
    pub(crate) async fn global_config_watcher(&self, root: PathBuf) {
        let Some(path) = self.workspace.global_config_path.clone() else {
            return;
        };

        let mtime = |p: &std::path::Path| std::fs::metadata(p).ok().and_then(|m| m.modified().ok());
        let mut last_modified = mtime(&path);

        loop {
            if self.shutdown_flag.load(Ordering::Acquire) {
                return;
            }
            tokio::time::sleep(GLOBAL_CONFIG_POLL_INTERVAL).await;

            let modified = mtime(&path);
            if modified == last_modified {
                continue;
            }
            last_modified = modified;
            tracing::info!("PHPantom: global config changed, reloading configuration");
            self.reload_config(&root);
        }
    }

    /// Follow changes made on disk behind the back of a client that
    /// reports none.
    ///
    /// Claude Code registers no file watchers, and the files its agent
    /// edits stay open, so a file rewritten by a shell command (a
    /// formatter, `git checkout`, a code generator) would otherwise keep
    /// its old text and declarations until the agent next edits it.  It
    /// also saves every edit as it makes it, so unlike an editor buffer an
    /// open file never holds unsaved work, and the text on disk can be
    /// taken as the file's own.
    ///
    /// Each sweep stats the open and parsed files.  An open file whose
    /// text on disk differs is put through `didChange` and `didSave`, as if
    /// the client had sent them; one gone from disk is closed.  A parsed
    /// file that is not open is reported as a watched-file event.
    pub(crate) async fn disk_sync_watcher(&self) {
        let mut seen = std::collections::HashMap::new();
        loop {
            if self.shutdown_flag.load(Ordering::Acquire) {
                return;
            }
            tokio::time::sleep(DISK_SYNC_POLL_INTERVAL).await;
            if self.shutdown_flag.load(Ordering::Acquire) {
                return;
            }

            let backend = self.clone_for_blocking();
            let previous = std::mem::take(&mut seen);
            let Some((next, changes)) = crate::server::run_blocking_cancel_safe("disk sync", {
                move || backend.disk_sync_sweep(&previous)
            })
            .await
            else {
                continue;
            };
            seen = next;
            self.apply_disk_changes(changes).await;
        }
    }

    /// Stat the open and parsed files against what the previous sweep saw.
    fn disk_sync_sweep(
        &self,
        seen: &std::collections::HashMap<String, DiskStamp>,
    ) -> (std::collections::HashMap<String, DiskStamp>, DiskChanges) {
        let open: Vec<(String, std::sync::Arc<String>)> = self
            .open_files
            .read()
            .iter()
            .map(|(uri, text)| (uri.clone(), std::sync::Arc::clone(text)))
            .collect();
        let parsed: Vec<String> = self.parsed_uris.read().iter().cloned().collect();

        let mut next = std::collections::HashMap::with_capacity(open.len() + parsed.len());
        let mut changes = DiskChanges::default();

        for (uri, text) in open {
            let Some(path) = crate::util::uri_to_path(&uri) else {
                continue;
            };
            let stamp = disk_stamp(&path);
            let previous = seen.get(&uri).copied();
            next.insert(uri.clone(), stamp);
            if previous == Some(stamp) {
                continue;
            }
            // A file first seen is compared too: it may have been rewritten
            // between being opened and this sweep.
            match stamp {
                Some(_) => {
                    if let Some(disk) = crate::util::read_php_source(&path)
                        && disk != *text
                    {
                        changes.rewritten.push((uri, text, disk));
                    }
                }
                // Never on disk is a buffer not yet saved, not a deletion.
                None if previous.flatten().is_some() => changes.removed.push(uri),
                None => {}
            }
        }

        for uri in parsed {
            if next.contains_key(&uri) {
                continue;
            }
            let Ok(parsed_uri) = uri.parse::<Uri>() else {
                continue;
            };
            let Some(path) = crate::util::url_to_path(&parsed_uri) else {
                continue;
            };
            let stamp = disk_stamp(&path);
            if let Some(previous) = seen.get(&uri)
                && *previous != stamp
            {
                let typ = if stamp.is_some() {
                    FileChangeType::Changed
                } else {
                    FileChangeType::Deleted
                };
                changes.watched.push(FileEvent::new(parsed_uri, typ));
            }
            next.insert(uri, stamp);
        }

        (next, changes)
    }

    /// Hand what [`Self::disk_sync_sweep`] found to the handlers the
    /// client's own notifications would have reached.
    async fn apply_disk_changes(&self, changes: DiskChanges) {
        for (uri, compared, disk) in changes.rewritten {
            // The client changed the file itself since the sweep read it.
            let unchanged = self
                .open_files
                .read()
                .get(&uri)
                .is_some_and(|current| std::sync::Arc::ptr_eq(current, &compared));
            let Ok(uri) = uri.parse::<Uri>() else {
                continue;
            };
            if !unchanged {
                continue;
            }
            tracing::info!("PHPantom: {} changed on disk, reloading it", uri.as_str());
            self.on_did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    text_document_identifier: TextDocumentIdentifier { uri: uri.clone() },
                    version: 0,
                },
                content_changes: vec![
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        TextDocumentContentChangeWholeDocument { text: disk },
                    ),
                ],
            })
            .await;
            self.on_did_save(DidSaveTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
                text: None,
            })
            .await;
        }

        for uri in changes.removed {
            let Ok(uri) = uri.parse::<Uri>() else {
                continue;
            };
            tracing::info!("PHPantom: {} was deleted, closing it", uri.as_str());
            self.on_did_close(DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
            })
            .await;
        }

        if !changes.watched.is_empty() {
            self.on_did_change_watched_files(DidChangeWatchedFilesParams {
                changes: changes.watched,
            })
            .await;
        }
    }
}

/// How often [`Backend::disk_sync_watcher`] sweeps the open and parsed
/// files.  Each sweep is one `stat` per file, and an agent rarely acts
/// again within a second of the shell command that changed a file.
const DISK_SYNC_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// A file's modification time and size, or `None` if it is not on disk.
type DiskStamp = Option<(std::time::SystemTime, u64)>;

fn disk_stamp(path: &Path) -> DiskStamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// What one [`Backend::disk_sync_sweep`] found.
#[derive(Default)]
struct DiskChanges {
    /// Open files whose text on disk differs: the URI, the open text it
    /// was compared with, and the text on disk.
    rewritten: Vec<(String, std::sync::Arc<String>, String)>,
    /// Open files that were on disk and no longer are.
    removed: Vec<String>,
    /// Parsed files that are not open and changed or went away.
    watched: Vec<FileEvent>,
}

/// A watcher glob for every file with extension `ext` in any ASCII case,
/// matching [`IndexFilters::is_php_extension`](crate::classmap_scanner::IndexFilters::is_php_extension):
/// `php` becomes `**/*.[pP][hH][pP]`.
fn any_case_extension_glob(ext: &str) -> String {
    let mut glob = String::with_capacity(5 + ext.len() * 4);
    glob.push_str("**/*.");
    for ch in ext.chars() {
        if ch.is_ascii_alphabetic() {
            glob.extend(['[', ch.to_ascii_lowercase(), ch.to_ascii_uppercase(), ']']);
        } else {
            glob.push(ch);
        }
    }
    glob
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
