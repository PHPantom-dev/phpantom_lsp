//! Centralized Laravel class patch system.
//!
//! After virtual members are applied during [`resolve_class_fully_inner`],
//! certain Laravel classes need post-resolution fixups that cannot be
//! expressed as virtual member providers (which add new members) but
//! instead modify existing members' type information.
//!
//! This module provides a single entry point, [`apply_laravel_patches`],
//! that dispatches to per-class patch functions based on the fully-qualified
//! class name.  All Laravel-specific class mutations live here, making it
//! easy to audit and extend the patch inventory.
//!
//! A correction a plain declaration can express (a return type, a
//! parameter type, a template) does not belong here: it is an override
//! stub under `overrides/`, which the class loader lays over the
//! framework's declaration (see `resolution/class_overrides.rs`).  What
//! stays here is what a declaration cannot say: a correction that depends
//! on what the installed version declares, one applied to every class
//! that inherits a member, or metadata only the type engine reads.
//!
//! ## Patch inventory
//!
//! 1. **`Conditionable::when()` / `unless()` return type.**
//!    The trait declares `@return $this|TWhenReturnType` (or a conditional
//!    form in the Laravel PHPStan extensions' stubs).  The unresolved
//!    `TWhenReturnType` template
//!    parameter breaks `is_self_like` checks, degrading Builder chains.
//!    The patch replaces the return type with `$this` so that chained
//!    `when()` / `unless()` calls preserve the receiver type.  It also gives
//!    the `$default` callback a value template of its own, so each callback
//!    is bound to the half of the value (truthy or falsy) it is called with.
//!    Applied whatever form the declaration has, which a stub path may
//!    have replaced, and the value templates are names the type engine
//!    reads (`narrow_conditionable_value_binding`).
//!
//! 2. **Bare `Builder` return types on scope methods** are handled
//!    separately in `scopes.rs` (`is_bare_builder_type`) because that
//!    patch runs at scope-injection time (post-generic-substitution),
//!    not during `resolve_class_fully_inner`.  It is documented here
//!    as part of the patch inventory but not dispatched from this module.
//!
//! 3. **`Redis\Connections\Connection` mixin.**
//!    The base `Connection` class delegates all Redis commands to the
//!    underlying `\Redis` client via `__call`, but lacks a `@mixin`
//!    annotation.  The patch injects `@mixin \Redis` **pre-resolution**
//!    (in `resolve_class_fully_inner`, before virtual member providers
//!    run) so that `collect_mixin_members` picks it up and merges
//!    `del()`, `get()`, `set()`, etc. from the stubs.  This patch is
//!    not dispatched from `apply_laravel_patches` because that runs
//!    post-resolution, after mixin collection has already completed.
//!
//! 4. **`Storage::fake()` / `persistentFake()` return types.**
//!    Older versions declare the `Filesystem` contract but always build a
//!    concrete `FilesystemAdapter`.  The patch corrects only that form,
//!    since newer versions declare the narrower `LocalFilesystemAdapter`,
//!    so that adapter-only assertion helpers (`assertExists()`,
//!    `assertMissing()`, …) resolve on the faked disk.
//!
//! 5. **Testing `mock()` / `partialMock()` / `spy()` return types.**
//!    The framework's `InteractsWithContainer` trait declares these as
//!    returning a bare `Mockery\MockInterface`, discarding the mocked
//!    class.  The patch makes them generic (`@template TMock` bound from
//!    the `$abstract` argument, returning `MockInterface&TMock`) so that
//!    `$this->mock(Foo::class)` resolves to the intersection.  The mock
//!    then satisfies parameters and array element types typed as `Foo`
//!    and keeps resolving mock-expectation chains (`shouldReceive()`,
//!    `with()`, …).  This is dispatched unconditionally because the
//!    helpers are inherited into every test class rather than living on
//!    a fixed FQN.
//!
//! 6. **Higher-order collection proxy properties.**  The magic
//!    `map` / `filter` / `sum` / … properties every `Enumerable`
//!    inherits are all annotated
//!    `@property-read HigherOrderCollectionProxy<TKey, TValue>`, which
//!    records neither the proxied method nor the collection it came
//!    from.  The patch appends both as extra generic arguments so that
//!    member access on the proxy can be resolved.  See
//!    [`super::higher_order_proxy`].
//!
//! 7. **Eloquent Builder `chunk*()` callback parameter.**  The shared
//!    `BuildsQueries` trait types the callback of `chunk()`,
//!    `chunkById()`, `chunkByIdDesc()` and `orderedChunkById()` as
//!    `callable(Support\Collection<int, TValue>, int)`, but each hands the
//!    callback what `get()` returns on the builder using the trait.  On
//!    the Eloquent builder that is the model's collection, so the patch
//!    names `Eloquent\Collection` there, which the call site then
//!    narrows to the model's custom collection like any other.  An
//!    override declaring the methods on the builder would make the
//!    builder their declaring class, sending go-to-definition nowhere.

