//! Laravel alias tables parsed from the *installed framework source* and the
//! project's `config/app.php`.
//!
//! Laravel registers two kinds of string aliases that neither PHP nor a naive
//! static analyzer can follow, because both are wired up at runtime through the
//! service container:
//!
//! * **Container string aliases** — `resolve('blade.compiler')` /
//!   `app('cache')` bind a short string to a concrete class. The mapping lives
//!   in [`Application::registerCoreContainerAliases()`][core] as a literal
//!   `'alias' => [Concrete::class, Contract::class, …]` array.
//! * **Global facade class aliases** — a bare `\App`, `\DB`, `\Route`, … refers
//!   to a facade class that is `class_alias()`-ed into the global namespace.
//!   The base set is the literal collection in
//!   [`Facade::defaultAliases()`][def]; a project may add to (or override) it in
//!   `config/app.php`'s `aliases` value.
//!
//! Both tables are read by *parsing the framework the project actually has
//! installed* — never a version-specific list baked into PHPantom. If Laravel
//! changes either shape to something we do not recognize we simply bail and the
//! name stays unresolved (intended degradation, no guessing). Only the
//! *concrete* class of each container entry is used (string → class); the
//! contract-typed entries are deliberately ignored.
//!
//! [core]: https://github.com/laravel/framework/blob/master/src/Illuminate/Foundation/Application.php
//! [def]: https://github.com/laravel/framework/blob/master/src/Illuminate/Support/Facades/Facade.php

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::RwLock;

use mago_allocator::LocalArena;
use mago_database::file::FileId;
use mago_names::resolver::NameResolver;
use mago_syntax::cst::*;
use mago_syntax::parser::parse_file_content;

use crate::Backend;
use crate::atom::{atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader, is_subtype_of};
use crate::names::OwnedResolvedNames;
use crate::parser::{find_node, walk_nodes};
use crate::php_type::PhpType;
use crate::types::{ClassInfo, FacadeAccessor};
use crate::util::strip_fqn_prefix;

/// FQN of the framework class that declares the core container aliases.
const APPLICATION_FQN: &str = "Illuminate\\Foundation\\Application";
/// The classes whose `make()` family asks the container for a key.
const CONTAINER_FQNS: [&str; 3] = [
    "Illuminate\\Contracts\\Container\\Container",
    APPLICATION_FQN,
    "Illuminate\\Support\\Facades\\App",
];
/// FQN of the base facade whose `defaultAliases()` declares the global set.
const FACADE_FQN: &str = "Illuminate\\Support\\Facades\\Facade";

