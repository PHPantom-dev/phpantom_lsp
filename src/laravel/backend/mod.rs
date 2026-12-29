//! Laravel self-scan: the index-building passes that read the project's
//! own source (service providers, macro registrations, morph maps, gates,
//! event listeners and observers, console commands, middleware, published
//! resources, migrations) and the incremental refreshes that re-run one of
//! them when a file the pass depends on changes.
//!
//! The indexes these passes fill are consumed by
//! [`crate::laravel::virtual_members`]; this module is only the scanner.
//! Each index has its own file; what they share is the discovery of the
//! registered service providers, which lives here.

mod class_loading;
mod commands;
mod date_class;
mod edits;
mod events;
mod gates;
mod macros;
mod middleware;
mod modules;
mod morph_map;
mod pivots;
mod provider_resources;
mod related;
mod schema;
mod startup;
mod state;
mod storage;
mod string_key_cache;
mod watch;

pub(crate) use class_loading::CLASS_LOAD_HOOKS;
pub(crate) use startup::discover_laravel_resources;
pub(crate) use state::LaravelState;
pub(crate) use string_key_cache::{
    KeyTable, LaravelStringKeyBuildLocks, LaravelStringKeyCache, has_validation_registration,
    view_roots_miss,
};
pub(crate) use watch::{LaravelWatchClassifier, LaravelWatchedChanges};

use crate::Backend;
use crate::laravel::virtual_members::file_contributions::{Contribution, FileContributions};

/// The app's provider registration files: `bootstrap/providers.php`
/// (Laravel 11+) and `config/app.php` (Laravel 10 and older).
const PROVIDER_LIST_FILES: [&str; 2] = ["bootstrap/providers.php", "config/app.php"];

/// Orchestra Testbench's configuration file, in the order it looks for one.
const TESTBENCH_CONFIG_FILES: [&str; 3] = [
    "testbench.yaml",
    "testbench.yaml.example",
    "testbench.yaml.dist",
];

/// The service providers a Laravel project registers, each tagged with how
/// it was registered so a container key two of them bind can be settled the
/// way the container settles it.
///
/// Reading the list means parsing every `vendor/composer/installed.json`
/// (often megabytes of JSON) plus the app's own provider files, so a pass
/// that builds several indexes reads it once and hands it to each one.
pub(crate) struct LaravelProviders {
    providers: Vec<(String, crate::laravel::virtual_members::ProviderOrigin)>,
}

impl LaravelProviders {
    /// Every provider FQN, in registration order.
    pub(crate) fn fqns(&self) -> impl Iterator<Item = &str> {
        self.providers.iter().map(|(fqn, _)| fqn.as_str())
    }

    /// Every provider with the way it was registered, in registration
    /// order.
    pub(crate) fn with_origin(
        &self,
    ) -> &[(String, crate::laravel::virtual_members::ProviderOrigin)] {
        &self.providers
    }
}

/// The provider list for one refresh, read the first time a pass in that
/// refresh asks for it and shared by every pass after.
///
/// An `update_ast` runs several refreshes, and an edit to a seed file (a
/// service provider, or the app's provider-registration files) can make
/// two or three of them rebuild from the list; without this each rebuild
/// would parse every `installed.json` again.
pub(crate) struct ProvidersOnce<'a> {
    backend: &'a Backend,
    providers: std::cell::OnceCell<LaravelProviders>,
}

impl<'a> ProvidersOnce<'a> {
    pub(crate) fn new(backend: &'a Backend) -> Self {
        Self {
            backend,
            providers: std::cell::OnceCell::new(),
        }
    }

    /// The provider list, read on first use.
    pub(crate) fn get(&self) -> &LaravelProviders {
        self.providers
            .get_or_init(|| self.backend.laravel_providers())
    }
}

impl Backend {
    /// Collect every Laravel service provider that could register a macro, a
    /// resource, or a binding: those installed vendor packages auto-discover
    /// (via `extra.laravel.providers` in each vendor's `installed.json`),
    /// those the app lists in `bootstrap/providers.php` / `config/app.php`,
    /// for a package that is the project, its own `extra.laravel.providers`
    /// and the ones its `testbench.yaml` lists, and those of the modules
    /// `[laravel.modules]` names.
    ///
    /// A provider reached both ways keeps the origin it was first found under:
    /// the container registers it once, at the first point it is named.
    pub(crate) fn laravel_providers(&self) -> LaravelProviders {
        use crate::laravel::virtual_members::ProviderOrigin;

        let mut providers: Vec<(String, ProviderOrigin)> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut push =
            |providers: &mut Vec<(String, ProviderOrigin)>, fqn: String, origin: ProviderOrigin| {
                if seen.insert(fqn.clone()) {
                    providers.push((fqn, origin));
                }
            };

        // Copied out so the lock is not held across the file reads.
        let vendor_dirs = self.workspace.vendor_dir_paths.lock().clone();
        for vendor_dir in &vendor_dirs {
            let installed = vendor_dir.join("composer").join("installed.json");
            if let Ok(content) = crate::util::read_file_to_string(&installed) {
                for fqn in crate::laravel::virtual_members::parse_installed_providers(&content) {
                    push(&mut providers, fqn, ProviderOrigin::Package);
                }
            }
        }

        // A package worked on from its own repository has no application
        // around it to list its providers.  Its own `composer.json` names
        // the ones an installing application would discover, and
        // `testbench.yaml` the ones Orchestra Testbench registers for its
        // tests.
        let root = self.laravel_root();
        if let Some(root) = &root
            && let Ok(content) = crate::util::read_file_to_string(root.join("composer.json"))
        {
            for fqn in crate::laravel::virtual_members::parse_root_package_providers(&content) {
                push(&mut providers, fqn, ProviderOrigin::Package);
            }
        }

        for uri in self.laravel_provider_list_uris().into_iter().flatten() {
            let Some(content) = self.get_file_content(&uri) else {
                continue;
            };
            for fqn in crate::laravel::virtual_members::parse_provider_class_list(&content) {
                // The configured list is registered `Illuminate\*` first,
                // then the auto-discovered packages, then the rest, which is
                // the order `registerConfiguredProviders()` partitions it
                // into.
                let origin = if fqn.starts_with("Illuminate\\") {
                    ProviderOrigin::Framework
                } else {
                    ProviderOrigin::Application
                };
                push(&mut providers, fqn, origin);
            }
        }

        // Testbench reads the first of these that exists.
        if let Some(root) = &root
            && let Some(content) = TESTBENCH_CONFIG_FILES
                .iter()
                .find_map(|name| crate::util::read_file_to_string(root.join(name)).ok())
        {
            for fqn in crate::laravel::virtual_members::parse_testbench_providers(&content) {
                push(&mut providers, fqn, ProviderOrigin::Application);
            }
        }

        for fqn in self.laravel_module_providers() {
            push(&mut providers, fqn, ProviderOrigin::Application);
        }

        LaravelProviders { providers }
    }