use crate::atom::atom;
use std::sync::Arc;

use crate::php_type::{PhpType, TypeKind};
use crate::types::ClassInfo;

use super::ELOQUENT_BUILDER_FQN;

/// FQN of the `Conditionable` trait from `illuminate/support`.
const CONDITIONABLE_FQN: &str = "Illuminate\\Support\\Traits\\Conditionable";

/// FQN of the `Storage` facade from `illuminate/support`.
///
/// `pub(crate)` because [`super::storage`] also patches this class's
/// `@method` tags (`drive()`/`disk()`/`cloud()`/`build()`) once
/// `config/filesystems.php` proves it safe.
pub(crate) const STORAGE_FACADE_FQN: &str = "Illuminate\\Support\\Facades\\Storage";

/// FQN of the `Filesystem` contract that `Storage::fake()` declares but
/// never actually returns.
///
/// `pub(crate)` because [`super::storage`] also corrects `drive()` /
/// `disk()` / `build()`, which declare the same contract.
pub(crate) const FILESYSTEM_CONTRACT_FQN: &str = "Illuminate\\Contracts\\Filesystem\\Filesystem";

/// FQN of the concrete `FilesystemAdapter` that `Storage::fake()` and
/// `Storage::persistentFake()` always construct at runtime.
///
/// `pub(crate)` because [`super::storage`] targets the same concrete class.
pub(crate) const FILESYSTEM_ADAPTER_FQN: &str = "Illuminate\\Filesystem\\FilesystemAdapter";

/// FQN of the Mockery mock contract that Laravel's testing helpers
/// (`mock()`, `partialMock()`, `spy()`) declare as their return type.
const MOCK_INTERFACE_FQN: &str = "Mockery\\MockInterface";

/// Map a core Illuminate contract to the framework's default concrete class.
///
/// Several Laravel contracts (interfaces under `Illuminate\Contracts\*`) are
/// type-hinted throughout application and package code, but the object bound
/// in the container at runtime is a concrete class that uses the `Macroable`
/// trait (and therefore has a `__call` magic method).  Because the contract
/// itself declares no `__call`, member access on a contract-typed value
/// raises a false "method not found" for anything the concrete resolves
/// dynamically (macros, forwarded calls).
///
/// Returning the concrete FQN here lets [`resolve_class_fully_inner`] inject
/// it as a `@mixin` on the contract before virtual member providers run, so
/// the concrete's members (including `__call`) merge into the contract.  This
/// mirrors how the Laravel PHPStan extensions resolve `Illuminate\Contracts\*`
/// interfaces through the booted container, without executing any user code.
///
/// A class that implements the contract does not get them: it is a different
/// implementation, without the concrete's members or `__call`.
///
/// The map is seeded with the bindings triage has surfaced; add entries as
/// more contracts prove to need them.
pub(crate) fn contract_concrete_mixin(fqn: &str) -> Option<&'static str> {
    match fqn {
        "Illuminate\\Contracts\\View\\View" => Some("Illuminate\\View\\View"),
        // `auth()` with no argument returns the `Factory` contract, but the
        // container binds `AuthManager`, whose `@mixin Guard` supplies
        // `user()`, `check()`, `id()`, … via `__call` to the default guard.
        "Illuminate\\Contracts\\Auth\\Factory" => Some("Illuminate\\Auth\\AuthManager"),
        // `Cache::store()` and `Cache::driver()` declare the contract, but the
        // manager builds the concrete, whose `__call` forwards `lock()` and
        // the store's other methods.
        "Illuminate\\Contracts\\Cache\\Repository" => Some("Illuminate\\Cache\\Repository"),
        _ => None,
    }
}

