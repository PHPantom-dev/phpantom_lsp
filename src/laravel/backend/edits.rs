//! Keeping the Laravel indexes coherent with an edit to a file.

use std::path::PathBuf;

use tower_lsp_server::gen_lsp_types::FileChangeType;

use super::ProvidersOnce;
use crate::Backend;

impl Backend {
    /// Drop what an edit to `uri` makes stale before the file is parsed:
    /// the string keys it declared, and the Blade templates and blocks it
    /// adds or removes.
    pub(crate) fn refresh_laravel_before_parse(&self, uri: &str, content: &str) {
        self.invalidate_laravel_string_keys(uri, content);
        self.refresh_blade_discovery(uri);
        self.refresh_blade_block_index(uri, content);
    }

    /// Bring the Laravel registries `uri` feeds up to date with its new
    /// `content`, once it is parsed.
    pub(crate) fn refresh_laravel_after_parse(&self, uri: &str, content: &str) {
        // The refreshes below that rebuild from the registered provider list
        // share one read of it.
        let providers = ProvidersOnce::new(self);

        // Keep the Laravel macro index coherent with edits to files that
        // register macros.  Cheap no-op for files without a `macro(` call.
        self.refresh_laravel_macros(uri, content, &providers);

        // Keep the filesystem disk type coherent with edits to `config/` and
        // to files that register a `Storage::extend()` driver.
        self.refresh_laravel_storage_drivers(uri, content);

        // Keep the reverse pivot index coherent with edits to files that
        // declare (or previously declared) a many-to-many relationship.
        self.refresh_laravel_pivots(uri, content);

        // Keep the Artisan command index coherent with edits to command
        // files.  Cheap no-op for files that are not (and were not) commands.
        self.refresh_laravel_command_index(uri);
        // An edit can also make a class that commands extend a command, or
        // stop it being one.  Cheap no-op while no class changed.
        self.refresh_laravel_command_bases();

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
    }

    /// Drop the string keys read while the files of `changes` were being
    /// indexed again after a change on disk, and re-read the commands those
    /// files declare.
    ///
    /// Between the purge of a file and its new parse no index knows what it
    /// declares, so a table built in that time lacks it.
    pub(crate) fn refresh_laravel_after_reindex(
        &self,
        changes: &[(String, PathBuf, FileChangeType)],
        classes_changed: bool,
    ) {
        if classes_changed {
            self.forget_laravel_class_catalogs();
            let mut cache = self.laravel.string_key_cache.write();
            cache.gate_abilities.forget();
            cache.discovered_listeners.forget();
        }
        let is_laravel = self.resolved_class_cache.read().is_laravel_enabled();
        for (_, path, change_type) in changes {
            let uri = crate::util::path_to_uri(path);
            if *change_type == FileChangeType::Deleted {
                self.forget_deleted_blade_source(&uri);
            } else if is_laravel && let Some(content) = self.get_file_content(&uri) {
                self.refresh_laravel_before_parse(&uri, &content);
                // A command can be declared in any file, so one that is new
                // to the index is read as well.
                self.refresh_laravel_command_index(&uri);
            } else {
                self.refresh_blade_discovery(&uri);
            }
        }
    }

    /// Forget the config keys `uri` declared at runtime
    /// (`Config::set(...)`), for a file that is gone or about to be
    /// re-parsed.
    pub(crate) fn forget_laravel_runtime_config_keys(&self, uri: &str) {
        self.laravel.runtime_config_keys.write().remove(uri);
    }

    /// Forget the confirmed morph-column spans of every file, after a
    /// change that can retype any receiver.
    pub(crate) fn clear_morph_column_spans(&self) {
        self.laravel.morph_column_spans_cache.write().clear();
    }

    /// Forget the catalogs a class can join through an ancestor (models,
    /// validation rules) or a provider's helpers (rate limiters), after a
    /// signature change.
    pub(crate) fn forget_laravel_class_catalogs(&self) {
        let mut cache = self.laravel.string_key_cache.write();
        cache.validation_rules.forget();
        cache.rate_limiters.forget();
    }

    /// Whether the project's models reject reading an attribute they do not
    /// have (`Model::shouldBeStrict()` or `preventAccessingMissingAttributes()`).
    pub(crate) fn laravel_strict_attributes(&self) -> bool {
        self.laravel
            .strict_attributes
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}