/// The class the container builds for the string `key`.
///
/// The container looks a string up among its keys before it tries it as a
/// class name, so `app('redis')` is the class bound to `redis` even where
/// PHP's own `Redis` class exists.  A key that spells a namespaced class
/// (`'App\Contracts\Clock'`) is that class, as `Clock::class` is: which
/// implementation a provider binds to it is not part of its type.
pub(crate) fn container_string_class(
    key: &str,
    backend: Option<&Backend>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Arc<ClassInfo>> {
    match backend.and_then(|backend| backend.container_named_key_fqn(key)) {
        Some(fqn) => class_loader(Fqn::new(&fqn)),
        None => class_loader(Fqn::new(key)),
    }
}

/// The classes the container builds for a key held in a variable, a constant
/// or any other expression of type `key`: one for each string the key may be.
///
/// `None` unless the type names every string the key may be and one of them
/// is a registered key.  Without a registered key it is a class name, which
/// the declared return type reads.
pub(crate) fn container_key_type_classes(
    key: &PhpType,
    backend: Option<&Backend>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Vec<Arc<ClassInfo>>> {
    let backend = backend?;
    let keys = key.string_literal_values()?;
    if !keys
        .iter()
        .any(|key| backend.container_named_key_fqn(key).is_some())
    {
        return None;
    }
    let mut classes = Vec::new();
    for key in &keys {
        if let Some(class) = container_string_class(key, Some(backend), class_loader) {
            ClassInfo::push_unique_arc(&mut classes, class);
        }
    }
    (!classes.is_empty()).then_some(classes)
}

/// Whether `owner` is a class whose `make()` family asks the container.
fn is_container(owner: &ClassInfo, class_loader: &ResolvedClassLoader<'_>) -> bool {
    CONTAINER_FQNS
        .iter()
        .any(|container| is_subtype_of(owner, container, class_loader))
}

/// The parameter that takes the key, when `method_name` is one of the
/// container methods that return what is bound to the key they are given.
pub(crate) fn container_make_key_param(method_name: &str) -> Option<&'static str> {
    [
        ("make", "abstract"),
        ("makeWith", "abstract"),
        ("get", "id"),
    ]
    .into_iter()
    .find_map(|(name, param)| method_name.eq_ignore_ascii_case(name).then_some(param))
}

/// The two alias tables PHPantom resolves, both keyed by the string as written
/// in source (case-sensitive; Laravel's alias keys are declared exactly once).
#[derive(Debug, Default)]
pub(crate) struct LaravelAliases {
    /// Container string alias → concrete class FQN
    /// (e.g. `"blade.compiler"` → `"Illuminate\\View\\Compilers\\BladeCompiler"`).
    pub(crate) container: HashMap<String, String>,
    /// Global facade class alias → facade class FQN
    /// (e.g. `"App"` → `"Illuminate\\Support\\Facades\\App"`).
    pub(crate) facade: HashMap<String, String>,
    /// Facade FQN → the concrete class its `getFacadeAccessor()` names,
    /// filled on first use by [`Backend::facade_macro_concrete`].  Facades
    /// are framework source, so the answer holds until the tables are
    /// rebuilt.
    facade_concrete: RwLock<HashMap<String, Option<String>>>,
}

impl LaravelAliases {
    /// Whether both tables are empty (a non-Laravel project, or a Laravel whose
    /// framework source we could not parse). Used to skip the alias fallback
    /// entirely on the hot class-resolution path.
    fn is_empty(&self) -> bool {
        self.container.is_empty() && self.facade.is_empty()
    }
}

/// What a container binding key resolves to, and where it was registered.
#[derive(Debug, Clone)]
pub(crate) struct ContainerBindingTarget {
    /// FQN of the class the container hands back for the key.
    pub(crate) fqn: String,
    /// The service-provider registration the key comes from, absent for the
    /// framework's own core aliases.
    pub(crate) site: Option<ContainerBindingSite>,
}

/// Where a service provider registers a container binding key.
#[derive(Debug, Clone)]
pub(crate) struct ContainerBindingSite {
    /// URI of the provider file holding the registration.
    pub(crate) uri: String,
    /// Byte offset of the key within that file.
    pub(crate) offset: u32,
}

/// The slot the built [`LaravelAliases`] live in, shared by handle between the
/// [`Backend`] that builds them and the resolved-class cache, so a virtual
/// member provider (which sees the cache but not the `Backend`) can read the
/// container table. Empty until something first asks for it.
///
/// The tables are published only once they are complete, and only one thread
/// builds them at a time: a half-built table is indistinguishable from a
/// project that binds nothing, so a reader that saw one would report a real
/// container key as unbound (no hover, no go-to-definition, and a resolution
/// that silently falls through to `mixed`).
#[derive(Debug, Default)]
pub(crate) struct LaravelAliasCell {
    tables: RwLock<Option<Arc<LaravelAliases>>>,
    /// Serializes builds, so a thread arriving mid-build waits for the
    /// finished tables instead of starting a second build of its own.
    build: parking_lot::Mutex<()>,
    /// Bumped by every [`invalidate`](LaravelAliasCell::invalidate). A build
    /// that spans one is discarded rather than published, so the edit that
    /// invalidated it is not lost to the tables that were already in flight.
    generation: std::sync::atomic::AtomicU64,
}

impl LaravelAliasCell {
    /// The built tables, or `None` when nothing has built them yet. Never
    /// waits on an in-flight build: the callers that cannot build (they hold
    /// the resolved-class cache, not the `Backend`) have their own fallback.
    pub(crate) fn peek(&self) -> Option<Arc<LaravelAliases>> {
        self.tables.read().clone()
    }

    /// Stand in for a build, so a test can hand a consumer the tables a real
    /// project's framework source and providers would have produced.
    #[cfg(test)]
    pub(crate) fn publish_for_test(&self, tables: Arc<LaravelAliases>) {
        *self.tables.write() = Some(tables);
    }

    /// A stamp that moves with every [`invalidate`](Self::invalidate).
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Discard the built tables so the next reader rebuilds them.
    pub(crate) fn invalidate(&self) {
        self.generation
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        *self.tables.write() = None;
    }
}

/// The handle the [`Backend`] and the resolved-class cache share.
pub(crate) type LaravelAliasSlot = Arc<LaravelAliasCell>;

/// An empty alias slot, shared into the resolved-class cache at
/// [`Backend`] construction.
pub(crate) fn new_alias_slot() -> LaravelAliasSlot {
    Arc::new(LaravelAliasCell::default())
}

thread_local! {
    /// The alias cells this thread is part-way through building, keyed by
    /// cell address. Keyed rather than a plain flag so a nested build of a
    /// *different* project's tables (one process holds many `Backend`s) still
    /// runs instead of being handed an empty answer.
    static BUILDING_ALIASES: std::cell::RefCell<Vec<usize>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Marks `cell` as building on this thread for as long as it is alive.
struct BuildMarker(usize);

impl BuildMarker {
    fn enter(cell: usize) -> Self {
        BUILDING_ALIASES.with(|building| building.borrow_mut().push(cell));
        Self(cell)
    }

    fn is_building(cell: usize) -> bool {
        BUILDING_ALIASES.with(|building| building.borrow().contains(&cell))
    }
}

impl Drop for BuildMarker {
    fn drop(&mut self) {
        BUILDING_ALIASES.with(|building| {
            let mut building = building.borrow_mut();
            if let Some(index) = building.iter().rposition(|cell| *cell == self.0) {
                building.remove(index);
            }
        });
    }
}

/// The empty tables a re-entrant build is answered with.
fn empty_aliases() -> Arc<LaravelAliases> {
    static EMPTY: std::sync::OnceLock<Arc<LaravelAliases>> = std::sync::OnceLock::new();
    Arc::clone(EMPTY.get_or_init(|| Arc::new(LaravelAliases::default())))
}

impl Backend {
    /// Resolve a name through Laravel's alias tables, loading the target class.
    ///
    /// Consulted by [`find_or_load_class`](Backend::find_or_load_class) only as
    /// a *fallback*, after every ordinary resolution phase has missed — so a
    /// project class named `App` (or any collision) always wins over the
    /// facade, and a plain string like `blade.compiler` (never a valid class
    /// name) resolves to its bound concrete class.
    ///
    /// Container aliases are checked before facade aliases; the two key spaces
    /// do not overlap in practice (`blade.compiler` vs `Blade`).
    pub(crate) fn resolve_laravel_alias(&self, name: &str) -> Option<Arc<ClassInfo>> {
        let aliases = self.laravel_aliases();
        if aliases.is_empty() {
            return None;
        }
        let fqn = aliases
            .container
            .get(name)
            .or_else(|| aliases.facade.get(name))?;
        self.find_or_load_class(fqn)
    }

    /// The global facade aliases that name `class`.
    pub(crate) fn facade_aliases_of(&self, class: &str) -> Vec<String> {
        self.laravel_aliases()
            .facade
            .iter()
            .filter(|(_, named)| strip_fqn_prefix(named).eq_ignore_ascii_case(class))
            .map(|(alias, _)| strip_fqn_prefix(alias).to_owned())
            .collect()
    }

    /// The concrete class FQN a container string alias (e.g. `'app'`, as
    /// returned by a facade's `getFacadeAccessor()`) is bound to, without
    /// loading the class. Used when a caller needs the name itself rather
    /// than the loaded `ClassInfo` (e.g. to feed a caller-supplied loader).
    pub(crate) fn container_alias_concrete_fqn(&self, key: &str) -> Option<String> {
        self.laravel_aliases().container.get(key).cloned()
    }

    /// [`container_alias_concrete_fqn`](Self::container_alias_concrete_fqn)
    /// for a key that is a name of its own rather than a namespaced class.
    fn container_named_key_fqn(&self, key: &str) -> Option<String> {
        (!key.contains('\\'))
            .then(|| self.container_alias_concrete_fqn(key))
            .flatten()
    }

    /// The class a [`container_make_key_param`] method on `owner` returns for
    /// `key` when that asks the container for a registered key.  `None` for a
    /// key nothing registers, which leaves a class name to the method's
    /// declared return type.
    pub(crate) fn container_make_class(
        &self,
        owner: &ClassInfo,
        key: &str,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<Arc<ClassInfo>> {
        let fqn = self.container_named_key_fqn(key)?;
        if !is_container(owner, class_loader) {
            return None;
        }
        class_loader(Fqn::new(&fqn))
    }

    /// [`container_make_class`](Self::container_make_class) for a key that is
    /// not written in the call.  `key_type` is only asked for its type once
    /// `owner` is known to be a container, since `get()` is a common name.
    pub(crate) fn container_make_classes_for_type(
        &self,
        owner: &ClassInfo,
        key_type: impl FnOnce() -> Option<PhpType>,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        if !is_container(owner, class_loader) {
            return None;
        }
        container_key_type_classes(&key_type()?, Some(self), class_loader)
    }

    /// What a container binding key stands for: the class it resolves to, and
    /// the service-provider registration that put it there.
    ///
    /// A core alias has no registration site of its own — the framework
    /// declares the lot in one table — so `site` is `None` for those and the
    /// class is all the key has to show.
    pub(crate) fn container_binding_target(&self, key: &str) -> Option<ContainerBindingTarget> {
        let fqn = self.container_alias_concrete_fqn(key)?;
        let site = self
            .laravel
            .provider_resources
            .read()
            .bindings
            .get(key)
            .map(|binding| ContainerBindingSite {
                uri: crate::util::path_to_uri(&binding.site.path),
                offset: binding.site.offset,
            });
        Some(ContainerBindingTarget { fqn, site })
    }

    /// Build the alias tables if they are not built yet, so a consumer that
    /// reads the shared slot directly rather than through the `Backend` finds
    /// them populated.
    ///
    /// The facade virtual member provider is the one such consumer: it maps a
    /// `getFacadeAccessor()` binding key to its concrete class through the
    /// container table, and reaches that table through the resolved-class
    /// cache because a provider never sees the `Backend`.  The class loader
    /// calls this when it hands out a facade of that shape, which is always
    /// before the provider runs for it.
    pub(crate) fn ensure_laravel_aliases(&self) {
        self.laravel_aliases();
    }

    /// Expand a file's macro registrations so a macro registered through a
    /// facade also attaches to the facade's concrete container-bound class.
    ///
    /// `View::macro('extends', …)` lands, at runtime, on the object the `View`
    /// facade proxies (the view factory) — not on the facade class itself. The
    /// scan records the written target (the facade FQN), which is correct for
    /// static facade calls (`View::extends()`). This appends a second
    /// registration targeting the concrete class so an instance call
    /// (`$factory->extends()`) resolves too. Both registrations share the same
    /// source location, so go-to-definition still lands on the `::macro(...)`
    /// call regardless of which subject the call was made on.
    ///
    /// A no-op for the common case (targets like `Str`, `Collection` are not
    /// facades): [`facade_macro_concrete`](Self::facade_macro_concrete) gates on
    /// the facade alias table before reading any source.
    pub(crate) fn expand_facade_macros(&self, regs: &mut Vec<super::macros::MacroRegistration>) {
        let mut extra = Vec::new();
        for reg in regs.iter() {
            if let Some(concrete) = self.facade_macro_concrete(&reg.target)
                && concrete != reg.target
            {
                let mut cloned = reg.clone();
                cloned.target = concrete;
                extra.push(cloned);
            }
        }
        regs.extend(extra);
    }

    /// The concrete container-bound class a Laravel facade proxies to, resolved
    /// statically without booting the application.
    ///
    /// Returns `None` unless `target` is a known facade (a value in the global
    /// facade alias table), so a non-facade macro target never pays a source
    /// read. For a genuine facade it parses `getFacadeAccessor()`: a string
    /// return (`'view'`) is looked up in the core container alias table, and a
    /// `::class` return resolves directly to that FQN. A string accessor that
    /// is not in the container table (a binding registered only at runtime by a
    /// service provider) yields `None`.
    pub(crate) fn facade_macro_concrete(&self, target: &str) -> Option<String> {
        let aliases = self.laravel_aliases();
        // Gate on the facade table so only real facades trigger a source read.
        if !aliases.facade.values().any(|fqn| fqn == target) {
            return None;
        }
        if let Some(concrete) = aliases.facade_concrete.read().get(target) {
            return concrete.clone();
        }
        let concrete = read_source_by_fqn(self, target)
            .and_then(|source| parse_facade_accessor(&source))
            .and_then(|accessor| match accessor {
                FacadeAccessor::Alias(key) => aliases.container.get(key.as_str()).cloned(),
                FacadeAccessor::Class(fqn) => Some(fqn.to_string()),
            });
        aliases
            .facade_concrete
            .write()
            .insert(target.to_string(), concrete.clone());
        concrete
    }

    /// The memoized Laravel alias tables, built on first use from the installed
    /// framework source and cached on the [`Backend`]. Rebuilt after a
    /// reindex (the cache is cleared alongside the other resolution caches).
    fn laravel_aliases(&self) -> Arc<LaravelAliases> {
        use std::sync::atomic::Ordering;

        if let Some(cached) = self.laravel.aliases.peek() {
            return cached;
        }

        let cell = Arc::as_ptr(&self.laravel.aliases) as usize;
        // Break re-entry: the build may parse framework source, and a class
        // that is loaded on the way and missed falls back to
        // `resolve_laravel_alias`, which lands back here on this same thread.
        // The names it looks up are class FQNs, never alias keys, so empty
        // tables are the right answer for the nested call — and it must not
        // wait on the build its own caller is running.
        if BuildMarker::is_building(cell) {
            return empty_aliases();
        }

        let _build = self.laravel.aliases.build.lock();
        // Another thread may have published while we waited for the lock.
        if let Some(cached) = self.laravel.aliases.peek() {
            return cached;
        }

        let generation = self.laravel.aliases.generation.load(Ordering::Acquire);
        let built = {
            let _marker = BuildMarker::enter(cell);
            Arc::new(build_laravel_aliases(self))
        };
        // An invalidation that landed mid-build read state the project has
        // already moved past: hand the tables to this caller, but leave the
        // slot empty so the next reader builds them against what arrived.
        if self.laravel.aliases.generation.load(Ordering::Acquire) == generation {
            *self.laravel.aliases.tables.write() = Some(Arc::clone(&built));
        }
        built
    }
}

/// Build both alias tables by parsing the framework source the project has
/// installed. Returns empty tables for a non-Laravel project (the framework
/// classes are absent from the class index).
fn build_laravel_aliases(backend: &Backend) -> LaravelAliases {
    let mut container = read_source_by_fqn(backend, APPLICATION_FQN)
        .and_then(|src| parse_container_aliases(&src, APPLICATION_FQN))
        .unwrap_or_default();

    // Overlay the string keys the project's own service providers bind
    // (`$this->app->singleton('sentry', fn () => new HubAdapter())`).  These
    // are registered after the core aliases at runtime, so a provider that
    // rebinds a core key wins here too.
    for (key, binding) in backend.laravel.provider_resources.read().bindings.iter() {
        container.insert(key.clone(), binding.class.clone());
    }

    // Facade aliases: the framework defaults, then the project's config
    // overlay (which may add to or override individual entries).
    let mut facade = read_source_by_fqn(backend, FACADE_FQN)
        .and_then(|src| parse_facade_default_aliases(&src))
        .unwrap_or_default();
    if let Some(config) = read_project_config(backend, "app.php") {
        for (alias, fqn) in parse_config_facade_aliases(&config) {
            facade.insert(alias, fqn);
        }
    }

    LaravelAliases {
        container,
        facade,
        facade_concrete: RwLock::default(),
    }
}

// ─── Source access ────────────────────────────────────────────────────────

/// Read a framework class's source, preferring an open editor buffer over the
/// on-disk copy. Located via the class index (`fqn_uri_index`), which already
/// covers every vendor class from the Composer classmap.
fn read_source_by_fqn(backend: &Backend, fqn: &str) -> Option<String> {
    // Bind the lookup to a `let` so the `fqn_uri_index` read guard is
    // released before the `None` arm runs.  Holding it across
    // `find_or_load_class` would self-deadlock: parsing the class takes a
    // `write()` on the same index, which blocks forever waiting for this
    // thread's own outstanding reader (a temporary in a `match` scrutinee
    // lives to the end of the `match`).
    let indexed = backend.symbols.fqn_uri_index.read().get(fqn).cloned();
    let uri = match indexed {
        Some(uri) => uri,
        None => {
            // Not yet in the class index (e.g. a lazily-loaded PSR-4 project).
            // Parsing the class populates its FQN → URI entry.  It is not
            // refined: that waits for a pivot index rebuild on another
            // thread, which may itself be waiting for these tables.
            backend.find_indexed_class(&crate::php_type::PhpType::parse(fqn))?;
            backend.symbols.fqn_uri_index.read().get(fqn).cloned()?
        }
    };
    if let Some(content) = backend.get_file_content(&uri) {
        return Some(content);
    }
    let path = crate::util::uri_to_path(&uri)?;
    crate::util::read_file_to_string(&path).ok()
}

/// Read a `config/*.php` file, preferring an open editor buffer over disk.
/// Mirrors the auth-config reader so in-editor edits take effect immediately.
fn read_project_config(backend: &Backend, file_name: &str) -> Option<String> {
    let root = backend.laravel_root()?;
    let path = root.join("config").join(file_name);
    if !path.is_file() {
        return None;
    }
    if let Some(uri) = crate::util::path_to_url(&path)
        && let Some(content) = backend.get_file_content(uri.as_ref())
    {
        return Some(content);
    }
    crate::util::read_file_to_string(&path).ok()
}

// ─── Parsers ──────────────────────────────────────────────────────────────

/// Run the parser and mago-names resolver over `content`, then hand the parsed
/// program and resolved-name table to `f` (which must extract owned data before
/// the arena is dropped).
fn with_parsed<R>(content: &str, f: impl FnOnce(&Program<'_>, &OwnedResolvedNames) -> R) -> R {
    let arena = LocalArena::new();
    let file_id = FileId::new(b"input.php");
    let program = parse_file_content(&arena, file_id, content.as_bytes());
    let resolved = NameResolver::new(&arena).resolve(program);
    let owned = OwnedResolvedNames::from_resolved(&resolved);
    f(program, &owned)
}

/// Parse the core container aliases out of `registerCoreContainerAliases()`.
///
/// Shape: a `'alias' => [Concrete::class, Contract::class, …]` array. We take
/// the *concrete* class (first element) of each entry and map the string key
/// to it. `self_fqn` is the FQN of the class this source belongs to
/// (`Illuminate\Foundation\Application`), needed because the `'app'` entry's
/// concrete is written as `self::class`. Returns `None` when no array of
/// that shape is found.
fn parse_container_aliases(content: &str, self_fqn: &str) -> Option<HashMap<String, String>> {
    with_parsed(content, |program, resolved| {
        let mut arrays = Vec::new();
        collect_arrays(Node::Program(program), &mut arrays);
        // The alias array is the one whose values are themselves arrays.
        let array = arrays
            .into_iter()
            .find(|arr| array_values_are_arrays(arr))?;

        let mut out = HashMap::new();
        for (key, value) in key_value_elements(array) {
            let Some(alias) = string_literal(key, content) else {
                continue;
            };
            // Concrete class = first element of the `[Concrete, Contract, …]`.
            let Some(concrete) = first_array_element(value) else {
                continue;
            };
            if let Some(fqn) = class_const_fqn(concrete, resolved, Some(self_fqn)) {
                out.insert(alias, fqn);
            }
        }
        (!out.is_empty()).then_some(out)
    })
}

/// Parse the global facade defaults out of `Facade::defaultAliases()`.
///
/// Shape: an `'Alias' => Facade::class` array (short class names resolved
/// against the file's namespace and use statements). Returns `None` when no
/// array of that shape is found.
fn parse_facade_default_aliases(content: &str) -> Option<HashMap<String, String>> {
    with_parsed(content, |program, resolved| {
        let mut arrays = Vec::new();
        collect_arrays(Node::Program(program), &mut arrays);
        // The defaults are the largest array whose values are all `::class`
        // constants keyed by strings.
        let array = arrays
            .into_iter()
            .filter(|arr| array_values_are_class_consts(arr))
            .max_by_key(|arr| arr.elements.len())?;

        let out = collect_string_class_pairs(array, content, resolved);
        (!out.is_empty()).then_some(out)
    })
}

/// Parse the `aliases` overlay from `config/app.php`.
///
/// Handles both the plain-array shape and the modern
/// `Facade::defaultAliases()->merge([…])` shape by collecting every
/// `'Alias' => Class::class` pair found anywhere inside the `aliases` value.
fn parse_config_facade_aliases(content: &str) -> HashMap<String, String> {
    with_parsed(content, |program, resolved| {
        let Some(aliases_value) = crate::array_file::returned_array_entry(program, "aliases")
        else {
            return HashMap::new();
        };
        let mut arrays = Vec::new();
        collect_arrays(node_of_expression(aliases_value), &mut arrays);
        let mut out = HashMap::new();
        for array in arrays {
            for (alias, fqn) in collect_string_class_pairs(array, content, resolved) {
                out.insert(alias, fqn);
            }
        }
        out
    })
}

/// Parse the return value of a facade's `getFacadeAccessor()` method.
///
/// Facades declare `protected static function getFacadeAccessor()` returning
/// either a container-binding string or a `::class` reference. Returns `None`
/// when the method is absent or returns anything else (e.g. a computed value).
pub(crate) fn parse_facade_accessor(content: &str) -> Option<FacadeAccessor> {
    with_parsed(content, |program, resolved| {
        let return_value = find_facade_accessor_return(Node::Program(program))?;
        if let Some((text, _, _)) = crate::parser::extract_string_literal(return_value, content) {
            return Some(FacadeAccessor::Alias(atom(text)));
        }
        class_const_fqn(return_value, resolved, None).map(|fqn| FacadeAccessor::Class(atom(&fqn)))
    })
}

/// Find the first return-statement value inside a `getFacadeAccessor()` method
/// reachable from `node`.
fn find_facade_accessor_return<'ast, 'arena>(
    root: Node<'ast, 'arena>,
) -> Option<&'ast Expression<'arena>> {
    use mago_syntax::cst::class_like::method::MethodBody;

    find_node(root, |node| match node {
        Node::Method(method)
            if bytes_to_str(method.name.value).eq_ignore_ascii_case("getFacadeAccessor") =>
        {
            let MethodBody::Concrete(block) = &method.body else {
                return None;
            };
            Some(block.statements.iter().find_map(|stmt| match stmt {
                Statement::Return(ret) => ret.value,
                _ => None,
            }))
        }
        _ => None,
    })
    .flatten()
}

// ─── AST helpers ────────────────────────────────────────────────────────────

/// Collect every array literal (`[…]` and `array(…)`) reachable from `node`.
fn collect_arrays<'ast, 'arena>(root: Node<'ast, 'arena>, out: &mut Vec<&'ast Array<'arena>>) {
    walk_nodes(root, |node| {
        if let Node::Array(arr) = node {
            out.push(arr);
        }
        true
    });
}

/// Iterate the key/value pairs of an array literal, skipping non-keyed and
/// spread elements.
fn key_value_elements<'ast, 'arena>(
    array: &'ast Array<'arena>,
) -> impl Iterator<Item = (&'ast Expression<'arena>, &'ast Expression<'arena>)> {
    array.elements.iter().filter_map(|element| match element {
        ArrayElement::KeyValue(kv) => Some((kv.key, kv.value)),
        _ => None,
    })
}

/// Whether every keyed element of `array` has an array-literal value
/// (the `'alias' => [Concrete, …]` container shape).
fn array_values_are_arrays(array: &Array<'_>) -> bool {
    let mut any = false;
    for (_, value) in key_value_elements(array) {
        any = true;
        if !matches!(value, Expression::Array(_) | Expression::LegacyArray(_)) {
            return false;
        }
    }
    any
}

/// Whether every keyed element of `array` has a `::class` value
/// (the `'Alias' => Facade::class` facade shape).
fn array_values_are_class_consts(array: &Array<'_>) -> bool {
    let mut any = false;
    for (_, value) in key_value_elements(array) {
        any = true;
        if crate::parser::class_fetch_target(value).is_none() {
            return false;
        }
    }
    any
}

/// The first element expression of an array literal, if any.
fn first_array_element<'ast, 'arena>(
    expr: &'ast Expression<'arena>,
) -> Option<&'ast Expression<'arena>> {
    let elements = crate::parser::array_literal_elements(expr)?;
    elements.iter().find_map(|element| match element {
        ArrayElement::Value(v) => Some(v.value),
        _ => None,
    })
}

/// Collect the `'Alias' => Class::class` pairs of an array, resolving each
/// class name to its FQN via the file's resolved-name table.
fn collect_string_class_pairs(
    array: &Array<'_>,
    content: &str,
    resolved: &OwnedResolvedNames,
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (key, value) in key_value_elements(array) {
        let Some(alias) = string_literal(key, content) else {
            continue;
        };
        if let Some(fqn) = class_const_fqn(value, resolved, None) {
            out.insert(alias, fqn);
        }
    }
    out
}

/// Extract the fully-qualified name from a `Something::class` expression,
/// resolving short names through the file's namespace and use statements.
/// Returns `None` for non-`::class` expressions and for `parent::class` /
/// dynamic class expressions we cannot pin to a name. `self::class` /
/// `static::class` resolve to `self_fqn` when the caller knows which class's
/// source is being parsed (e.g. `registerCoreContainerAliases()`'s own
/// `self::class` entry), and are otherwise treated like `parent::class`.
fn class_const_fqn(
    expr: &Expression<'_>,
    resolved: &OwnedResolvedNames,
    self_fqn: Option<&str>,
) -> Option<String> {
    // `self::class` / `static::class` are their own expression variants (not
    // `Expression::Identifier`); resolve them to `self_fqn` when the caller
    // knows which class's source is being parsed. `parent::class` is
    // relative and carries no useful concrete for an alias table.
    match crate::parser::class_fetch_target(expr)? {
        Expression::Self_(_) | Expression::Static(_) => {
            self_fqn.map(|fqn| fqn.trim_start_matches('\\').to_string())
        }
        Expression::Identifier(ident) => resolved.class_fqn(ident),
        _ => None,
    }
}

/// The [`Node`] for an expression, so it can be fed to [`collect_arrays`].
fn node_of_expression<'ast, 'arena>(expr: &'ast Expression<'arena>) -> Node<'ast, 'arena> {
    Node::Expression(expr)
}

/// Extract a string-literal's content (without quotes) from an expression.
fn string_literal(expr: &Expression<'_>, content: &str) -> Option<String> {
    crate::parser::extract_string_literal(expr, content).map(|(text, _, _)| text.to_string())
}

#[cfg(test)]
#[path = "aliases_tests.rs"]
mod tests;
