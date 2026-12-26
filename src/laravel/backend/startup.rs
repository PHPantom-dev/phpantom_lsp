//! The Laravel part of startup: the indexes and caches read from the
//! project's providers, migrations and schema dumps once the workspace is
//! classified.

use std::path::Path;

use tower_lsp_server::gen_lsp_types::MessageType;

use crate::Backend;
use crate::backend::StartupGuard;
use crate::progress::ScanProgress;
use crate::server::{run_background_pass, run_blocking_cancel_safe};

impl Backend {
    /// The Laravel startup work that runs before the open files are
    /// diagnosed: the macro index, the schema index (which reads the
    /// `Blueprint` macros) and the Eloquent completion warm-up.  Nothing
    /// outside a Laravel project.
    pub(crate) async fn run_laravel_startup(&self, root: &Path, progress: &ScanProgress) {
        if !self.resolved_class_cache.read().is_laravel_enabled() {
            return;
        }
        // The macro index must be built before the schema index:
        // `load_schema_index` takes the project's `Blueprint` macro
        // closures so a migration calling a custom column helper
        // (`$table->money(...)`, registered via `Blueprint::macro()`)
        // contributes its columns.  Building it here (rather than
        // later, alongside the other Laravel indexes) means the
        // first schema load already sees the populated macro map
        // instead of an empty one.
        let macro_backend = self.clone_for_blocking();
        run_blocking_cancel_safe("build_laravel_macro_index", move || {
            macro_backend.build_laravel_macro_index(&macro_backend.laravel_providers())
        })
        .await;

        let laravel_config = self.config().laravel;
        if laravel_config.schema.enabled() || laravel_config.migrations.enabled() {
            let bp_macros = self.laravel.macros.read().blueprint_macro_closures();
            let schema_root = root.to_path_buf();
            let app_root = self.laravel_root().unwrap_or_else(|| root.to_path_buf());
            let schema_config = laravel_config.clone();
            let loaded = run_blocking_cancel_safe("load_schema_index", move || {
                crate::laravel::virtual_members::database_schema::load_schema_index(
                    &schema_root,
                    &app_root,
                    &schema_config,
                    &bp_macros,
                )
            })
            .await;
            match loaded {
                Some(Ok(index)) => {
                    self.resolved_class_cache
                        .write()
                        .laravel_mut()
                        .set_schema_index(index.clone());
                    *self.laravel.schema_index.write() = index;
                }
                Some(Err(e)) => {
                    self.log(
                        MessageType::Warning,
                        format!("Failed to load Laravel schema dumps: {}", e),
                    )
                    .await;
                }
                None => {}
            }
        }

        // Warm the Eloquent Builder resolution cache; a non-Laravel
        // workspace has nothing to warm.
        progress.set_percentage(90, "Warming Laravel completions");
        let warm_backend = self.clone_for_blocking();
        let warmed = run_blocking_cancel_safe("warm_laravel_completion_cache", move || {
            warm_backend.warm_laravel_completion_cache()
        })
        .await
        .unwrap_or(0);
        if warmed > 0 {
            tracing::info!("PHPantom: warmed {} Laravel completion classes", warmed);
        }
    }

    /// Read what the service providers register and build the Blade index
    /// on it, then let the requests that need either proceed by dropping
    /// `indexing`.
    ///
    /// Needs only the class index, so it runs beside
    /// [`Self::run_laravel_startup`] rather than after it: requests against
    /// a template wait for this.
    pub(crate) async fn build_template_index(&self, indexing: StartupGuard) {
        if !self.resolved_class_cache.read().is_laravel_enabled() {
            return;
        }
        // Each of these parses the project's provider and Blade files, so
        // they run on the blocking pool: `initialized` is a notification
        // and tower-lsp cannot dispatch anything else while it runs.
        let backend = self.clone_for_blocking();
        let discovered = run_blocking_cancel_safe("build_template_index", move || {
            let _indexing = indexing;
            // A file opened before the class index was complete can have
            // recorded a provider's class as missing.
            backend.clear_not_found_caches();
            backend.build_laravel_provider_indexes();
            let discovery = backend.blade_discovery();
            // The templates lowered before now were lowered without either.
            backend.refresh_blade_injected_vars();
            (
                discovery.views.len(),
                discovery.components.len(),
                discovery.livewire.len(),
            )
        })
        .await;
        if let Some((views, components, livewire)) = discovered {
            tracing::info!(
                "PHPantom: discovered {} Blade templates, {} component classes, {} Livewire components",
                views,
                components,
                livewire,
            );
        }
    }

    /// Scan project source for the remaining Laravel indexes, once the
    /// workspace is indexed: the Artisan commands and the pivot sources,
    /// which no request at startup waits for.
    pub(crate) async fn build_laravel_indexes(&self) {
        if !self.resolved_class_cache.read().is_laravel_enabled() {
            return;
        }
        let index_backend = self.clone_for_blocking();
        run_background_pass("build_laravel_indexes", move || {
            index_backend.build_laravel_command_index();
            index_backend.load_laravel_pivot_sources();
        })
        .await;
    }

    /// Record whether the project is a Laravel application, which turns
    /// the Laravel providers and indexes on or off.
    pub(crate) fn set_laravel_project(&self, is_laravel: bool) {
        self.resolved_class_cache
            .write()
            .laravel_mut()
            .set_enabled(is_laravel);
    }

    /// Record whether a permission package answers authorization checks
    /// from the database, so the abilities the project uses are not
    /// written in its source.
    pub(crate) fn set_runtime_permission_package(&self, runtime_permissions: bool) {
        self.laravel
            .gates
            .write()
            .set_runtime_permission_package(runtime_permissions);
    }

    /// Forget the facts read from the project's config files, for them to
    /// be read again.
    pub(crate) fn clear_laravel_config_facts(&self) {
        self.laravel.clear_config_facts();
        // A class can extend another by its facade alias.
        self.symbols.note_subtype_change();
    }
}

/// Discover what a Laravel project registers through its service
/// providers, the way the LSP's `initialized` handler does once the
/// workspace is indexed.
///
/// Must run after [`parse_user_files`](crate::analyse::parse_user_files): discovery reads the project's own
/// providers.  Without it the `now()`/`today()` helpers and the Date
/// facade resolve to nothing, `config()`/`view()`/`trans()`/`route()`
/// string keys are all unknown, and morph aliases, gate abilities, Artisan
/// command names, and vendor-registered macros read as invalid, model
/// columns ignore the schema dumps and migrations, and a
/// many-to-many target declared outside the analysed paths has no `$pivot`,
/// so a run
/// would report (or fix against) false positives.  A project that is not
/// Laravel has nothing to discover.
pub(crate) fn discover_laravel_resources(backend: &Backend) {
    if !backend.resolved_class_cache.read().is_laravel_enabled() {
        return;
    }
    let providers = backend.laravel_providers();
    backend.build_laravel_date_class(&providers);
    backend.build_provider_resources(&providers);
    backend.build_laravel_morph_map_index(&providers);
    backend.build_laravel_gate_index(&providers);
    backend.build_laravel_middleware_index(&providers);
    // `update_ast` only refreshes these from the files it parses, which
    // here is the project's own source, so without a scan of the whole
    // FQN index the vendor entries are missing.
    backend.build_laravel_command_index();
    backend.build_laravel_macro_index(&providers);
    // After the macro index: a migration's custom `Blueprint` column
    // helpers come from it.
    let root = backend.workspace_root().read().clone();
    if let Some(root) = root {
        backend.reload_laravel_schema_index(&root);
    }
    backend.load_laravel_pivot_sources();
}