/// Apply all registered Laravel class patches to a fully-resolved class.
///
/// Called from [`resolve_class_fully_inner`] after virtual members have
/// been merged and before the result is cached.  Dispatches to per-class
/// patch functions based on `fqn`.
///
/// This is also applied transitively: when a class uses the
/// `Conditionable` trait, the trait's `when()` / `unless()` methods are
/// merged into the class.  The patch scans the merged method list by
/// name, so it fixes the return type regardless of whether the method
/// was inherited from the trait directly or through a parent class.
pub fn apply_laravel_patches(class: &mut ClassInfo, fqn: &str) {
    if fqn == ELOQUENT_BUILDER_FQN {
        // Builder uses Conditionable, so patch when/unless too.
        patch_conditionable_when_unless(class);
        patch_eloquent_builder_chunk_callbacks(class);
    } else if fqn == CONDITIONABLE_FQN || class_uses_conditionable(class) {
        patch_conditionable_when_unless(class);
    }

    if fqn == STORAGE_FACADE_FQN {
        patch_storage_fake_return_types(class);
    }

    // The testing mock helpers are inherited into every test class from
    // the framework's base `TestCase` (via the `InteractsWithContainer`
    // trait), so they cannot be dispatched by a fixed FQN.  The patch
    // scans the merged method list by name and only rewrites methods
    // whose signature matches the framework helper, so it is a cheap
    // no-op for classes that do not carry them.
    patch_testcase_mock_return_types(class);

    // Collections carry one `HigherOrderCollectionProxy` property per
    // proxyable method.  Tagging them with the method name and the owning
    // collection class is what lets `$users->map->name` resolve later; see
    // `higher_order_proxy.rs`.  Dispatched unconditionally because every
    // `Enumerable` implementation inherits the properties, including
    // application-defined collections.
    super::higher_order_proxy::tag_higher_order_proxy_properties(class, fqn);
}

/// Patch `when()` and `unless()` return types to `$this`.
///
/// The `Conditionable` trait declares these methods with return types
/// like `$this|TWhenReturnType` or the stubbed conditional form
/// `(TWhenReturnType is void|null ? $this : TWhenReturnType)`.  In
/// either case the unresolved method-level template parameter
/// `TWhenReturnType` / `TUnlessReturnType` prevents `is_self_like`
/// from recognizing the return as self-referential, which breaks method
/// chain resolution on Builder and Collection.
///
/// Since we cannot currently bind method-level templates during chain
/// resolution, the pragmatic fix is to treat these methods as returning
/// `$this` unconditionally.  This matches the common case (the callback
/// returns void and the method returns the receiver) and preserves
/// chain continuation.
///
/// The `$callback` and `$default` callbacks are also moved onto value
/// templates of their own (see [`split_conditionable_callback_templates`]).
fn patch_conditionable_when_unless(class: &mut ClassInfo) {
    let this_type = PhpType::this();
    for method in class.methods.make_mut().iter_mut() {
        if method.name != "when" && method.name != "unless" {
            continue;
        }
        let method = Arc::make_mut(method);
        split_conditionable_callback_templates(method);
        let dominated_by_template = match &method.return_type {
            Some(rt) => return_type_has_unresolved_template(rt),
            None => false,
        };
        if dominated_by_template {
            method.return_type = Some(this_type.clone());
        }
    }
}

/// The templates of a `Conditionable` method's value: the one its
/// signature names, the ones this patch gives the `$callback` and
/// `$default` callbacks instead, and whether the main callback runs on a
/// truthy value (`when()`) or a falsy one (`unless()`).
struct ConditionableValueTemplates {
    value: &'static str,
    callback: &'static str,
    default: &'static str,
    truthy: bool,
}

fn conditionable_value_templates(method_name: &str) -> Option<ConditionableValueTemplates> {
    match method_name {
        "when" => Some(ConditionableValueTemplates {
            value: "TWhenParameter",
            callback: "TWhenCallbackParameter",
            default: "TWhenDefaultParameter",
            truthy: true,
        }),
        "unless" => Some(ConditionableValueTemplates {
            value: "TUnlessParameter",
            callback: "TUnlessCallbackParameter",
            default: "TUnlessDefaultParameter",
            truthy: false,
        }),
        _ => None,
    }
}

