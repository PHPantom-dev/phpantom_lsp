//! The workspace-wide Laravel string-key enumerations, cached on the
//! `Backend` until an edit invalidates them.

use std::sync::Arc;

use crate::laravel::virtual_members::is_route_file_uri;
use crate::parser::ast_publish::PreparedAstIndexUpdate;

/// One enumeration of [`LaravelStringKeyCache`]: what the last build
/// returned, and what happened to the files behind it while a build is under
/// way.
///
/// The value can only be dropped through [`forget`](Self::forget), which
/// counts the drop, so a build that began before one is never kept after it.
pub(crate) struct KeyTable<T> {
    value: Option<T>,
    /// How many times the table was dropped, built or not.
    drops: u64,
    /// The files edited since the build under way began.  `None` when no
    /// build is under way.
    edited: Option<Vec<String>>,
}

impl<T> Default for KeyTable<T> {
    fn default() -> Self {
        Self {
            value: None,
            drops: 0,
            edited: None,
        }
    }
}

impl<T> KeyTable<T> {
    /// A table already built.
    #[cfg(test)]
    pub(crate) fn built(value: T) -> Self {
        Self {
            value: Some(value),
            ..Self::default()
        }
    }

    pub(crate) fn get(&self) -> Option<&T> {
        self.value.as_ref()
    }

    /// Drop the table, along with any build of it that is under way.
    pub(crate) fn forget(&mut self) {
        self.value = None;
        self.drops += 1;
    }

    /// Whether a build is under way.
    pub(crate) fn is_building(&self) -> bool {
        self.edited.is_some()
    }

    /// Whether there is anything for [`forget`](Self::forget) to drop.
    pub(crate) fn is_built_or_building(&self) -> bool {
        self.value.is_some() || self.is_building()
    }

    /// Have a build under way look at the edit to `uri` once it is done.
    pub(crate) fn note_edit(&mut self, uri: &str) {
        if let Some(edited) = &mut self.edited {
            edited.push(uri.to_string());
        }
    }

    /// Start a build.  Returns the drop count to finish it with.
    pub(crate) fn begin_build(&mut self) -> u64 {
        self.edited = Some(Vec::new());
        self.drops
    }

    /// End the build that began at `drops`, keeping `value` unless the table
    /// was dropped meanwhile.
    ///
    /// Returns the files edited since the build began, past the first
    /// `settled` of them, when there are any.  The build is then still under
    /// way, and is to be finished again once `value` accounts for them.
    pub(crate) fn finish_build(
        &mut self,
        drops: u64,
        settled: usize,
        value: &T,
    ) -> Option<Vec<String>>
    where
        T: Clone,
    {
        if self.drops == drops {
            let unsettled = self
                .edited
                .as_ref()
                .and_then(|edited| edited.get(settled..));
            if let Some(unsettled) = unsettled.filter(|uris| !uris.is_empty()) {
                return Some(unsettled.to_vec());
            }
            self.value = Some(value.clone());
        }
        self.edited = None;
        None
    }
}

