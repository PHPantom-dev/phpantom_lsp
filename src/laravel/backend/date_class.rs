//! The date class the project's providers select with `Date::use()`, which
//! is what `now()` and `today()` return, and the other runtime switch the
//! same providers flip: whether Eloquent throws on a missing attribute.

use crate::Backend;

impl Backend {
    /// Borrow the configured Laravel date class (used by integration tests
    /// to verify that provider edits keep the `Date::use()` selection
    /// current).  The outer option is `None` until startup discovery runs;
    /// the inner option is `None` when no project override was found.
    pub fn laravel_date_class(&self) -> &parking_lot::RwLock<Option<Option<String>>> {
        &self.laravel.date_class
    }

    /// Find the date class selected by project service providers. Laravel's
    /// helpers use this factory, so `now()` and `today()` return this class
    /// rather than their broad `CarbonInterface` declaration.
    ///
    /// Runs in both the LSP `initialized` handler and the headless `analyze`
    /// pipeline so every consumer resolves the date helpers to a concrete
    /// class. Until this has run, `laravel_date_class` stays `None` and the
    /// helpers resolve to nothing rather than a stale default.
    ///
    /// The same pass records whether the providers turn on Eloquent's
    /// missing-attribute exception (see
    /// [`LaravelState::strict_attributes`](super::LaravelState::strict_attributes)).
    pub(crate) fn build_laravel_date_class(&self, providers: &super::LaravelProviders) {
        let mut configured = None;
        let mut strict_attributes = false;
        // Track every file this scan reads so the single-file refresh can tell
        // whether an edit could change the configured class.  The app's
        // provider-registration files are seeds too: editing them changes which
        // providers are registered, so a `Date::use()` in a newly added (or
        // removed) provider is picked up on the next scan.
        let mut seed_uris: std::collections::HashSet<String> = self
            .laravel_provider_list_uris()
            .into_iter()
            .flatten()
            .collect();
        for fqn in providers.fqns() {
            let Some(uri) = self.resolve_class_uri(fqn) else {
                continue;
            };
            let Some(url) = crate::util::parse_url(&uri) else {
                continue;
            };
            let Some(path) = crate::util::url_to_path(&url) else {
                continue;
            };
            if self.is_in_vendor_dir(&path) {
                continue;
            }
            seed_uris.insert(uri.clone());
            let Some(content) = self.get_file_content(&uri) else {
                continue;
            };
            if let Some(class) =
                crate::laravel::virtual_members::extract_date_factory_class(&content)
            {
                configured = Some(class);
            }
            if let Some(strict) =
                crate::laravel::virtual_members::extract_strict_attributes(&content)
            {
                strict_attributes = strict;
            }
        }
        *self.laravel.date_seed_uris.write() = seed_uris;
        self.laravel
            .strict_attributes
            .store(strict_attributes, std::sync::atomic::Ordering::Relaxed);
        let previous = self.laravel.date_class.write().replace(configured.clone());
        // `now()` reaches the configured class through this slot rather than
        // through a lookup of the provider that set it, so a cached receiver
        // resolution records no dependency on it.
        if previous != Some(configured) {
            self.clear_resolved_member_files();
        }
    }
}
