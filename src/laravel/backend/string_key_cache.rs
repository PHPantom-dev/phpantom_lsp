//! The workspace-wide Laravel string-key enumerations, cached on the
//! `Backend` until an edit invalidates them.

use std::sync::Arc;

use crate::laravel::virtual_members::is_route_file_uri;

/// The Laravel string keys (routes, config keys, views, translations,
/// abilities, …) enumerated from the workspace, each built on first use
/// and dropped again when an edit could change it.
#[derive(Default)]
pub(crate) struct LaravelStringKeyCache {
    /// Named rate limiters registered by service providers and their helpers.
    pub rate_limiters:
        Option<Arc<crate::laravel::virtual_members::rate_limiters::RateLimiterCatalog>>,
    /// Installed validation rules and the project's custom registrations.
    pub validation_rules:
        Option<Arc<crate::laravel::virtual_members::validation_strings::catalog::RuleCatalog>>,
    /// Named routes with the URI each was registered with, plus any group
    /// prefixes whose full set of children is unknowable.  Shared behind an
    /// `Arc` because both the name list and the parameter names of one route
    /// are read from it, and cloning the whole table per read would be waste.
    pub routes: Option<std::sync::Arc<crate::laravel::virtual_members::RouteDiscovery>>,
    /// How many times what the route files declare was dropped, so that a
    /// table whose build began before a drop is not kept after it.
    pub route_drops: u64,
    /// The files edited since the build of `routes` under way began.
    /// `None` when no build is under way.
    pub routes_edited: Option<Vec<String>>,
    /// The same for the build of `rate_limiters`.
    pub rate_limiters_edited: Option<Vec<String>>,
    /// The config keys `config/` declares, sorted, so a lookup is a binary
    /// search rather than a set built per diagnostic pass.  Like the other
    /// key lists, shared behind an `Arc` so a read does not copy it.
    pub config_keys: Option<std::sync::Arc<[String]>>,
    /// Every Blade view name the project ships, sorted.
    pub view_names: Option<std::sync::Arc<[String]>>,
    /// The Blade view roots `config/view.php` configures, each with its
    /// canonical spelling.  Every template's view name is worked out
    /// against them, which would otherwise re-read and re-parse the config
    /// file once per template.
    pub view_roots: Option<std::sync::Arc<Vec<crate::blade::view_paths::ViewRoot>>>,
    /// Livewire 4's view-based component directories, read from
    /// `config/livewire.php` and the installed Livewire's own config.
    pub livewire_views: Option<std::sync::Arc<crate::blade::livewire_views::LivewireViews>>,
    /// Shared translation declarations, values, locales, and file locations.
    pub translations: Option<Arc<crate::laravel::virtual_members::TranslationCatalog>>,
    /// The Blade templates and component classes the project ships, keyed
    /// by the names Laravel addresses them under.  Shared behind an `Arc`
    /// because consumers look up a single name in one of its three maps and
    /// cloning the whole index per lookup would be waste.
    pub blade_discovery: Option<std::sync::Arc<crate::blade::discovery::BladeDiscovery>>,
    /// The section and stack names every template of the project writes,
    /// with what each one extends and includes.  Shared behind an `Arc`
    /// because an edit updates the entry of the one template that changed
    /// rather than replacing the whole index.
    pub blade_blocks: Option<std::sync::Arc<crate::blade::block_index::BladeBlockIndex>>,
    /// The parsed tree of every config file, framework defaults merged in,
    /// keyed by its prefix.  Shared behind an `Arc` because every
    /// `config('…')` call the type engine resolves reads it.
    pub config_trees: Option<std::sync::Arc<Vec<(String, crate::array_file::values::ConfigNode)>>>,
    /// The variables service providers share into every template, and the
    /// ones their view composers add to the templates they target, with each
    /// value expression already resolved to a type.  Shared behind an `Arc`
    /// because every Blade template reads the whole set to pick the groups
    /// that reach it.
    pub shared_view_vars: Option<std::sync::Arc<Vec<crate::blade::shared_vars::SharedVarGroup>>>,
    /// Every authorization ability the project knows: `Gate::define()`
    /// registrations plus the methods of every policy class, sorted.
    pub gate_abilities: Option<std::sync::Arc<[String]>>,
    /// The listeners Laravel's event discovery registers, for the code
    /// lenses that link an event and its listeners.
    pub discovered_listeners: Option<Arc<[super::related::DiscoveredListener]>>,
    /// Where Inertia looks for the pages a render names, read from
    /// `config/inertia.php`.
    #[cfg(feature = "inertia")]
    pub inertia_pages: Option<Arc<crate::inertia::InertiaPages>>,
}