/// Give `when()` / `unless()`'s `$callback` and `$default` callbacks value
/// templates of their own.
///
/// The callbacks are each called with one half of the value (`when()` calls
/// `$callback` only when the value is truthy and `$default` only when it is
/// falsy), yet the signature names the value's own template for both.
/// Separate templates let [`narrow_conditionable_value_binding`] bind each
/// callback to the half it actually receives while `$value` keeps the whole.
///
/// The new templates are derived from `$value`, not bound by the callbacks,
/// so the callbacks' binding entries for the value template are dropped
/// rather than renamed.  Otherwise each callback would be the only argument
/// binding its template, and the argument check would skip it as circular.
fn split_conditionable_callback_templates(method: &mut crate::types::MethodInfo) {
    let Some(templates) = conditionable_value_templates(&method.name) else {
        return;
    };
    // A method inherited from an already-patched class has been split once.
    if !method
        .template_params()
        .iter()
        .any(|t| t == templates.value)
        || method
            .template_params()
            .iter()
            .any(|t| t == templates.callback || t == templates.default)
    {
        return;
    }
    let renamed = |template: &str| -> std::collections::HashMap<String, PhpType> {
        [(templates.value.to_string(), PhpType::named(atom(template)))].into()
    };
    let to_callback = renamed(templates.callback);
    let to_default = renamed(templates.default);
    for param in method.parameters.make_mut().iter_mut() {
        let renamed = match param.name.as_str() {
            "$callback" => &to_callback,
            "$default" => &to_default,
            _ => continue,
        };
        if let Some(hint) = param.type_hint.as_mut() {
            *hint = hint.substitute(renamed);
        }
    }
    let extras = method.extras_mut();
    extras.template_params.push(atom(templates.callback));
    extras.template_params.push(atom(templates.default));
    extras.template_bindings.retain(|(template, param)| {
        template != templates.value || (param != "$callback" && param != "$default")
    });
}

/// Bind the value templates a `Conditionable::when()` / `unless()` call's
/// callbacks see to the half of the `$value` argument that runs them.
///
/// `when()` only runs its callback when the value is truthy, and `unless()`
/// only when it is falsy.  Binding the callback to the raw argument type
/// would make `->when($nullableString, fn ($q, string $s) => …)` look like
/// it hands the callback a `null` it can never receive.  `$default` gets the
/// opposite half.  `$value`'s own template keeps the argument's whole type.
///
/// A value with no half for one of the callbacks means that callback never
/// runs, so its binding is left at the full value rather than collapsed to
/// nothing.
///
/// `$value` is declared `…|TWhenParameter|null`, so a `?Job` argument binds
/// the template to `Job` alone; `value_arg` gives the argument's own type,
/// whose `null` is the falsy half `unless()` hands its callback.
pub(crate) fn narrow_conditionable_value_binding(
    method: &crate::types::MethodInfo,
    subs: &mut std::collections::HashMap<String, PhpType>,
    value_arg: &dyn Fn() -> Option<PhpType>,
) {
    let Some(templates) = conditionable_value_templates(&method.name) else {
        return;
    };
    if !method
        .template_params()
        .iter()
        .any(|t| t == templates.callback)
    {
        return;
    }
    let Some(mut bound) = subs.get(templates.value).cloned() else {
        return;
    };
    if let Some(arg) = value_arg()
        && arg
            .non_null_type()
            .is_some_and(|non_null| non_null.equivalent(&bound))
    {
        bound = arg;
    }
    let (callback_half, default_half) = if templates.truthy {
        (bound.truthy_type(), bound.falsy_type())
    } else {
        (bound.falsy_type(), bound.truthy_type())
    };
    subs.insert(
        templates.default.to_string(),
        default_half.unwrap_or_else(|| bound.clone()),
    );
    subs.insert(
        templates.callback.to_string(),
        callback_half.unwrap_or(bound),
    );
}

/// Check whether a return type contains an unresolved template parameter
/// that would prevent `is_self_like` from matching.
///
/// Recognizes patterns like:
/// - `$this|TWhenReturnType` (union with an unknown non-self member)
/// - `TWhenReturnType` (bare template parameter)
/// - `static|TWhenReturnType` (union mixing self-like and template)
///
/// A type name is considered a template parameter if it starts with an
/// uppercase `T` followed by another uppercase letter, or if it is not
/// a known keyword / built-in type and is not fully-qualified (no `\`).
fn return_type_has_unresolved_template(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Union(members) => members.iter().any(is_likely_template_param),
        _ => is_likely_template_param(ty),
    }
}