/// The Laravel string keys (routes, config keys, views, translations,
/// abilities, …) enumerated from the workspace, each built on first use
/// and dropped again when an edit could change it.
#[derive(Default)]
pub(crate) struct LaravelStringKeyCache {
    /// Named rate limiters registered by service providers and their helpers.
    pub rate_limiters:
        KeyTable<Arc<crate::laravel::virtual_members::rate_limiters::RateLimiterCatalog>>,
    /// Installed validation rules and the project's custom registrations.
    pub validation_rules:
        KeyTable<Arc<crate::laravel::virtual_members::validation_strings::catalog::RuleCatalog>>,
    /// Named routes with the URI each was registered with, plus any group
    /// prefixes whose full set of children is unknowable.  Shared behind an
    /// `Arc` because both the name list and the parameter names of one route
    /// are read from it, and cloning the whole table per read would be waste.
    pub routes: KeyTable<std::sync::Arc<crate::laravel::virtual_members::RouteDiscovery>>,
    /// The config keys `config/` declares, sorted, so a lookup is a binary
    /// search rather than a set built per diagnostic pass.  Like the other
    /// key lists, shared behind an `Arc` so a read does not copy it.
    pub config_keys: KeyTable<std::sync::Arc<[String]>>,
    /// Every Blade view name the project ships, sorted.
    pub view_names: KeyTable<std::sync::Arc<[String]>>,
    /// The Blade view roots `config/view.php` configures, each with its
    /// canonical spelling.  Every template's view name is worked out
    /// against them, which would otherwise re-read and re-parse the config
    /// file once per template.
    pub view_roots: KeyTable<std::sync::Arc<Vec<crate::blade::view_paths::ViewRoot>>>,
    /// Livewire 4's view-based component directories, read from
    /// `config/livewire.php` and the installed Livewire's own config.
    pub livewire_views: KeyTable<std::sync::Arc<crate::blade::livewire_views::LivewireViews>>,
    /// Shared translation declarations, values, locales, and file locations.
    pub translations: KeyTable<Arc<crate::laravel::virtual_members::TranslationCatalog>>,
    /// The Blade templates and component classes the project ships, keyed
    /// by the names Laravel addresses them under.  Shared behind an `Arc`
    /// because consumers look up a single name in one of its three maps and
    /// cloning the whole index per lookup would be waste.
    pub blade_discovery: KeyTable<std::sync::Arc<crate::blade::discovery::BladeDiscovery>>,
    /// The section and stack names every template of the project writes,
    /// with what each one extends and includes.  Shared behind an `Arc`
    /// because an edit updates the entry of the one template that changed
    /// rather than replacing the whole index.
    pub blade_blocks: KeyTable<std::sync::Arc<crate::blade::block_index::BladeBlockIndex>>,
    /// The parsed tree of every config file, framework defaults merged in,
    /// keyed by its prefix.  Shared behind an `Arc` because every
    /// `config('…')` call the type engine resolves reads it.
    pub config_trees:
        KeyTable<std::sync::Arc<Vec<(String, crate::array_file::values::ConfigNode)>>>,
    /// The variables service providers share into every template, and the
    /// ones their view composers add to the templates they target, with each
    /// value expression already resolved to a type.  Shared behind an `Arc`
    /// because every Blade template reads the whole set to pick the groups
    /// that reach it.
    pub shared_view_vars: KeyTable<std::sync::Arc<Vec<crate::blade::shared_vars::SharedVarGroup>>>,
    /// Every authorization ability the project knows: `Gate::define()`
    /// registrations plus the methods of every policy class, sorted.
    pub gate_abilities: KeyTable<std::sync::Arc<[String]>>,
    /// The listeners Laravel's event discovery registers, for the code
    /// lenses that link an event and its listeners.
    pub discovered_listeners: KeyTable<Arc<[super::related::DiscoveredListener]>>,
    /// Where Inertia looks for the pages a render names, read from
    /// `config/inertia.php`.
    #[cfg(feature = "inertia")]
    pub inertia_pages: KeyTable<Arc<crate::inertia::InertiaPages>>,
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
    /// Run once by the next build to end, before its result is stored, so
    /// that a test can change a file the build has already read.
    #[cfg(test)]
    pub before_store: parking_lot::Mutex<Option<BeforeStore>>,
}

#[cfg(test)]
pub(crate) type BeforeStore = Box<dyn FnOnce(&crate::Backend) + Send>;