/// Compute-once guards for the entries of [`LaravelStringKeyCache`].
///
/// Every enumeration behind that cache walks the workspace from disk.
/// A plain check-then-fill cache stampedes under the parallel
/// diagnostic pass: all workers miss the empty slot in the same
/// instant, and each one repeats the identical walk while the others
/// queue behind the workspace index lock. Holding the matching guard
/// across the build means one worker walks and the rest wait once,
/// then read the filled slot.
///
/// One guard per slot rather than one shared guard: the enumerations
/// are independent, and a shared guard would let a worker that needs
/// view names wait out an unrelated route-name build.
#[derive(Default)]
pub(crate) struct LaravelStringKeyBuildLocks {
    /// Serializes discovery of provider-defined rate limiters.
    pub rate_limiters: parking_lot::Mutex<()>,
    /// Serializes discovery of installed and application validation rules.
    pub validation_rules: parking_lot::Mutex<()>,
    pub routes: parking_lot::Mutex<()>,
    pub config_keys: parking_lot::Mutex<()>,
    pub view_names: parking_lot::Mutex<()>,
    pub view_roots: parking_lot::Mutex<()>,
    pub livewire_views: parking_lot::Mutex<()>,
    pub translations: parking_lot::Mutex<()>,
    pub config_trees: parking_lot::Mutex<()>,
    pub blade_discovery: parking_lot::Mutex<()>,
    pub blade_blocks: parking_lot::Mutex<()>,
    pub shared_view_vars: parking_lot::Mutex<()>,
    pub gate_abilities: parking_lot::Mutex<()>,
    pub discovered_listeners: parking_lot::Mutex<()>,
    #[cfg(feature = "inertia")]
    pub inertia_pages: parking_lot::Mutex<()>,
}

impl crate::Backend {
    /// Drop the routes when `published` holds a route file.
    ///
    /// A file that changed on disk is in no list of files from the moment
    /// its old parse goes until its new one is published, so routes read in
    /// between are missing its own.  Library code is never listed: its route
    /// files are read by path, so parsing one changes nothing.
    pub(crate) fn forget_routes_read_before<'a>(
        &self,
        mut published: impl Iterator<Item = &'a str>,
    ) {
        if published.any(|uri| is_route_file_uri(uri) && !self.is_library_uri(uri)) {
            self.laravel.string_key_cache.write().forget_routes();
        }
    }

    /// Drop the key lists and typed usages affected by an edited or removed file.
    pub(crate) fn invalidate_laravel_string_keys(&self, uri: &str, content: &str) {
        self.laravel
            .string_key_cache
            .write()
            .invalidate_for_uri(uri, content);
        // Provider configuration can change which checks are confirmed in
        // other files even when no PHP class signature changes.
        if uri.ends_with("/config/auth.php")
            && self.laravel.auth_provider_models.write().take().is_some()
        {
            self.retire_typed_receiver_spans();
        }
    }
}

impl LaravelStringKeyCache {
    /// Drop the routes and the rate limiters, which are read from the same
    /// files, along with any build of either that is under way.
    pub(crate) fn forget_routes(&mut self) {
        self.routes = None;
        self.rate_limiters = None;
        self.route_drops += 1;
    }

