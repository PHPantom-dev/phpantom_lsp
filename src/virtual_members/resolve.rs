//! Full class resolution.
//!
//! The `resolve_class_fully*` entry points and their shared
//! implementation: base inheritance merging (via
//! [`resolve_class_with_inheritance`]), virtual member providers,
//! transitive interface merging with `@implements` generic
//! substitution, and Laravel patches.  Results are stored in the
//! [`ResolvedClassCache`] defined in [`super::cache`], which also
//! tracks in-flight resolutions so genuine dependency cycles (e.g.
//! two Eloquent models whose relationship providers resolve each
//! other) break with a base-inheritance partial result instead of
//! recursing forever.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::atom::atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader, reload_class};
use crate::inheritance::{
    ClassRef, apply_substitution_to_method, apply_substitution_to_property, build_generic_subs,
    build_substitution_map, enrich_method_arc_from_ancestor, enrich_property_arc_from_ancestor,
    fill_template_bounds, resolve_class_with_inheritance,
};
use crate::laravel::apply_laravel_patches;
use crate::php_type::PhpType;
use crate::types::{ClassInfo, MethodInfo};

use super::cache::{PendingClaim, ResolvedCacheInner};
use super::{
    ResolvedClassCache, ResolvedClassCacheKey, active_resolved_class_cache, apply_virtual_members,
    default_providers,
};
use crate::laravel;

// ─── Cycle breaking ─────────────────────────────────────────────────────────
//
// `resolve_class_fully_inner` can re-enter itself when a virtual member
// provider or interface merge resolves a class that (transitively)
// depends on the class being resolved — a genuine dependency cycle,
// e.g. two Eloquent models whose relationship providers resolve each
// other.  Eager population in toposorted order makes such re-entry rare
// (dependencies are usually already cached), but cycles broken by the
// toposort and classes loaded on demand mid-resolution can still hit
// it.  The [`ResolvedCacheInner::mark_in_flight`] set — keyed by
// `(thread, FQN)` so concurrent resolutions of the same class on other
// threads proceed independently — detects the re-entry, and the
// re-entrant call returns a base-inheritance partial result instead of
// recursing forever.

/// RAII guard that removes a class's in-flight marker when its
/// resolution call tree unwinds (normally or by panic).
struct InFlightGuard<'a> {
    cache: &'a ResolvedClassCache,
    fqn: crate::atom::Atom,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.cache.write().unmark_in_flight(self.fqn);
    }
}

/// RAII guard that releases a cross-thread single-flight claim (see
/// [`super::cache::ResolvedCacheInner::claim_pending`]) when the
/// resolution that took it finishes, normally or by panic.
struct PendingGuard<'a> {
    cache: &'a ResolvedClassCache,
    key: ResolvedClassCacheKey,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.cache.write().release_pending(&self.key);
    }
}

/// RAII guard that ends the wait [`PendingClaim::OwnedByOtherThread`]
/// recorded for the current thread.
struct PendingWaitGuard<'a> {
    cache: &'a ResolvedClassCache,
}

impl Drop for PendingWaitGuard<'_> {
    fn drop(&mut self) {
        self.cache
            .write()
            .end_pending_wait(std::thread::current().id());
    }
}

/// Bound on how long a thread waits for another thread's first-time
/// resolution of the same not-yet-cached class before giving up and
/// resolving it independently.
///
/// A single resolution takes a fraction of a millisecond in the common
/// case (see [`MAX_POPULATE_WORKERS`]), so this is orders of magnitude
/// above normal contention.  Waits between claims never form a cycle
/// (see [`PendingClaim::OwnedByThreadWaitingOnCaller`]), so this only
/// fires if the owning thread is abnormally stuck — mirroring
/// `ParseInflight`'s escape hatch in `resolution/inflight.rs`.
const PENDING_WAIT_ESCAPE_HATCH: std::time::Duration = std::time::Duration::from_secs(5);

/// Wait for another thread's first-time resolution of `key` to land in
/// the cache, ending the wait the claim recorded.
///
/// Returns `None` when the caller should give up waiting and resolve
/// the class itself instead: either the owning thread released its
/// claim without inserting a result (e.g. it hit its own cycle break
/// at this very key from a different angle), or the wait exceeded [`PENDING_WAIT_ESCAPE_HATCH`].
fn wait_for_pending(
    cache: &ResolvedClassCache,
    key: &ResolvedClassCacheKey,
) -> Option<Arc<ClassInfo>> {
    let _wait = PendingWaitGuard { cache };
    let deadline = std::time::Instant::now() + PENDING_WAIT_ESCAPE_HATCH;
    loop {
        std::thread::sleep(std::time::Duration::from_micros(50));
        {
            let guard = cache.read();
            if let Some(cached) = guard.get(key) {
                return Some(Arc::clone(cached));
            }
            if !guard.is_pending(key) {
                return None;
            }
        }
        if std::time::Instant::now() >= deadline {
            tracing::warn!(
                "PHPantom: gave up waiting for another thread to resolve {} \
                 after {PENDING_WAIT_ESCAPE_HATCH:?}; resolving independently",
                key.0
            );
            return None;
        }
    }
}

// ─── Eager class population ─────────────────────────────────────────────────