impl crate::Backend {
    /// Drop the tables that may have been read from what the files of
    /// `published` declared before this publication.
    ///
    /// An edit drops them before the file is parsed, so a table built since
    /// then was still read from the previous parse.  `evicted` names the
    /// classes whose resolution the publication changed, which includes the
    /// ones inheriting from a class it holds.
    ///
    /// Only a file whose classes differ from its previous parse counts:
    /// reading a table can itself wake a dormant file, which publishes the
    /// classes it already had, and a table dropped by its own build would
    /// never be kept.  Library code is in none of these tables, except for
    /// its route files, which are read by path.
    pub(crate) fn forget_laravel_keys_read_before(
        &self,
        published: &[PreparedAstIndexUpdate],
        evicted: &[String],
    ) {
        // A file that changed on disk is in no list of files from the moment
        // its old parse goes until its new one is published, so routes read
        // in between are missing its own.
        if published
            .iter()
            .any(|update| is_route_file_uri(&update.uri) && !self.is_library_uri(&update.uri))
        {
            self.laravel.string_key_cache.write().forget_routes();
        }

        // A build that begins after this check reads what was published.
        let (abilities, listeners, components, rules) = {
            let cache = self.laravel.string_key_cache.read();
            (
                cache.gate_abilities.is_built_or_building(),
                cache.discovered_listeners.is_built_or_building(),
                cache.blade_discovery.is_built_or_building(),
                cache.validation_rules.is_built_or_building(),
            )
        };
        if !(abilities || listeners || components || rules) {
            return;
        }

        let registered_policies = if abilities {
            self.laravel.gates.read().registered_policy_fqns()
        } else {
            Vec::new()
        };
        let is_policy = |fqn: &String| {
            abilities && (fqn.ends_with("Policy") || registered_policies.contains(fqn))
        };
        let is_listener = |fqn: &String| listeners && fqn.contains("\\Listeners\\");

        let mut policy_changed = evicted.iter().any(is_policy);
        let mut listener_changed = evicted.iter().any(is_listener);
        let mut component_changed = false;
        let mut rule_appeared = false;
        for update in published {
            let declared = || update.old_fqns.iter().chain(&update.new_fqns);
            let names_policy = !policy_changed && declared().any(is_policy);
            let names_listener = !listener_changed && declared().any(is_listener);
            // The index holds the names of the component classes only.
            let names_component = components
                && !component_changed
                && update.old_fqns != update.new_fqns
                && crate::blade::discovery::is_component_class_uri(&update.uri);
            // A changed signature drops the rules on its own, which leaves
            // the classes of a file that had no previous parse.
            let first_parse = rules && !rule_appeared && update.old_classes.is_empty();
            if !(names_policy || names_listener || names_component || first_parse)
                || self.is_library_uri(&update.uri)
            {
                continue;
            }
            component_changed |= names_component;
            if !(names_policy || names_listener || first_parse) {
                continue;
            }
            let classes = self
                .symbols
                .uri_classes_index
                .read()
                .get(&update.uri)
                .cloned()
                .unwrap_or_default();
            rule_appeared |= first_parse
                && classes
                    .iter()
                    .any(|class| class.parent_class.is_some() || !class.interfaces.is_empty());
            let unchanged = update.old_classes.len() == classes.len()
                && update
                    .old_classes
                    .iter()
                    .zip(&classes)
                    .all(|(old, new)| old.signature_eq(new));
            policy_changed |= names_policy && !unchanged;
            listener_changed |= names_listener && !unchanged;
        }

        if component_changed {
            self.forget_blade_discovery();
        }
        if policy_changed || listener_changed || rule_appeared {
            let mut cache = self.laravel.string_key_cache.write();
            if policy_changed {
                cache.gate_abilities.forget();
            }
            if listener_changed {
                cache.discovered_listeners.forget();
            }
            if rule_appeared {
                cache.validation_rules.forget();
            }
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
        self.routes.forget();
        self.rate_limiters.forget();
    }

    pub(crate) fn invalidate_for_uri(&mut self, uri: &str, content: &str) {
        // The tables whose own content decides whether an edit matters to
        // them, which a build under way can only tell once it is done.
        self.rate_limiters.note_edit(uri);
        self.validation_rules.note_edit(uri);
        self.routes.note_edit(uri);
        self.view_roots.note_edit(uri);
        self.translations.note_edit(uri);
        self.blade_discovery.note_edit(uri);
        self.blade_blocks.note_edit(uri);

        if self.rate_limiters.is_built_or_building()
            && (self
                .rate_limiters
                .get()
                .is_some_and(|catalog| catalog.reads(uri))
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
            self.rate_limiters.forget();
        }
        if self
            .validation_rules
            .get()
            .is_some_and(|catalog| catalog.reads(uri))
            || uri.ends_with("/bootstrap/providers.php")
            || uri.ends_with("/config/app.php")
            || uri.ends_with("/composer.json")
            || uri.ends_with("/composer.lock")
            || has_validation_registration(content)
        {
            self.validation_rules.forget();
        }
        // Abilities come from `Gate::define()` calls and from the methods of
        // every policy class, so an edit to either invalidates the set.  The
        // token is `Gate::` rather than `Gate` so an unrelated `Gateway` does
        // not throw the enumeration away on every keystroke.
        // Discovery reads the classes under a `Listeners` namespace, which
        // PSR-4 puts under a `Listeners` directory.
        if uri.contains("/Listeners/") {
            self.discovered_listeners.forget();
        }
        if uri.ends_with("Policy.php")
            || memchr::memmem::find(content.as_bytes(), b"Gate::").is_some()
        {
            self.gate_abilities.forget();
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
        // to any file the last scan read drops them too.
        if is_route_file_uri(uri)
            || uri.ends_with("/bootstrap/app.php")
            || (uri.ends_with(".blade.php")
                && memchr::memmem::find(content.as_bytes(), b"Folio").is_some())
            || self.routes.get().is_some_and(|routes| routes.reads(uri))
        {
            self.forget_routes();
        }
        if uri.contains("/config/") {
            self.config_keys.forget();
            self.config_trees.forget();
        }
        #[cfg(feature = "inertia")]
        if uri.ends_with("/config/inertia.php") {
            self.inertia_pages.forget();
        }
        // View roots are configurable via `config/view.php`, so a Blade
        // file may live outside `resources/views/`. Invalidate on any
        // Blade file, any path containing a `views/` directory, and on
        // `config/view.php` itself (which changes the set of roots).
        // Livewire 4 adds the directories `config/livewire.php` lists as
        // view roots and view namespaces of their own.
        let livewire_config = uri.ends_with("/config/livewire.php");
        if livewire_config {
            self.livewire_views.forget();
        }
        if looks_like_view_file(uri) || livewire_config || uri.contains("/config/view.php") {
            self.view_names.forget();
        }
        // A file that is not covered by any already-known root may be the
        // first one to land under a directory that has just appeared (a
        // `resources/views` created after the roots were cached, or a
        // custom root from `config/view.php` that didn't exist yet):
        // recompute so the new directory is picked up without waiting for
        // `config/view.php` itself to change.
        if uri.contains("/config/view.php")
            || livewire_config
            || self
                .view_roots
                .get()
                .is_some_and(|roots| view_roots_miss(roots, uri))
        {
            self.view_roots.forget();
        }
        if uri.contains("/lang/")
            || self
                .translations
                .get()
                .is_some_and(|catalog| catalog.contains_uri(uri))
        {
            self.translations.forget();
        }
    }
}

fn looks_like_view_file(uri: &str) -> bool {
    uri.ends_with(".blade.php") || uri.contains("/views/")
}

/// Whether `uri` is a view under none of `roots`, so that its directory may
/// be a root that did not exist when they were read.
pub(crate) fn view_roots_miss(roots: &[crate::blade::view_paths::ViewRoot], uri: &str) -> bool {
    looks_like_view_file(uri) && !crate::blade::view_paths::view_root_covers(roots, uri)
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
            validation_rules: KeyTable::built(Arc::clone(&catalog)),
            ..LaravelStringKeyCache::default()
        };
        for content in [
            "<?php class Request extends FormRequest { public function rules() { return ['name' => 'required']; } }",
            "<?php class Request extends FormRequest { public function rules() { return ['name' => 'required|string']; } }",
            "<?php SomeClass::extended(); SomeClass::extendImplicitly(); SomeClass::extend;",
            "<?php SomeClass:: /* unfinished comment",
        ] {
            cache.invalidate_for_uri("file:///app/Request.php", content);
            assert!(Arc::ptr_eq(cache.validation_rules.get().unwrap(), &catalog));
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
                validation_rules: KeyTable::built(Arc::new(RuleCatalog::default())),
                ..LaravelStringKeyCache::default()
            };
            cache.invalidate_for_uri("file:///app/NewRules.php", content);
            assert!(cache.validation_rules.get().is_none(), "{content}");
        }
    }
}