    pub(crate) fn invalidate_for_uri(&mut self, uri: &str, content: &str) {
        for edited in [&mut self.routes_edited, &mut self.rate_limiters_edited]
            .into_iter()
            .flatten()
        {
            edited.push(uri.to_string());
        }
        if let Some(catalog) = &self.rate_limiters
            && (catalog.reads(uri)
                || uri.ends_with("/bootstrap/providers.php")
                || uri.ends_with("/config/app.php")
                || uri.ends_with("/composer.json")
                || uri.ends_with("/composer.lock")
                || uri.ends_with("/composer/installed.json")
                || (memchr::memmem::find(content.as_bytes(), b"RateLimiter").is_some()
                    && crate::laravel::virtual_members::rate_limiters::may_register_rate_limiter(
                        content,
                    )))
        {
            self.rate_limiters = None;
        }
        if self
            .validation_rules
            .as_ref()
            .is_some_and(|catalog| catalog.reads(uri))
            || uri.ends_with("/bootstrap/providers.php")
            || uri.ends_with("/config/app.php")
            || uri.ends_with("/composer.json")
            || uri.ends_with("/composer.lock")
            || has_validation_registration(content)
        {
            self.validation_rules = None;
        }
        // Abilities come from `Gate::define()` calls and from the methods of
        // every policy class, so an edit to either invalidates the set.  The
        // token is `Gate::` rather than `Gate` so an unrelated `Gateway` does
        // not throw the enumeration away on every keystroke.
        // Discovery reads the classes under a `Listeners` namespace, which
        // PSR-4 puts under a `Listeners` directory.
        if uri.contains("/Listeners/") {
            self.discovered_listeners = None;
        }
        if uri.ends_with("Policy.php")
            || memchr::memmem::find(content.as_bytes(), b"Gate::").is_some()
        {
            self.gate_abilities = None;
        }
        // A Folio page registers a route without ever touching `routes/`, so
        // its own edits have to invalidate the route cache too — gated on
        // the page mentioning `Folio` at all (its `name()` import or a
        // fully-qualified call), the same way the `Gate::` check above
        // avoids paying for every unrelated Blade edit.  `bootstrap/app.php`
        // is where a Folio mount is most commonly registered
        // (`withRouting(pages: ...)`), and it is not a service provider, so
        // it needs its own trigger rather than riding along with one.
        // Routes are also registered from files loaded outside `routes/`,
        // such as a module's route file a service provider loads, so an edit
        // to any file the last scan read drops them too.  A scan still under way
        // checks the files noted above once it is done.
        if is_route_file_uri(uri)
            || uri.ends_with("/bootstrap/app.php")
            || (uri.ends_with(".blade.php")
                && memchr::memmem::find(content.as_bytes(), b"Folio").is_some())
            || self.routes.as_ref().is_some_and(|routes| routes.reads(uri))
        {
            self.forget_routes();
        }
        if uri.contains("/config/") {
            self.config_keys = None;
            self.config_trees = None;
        }
        #[cfg(feature = "inertia")]
        if uri.ends_with("/config/inertia.php") {
            self.inertia_pages = None;
        }
        // View roots are configurable via `config/view.php`, so a Blade
        // file may live outside `resources/views/`. Invalidate on any
        // Blade file, any path containing a `views/` directory, and on
        // `config/view.php` itself (which changes the set of roots).
        let looks_like_view_file = uri.ends_with(".blade.php") || uri.contains("/views/");
        // Livewire 4 adds the directories `config/livewire.php` lists as
        // view roots and view namespaces of their own.
        let livewire_config = uri.ends_with("/config/livewire.php");
        if livewire_config {
            self.livewire_views = None;
        }
        if looks_like_view_file || livewire_config || uri.contains("/config/view.php") {
            self.view_names = None;
        }
        // A file that is not covered by any already-known root may be the
        // first one to land under a directory that has just appeared (a
        // `resources/views` created after the roots were cached, or a
        // custom root from `config/view.php` that didn't exist yet):
        // recompute so the new directory is picked up without waiting for
        // `config/view.php` itself to change.
        if uri.contains("/config/view.php")
            || livewire_config
            || (looks_like_view_file
                && self
                    .view_roots
                    .as_deref()
                    .is_some_and(|roots| !crate::blade::view_paths::view_root_covers(roots, uri)))
        {
            self.view_roots = None;
        }
        if uri.contains("/lang/")
            || self
                .translations
                .as_ref()
                .is_some_and(|catalog| catalog.contains_uri(uri))
        {
            self.translations = None;
        }
    }
}