    /// Build every index that is read out of the registered service
    /// providers, reading the provider list once for all of them.
    ///
    /// The macro index is left out: startup builds it earlier, before the
    /// schema index that reads its `Blueprint` macros.
    pub(crate) fn build_laravel_provider_indexes(&self) {
        let providers = self.laravel_providers();
        self.build_laravel_date_class(&providers);
        self.build_provider_resources(&providers);
        self.build_laravel_morph_map_index(&providers);
        self.build_laravel_gate_index(&providers);
        self.build_laravel_event_index(&providers);
        self.build_laravel_middleware_index(&providers);
    }

    /// Scan every registered service provider's file into `files`, one
    /// contribution per file, and report how many files were read.
    ///
    /// A file two providers share is read once, and a scan that registers
    /// nothing leaves no entry.  The caller rebuilds the registry's derived
    /// lookups afterwards, so a bulk build rebuilds once.
    fn scan_providers_into<C: Contribution>(
        &self,
        providers: &LaravelProviders,
        files: &mut FileContributions<C>,
        mut scan: impl FnMut(&str) -> C,
    ) -> usize {
        let mut scanned = 0usize;
        for fqn in providers.fqns() {
            let Some(uri) = self.resolve_class_uri(fqn) else {
                continue;
            };
            if files.has_uri(&uri) {
                continue;
            }
            let Some(content) = self.get_file_content(&uri) else {
                continue;
            };
            scanned += 1;
            files.set_file(uri, scan(&content));
        }
        scanned
    }

    /// Resolve a class FQN to the URI of the file that declares it, loading the
    /// class if it is not yet in the FQN → URI index.  Used to locate provider
    /// source files for the macro scan.
    pub(crate) fn resolve_class_uri(&self, fqn: &str) -> Option<String> {
        if let Some(uri) = self.symbols.fqn_uri_index.read().get(fqn).cloned() {
            return Some(uri);
        }
        // Not indexed yet: loading the class populates its FQN → URI entry.
        self.find_or_load_class(fqn);
        self.symbols.fqn_uri_index.read().get(fqn).cloned()
    }

    /// The URIs of the app's provider registration files
    /// ([`PROVIDER_LIST_FILES`]), or none outside a workspace.
    fn laravel_provider_list_uris(&self) -> Option<[String; 2]> {
        let root = self.laravel_root()?;
        Some(PROVIDER_LIST_FILES.map(|rel| crate::util::path_to_uri(&root.join(rel))))
    }

    /// Whether `uri` is one of the app's provider registration files
    /// (`bootstrap/providers.php` / `config/app.php`), whose macro-relevant
    /// references are the provider class list rather than method-body class
    /// references.
    fn is_laravel_provider_list_uri(&self, uri: &str) -> bool {
        self.laravel_provider_list_uris()
            .is_some_and(|uris| uris.iter().any(|list_uri| list_uri == uri))
    }

    /// Drop what a file deleted from disk contributed to the Laravel
    /// registries.
    ///
    /// Each registry keys a file's registrations by its URI and replaces
    /// them whenever the file is parsed, which a deleted file never is
    /// again.  Re-running the passes against empty content hands them what
    /// the file now contributes and lets each keep its own downstream
    /// invalidation (evicting the classes a macro attached to, dropping the
    /// storage disk type, marking the pivot index dirty).
    pub(crate) fn forget_laravel_file_contributions(&self, uri: &str) {
        let providers = ProvidersOnce::new(self);
        self.refresh_laravel_macros(uri, "", &providers);
        self.refresh_laravel_storage_drivers(uri, "");
        self.refresh_laravel_pivots(uri, "");
        self.refresh_laravel_command_index(uri);
        self.refresh_laravel_morph_map(uri, "");
        self.refresh_laravel_gates(uri, "");
        self.refresh_laravel_events(uri, "");
        self.refresh_laravel_middleware(uri, "");
        self.forget_laravel_provider_resources(uri);
    }

    fn is_in_vendor_dir(&self, path: &std::path::Path) -> bool {
        self.workspace
            .vendor_dir_paths
            .lock()
            .iter()
            .any(|vendor_dir| path.starts_with(vendor_dir))
    }
}
