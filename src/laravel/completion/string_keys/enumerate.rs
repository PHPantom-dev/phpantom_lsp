//! Enumerating the keys a project declares: routes, config, views,
//! translations, and gate abilities.
//!
//! Each enumeration walks the workspace from disk, so the results are
//! memoized in the backend's string-key cache and rebuilt only when a file
//! that feeds them changes.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::Backend;
use crate::laravel::backend::{KeyTable, LaravelStringKeyCache};
use crate::laravel::virtual_members::RouteDiscovery;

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

    /// Read one table of [`LaravelStringKeyCache`], building it under
    /// `build_lock` when empty.
    ///
    /// The build is guarded rather than raced because every enumeration
    /// walks the workspace from disk: the parallel diagnostic pass
    /// otherwise has all N workers miss the same empty table at once and
    /// each repeat the identical walk. Waiters re-check the table after
    /// acquiring the guard, so exactly one walk happens per
    /// invalidation.
    ///
    /// A build that the table was dropped under is handed to its caller and
    /// not kept, so the next caller reads the files again.
    ///
    /// `settle` accounts for a file edited during the build, as an edit to
    /// it would for the built table: it drops the table, brings the value up
    /// to date, or does nothing when the file does not matter to it. Only
    /// the tables that
    /// [`invalidate_for_uri`](LaravelStringKeyCache::invalidate_for_uri)
    /// notes edits for need one. It runs without the cache lock, since it
    /// can read other tables.
    pub(crate) fn cached_laravel_enumeration<T: Clone>(
        &self,
        build_lock: &parking_lot::Mutex<()>,
        table: impl Fn(&LaravelStringKeyCache) -> &KeyTable<T>,
        table_mut: impl Fn(&mut LaravelStringKeyCache) -> &mut KeyTable<T>,
        settle: impl Fn(&T, &str),
        build: impl FnOnce() -> T,
    ) -> T {
        // Loaded first: the workers of one pass share the flag, and a store
        // each would have them contend for it.
        if !self.read_laravel_tables.load(Ordering::Relaxed) {
            self.read_laravel_tables.store(true, Ordering::Relaxed);
        }
        let cache = &self.laravel.string_key_cache;
        if let Some(cached) = table(&cache.read()).get() {
            return cached.clone();
        }
        let _build_guard = build_lock.lock();
        if let Some(cached) = table(&cache.read()).get() {
            return cached.clone();
        }
        let drops = table_mut(&mut cache.write()).begin_build();
        let value = build();
        #[cfg(test)]
        {
            let before_store = self
                .laravel
                .string_key_build_locks
                .before_store
                .lock()
                .take();
            if let Some(before_store) = before_store {
                before_store(self);
            }
        }
        let mut settled = 0;
        loop {
            let edited = table_mut(&mut cache.write()).finish_build(drops, settled, &value);
            let Some(edited) = edited else {
                return value;
            };
            settled += edited.len();
            for uri in &edited {
                settle(&value, uri);
            }
        }
    }

    /// [`Self::cached_laravel_enumeration`] for a table read from the parsed
    /// files of the workspace.  The index is waited for before the build
    /// begins, as the files it publishes would count as edits made during it.
    pub(crate) fn cached_indexed_enumeration<T: Clone>(
        &self,
        build_lock: &parking_lot::Mutex<()>,
        table: impl Fn(&LaravelStringKeyCache) -> &KeyTable<T>,
        table_mut: impl Fn(&mut LaravelStringKeyCache) -> &mut KeyTable<T>,
        settle: impl Fn(&T, &str),
        build: impl FnOnce() -> T,
    ) -> T {
        if let Some(cached) = table(&self.laravel.string_key_cache.read()).get() {
            return cached.clone();
        }
        self.ensure_workspace_index_ready_for_request();
        self.cached_laravel_enumeration(build_lock, table, table_mut, settle, build)
    }

    /// Every named route in the project, with the URI it was registered with,
    /// plus group prefixes whose full set of children is unknowable.
    pub(crate) fn cached_routes(&self) -> Arc<RouteDiscovery> {
        self.cached_routes_built_by(|| {
            Arc::new(crate::laravel::virtual_members::enumerate_all_routes(self))
        })
    }

    pub(super) fn cached_routes_built_by(
        &self,
        build: impl FnOnce() -> Arc<RouteDiscovery>,
    ) -> Arc<RouteDiscovery> {
        self.cached_indexed_enumeration(
            &self.laravel.string_key_build_locks.routes,
            |cache| &cache.routes,
            |cache| &mut cache.routes,
            |routes, uri| {
                if routes.reads(uri) {
                    // The rate limiters may be under way from this table.
                    self.laravel.string_key_cache.write().forget_routes();
                }
            },
            build,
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
            |cache| &cache.config_keys,
            |cache| &mut cache.config_keys,
            |_, _| {},
            || self.enumerate_all_config_keys().into(),
        )
    }

    /// Every Blade view name the project ships, sorted.
    pub(crate) fn cached_view_names(&self) -> std::sync::Arc<[String]> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.view_names,
            |cache| &cache.view_names,
            |cache| &mut cache.view_names,
            |_, _| {},
            || self.blade_view_names().into(),
        )
    }

    /// Every authorization ability the project defines, from `Gate::define()`
    /// registrations and policy class methods, sorted.
    pub(crate) fn cached_gate_abilities(&self) -> std::sync::Arc<[String]> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.gate_abilities,
            |cache| &cache.gate_abilities,
            |cache| &mut cache.gate_abilities,
            |_, _| {},
            || crate::laravel::virtual_members::enumerate_gate_abilities(self).into(),
        )
    }

    /// Every translation key, sorted and shared with the translation catalog.
    pub(crate) fn cached_trans_keys(&self) -> std::sync::Arc<[String]> {
        std::sync::Arc::clone(&self.cached_translations().keys)
    }
}