/// Check only registration call tokens: `extends` occurs in nearly
/// every form request, where body edits must retain the workspace catalog.
pub(crate) fn has_validation_registration(content: &str) -> bool {
    let bytes = content.as_bytes();
    memchr::memmem::find_iter(bytes, b"::")
        .chain(memchr::memmem::find_iter(bytes, b"->"))
        .any(|offset| {
            let start = crate::text_scan::skip_php_trivia(bytes, offset + 2);
            let mut end = start;
            while bytes
                .get(end)
                .is_some_and(|byte| crate::text_scan::is_ident_byte(*byte))
            {
                end += 1;
            }
            [
                b"extend".as_slice(),
                b"extendImplicit",
                b"extendDependent",
                b"resolver",
            ]
            .iter()
            .any(|name| bytes[start..end].eq_ignore_ascii_case(name))
                && bytes.get(crate::text_scan::skip_php_trivia(bytes, end)) == Some(&b'(')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::laravel::virtual_members::validation_strings::catalog::RuleCatalog;

    #[test]
    fn validation_catalog_survives_unrelated_class_body_edits() {
        let catalog = Arc::new(RuleCatalog::default());
        let mut cache = LaravelStringKeyCache {
            validation_rules: Some(Arc::clone(&catalog)),
            ..LaravelStringKeyCache::default()
        };
        for content in [
            "<?php class Request extends FormRequest { public function rules() { return ['name' => 'required']; } }",
            "<?php class Request extends FormRequest { public function rules() { return ['name' => 'required|string']; } }",
            "<?php SomeClass::extended(); SomeClass::extendImplicitly(); SomeClass::extend;",
            "<?php SomeClass:: /* unfinished comment",
        ] {
            cache.invalidate_for_uri("file:///app/Request.php", content);
            assert!(Arc::ptr_eq(
                cache.validation_rules.as_ref().unwrap(),
                &catalog
            ));
        }
    }

    #[test]
    fn validation_catalog_detects_new_registration_calls() {
        for content in [
            "<?php Validator::extend('custom', fn () => true);",
            "<?php Rules::extendImplicit ('custom', fn () => true);",
            "<?php Rules :: \n extendDependent \t ('custom', fn () => true);",
            "<?php Rules::EXTEND('custom', fn () => true);",
            "<?php Rules::EXTENDIMPLICIT('custom', fn () => true);",
            "<?php Rules::EXTENDDEPENDENT('custom', fn () => true);",
            "<?php Rules:: /* method */ extend /* arguments */ ('custom', fn () => true);",
            "<?php Rules:: // method\n extend # arguments\n ('custom', fn () => true);",
            "<?php $factory->extend('custom', fn () => true);",
            "<?php $factory -> EXTENDIMPLICIT ('custom', fn () => true);",
            "<?php $factory?-> /* comment */ extendDependent ('custom', fn () => true);",
            "<?php Validator::resolver(fn () => new CustomValidator);",
            "<?php $factory->RESOLVER (fn () => new CustomValidator);",
        ] {
            let mut cache = LaravelStringKeyCache {
                validation_rules: Some(Arc::new(RuleCatalog::default())),
                ..LaravelStringKeyCache::default()
            };
            cache.invalidate_for_uri("file:///app/NewRules.php", content);
            assert!(cache.validation_rules.is_none(), "{content}");
        }
    }
}
