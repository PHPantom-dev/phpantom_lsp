//! What a watched-file batch means for a Laravel project: the cache
//! artifacts a running application churns, and the translations, schema
//! dumps and migrations the batch touched.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{FileChangeType, FileEvent};

use crate::Backend;
use crate::classmap_scanner::IndexFilters;
use crate::config::LaravelConfig;
use crate::laravel::virtual_members::TranslationCatalog;
use crate::laravel::virtual_members::database_schema::{
    MigrationDiscovery, SchemaIndex, is_migration_php_file,
};

/// The translations, schema dumps and migrations a watched batch touched.
#[derive(Default)]
pub(crate) struct LaravelWatchedChanges {
    translations_changed: bool,
    schema_full_rebuild: bool,
    migration_changes: Vec<(PathBuf, FileChangeType)>,
    /// Files the provider-built registries (macros, gates, events,
    /// middleware, morph map, storage drivers, provider resources) read,
    /// under the URI each is tracked by.
    registry_files: Vec<String>,
    /// Whether a file named like a service provider, which no registry
    /// reads, was created or changed in one of the project's modules.
    module_provider_touched: bool,
}

impl LaravelWatchedChanges {
    pub(crate) fn is_empty(&self) -> bool {
        !self.translations_changed
            && !self.schema_full_rebuild
            && self.migration_changes.is_empty()
            && self.registry_files.is_empty()
            && !self.module_provider_touched
    }

    /// Rebuild the whole schema index, as for a change to the settings the
    /// schema and migrations are read with.
    pub(crate) fn rebuild_schema(&mut self) {
        self.schema_full_rebuild = true;
    }
}

/// Sorts the events of a watched batch in a Laravel project.
pub(crate) struct LaravelWatchClassifier {
    root: PathBuf,
    app_root: PathBuf,
    config: LaravelConfig,
    migration_discovery: MigrationDiscovery,
    translations: Option<Arc<TranslationCatalog>>,
    /// Whether `translations` is being built, so that which files it reads
    /// is not known yet.
    translations_building: bool,
}

impl LaravelWatchClassifier {
    /// The classifier for the project rooted at `root`, `None` outside a
    /// Laravel project.
    pub(crate) fn new(backend: &Backend, root: &Path) -> Option<Self> {
        if !backend.resolved_class_cache.read().is_laravel_enabled() {
            return None;
        }
        let (translations, translations_building) = {
            let cache = backend.laravel.string_key_cache.read();
            let table = &cache.translations;
            (table.get().cloned(), table.is_building())
        };
        Some(Self {
            root: root.to_path_buf(),
            app_root: backend.laravel_root().unwrap_or_else(|| root.to_path_buf()),
            config: backend.config().laravel,
            migration_discovery: MigrationDiscovery::default(),
            translations,
            translations_building,
        })
    }

    /// Record what `change` means for the project in `batch`.  Returns
    /// `true` for a cache artifact of the running application, whose event
    /// is to be ignored; every other event still goes on to be indexed.
    pub(crate) fn classify(
        &mut self,
        change: &FileEvent,
        is_open: bool,
        filters: &IndexFilters,
        batch: &mut LaravelWatchedChanges,
    ) -> bool {
        let path_str = change.uri.path();
        let root = self.root.as_path();
        let laravel_config = &self.config;
        // A running Laravel application churns its own cache
        // artifacts: every request can compile a Blade template
        // into storage/framework/views, and artisan rewrites the
        // manifests in bootstrap/cache.  None of it is authored
        // code and the workspace walkers never index those
        // directories (Laravel ships .gitignore files inside
        // them), so reacting to their events would chain the
        // editor's responsiveness to the application's request
        // traffic.
        if path_str.contains("/storage/framework/") || path_str.contains("/bootstrap/cache/") {
            return true;
        }
        // The schema is not all that a migration or `config/database.php`
        // means: the first uses classes and the second declares config keys,
        // so both go on to be indexed as PHP.
        if let Some(file_path) = crate::util::url_to_path(&change.uri)
            && SchemaIndex::watched_path_affects_schema(
                root,
                &self.app_root,
                laravel_config,
                &file_path,
            )
        {
            if laravel_config.migrations.enabled()
                && is_migration_php_file(root, &laravel_config.migrations, &file_path)
            {
                // A deletion only ever removes a file the initial
                // scan itself put in the plan, so it needs no
                // discovery check -- and the file is gone from disk
                // by now, so a walk could not find it anyway.
                if change.kind == FileChangeType::Deleted
                    || self.migration_discovery.is_discoverable(
                        root,
                        &laravel_config.migrations,
                        &file_path,
                    )
                {
                    batch.migration_changes.push((file_path, change.kind));
                }
            } else {
                batch.schema_full_rebuild = true;
            }
        }
        let uri_str = change.uri.to_string();
        if !is_open
            && (path_str.contains("/lang/")
                || (self.translations_building && path_str.ends_with(".json"))
                || self
                    .translations
                    .as_ref()
                    .is_some_and(|catalog| catalog.contains_uri(&uri_str)))
            && crate::util::url_to_path(&change.uri)
                .is_some_and(|path| !filters.is_excluded_path(&path, false))
        {
            batch.translations_changed = true;
        }
        false
    }
}