/// Heuristic: does this type look like an unresolved template parameter?
///
/// Template parameters in PHPDoc are typically `TFoo` (uppercase T + more).
/// We also catch any single bare name that is not a PHP keyword, not
/// fully-qualified, and not a self-reference.
fn is_likely_template_param(ty: &PhpType) -> bool {
    let name = match ty.kind() {
        TypeKind::Named(n) => n.as_str(),
        _ => return false,
    };

    // PHP built-in / keyword types (includes self, static, $this, parent).
    if crate::php_type::is_keyword_type(name) {
        return false;
    }

    // FQN references (contain `\`) are concrete classes, not template params.
    if name.contains('\\') {
        return false;
    }

    // Common Conditionable template param names.
    if name == "TWhenReturnType" || name == "TUnlessReturnType" {
        return true;
    }

    // General heuristic: starts with T followed by an uppercase letter.
    if name.len() >= 2 {
        let mut chars = name.chars();
        if let (Some('T'), Some(c)) = (chars.next(), chars.next())
            && c.is_ascii_uppercase()
        {
            return true;
        }
    }

    false
}

/// FQN of the collection `Query\Builder::get()` returns, which the
/// `BuildsQueries` trait names for every builder using it.
const SUPPORT_COLLECTION_FQN: &str = "Illuminate\\Support\\Collection";

/// Type the collection the Eloquent builder's `chunk*()` methods hand
/// their callback as the one its `get()` returns.
///
/// `BuildsQueries::chunk()` calls `$this->…->get()` and passes the result
/// straight to the callback, so the argument is whatever `get()` returns
/// on the class using the trait: a `Support\Collection` of rows on the
/// query builder, the model's collection on the Eloquent builder. The
/// trait can only spell the common supertype, which makes a callback
/// typed with the model's collection look like it demands more than it
/// is given.
fn patch_eloquent_builder_chunk_callbacks(class: &mut ClassInfo) {
    for method in class.methods.make_mut().iter_mut() {
        if !matches!(
            method.name.as_str(),
            "chunk" | "chunkById" | "chunkByIdDesc" | "orderedChunkById"
        ) {
            continue;
        }
        let Some(idx) = method
            .parameters
            .iter()
            .position(|p| p.name.as_str() == "$callback")
        else {
            continue;
        };
        let Some(patched) = method.parameters[idx]
            .type_hint
            .as_ref()
            .and_then(callback_with_eloquent_collection)
        else {
            continue;
        };
        Arc::make_mut(method).parameters.make_mut()[idx].type_hint = Some(patched);
    }
}

/// `callable(Support\Collection<…>, …)` with its first parameter renamed to
/// the Eloquent collection, keeping the generic arguments. `None` when the
/// type is not of that shape.
fn callback_with_eloquent_collection(hint: &PhpType) -> Option<PhpType> {
    let TypeKind::Callable(callable) = hint.kind() else {
        return None;
    };
    let first = callable.params.first()?;
    let TypeKind::Generic(collection) = first.type_hint.kind() else {
        return None;
    };
    if collection.name.trim_start_matches('\\') != SUPPORT_COLLECTION_FQN {
        return None;
    }
    let mut patched = (**callable).clone();
    patched.params[0].type_hint = PhpType::generic(
        crate::types::ELOQUENT_COLLECTION_FQN,
        collection.args.to_vec(),
    );
    Some(TypeKind::Callable(Box::new(patched)).into())
}

/// Correct `Storage::fake()` and `Storage::persistentFake()` return
/// types from the `Filesystem` contract to the concrete
/// `Illuminate\Filesystem\FilesystemAdapter`.
///
/// Both methods declare `@return \Illuminate\Contracts\Filesystem\Filesystem`
/// but their bodies unconditionally build a `FilesystemAdapter` via
/// `createLocalDriver()`.  Assertion helpers like `assertExists()` and
/// `assertMissing()` live only on the concrete adapter, so the idiomatic
/// `$disk = Storage::fake(); $disk->assertExists(...)` pattern needs the
/// precise return type to resolve.  This is a declared-type correction
/// (the runtime type is always the adapter), not container-binding
/// resolution.
fn patch_storage_fake_return_types(class: &mut ClassInfo) {
    let adapter = PhpType::named(atom(FILESYSTEM_ADAPTER_FQN));
    for method in class.methods.make_mut().iter_mut() {
        if method.name != "fake" && method.name != "persistentFake" {
            continue;
        }
        // Only correct the honestly-declared contract return.  Leave a
        // hand-written override with a different type untouched.
        let returns_contract = method
            .return_type
            .as_ref()
            .and_then(|rt| rt.class_name())
            .is_some_and(|n| n.trim_start_matches('\\') == FILESYSTEM_CONTRACT_FQN);
        if returns_contract {
            Arc::make_mut(method).return_type = Some(adapter.clone());
        }
    }
}

