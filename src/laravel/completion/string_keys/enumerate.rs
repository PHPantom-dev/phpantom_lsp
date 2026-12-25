//! Enumerating the keys a project declares: routes, config, views,
//! translations, and gate abilities.
//!
//! Each enumeration walks the workspace from disk, so the results are
//! memoized in the backend's string-key cache and rebuilt only when a file
//! that feeds them changes.

use crate::Backend;

impl Backend {
    /// Enumerate all config keys the merged configuration holds: the
    /// project's `config/` files with the package and framework defaults
    /// merged beneath them, the way Laravel merges them.
    fn enumerate_all_config_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        for (prefix, tree) in self.cached_config_trees().iter() {
            tree.collect_keys(prefix, &mut keys);
        }
        keys.sort();
        keys.dedup();
        keys
    }

    /// Read one slot of [`LaravelStringKeyCache`], building it under
    /// `build_lock` when empty.
    ///
    /// The build is guarded rather than raced because every enumeration
    /// walks the workspace from disk: the parallel diagnostic pass
    /// otherwise has all N workers miss the same empty slot at once and
    /// each repeat the identical walk. Waiters re-check the slot after
    /// acquiring the guard, so exactly one walk happens per
    /// invalidation.
    pub(crate) fn cached_laravel_enumeration<T: Clone>(
        &self,
        build_lock: &parking_lot::Mutex<()>,
        read: impl Fn(&crate::laravel::backend::LaravelStringKeyCache) -> Option<T>,
        store: impl Fn(&mut crate::laravel::backend::LaravelStringKeyCache, T),
        build: impl FnOnce() -> T,
    ) -> T {
        if let Some(cached) = read(&self.laravel.string_key_cache.read()) {
            return cached;
        }
        let _build_guard = build_lock.lock();
        if let Some(cached) = read(&self.laravel.string_key_cache.read()) {
            return cached;
        }
        let value = build();
        store(&mut self.laravel.string_key_cache.write(), value.clone());
        value
    }

    /// [`Self::cached_laravel_enumeration`] for what is read from the route
    /// files.  A build that one of them changed under is handed to its
    /// caller and not kept, so the next caller reads the files again.
    ///
    /// `edited` is where the table's build has the files edited meanwhile
    /// noted, and `reads` tells whether the finished table read one.  Only
    /// such an edit discards it: typing in any other file would otherwise
    /// have every request build the table again.
    pub(crate) fn cached_route_enumeration<T: Clone>(
        &self,
        build_lock: &parking_lot::Mutex<()>,
        read: impl Fn(&crate::laravel::backend::LaravelStringKeyCache) -> Option<T>,
        store: impl Fn(&mut crate::laravel::backend::LaravelStringKeyCache, T),
        edited: impl Fn(&mut crate::laravel::backend::LaravelStringKeyCache) -> &mut Option<Vec<String>>,
        reads: impl Fn(&T, &str) -> bool,
        build: impl FnOnce() -> T,
    ) -> T {
        let drops_before = std::cell::Cell::new(0);
        self.cached_laravel_enumeration(
            build_lock,
            read,
            |cache, value| {
                let edits = edited(cache).take().unwrap_or_default();
                if cache.route_drops != drops_before.get() {
                    return;
                }
                if edits.iter().any(|uri| reads(&value, uri)) {
                    // The rate limiters may be under way from this table.
                    cache.route_drops += 1;
                    return;
                }
                store(cache, value);
            },
            || {
                // The index publishes the route files, and the build would wait for it.
                self.ensure_workspace_index_ready_for_request();
                {
                    let mut cache = self.laravel.string_key_cache.write();
                    *edited(&mut cache) = Some(Vec::new());
                    drops_before.set(cache.route_drops);
                }
                build()
            },
        )
    }

    /// Every named route in the project, with the URI it was registered with,
    /// plus group prefixes whose full set of children is unknowable.
    pub(crate) fn cached_routes(
        &self,
    ) -> std::sync::Arc<crate::laravel::virtual_members::RouteDiscovery> {
        self.cached_route_enumeration(
            &self.laravel.string_key_build_locks.routes,
            |cache| cache.routes.clone(),
            |cache, routes| cache.routes = Some(routes),
            |cache| &mut cache.routes_edited,
            |routes, uri| routes.reads(uri),
            || std::sync::Arc::new(crate::laravel::virtual_members::enumerate_all_routes(self)),
        )
    }

    /// Every named route's name, sorted.
    pub(crate) fn cached_route_names(&self) -> std::sync::Arc<[String]> {
        std::sync::Arc::clone(&self.cached_routes().names)
    }

    /// Every config key `config/` declares, sorted.
    pub(crate) fn cached_config_keys(&self) -> std::sync::Arc<[String]> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.config_keys,
            |cache| cache.config_keys.clone(),
            |cache, keys| cache.config_keys = Some(keys),
            || self.enumerate_all_config_keys().into(),
        )
    }

    /// Every Blade view name the project ships, sorted.
    pub(crate) fn cached_view_names(&self) -> std::sync::Arc<[String]> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.view_names,
            |cache| cache.view_names.clone(),
            |cache, names| cache.view_names = Some(names),
            || self.blade_view_names().into(),
        )
    }

    /// Every authorization ability the project defines, from `Gate::define()`
    /// registrations and policy class methods, sorted.
    pub(crate) fn cached_gate_abilities(&self) -> std::sync::Arc<[String]> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.gate_abilities,
            |cache| cache.gate_abilities.clone(),
            |cache, names| cache.gate_abilities = Some(names),
            || crate::laravel::virtual_members::enumerate_gate_abilities(self).into(),
        )
    }

    /// Every translation key, sorted and shared with the translation catalog.
    pub(crate) fn cached_trans_keys(&self) -> std::sync::Arc<[String]> {
        std::sync::Arc::clone(&self.cached_translations().keys)
    }
}