impl Backend {
    /// Record a change on disk to a file the Laravel registries read, in
    /// `batch`.
    ///
    /// The registries read their files from disk without parsing them,
    /// and only an edit or a parse refreshes them, so a file changed
    /// outside the editor (a `git pull`) would otherwise keep feeding them
    /// its old registrations until a restart.  Only a file they already
    /// track is followed, or a provider new to a module, so the
    /// whole-workspace report of a refocus reads nothing else.
    pub(crate) fn note_watched_laravel_registry_file(
        &self,
        uri: &str,
        path: &Path,
        batch: &mut LaravelWatchedChanges,
    ) {
        let canonical = crate::util::path_to_uri(path);
        let tracked = [uri, canonical.as_str()]
            .into_iter()
            .find(|spelling| self.laravel_registry_tracks(spelling));
        if let Some(tracked) = tracked {
            batch.registry_files.push(tracked.to_string());
        } else if self.is_laravel_module_provider_file(path) {
            batch.module_provider_touched = true;
        }
    }

    /// Whether a Laravel registry reads `uri`: a service provider or a
    /// provider list file seeding the macro scan, or a file contributing
    /// to one of the registries.
    fn laravel_registry_tracks(&self, uri: &str) -> bool {
        use crate::laravel::virtual_members::file_contributions::Registry;
        fn contributes<R: Registry>(registry: &parking_lot::RwLock<R>, uri: &str) -> bool {
            registry.read().files().has_uri(uri)
        }
        let laravel = &self.laravel;
        laravel.macro_seeds.read().contains_key(uri)
            || laravel.macro_mixin_uris.read().contains(uri)
            || laravel.date_seed_uris.read().contains(uri)
            || {
                let macros = laravel.macros.read();
                macros.files.has_uri(uri) || macros.open_call_files.has_uri(uri)
            }
            || laravel.provider_scans.read().scan_for(uri).is_some()
            || contributes(&laravel.storage_drivers, uri)
            || contributes(laravel.commands.index(), uri)
            || laravel.command_bases.lock().has_uri(uri)
            || contributes(&laravel.morph_map, uri)
            || contributes(&laravel.gates, uri)
            || contributes(&laravel.events, uri)
            || contributes(&laravel.middleware, uri)
    }

    /// Bring the Laravel registries up to date with the files a watched
    /// batch changed on disk, as an edit to each would.
    pub(crate) fn apply_watched_laravel_registry_changes(&self, changes: &LaravelWatchedChanges) {
        if changes.module_provider_touched && self.has_unread_laravel_module_provider() {
            self.rebuild_laravel_providers();
        }
        for uri in &changes.registry_files {
            // Gone again since the event: the deletion event that follows
            // drops what it contributed.
            let Some(content) = self.get_file_content(uri) else {
                continue;
            };
            self.refresh_laravel_before_parse(uri, &content);
            self.refresh_laravel_after_parse(uri, &content);
        }
        self.refresh_laravel_command_bases();
    }

    /// Forget the translation catalogue when a watched batch changed a
    /// translation file.
    pub(crate) fn forget_watched_laravel_translations(&self, changes: &LaravelWatchedChanges) {
        if changes.translations_changed {
            self.laravel.string_key_cache.write().translations.forget();
        }
    }

    /// Bring the schema index up to date with the schema dumps and
    /// migrations a watched batch changed.
    pub(crate) fn apply_watched_laravel_schema_changes(
        &self,
        root: &Path,
        changes: &LaravelWatchedChanges,
    ) {
        if changes.schema_full_rebuild {
            tracing::info!("PHPantom: Laravel schema files changed, reloading schema index");
            self.reload_laravel_schema_index(root);
        } else if !changes.migration_changes.is_empty() {
            tracing::info!(
                "PHPantom: {} migration file(s) changed, incremental schema update",
                changes.migration_changes.len()
            );
            self.update_laravel_migrations(&changes.migration_changes);
        }
    }
}