/// Pre-populate the [`ResolvedClassCache`] from a pre-computed
/// topologically sorted list of class FQNs.
///
/// Because the topological sort guarantees that all dependencies of a
/// class are processed before the class itself, each call to
/// [`resolve_class_fully_inner`] finds its parents, traits, interfaces,
/// and mixins already in the cache.  Provider callbacks (which call
/// `resolve_class_fully` for related classes) hit the cache immediately
/// instead of recursing, eliminating the unbounded mutual recursion that
/// previously caused stack overflow on large codebases.
///
/// This function should be called once after initial indexing is complete
/// (all files parsed into `uri_classes_index`) and again incrementally when files
/// change.
///
/// The list is consumed by [`crate::parallel::map_indexed_with_threads`]
/// workers on [`PARSE_WORKER_STACK_SIZE`](crate::PARSE_WORKER_STACK_SIZE)
/// stacks, so callers do not need to arrange either the parallelism or
/// the stack size themselves; the call blocks until the whole list is
/// populated.
/// Workers pull indices off a shared counter, so the list is still
/// consumed dependency-first overall and a class's dependencies are
/// normally cached by the time it is claimed.  Immediate neighbours can
/// race: a worker that claims a class whose parent another worker is
/// still resolving resolves that parent itself, since the in-flight set
/// is keyed per thread.  That duplicates a bounded amount of work (under
/// 6 % of resolutions even with far more workers than are used here) and
/// leaves one of the two identical results in the cache.
///
/// # Arguments
///
/// * `sorted_fqns` — class FQNs in topological (dependency-first) order,
///   e.g. from [`crate::toposort::toposort_from_uri_classes_index`].
/// * `cache` — the [`ResolvedClassCache`] to populate (typically
///   `Backend.resolved_class_cache`).
/// * `class_loader` — a closure that resolves a class FQN to its raw
///   (un-merged) `ClassInfo`.  Typically `Backend::class_loader` or a
///   closure over `fqn_index` + `find_or_load_class`.
pub fn populate_from_sorted(
    sorted_fqns: &[String],
    cache: &ResolvedClassCache,
    class_loader: &(dyn Fn(Fqn<'_>) -> Option<Arc<ClassInfo>> + Sync),
) {
    let cap = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_POPULATE_WORKERS);
    let workers = (sorted_fqns.len() / MIN_CLASSES_PER_WORKER).clamp(1, cap);

    // The pool's parse-sized stacks matter here too: class resolution
    // walks parsed ASTs and can nest when the toposort misses
    // dependencies (stubs, on-demand vendor loads).
    crate::parallel::map_indexed_with_threads(
        "eager-populate",
        sorted_fqns.len(),
        Some(workers),
        |_, i| {
            populate_one(&sorted_fqns[i], cache, class_loader);
            None::<()>
        },
    );
}

/// Classes per worker below which fanning the population out costs more
/// than it saves.
///
/// Population averages a fraction of a millisecond per class, so a
/// worker needs a few dozen classes before its spawn cost disappears
/// into the work it does.  Incremental re-population after an edit
/// usually evicts a handful of classes and so stays on one worker.
const MIN_CLASSES_PER_WORKER: usize = 64;

/// Ceiling on the population worker pool, independent of core count.
///
/// Every resolution reads the shared [`ResolvedClassCache`] and takes its
/// write lock to insert the finished class and to intern transformed
/// members, so throughput is bounded by that one lock rather than by
/// cores.  Measured on large Laravel projects on a 32-core machine, wall
/// time falls steeply to roughly this many workers and then flattens;
/// past it the extra threads only contend, and at one worker per core
/// some projects regress to worse than four workers.  Duplicated work is
/// not the limit (it stays under 6 % of resolutions even at 32 workers).
const MAX_POPULATE_WORKERS: usize = 8;

/// Resolve one class into the cache, skipping it when already cached or
/// no longer loadable.
fn populate_one(
    fqn: &str,
    cache: &ResolvedClassCache,
    class_loader: &(dyn Fn(Fqn<'_>) -> Option<Arc<ClassInfo>> + Sync),
) {
    // Skip classes already in the cache (e.g. from a previous
    // incremental population run).
    let cache_key = resolved_key(atom(fqn), Vec::new());
    if cache.read().contains_key(&cache_key) {
        return;
    }

    // Load the raw (un-merged) class.  If the class_loader cannot find
    // it (e.g. it was removed between toposort and now), skip.
    let Some(raw_class) = class_loader(Fqn::new(fqn)) else {
        return;
    };

    resolve_class_fully_inner(&raw_class, class_loader, Some(cache));
}

// ─── Full class resolution ──────────────────────────────────────────────────

/// Resolve a class with full inheritance and virtual member providers.
///
/// This is the primary entry point for completion, go-to-definition,
/// and any other feature that needs the complete set of members
/// visible on a class instance or static access.
///
/// The resolution proceeds in two phases:
///
/// 1. **Base resolution** via
///    [`resolve_class_with_inheritance`]: merges own members, trait
///    members, and parent chain members, applying generic type
///    substitution along the way.
///
/// 2. **Virtual member providers**: queries each registered provider
///    in priority order and merges their contributions.  Virtual
///    members never overwrite real declared members or contributions
///    from higher-priority providers.
///
/// Code that needs only the base resolution (e.g. providers
/// themselves, to avoid circular loading) should call
/// [`resolve_class_with_inheritance`] directly.
pub fn resolve_class_fully(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Arc<ClassInfo> {
    resolve_class_fully_inner(class, class_loader, None)
}

/// Cached variant of [`resolve_class_fully`].
///
/// Identical semantics, but stores and retrieves results from `cache`
/// so that repeated resolutions of the same class within a single
/// request cycle (or across requests between edits) are free.
///
/// The cache is keyed by the class's fully-qualified name
/// (`namespace\ClassName` or just `ClassName` for the global namespace).
/// Callers that apply post-resolution transforms (e.g.
/// [`apply_generic_args`](crate::inheritance::apply_generic_args)) should
/// still call this function for the base resolution and apply the
/// transform to the returned value.
pub fn resolve_class_fully_cached(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: &ResolvedClassCache,
) -> Arc<ClassInfo> {
    resolve_class_fully_inner(class, class_loader, Some(cache))
}

/// Resolve a class fully, using the cache when available.
///
/// This is the preferred entry point for code paths that may or may
/// not have access to a [`ResolvedClassCache`] (e.g. context structs
/// where the cache field is `Option<&ResolvedClassCache>`).  When
/// `cache` is `Some`, behaves like [`resolve_class_fully_cached`];
/// when `None`, behaves like [`resolve_class_fully`].
pub fn resolve_class_fully_maybe_cached(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> Arc<ClassInfo> {
    let started = std::time::Instant::now();
    let result = resolve_class_fully_inner(class, class_loader, cache);
    let elapsed = started.elapsed();
    if elapsed >= std::time::Duration::from_millis(50) {
        tracing::info!(
            "PHPantom: resolve_class_fully_cached({}) took {:?}",
            class.fqn(),
            elapsed
        );
    }
    result
}

/// Whether writing `prop_name` on `class` dispatches to the class's
/// `__set` magic method rather than storing the value in a property.
///
/// PHP calls `__set` for every property that is not present on the
/// object, from inside the class as well as from outside it.  Such a
/// write is opaque: the setter may transform, reroute, or drop the
/// value, and a later read goes through `__get`, which decides what
/// comes back.  Callers that record a written type against a property
/// must therefore leave magic writes alone (Psalm and PHPStan treat
/// them the same way).
///
/// `@property` tags count as declared: they name a type for the path,
/// which the write is expected to respect.  A property a framework stores
/// through `__set` does not: the setter keeps its type whatever is written
/// (see [`writes_through_magic_set`]).
///
/// [`writes_through_magic_set`]: crate::types::PropertyInfo::writes_through_magic_set
pub fn property_write_is_magic(
    class: &ClassInfo,
    prop_name: &str,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> bool {
    let stores_value = |class: &ClassInfo| {
        class
            .properties
            .iter()
            .any(|property| property.name == prop_name && !property.writes_through_magic_set())
    };
    if stores_value(class) {
        return false;
    }
    // The property and `__set` may each come from a parent, a trait, a
    // `@mixin`, or an `@property` tag, so the negative answer above is
    // the only one the unmerged class can give.  Fall back to the
    // ambient cache when the caller has none, so a read-heavy walk does
    // not re-merge the same class per write.
    let ambient = match cache {
        Some(_) => None,
        None => active_resolved_class_cache(),
    };
    let merged = resolve_class_fully_maybe_cached(class, class_loader, cache.or(ambient));
    merged.has_method("__set") && !stores_value(&merged)
}

/// The cache key for `fqn` instantiated with `args`.
///
/// Marked with the Composer project the lookups run for, when the
/// workspace has several: what a class resolves to depends on which copy
/// of each ancestor those lookups find, and another project may have
/// installed different ones.
fn resolved_key(fqn: crate::atom::Atom, mut args: Vec<String>) -> ResolvedClassCacheKey {
    if let Some(scope) = crate::resolution::project_scope::active() {
        args.push(scope.cache_tag.clone());
    }
    (fqn, args)
}

/// The arguments part of a specialisation's cache key: the
/// [`PhpType::cache_key_text`] of `args`, whose display is `strings`.
fn generic_key_args(strings: &[String], args: &[PhpType]) -> Vec<String> {
    let mut key = strings.to_vec();
    for (text, arg) in key.iter_mut().zip(args) {
        arg.push_hidden_key(text);
    }
    key
}

/// The cache key for `class` instantiated with `args`: its name's, unless
/// it is a declaration that lost the name to another file's, which is
/// kept apart.
fn declaration_key(
    cache: &ResolvedCacheInner,
    class: &ClassInfo,
    mut args: Vec<String>,
) -> ResolvedClassCacheKey {
    if let Some(tag) = cache.losing_declaration_tag(class) {
        args.push(tag);
    }
    resolved_key(class.fqn(), args)
}

/// `class` as the loader has it now, for a result about to be cached under
/// its name, or `None` when `class` itself is the one to use.
///
/// The caller may have held `class` since before the cache generation was
/// read, so an edit to it in between would go unnoticed and the result
/// would be cached from the old copy.  Call this after reading the
/// generation, and key the result by the class it returns.
///
/// A declaration that lost its name is never swapped for the winning one,
/// which is a different class.
fn reload_for_caching(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: &ResolvedClassCache,
) -> Option<Arc<ClassInfo>> {
    let current = reload_class(class, class_loader)?;
    if std::ptr::eq(Arc::as_ptr(&current), class) {
        return None;
    }
    let map = cache.read();
    (!map.is_losing_declaration(class) || map.is_losing_declaration(&current)).then_some(current)
}

/// Reserved generic-args marker for [`resolve_class_base_cached`]'s cache
/// key. Contains a NUL byte, which `PhpType::to_string()` never produces,
/// so it can never collide with a real `(FQN, generic_args)` key.
const BASE_RESOLUTION_MARKER: &str = "\0base";

/// Resolve a class's base inheritance only (own members + traits +
/// parent chain), skipping the walk on repeat lookups of the same class
/// via the active [`ResolvedClassCache`].
///
/// This is the *pre-virtual-member-provider* stage of
/// [`resolve_class_fully_inner`]: unlike [`resolve_class_fully`], it does
/// not run virtual member providers, so scope methods (`scopeX` /
/// `#[Scope]`) are still present in their raw, undecorated form — the
/// Laravel provider replaces them with their public-facing scope method,
/// which would make them invisible to callers that need to recognize the
/// original scope declaration (e.g. Eloquent scope-method synthesis).
///
/// Stored under the same key space as the fully-resolved cache
/// (`(FQN, generic_args)`), tagged with [`BASE_RESOLUTION_MARKER`] so it
/// can never collide with a real generic instantiation. Sharing the key
/// space means base-resolution entries ride along with the fully-resolved
/// cache's existing FQN-keyed eviction (`evict_fqn`/`remove_all_variants`),
/// which already removes every generic-arg variant of an invalidated FQN
/// transitively through `reverse_deps` — a separate cache would have to
/// duplicate that invalidation graph to stay correct.
///
/// Falls back to an uncached call to [`resolve_class_with_inheritance`]
/// when no cache is active on this thread.
pub(crate) fn resolve_class_base_cached(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Arc<ClassInfo> {
    let Some(cache) = active_resolved_class_cache() else {
        return Arc::new(resolve_class_with_inheritance(class, class_loader));
    };

    let started = cache.generation();
    let key_for = |map: &ResolvedCacheInner, class: &ClassInfo| {
        declaration_key(map, class, vec![BASE_RESOLUTION_MARKER.to_string()])
    };
    let mut key = {
        let map = cache.read();
        let key = key_for(&map, class);
        if let Some(cached) = map.get(&key) {
            return Arc::clone(cached);
        }
        key
    };
    let reloaded = reload_for_caching(class, class_loader, cache);
    if let Some(current) = &reloaded {
        key = key_for(&cache.read(), current);
    }
    let class = reloaded.as_deref().unwrap_or(class);

    let mut merged = resolve_class_with_inheritance(class, class_loader);
    cache.read().share_members(&mut merged);
    let result = Arc::new(merged);
    cache
        .write()
        .insert_resolved(key, Arc::clone(&result), started);
    result
}

/// Resolve a class fully and apply generic type argument substitution,
/// caching the combined result under `(FQN, generic_arg_strings)`.
///
/// For generic classes like `Builder<Product>`, calling
/// [`resolve_class_fully_maybe_cached`] followed by
/// [`apply_generic_args`](crate::inheritance::apply_generic_args) is
/// expensive because `apply_generic_args` clones the entire class and
/// substitutes template parameters in every method and property.  On
/// an Eloquent model with hundreds of virtual members this takes
/// milliseconds per call, and a large service file can trigger it
/// hundreds of times for the same `(FQN, generic_args)` pair.
///
/// This function fuses the two steps and caches the result so the
/// substitution is performed at most once per `(FQN, generic_args)`.
/// When `generic_args` is empty or the class has no template
/// parameters, this behaves identically to
/// [`resolve_class_fully_maybe_cached`].
pub fn resolve_class_fully_with_generics(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
    generic_arg_strings: &[String],
    generic_args: &[crate::php_type::PhpType],
) -> Arc<ClassInfo> {
    // Fast path: no generic arguments to substitute.
    if generic_args.is_empty() {
        return resolve_class_fully_inner(class, class_loader, cache);
    }

    // Check the cache for (FQN, generic_args).
    let generation = cache.map(|c| c.generation());
    let fqn = class.fqn();
    let key_args = || generic_key_args(generic_arg_strings, generic_args);
    let cache_key = match cache {
        Some(c) => {
            let map = c.read();
            let key = declaration_key(&map, class, key_args());
            if let Some(cached) = map.get(&key) {
                return Arc::clone(cached);
            }
            key
        }
        None => resolved_key(fqn, key_args()),
    };

    let started = std::time::Instant::now();
    // Resolve the base class (cached at (FQN, [])).
    let base = resolve_class_fully_inner(class, class_loader, cache);

    // Set when the rebind below had to stop at base inheritance because
    // this specialisation was already being resolved on this thread.  The
    // result is missing its virtual members, `@mixin` methods, and
    // framework patches, so it is fit to return to the re-entrant caller
    // but must not be cached as if it were the finished article.
    let mut post_merge_skipped = false;

    let mut result = if !base.template_params.is_empty() {
        Arc::new(crate::inheritance::apply_generic_args(&base, generic_args))
    } else if let Some((overridden, mut rebound)) =
        crate::inheritance::rebind_extends_only_generics(class, class_loader, generic_args)
    {
        // The rebind restarts from base inheritance, so everything the
        // full resolution layers on top (virtual members, `@mixin`
        // expansion, interface members, framework patches) has to run
        // again over the re-merged class.  `mark_in_flight` keeps a
        // provider that resolves this same specialisation from
        // recursing back into the rebind; on re-entry the caller gets
        // the base-inheritance-only result instead.
        let temp_cache;
        let stage_cache: &ResolvedClassCache = match cache {
            Some(c) => c,
            None => match super::cache::active_resolved_class_cache() {
                Some(active) => active,
                None => {
                    temp_cache = super::cache::new_resolved_class_cache();
                    &temp_cache
                }
            },
        };
        if stage_cache.write().mark_in_flight(fqn) {
            let _in_flight = InFlightGuard {
                cache: stage_cache,
                fqn,
            };
            apply_post_merge_stages(&mut rebound, &overridden, class_loader, stage_cache);
        } else {
            post_merge_skipped = true;
        }
        rebound.rebuild_method_index();
        Arc::new(rebound)
    } else {
        base
    };

    // ── Higher-order collection proxy members ───────────────────────
    // `HigherOrderCollectionProxy` only becomes useful once its type
    // arguments are concrete: they name the value type whose members the
    // proxy forwards to, plus the proxied method and collection class
    // that decide what each forwarded member returns.  Doing this here
    // rather than at the call site means the synthesized members are
    // cached alongside the substitution under `(FQN, generic_args)`.
    if laravel::is_tagged_higher_order_proxy(fqn.as_str(), generic_args) {
        let mut proxy = Arc::unwrap_or_clone(result);
        laravel::inject_higher_order_proxy_members(&mut proxy, generic_args, class_loader, cache);
        proxy.rebuild_method_index();
        result = Arc::new(proxy);
    }

    if let Some((c, generation)) = cache.zip(generation)
        && !post_merge_skipped
    {
        // `result` is still `base` when nothing was substituted, and
        // `base` was pooled when it was cached.
        if let Some(specialised) = Arc::get_mut(&mut result) {
            c.read().share_members(specialised);
        }
        c.write()
            .insert_resolved(cache_key, Arc::clone(&result), generation);
    }

    let elapsed = started.elapsed();
    if elapsed >= std::time::Duration::from_millis(50) {
        tracing::info!(
            "PHPantom: resolve_class_fully_with_generics({}, {:?}) took {:?}",
            class.fqn(),
            generic_arg_strings,
            elapsed
        );
    }

    result
}

/// Resolve a class fully and apply generic type arguments, deriving the
/// cache key strings from the structured [`PhpType`] arguments.
///
/// Use this on hot paths that already have concrete type arguments and would
/// otherwise call `resolve_class_fully_maybe_cached` followed by
/// `apply_generic_args`. The substituted result is cached under
/// `(FQN, generic_args)` while the base resolved class is still shared under
/// `(FQN, [])`.
pub fn resolve_class_fully_with_type_args(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
    generic_args: &[crate::php_type::PhpType],
) -> Arc<ClassInfo> {
    if generic_args.is_empty() {
        return resolve_class_fully_inner(class, class_loader, cache);
    }

    let generic_arg_strings: Vec<String> = generic_args.iter().map(|arg| arg.to_string()).collect();
    resolve_class_fully_with_generics(
        class,
        class_loader,
        cache,
        &generic_arg_strings,
        generic_args,
    )
}

/// The marker that ends the generic-argument list of a cache key holding a
/// [`resolve_class_for_type_hint`] result, keeping it apart from the plain
/// specialisation under the same arguments.
const TYPE_HINT_KEY_MARKER: &str = "\0type-hint";

/// [`resolve_class_fully_with_generics`] followed by the stages that need a
/// type hint's concrete arguments: `@mixin TParam` mixins whose template
/// parameter the arguments bind, and the Eloquent scopes of the model a
/// `Builder<Model>` (or a relation inheriting `@mixin Builder<TModel>`)
/// names.
///
/// The result is cached alongside the plain specialisation, so a type such
/// as `Builder<User>` is specialised and given its scopes once rather than
/// copied and re-injected at every resolution.
#[cfg(feature = "drupal")]
pub fn resolve_class_for_type_hint(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    generic_arg_strings: &[String],
    generic_args: &[PhpType],
) -> Arc<ClassInfo> {
    resolve_class_for_field_type_hint(
        class,
        class_loader,
        generic_arg_strings,
        generic_args,
        |class| crate::drupal::field_items::field_type_hint(class, generic_args, class_loader),
    )
}

/// [`resolve_class_for_type_hint`] for a caller that has already asked
/// what the hint says about a Drupal field (`drupal`), so it is asked only
/// once, and only when the result is not cached.  `drupal` is handed the
/// class the result is built from, which is not `class` when that was
/// edited since the caller loaded it.
pub(crate) fn resolve_class_for_field_type_hint(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    generic_arg_strings: &[String],
    generic_args: &[PhpType],
    drupal: impl FnOnce(&ClassInfo) -> Option<crate::drupal::field_items::FieldTypeHint>,
) -> Arc<ClassInfo> {
    let cache = super::cache::active_resolved_class_cache();
    let started = cache.map(|c| c.generation());
    let fqn = class.fqn();
    let key_args = || {
        let mut args = generic_key_args(generic_arg_strings, generic_args);
        args.push(TYPE_HINT_KEY_MARKER.to_string());
        args
    };
    let mut key = match cache {
        Some(c) => {
            let map = c.read();
            let key = declaration_key(&map, class, key_args());
            if let Some(cached) = map.get(&key) {
                return Arc::clone(cached);
            }
            key
        }
        None => resolved_key(fqn, key_args()),
    };
    let reloaded = cache.and_then(|c| reload_for_caching(class, class_loader, c));
    if let Some((c, current)) = cache.zip(reloaded.as_ref()) {
        key = declaration_key(&c.read(), current, key_args());
    }
    let class = reloaded.as_deref().unwrap_or(class);

    // A Drupal field item list's template is its item, which carries the
    // reference field's target the list names after it.
    let drupal = drupal(class);
    let drupal_args = drupal.as_ref().map(|hint| hint.specialisation());
    let drupal_arg_strings: Option<Vec<String>> = drupal_args
        .as_ref()
        .map(|args| args.iter().map(ToString::to_string).collect());
    let (specialised_arg_strings, specialised_args) = match (&drupal_arg_strings, &drupal_args) {
        (Some(strings), Some(args)) => (strings.as_slice(), args.as_slice()),
        _ => (generic_arg_strings, generic_args),
    };
    let specialised = resolve_class_fully_with_generics(
        class,
        class_loader,
        cache,
        specialised_arg_strings,
        specialised_args,
    );
    // A specialisation that was left uncached is a partial result handed
    // to a re-entrant caller, and so is anything built on it.
    let cacheable = cache.is_some_and(|c| {
        let map = c.read();
        map.contains_key(&declaration_key(
            &map,
            class,
            generic_key_args(specialised_arg_strings, specialised_args),
        ))
    });

    let mut result = Arc::unwrap_or_clone(specialised);
    if class
        .mixins
        .iter()
        .any(|m| class.template_params.iter().any(|t| t == m.as_str()))
    {
        let subs = crate::inheritance::build_generic_subs(class, generic_args);
        if !subs.is_empty() {
            super::phpdoc::merge_template_param_mixins(&mut result, class, &subs, class_loader);
        }
    }
    laravel::try_inject_builder_scopes(&mut result, class, &fqn, generic_args, class_loader);
    // A class inheriting `@mixin Builder<TRelatedModel>` (a `HasMany`
    // through `Relation`) gets Builder's own methods from the mixin
    // expansion, but the model's scopes only once the model is known.
    laravel::try_inject_mixin_builder_scopes(&mut result, class, generic_args, class_loader);
    // `ObjectProphecy<Foo>` answers `Foo`'s methods with a `MethodProphecy`.
    crate::prophecy::apply_to_object_prophecy(
        &mut result,
        class,
        generic_args,
        class_loader,
        cache,
    );
    // `EntityRepository<User>` finds the entity its argument names.
    #[cfg(feature = "doctrine")]
    if !generic_args.is_empty() {
        let doctrine = cache
            .map(|c| c.read().doctrine().clone())
            .unwrap_or_default();
        crate::doctrine::apply_to_repository(
            &mut result,
            class,
            generic_args,
            class_loader,
            &doctrine,
        );
    }
    if let Some(hint) = &drupal {
        crate::drupal::field_items::apply_to_field_type(&mut result, hint, class_loader);
    }

    let result = Arc::new(result);
    if let Some((c, started)) = cache.zip(started)
        && cacheable
    {
        c.write().insert_resolved(key, Arc::clone(&result), started);
    }
    result
}

/// Shared implementation behind the `resolve_class_fully*` entry points.
///
/// This always produces the *base* resolution, cached under the bare
/// FQN key `(FQN, [])`. Generic specialisation is a separate, much
/// cheaper stage layered on top by
/// [`resolve_class_fully_with_generics`]: it looks up this base result
/// and applies [`apply_generic_args`](crate::inheritance::apply_generic_args),
/// caching the substituted class under `(FQN, generic_args)`. Keeping the
/// two stages distinct means the expensive inheritance/trait/virtual-member
/// merge runs once per class, no matter how many generic instantiations
/// (`Builder<User>`, `Builder<Order>`, …) are requested.
fn resolve_class_fully_inner(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> Arc<ClassInfo> {
    // Cycle breaking needs somewhere to record in-flight resolutions,
    // so cache-less callers fall back to the thread's active cache
    // when one is live, and otherwise get a throwaway cache scoped to
    // this call tree.  Nested provider resolutions also reuse it, so
    // shared dependencies within the tree resolve once instead of
    // repeatedly.
    let temp_cache;
    let cache: &ResolvedClassCache = match cache {
        Some(c) => c,
        None => match super::cache::active_resolved_class_cache() {
            Some(active) => active,
            None => {
                temp_cache = super::cache::new_resolved_class_cache();
                &temp_cache
            }
        },
    };

    // Make the effective cache visible to the merge layers below
    // (`resolve_class_with_inheritance`, trait/mixin merging), which
    // receive only a `class_loader`.  They use it to intern transformed
    // member copies so value-identical substitutions share one
    // allocation across all classes that embed them.  The guard nests
    // and restores the previous cache on drop, and this call tree is
    // fully synchronous, so the thread-local cannot leak across an
    // `.await`.
    let _active_guard = super::cache::with_active_resolved_class_cache(cache);

    let started = cache.generation();
    let fqn = class.fqn();

    // ── Reload raw class from class_loader ──────────────────────────
    // Callers sometimes pass a ClassInfo that has already been through
    // `apply_generic_args` (e.g. `MockBuilder<Rule>` where template
    // parameters are substituted with concrete types).  If we resolve
    // from that substituted class and cache the result under the bare
    // FQN key `(MockBuilder, [])`, every subsequent lookup gets the
    // contaminated version — causing non-deterministic diagnostics
    // depending on which thread/file was processed first.
    //
    // To prevent this, always try to reload the raw (un-substituted)
    // class from the class_loader.  The class_loader returns the
    // parsed ClassInfo from uri_classes_index/stubs, which has unsubstituted
    // template parameters.  Fall back to the passed-in `class` only
    // when the loader cannot find it (e.g. anonymous classes).
    //
    // The caller may also have loaded `class` before `started` was read,
    // so an edit that landed in between is only seen by reloading.
    let raw_class_arc = reload_class(class, class_loader);
    let effective_class: &ClassInfo = match &raw_class_arc {
        Some(raw) => raw,
        None => class,
    };

    // ── Cache lookup ────────────────────────────────────────────────
    let cache_key = {
        let map = cache.read();
        let key = declaration_key(&map, effective_class, Vec::new());
        if let Some(cached) = map.get(&key) {
            return Arc::clone(cached);
        }
        key
    };

    // ── Cross-thread single-flight for the first resolution ─────────
    // Two threads racing to resolve the same never-before-cached class
    // (common for a vendor interface reached only via a parameter type
    // hint, so it is never eagerly toposorted) would otherwise both
    // run the full merge independently and race to insert, each seeing
    // only its own `in_flight` set below — see
    // `ResolvedCacheInner::pending` for why that can silently diverge
    // rather than merely duplicate work.
    // Bound the write guard to a `let` (not a `match` scrutinee) so it
    // is dropped immediately: a `match`/`if let` scrutinee's temporary
    // lives for the whole expression, and the `OwnedByOtherThread` arm
    // below takes its own `cache.read()` inside `wait_for_pending` —
    // holding the write guard that long would self-deadlock.
    let claim = cache
        .write()
        .claim_pending(std::thread::current().id(), &cache_key);
    let pending_guard = match claim {
        PendingClaim::Fresh => Some(PendingGuard {
            cache,
            key: cache_key.clone(),
        }),
        // The owner needs a claim this thread holds, so it cannot finish
        // until this thread does.  Resolving here lets both proceed.
        PendingClaim::AlreadyOwnedByThisThread | PendingClaim::OwnedByThreadWaitingOnCaller => None,
        PendingClaim::OwnedByOtherThread => {
            if let Some(result) = wait_for_pending(cache, &cache_key) {
                return result;
            }
            // Gave up waiting; resolve independently instead of
            // blocking forever. `pending_guard` stays `None` so this
            // thread's completion below does not release a claim it
            // never took.
            None
        }
    };

    // ── Cycle break ─────────────────────────────────────────────────
    // If this class is already being resolved by this thread (re-entrant
    // call from a virtual member provider or interface merge on a
    // dependency cycle), return a partial result with base inheritance
    // only.  This breaks the mutual recursion that would otherwise
    // overflow the stack.
    if !cache.write().mark_in_flight(fqn) {
        return Arc::new(resolve_class_with_inheritance(
            effective_class,
            class_loader,
        ));
    }
    let _in_flight = InFlightGuard { cache, fqn };

    // ── Uncached resolution ─────────────────────────────────────────
    let mut merged = resolve_class_with_inheritance(effective_class, class_loader);
    apply_post_merge_stages(&mut merged, effective_class, class_loader, cache);

    // ── Cache store ─────────────────────────────────────────────────
    merged.rebuild_method_index();
    cache.read().share_members(&mut merged);
    let result = Arc::new(merged);
    cache
        .write()
        .insert_resolved(cache_key, Arc::clone(&result), started);
    drop(pending_guard);

    result
}

/// Layer virtual members, interface members, and framework patches onto
/// an inheritance-merged class.
///
/// Split out of [`resolve_class_fully_inner`] so that a class re-merged
/// under an overridden `@extends` binding (see
/// [`rebind_extends_only_generics`](crate::inheritance::rebind_extends_only_generics))
/// goes through exactly the same stages instead of stopping at base
/// inheritance.  `effective_class` is the un-merged class the stages
/// read structural information from (interfaces, `@implements`
/// generics, the parent chain); `merged` is the result of running the
/// inheritance merge over it.
fn apply_post_merge_stages(
    merged: &mut ClassInfo,
    effective_class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
    cache: &ResolvedClassCache,
) {
    let fqn = effective_class.fqn();

    // Whether Laravel- and Drupal-specific resolution should run.  A
    // throwaway cache has Laravel on, so behaviour is unchanged for
    // cache-less code paths and tests, and Drupal off.
    let (is_laravel, is_drupal) = {
        let cache = cache.read();
        (cache.is_laravel_enabled(), cache.drupal_enabled())
    };

    // ── Pre-provider patches ────────────────────────────────────────
    // Inject missing `@mixin` annotations before virtual member
    // providers run, so that `collect_mixin_members` picks them up.
    // All of these target framework classes, so they are skipped
    // entirely for non-Laravel projects.
    if is_laravel {
        if fqn.as_str() == "Illuminate\\Redis\\Connections\\Connection" {
            let mixin = atom("Redis");
            if !merged.mixins.contains(&mixin) {
                merged.mixins.push(mixin);
            }
        }
        if fqn.as_str() == "Illuminate\\Database\\Eloquent\\Builder" {
            let mixin = atom("Illuminate\\Database\\Query\\Builder");
            if !merged.mixins.contains(&mixin) {
                merged.mixins.push(mixin);
            }
        }
        // Bind core Illuminate contracts to their default concrete class as
        // a mixin, so unknown-method diagnostics resolve through the
        // concrete's `__call` (e.g. `Contracts\View\View` → `View\View`,
        // which uses `Macroable`).  The concrete is injected pre-provider
        // so `collect_mixin_members` merges its members.
        if let Some(concrete) = laravel::contract_concrete_mixin(fqn.as_str()) {
            let mixin = atom(concrete);
            if !merged.mixins.contains(&mixin) {
                merged.mixins.push(mixin);
            }
        }
    }

    super::phpdoc::drop_properties_redeclared_by_tags(merged, effective_class, class_loader);

    let providers = default_providers(is_laravel, is_drupal);
    if !providers.is_empty() {
        apply_virtual_members(merged, class_loader, &providers, Some(cache));
    }

    // ── Interface member merging ────────────────────────────────────
    // Interfaces can declare `@method` / `@property` / `@property-read`
    // tags that should be visible on implementing classes.  We collect
    // interfaces from the class itself and from every parent in the
    // extends chain, then fully resolve each interface (which applies
    // its own virtual member providers) and merge any members that
    // don't already exist.
    //
    // When a class declares `@implements SomeInterface<ConcreteType>`,
    // the interface's template parameters are substituted with the
    // concrete types before merging.  This mirrors how `@extends`
    // generics are handled in the parent chain walk.  Substitutions
    // from `@implements` on parent classes are also collected, with
    // the `@extends` chain substitutions applied so that template
    // parameters from intermediate classes resolve correctly.
    let mut all_iface_names: Vec<String> = effective_class
        .interfaces
        .iter()
        .map(|a| a.to_string())
        .collect();

    // Collect all `@implements` generics from the class and its parent
    // chain.  As we walk up the `extends` chain we apply the active
    // substitution map so that template parameter references in parent
    // `@implements` annotations resolve to concrete types.
    //
    // For example, given:
    //   class Test1<TKey> implements MyIterator<TKey, string>
    //   class Test2 extends Test1<int>
    //
    // Walking from Test2: active_subs starts empty, then after loading
    // Test1 we get {TKey => int}.  Test1's `@implements MyIterator<TKey, string>`
    // becomes `@implements MyIterator<int, string>` after substitution.
    let mut all_implements_generics: Vec<(String, Vec<PhpType>)> = effective_class
        .implements_generics
        .iter()
        .map(|(a, v)| (a.to_string(), v.clone()))
        .collect();
    {
        let mut current: ClassRef<'_> = ClassRef::Borrowed(effective_class);
        let mut depth = 0u32;
        let mut active_subs: HashMap<String, PhpType> = HashMap::new();

        while let Some(ref parent_name) = current.parent_class {
            depth += 1;
            if depth > 20 {
                break;
            }
            if let Some(parent) = class_loader(Fqn::new(parent_name)) {
                // Build the substitution map for this parent level with the
                // same builder the main inheritance merge uses, so a short
                // `@extends`/`@implements` argument list right-aligns onto
                // the trailing template params here too.
                let mut level_subs = build_substitution_map(&current, &parent, &active_subs);

                // A parent template the subclass leaves unbound (`extends
                // \ArrayObject` with no `@extends`) falls back to its bound,
                // as it does in the member merge, so the parent's
                // `@implements ArrayAccess<TKey, TValue>` does not reach the
                // subclass with raw template names.
                fill_template_bounds(&parent, &mut level_subs);

                for iface in &parent.interfaces {
                    let iface_str = iface.to_string();
                    if !all_iface_names.contains(&iface_str) {
                        all_iface_names.push(iface_str);
                    }
                }

                // Collect parent's @implements generics with substitutions
                // applied so that template params resolve to concrete types.
                for (iface_name, args) in &parent.implements_generics {
                    let resolved_args: Vec<PhpType> = if level_subs.is_empty() {
                        args.clone()
                    } else {
                        args.iter().map(|a| a.substitute(&level_subs)).collect()
                    };
                    all_implements_generics.push((iface_name.to_string(), resolved_args));
                }

                active_subs = level_subs;
                current = ClassRef::Owned(parent);
            } else {
                break;
            }
        }
    }

    // Use an index-based loop so that we can grow `all_iface_names`
    // while iterating — each resolved interface may itself extend
    // additional interfaces that need to be collected transitively.
    let mut iface_idx = 0;
    while iface_idx < all_iface_names.len() {
        let iface_name = all_iface_names[iface_idx].clone();
        iface_idx += 1;

        if let Some(iface) = class_loader(Fqn::new(&iface_name)) {
            // Collect interfaces that this interface itself extends.
            // For example, CarbonInterface extends DateTimeInterface,
            // JsonSerializable, UnitValue — all of those need to be
            // resolved and their members merged transitively.
            for child_iface in &iface.interfaces {
                let child_iface_str = child_iface.to_string();
                if !all_iface_names.contains(&child_iface_str) {
                    all_iface_names.push(child_iface_str);
                }
            }

            // Build a substitution map from `@implements` generics for
            // this interface.  If the class (or a parent) declared
            // `@implements ThisInterface<Type1, Type2>`, map the
            // interface's template params to those concrete types.
            let mut iface_subs =
                build_implements_substitution_map(&iface_name, &iface, &all_implements_generics);

            // When no @implements generics were provided but the interface
            // declares template parameters, substitute each template param
            // with its declared upper bound (or `mixed`).  Without this,
            // raw template names like `TKey` / `TValue` leak through
            // inherited method signatures into downstream consumers.
            if iface_subs.is_empty() && !iface.template_params.is_empty() {
                for param in &iface.template_params {
                    let bound = iface
                        .template_param_bounds
                        .get(param)
                        .cloned()
                        .unwrap_or_else(PhpType::mixed);
                    iface_subs.insert(param.to_string(), bound);
                }
            }

            // Collect @extends / @implements generics from the
            // interface so that template substitutions flow through
            // transitive interface chains.  Apply the substitution map
            // we just built so that template params like `T` in
            // `@extends IteratorAggregate<T>` are resolved to concrete
            // types (e.g. `ReflectionArgument`) before propagation.
            for (name, args) in &iface.extends_generics {
                if !all_implements_generics.iter().any(|(n, _)| n == name) {
                    let resolved_args: Vec<PhpType> = if iface_subs.is_empty() {
                        args.clone()
                    } else {
                        args.iter().map(|a| a.substitute(&iface_subs)).collect()
                    };
                    all_implements_generics.push((name.to_string(), resolved_args));
                }
            }
            for (name, args) in &iface.implements_generics {
                if !all_implements_generics
                    .iter()
                    .any(|(n, _)| n.as_str() == name.as_str())
                {
                    let resolved_args: Vec<PhpType> = if iface_subs.is_empty() {
                        args.clone()
                    } else {
                        args.iter().map(|a| a.substitute(&iface_subs)).collect()
                    };
                    all_implements_generics.push((name.to_string(), resolved_args));
                }
            }

            // Take the interface through the same full resolution whether
            // or not it is already cached.  Serving a warm cache the fully
            // resolved interface while a cold one got a base-plus-providers
            // approximation made a class's members depend on which classes
            // the workers happened to resolve first, so the same file
            // reported different diagnostics from one run to the next.
            //
            // The cached entry is keyed on the bare FQN and so still holds
            // unsubstituted template parameters; `merge_interface_members_into`
            // applies `iface_subs` to the members it copies, so it is the
            // right input for the substituted case too.
            let resolved_iface = resolve_class_fully_inner(&iface, class_loader, Some(cache));

            merge_interface_members_into(
                merged,
                &iface,
                ClassInfo::clone(&resolved_iface),
                &iface_subs,
                class_loader,
            );
        }
    }

    // Store the accumulated `@implements` generics (with `@extends`
    // chain substitutions applied) on the merged class so that
    // downstream consumers like foreach resolution can see generics
    // from parent classes too.  For example, when `Test2 extends
    // Test1<int>` and `Test1` has `@implements MyIterator<TKey, string>`,
    // the merged Test2 class gets `implements_generics` containing
    // `("MyIterator", ["int", "string"])`.
    for (name, args) in &all_implements_generics {
        if !merged
            .implements_generics
            .iter()
            .any(|(n, _)| n.as_str() == name.as_str())
        {
            merged.implements_generics.push((atom(name), args.clone()));
        }
    }

    // ── Laravel class patches ──────────────────────────────────────
    // Apply centralized post-resolution patches for Laravel classes.
    // These modify existing members' type information (e.g. fixing
    // return types) rather than adding new members.  See
    // `laravel/patches.rs` for the full patch inventory.  Skipped for
    // non-Laravel projects.
    if is_laravel {
        apply_laravel_patches(merged, &fqn);
    }

    // ── Doctrine magic finders ─────────────────────────────────────
    // A repository bound to its entity through its own `@extends` chain
    // (`UserRepository extends ServiceEntityRepository<User>`); one bound
    // by a type argument gets them in `resolve_class_for_type_hint`.
    #[cfg(feature = "doctrine")]
    if effective_class.parent_class.is_some() {
        let doctrine = cache.read().doctrine().clone();
        crate::doctrine::apply_to_repository(merged, effective_class, &[], class_loader, &doctrine);
    }
}

/// Merge resolved interface members into a class, applying `@implements`
/// generic substitutions.
///
/// For methods and properties that already exist on the class, this fills
/// in missing type information from the interface declaration.  When a
/// class declares `boo()` with no return type but the interface has
/// `@return Y`, the substituted interface return type is applied to the
/// class method.  Similarly, parameter docblock types from the interface
/// are applied when the class parameter lacks a type hint or has a
/// less-specific native hint (e.g. `object`) while the interface provides
/// a concrete docblock type.
///
/// Members that don't already exist on the class are added directly.
fn merge_interface_members_into(
    merged: &mut ClassInfo,
    iface: &ClassInfo,
    mut resolved_iface: ClassInfo,
    iface_subs: &HashMap<String, PhpType>,
    class_loader: &ResolvedClassLoader<'_>,
) {
    if laravel::contract_concrete_mixin(iface.fqn().as_str()).is_some() {
        drop_default_concrete_members(iface, &mut resolved_iface, class_loader);
    }

    // Apply @implements generic substitutions to the resolved interface
    // members before merging, and bind a bare `self` in them to the
    // interface: it names the interface that wrote it, not the class that
    // implements it, exactly as for a member inherited from a parent
    // class.  Only the members either rewrite touches are copied; the
    // rest keep sharing their allocation with the cached interface.
    let sub_keys: Vec<String> = iface_subs.keys().cloned().collect();
    let needs_sub = |m: &MethodInfo| {
        !sub_keys.is_empty() && crate::inheritance::method_references_params(m, &sub_keys)
    };
    let needs_self = |m: &MethodInfo| crate::inheritance::method_has_bare_self(m);
    if resolved_iface
        .methods
        .iter()
        .any(|m| needs_sub(m) || needs_self(m))
    {
        let iface_fqn = resolved_iface.fqn();
        let fp = super::cache::TransformFingerprint::new(Some(iface_subs), Some(&iface_fqn), 0);
        let rebase = std::cell::OnceCell::new();
        let self_type = crate::inheritance::declared_self_type(&resolved_iface, iface_subs);
        let declaring_templates = std::mem::take(&mut resolved_iface.template_params);
        for method in resolved_iface.methods.make_mut().iter_mut() {
            let (sub, bind_self) = (needs_sub(method), needs_self(method));
            if !sub && !bind_self {
                continue;
            }
            let fp = if sub && crate::inheritance::method_has_late_bound_generic(method) {
                let (_, rebase_key) = rebase.get_or_init(|| {
                    let rebind = crate::inheritance::late_bound_rebind(merged, iface, class_loader);
                    let key = crate::inheritance::late_bound_rebase_key(merged, rebind.as_ref());
                    (rebind, key)
                });
                fp.with_context(rebase_key)
            } else {
                fp
            };
            let transformed = super::cache::intern_transformed_method(method, fp, || {
                let mut m = (**method).clone();
                if sub {
                    apply_substitution_to_method(&mut m, iface_subs);
                    crate::inheritance::rebase_late_bound_returns(
                        &mut m,
                        &declaring_templates,
                        rebase.get().and_then(|(rebind, _)| rebind.as_ref()),
                        iface_subs,
                        merged,
                    );
                }
                if bind_self {
                    crate::inheritance::replace_bare_self_in_method(&mut m, &self_type);
                }
                m
            });
            *method = transformed;
        }
    }
    if !sub_keys.is_empty()
        && resolved_iface
            .properties
            .iter()
            .any(|p| crate::inheritance::property_references_params(p, &sub_keys))
    {
        let fp = super::cache::TransformFingerprint::new(Some(iface_subs), None, 0);
        for property in resolved_iface.properties.make_mut().iter_mut() {
            if crate::inheritance::property_references_params(property, &sub_keys) {
                let transformed = super::cache::intern_transformed_property(property, fp, || {
                    let mut p = (**property).clone();
                    apply_substitution_to_property(&mut p, iface_subs);
                    p
                });
                *property = transformed;
            }
        }
    }

    bind_interface_mixins(merged, iface, &mut resolved_iface, class_loader);

    // For small method counts, linear scan is cheaper than building a
    // HashMap (avoids N String allocations for the keys).  The threshold
    // is chosen so that the HashMap overhead is amortised by the number
    // of interface methods that need lookup.
    const HASHMAP_THRESHOLD: usize = 32;

    let method_index: Option<HashMap<String, usize>> = if merged.methods.len() >= HASHMAP_THRESHOLD
    {
        Some(
            merged
                .methods
                .iter()
                .enumerate()
                .map(|(i, m)| (m.name.to_string(), i))
                .collect(),
        )
    } else {
        None
    };

    for iface_method in resolved_iface.methods.into_vec() {
        let existing_idx = if let Some(ref index) = method_index {
            index.get(&iface_method.name.to_string()).copied()
        } else {
            merged
                .methods
                .iter()
                .position(|m| m.name == iface_method.name)
        };

        if let Some(idx) = existing_idx {
            let existing = &mut merged.methods.make_mut()[idx];
            enrich_method_arc_from_ancestor(existing, &iface_method, class_loader);
        } else {
            merged.methods.push(iface_method);
        }
    }
    for property in resolved_iface.properties.into_vec() {
        if let Some(existing) = merged
            .properties
            .make_mut()
            .iter_mut()
            .find(|p| p.name == property.name)
        {
            enrich_property_arc_from_ancestor(existing, &property);
        } else {
            merged.properties.push(property);
        }
    }
    let existing_consts: HashSet<String> = merged
        .constants
        .iter()
        .map(|c| c.name.to_string())
        .collect();
    for constant in resolved_iface.constants.into_vec() {
        if !existing_consts.contains(&constant.name.to_string()) {
            merged.constants.push(constant);
        }
    }
}

/// Bind the members an interface mixes in without type arguments to the
/// arguments the implementing class gives the same `@mixin`.
///
/// Laravel's relations implement the Eloquent builder contract, which
/// declares a bare `@mixin Builder`, and themselves declare `@mixin
/// Builder<TRelatedModel>`. The contract's members are the builder's with
/// `TModel` unbound; read through the class's own mixin they are the
/// builder of the related model, which is what a relation method that
/// forwards to its query and states no types of its own inherits.
fn bind_interface_mixins(
    merged: &ClassInfo,
    iface: &ClassInfo,
    resolved_iface: &mut ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) {
    let bare_mixins = iface.mixins.iter().filter(|mixin| {
        !iface
            .mixin_generics
            .iter()
            .any(|(name, args)| name == *mixin && !args.is_empty())
    });
    let mut class_generics = None;
    let mut subs: HashMap<String, PhpType> = HashMap::new();
    for mixin in bare_mixins {
        let class_generics = class_generics
            .get_or_insert_with(|| super::phpdoc::class_mixin_generics(merged, class_loader));
        let Some((_, args)) = class_generics
            .iter()
            .find(|(name, args)| name == mixin && !args.is_empty())
        else {
            continue;
        };
        let Some(mixin_class) = class_loader(Fqn::new(mixin)) else {
            continue;
        };
        for (param, arg) in mixin_class.template_params.iter().zip(args) {
            subs.entry(param.to_string()).or_insert_with(|| arg.clone());
        }
    }
    if subs.is_empty() {
        return;
    }
    let keys: Vec<String> = subs.keys().cloned().collect();
    for method in resolved_iface.methods.make_mut().iter_mut() {
        if crate::inheritance::method_references_params(method, &keys)
            && !interface_declares(iface, &method.name, class_loader)
        {
            let mut bound = (**method).clone();
            apply_substitution_to_method(&mut bound, &subs);
            *method = Arc::new(bound);
        }
    }
}

/// Keep only what a Laravel contract declares, for a class implementing it.
///
/// A value typed as the contract is taken to be the framework's default
/// concrete class, so the resolved contract carries that class's members
/// (see [`laravel::contract_concrete_mixin`]). A class implementing the
/// contract is another implementation: it has neither those members nor
/// their `__call`.
fn drop_default_concrete_members(
    iface: &ClassInfo,
    resolved_iface: &mut ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) {
    resolved_iface
        .methods
        .make_mut()
        .retain(|m| interface_declares(iface, &m.name, class_loader));
    resolved_iface.properties.make_mut().retain(|p| {
        iface
            .doc_properties()
            .iter()
            .any(|tag| tag.name.trim_start_matches('$') == p.name.trim_start_matches('$'))
            || iface.properties.iter().any(|own| own.name == p.name)
    });
}

/// Whether `iface` declares `method`: as a method of its own or of an
/// interface it extends, or in a `@method` tag. A member it reaches only
/// through a `@mixin` is not a declaration.
fn interface_declares(
    iface: &ClassInfo,
    method: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    iface.doc_methods().iter().any(|m| m.name == method)
        || resolve_class_base_cached(iface, class_loader)
            .get_method(method)
            .is_some()
}

/// Build a substitution map for an interface based on collected
/// `@implements` generics.
///
/// Searches `all_implements_generics` for an entry whose class name
/// matches `iface_name` (by FQN comparison), then zips the
/// type arguments with the interface's `template_params`.
///
/// Returns an empty map if no matching `@implements` annotation exists
/// or if the interface has no template parameters.
fn build_implements_substitution_map(
    iface_name: &str,
    iface: &ClassInfo,
    all_implements_generics: &[(String, Vec<PhpType>)],
) -> HashMap<String, PhpType> {
    if iface.template_params.is_empty() || all_implements_generics.is_empty() {
        return HashMap::new();
    }

    let type_args = all_implements_generics
        .iter()
        .find(|(name, _)| name == iface_name)
        .map(|(_, args)| args);

    let type_args = match type_args {
        Some(args) => args,
        None => return HashMap::new(),
    };

    build_generic_subs(iface, type_args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{make_class, make_method};
    use crate::virtual_members::new_resolved_class_cache;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn interface_extending(name: &str, parent: &str, method: &str) -> Arc<ClassInfo> {
        let mut class = make_class(name);
        class.interfaces.push(atom(parent));
        class
            .methods
            .push(Arc::new(make_method(method, Some("void"))));
        Arc::new(class)
    }

    /// Resolve `class` once its thread and the other thread both hold
    /// their claims, by pausing at the first lookup of the class the other
    /// thread is resolving.
    fn resolve_after_both_claimed(
        class: &Arc<ClassInfo>,
        other: &Arc<ClassInfo>,
        both_claimed: &Barrier,
        cache: &ResolvedClassCache,
    ) -> Arc<ClassInfo> {
        let paused = AtomicBool::new(false);
        let loader = |name: Fqn<'_>| {
            if name.as_str() == other.fqn().as_str() {
                if !paused.swap(true, Ordering::Relaxed) {
                    both_claimed.wait();
                }
                return Some(Arc::clone(other));
            }
            (name.as_str() == class.fqn().as_str()).then(|| Arc::clone(class))
        };
        resolve_class_fully_cached(class, &loader, cache)
    }

    #[test]
    fn threads_needing_each_others_claims_finish_without_the_timeout() {
        let a = interface_extending("A", "B", "fromA");
        let b = interface_extending("B", "A", "fromB");
        let cache = new_resolved_class_cache();
        let both_claimed = Barrier::new(2);

        let started = std::time::Instant::now();
        let (resolved_a, resolved_b) = std::thread::scope(|scope| {
            let first = scope.spawn(|| resolve_after_both_claimed(&a, &b, &both_claimed, &cache));
            let second = scope.spawn(|| resolve_after_both_claimed(&b, &a, &both_claimed, &cache));
            (first.join().unwrap(), second.join().unwrap())
        });

        let elapsed = started.elapsed();
        assert!(
            elapsed < PENDING_WAIT_ESCAPE_HATCH,
            "the threads waited for the timeout: {elapsed:?}"
        );
        assert!(resolved_a.methods.iter().any(|m| &*m.name == "fromA"));
        assert!(resolved_b.methods.iter().any(|m| &*m.name == "fromB"));
        let inner = cache.read();
        assert!(!inner.is_pending(&resolved_key(atom("A"), Vec::new())));
        assert!(!inner.is_pending(&resolved_key(atom("B"), Vec::new())));
    }
}