/// Make Laravel's testing `mock()` / `partialMock()` / `spy()` helpers
/// generic so they resolve to the intersection of the mocked class and
/// `Mockery\MockInterface`.
///
/// The framework declares all three on the `InteractsWithContainer`
/// trait as `@return \Mockery\MockInterface`, so the concrete class
/// passed as the first argument is lost.  A mock of `Foo` really behaves
/// as `Foo&MockInterface`: it satisfies parameters and array element
/// types declared as `Foo`, and it still exposes the mock-expectation
/// API (`shouldReceive()`, `allows()`, …).  Without the intersection,
/// `$this->mock(Foo::class)` degrades to a bare `MockInterface`, which
/// produces false-positive argument-type mismatches and breaks member
/// resolution on the mocked class.
///
/// The patch rewrites the signature to the generic form the Laravel PHPStan
/// extensions stub it with:
/// ```text
/// @template TMock of object
/// @param class-string<TMock>|TMock $abstract
/// @return \Mockery\MockInterface&TMock
/// ```
/// Binding `TMock` from the `$abstract` argument (a `::class` constant or
/// an instance) lets the shared generic-substitution pipeline produce the
/// intersection, exactly as it already does for `Mockery::mock()`.
///
/// It only rewrites methods whose declared return type is the bare
/// `Mockery\MockInterface` contract, leaving any hand-written override
/// with a richer type untouched.
fn patch_testcase_mock_return_types(class: &mut ClassInfo) {
    use crate::atom::atom;

    const MOCK_METHODS: &[&str] = &["mock", "partialMock", "spy"];
    const TEMPLATE: &str = "TMock";

    let abstract_hint = PhpType::parse("class-string<TMock>|TMock");
    let mock_return = PhpType::intersection(vec![
        PhpType::named(atom(MOCK_INTERFACE_FQN)),
        PhpType::named(atom(TEMPLATE)),
    ]);

    for method in class.methods.make_mut().iter_mut() {
        if !MOCK_METHODS.contains(&method.name.as_str()) {
            continue;
        }
        // Only rewrite a real declared helper (the framework's trait
        // method).  A `@method mock(...)` tag on an unrelated class is a
        // virtual member and keeps whatever return type the author
        // wrote.
        if method.is_virtual {
            continue;
        }
        // Only rewrite the honestly-declared bare-contract form.  A
        // hand-written override that already carries the mocked class is
        // left untouched.
        let returns_bare_mock = method
            .return_type
            .as_ref()
            .and_then(|rt| rt.class_name())
            .is_some_and(|n| {
                let n = n.trim_start_matches('\\');
                n == MOCK_INTERFACE_FQN || n == "Mockery\\LegacyMockInterface"
            });
        if !returns_bare_mock {
            continue;
        }
        // Locate the class/instance parameter that names the mock target.
        let abstract_name = match method.parameters.first() {
            Some(param) => param.name,
            None => continue,
        };

        let method = Arc::make_mut(method);
        for param in method.parameters.make_mut().iter_mut() {
            if param.name == abstract_name {
                param.type_hint = Some(abstract_hint.clone());
                param.native_type_hint = None;
                break;
            }
        }
        let extras = method.extras_mut();
        extras.template_params = vec![atom(TEMPLATE)];
        extras.template_param_bounds = Default::default();
        extras.template_bindings = vec![(atom(TEMPLATE), abstract_name)];
        method.return_type = Some(mock_return.clone());
    }
}

/// Check whether a class uses the `Conditionable` trait (directly or
/// through its trait list / parent chain markers).
///
/// We check `used_traits` for both the FQN and the short name since
/// trait usage may be recorded in either form depending on how the
/// source was parsed.
fn class_uses_conditionable(class: &ClassInfo) -> bool {
    class
        .used_traits
        .iter()
        .any(|t| t == CONDITIONABLE_FQN || t == "Conditionable" || t.ends_with("\\Conditionable"))
}

#[cfg(test)]
#[path = "patches_tests.rs"]
mod tests;
