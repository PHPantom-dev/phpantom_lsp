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
}

impl LaravelWatchedChanges {
    pub(crate) fn is_empty(&self) -> bool {
        !self.translations_changed && !self.schema_full_rebuild && self.migration_changes.is_empty()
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
}

impl LaravelWatchClassifier {
    /// The classifier for the project rooted at `root`, `None` outside a
    /// Laravel project.
    pub(crate) fn new(backend: &Backend, root: &Path) -> Option<Self> {
        if !backend.resolved_class_cache.read().is_laravel_enabled() {
            return None;
        }
        Some(Self {
            root: root.to_path_buf(),
            app_root: backend.laravel_root().unwrap_or_else(|| root.to_path_buf()),
            config: backend.config().laravel,
            migration_discovery: MigrationDiscovery::default(),
            translations: backend.laravel.string_key_cache.read().translations.clone(),
        })
    }

    /// Record what `change` means for the project in `batch`.  Returns
    /// `true` when that is all it means, so the event needs no other
    /// handling.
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
            return true;
        }
        let uri_str = change.uri.to_string();
        if !is_open
            && (path_str.contains("/lang/")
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
    /// Forget the translation catalogue when a watched batch changed a
    /// translation file.
    pub(crate) fn forget_watched_laravel_translations(&self, changes: &LaravelWatchedChanges) {
        if changes.translations_changed {
            self.laravel.string_key_cache.write().translations = None;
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
