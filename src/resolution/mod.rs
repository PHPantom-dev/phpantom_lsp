//! Cross-file class, function, and constant resolution.
//!
//! This module contains the heavyweight name-resolution logic that every
//! feature shares: completion, hover, go-to-definition, diagnostics, and
//! the type engine.
//!
//! # Resolution pipeline
//!
//! Each of the three lookups first asks the stub paths (`[stubs]` in
//! `.phpantom.toml` and the editor's stub directory): a name one of them
//! declares means that declaration, whatever else declares it.
//!
//! ## Class resolution ([`Backend::find_or_load_class`](crate::Backend::find_or_load_class))
//!
//! - **Phase 0, already-parsed files** — O(1) FQN lookup in the parsed
//!   classes
//! - **Phase 0.5, built-in names** — a global-namespace name the embedded
//!   stubs know resolves to the stub, ahead of any polyfill in vendor
//! - **Phase 1, class index** — direct FQN → URI lookup (covers non-PSR-4
//!   classes and Composer classmap entries)
//! - **Phase 2, PSR-4 resolution** — convert namespace to file path and
//!   parse
//! - **Phase 3, embedded stubs** — built-in PHP classes/interfaces bundled
//!   in the binary (e.g. `UnitEnum`, `BackedEnum`, `Iterator`)
//!
//! ## Function resolution ([`Backend::find_or_load_function`](crate::Backend::find_or_load_function))
//!
//! - **Phase 1, `global_functions`** — user code + already-cached stubs
//! - **Phase 1.5, autoload function index** — parse the file the
//!   byte-level scan found the function in
//! - **Phase 1.75, autoload files** — parse the remaining autoload files,
//!   for functions declared inside a `function_exists()` guard
//! - **Phase 2, embedded stubs** — built-in PHP functions from
//!   phpstorm-stubs
//!
//! ## Constant resolution ([`Backend::lookup_global_constant`](crate::Backend::lookup_global_constant))
//!
//!   The same sources as functions: parsed defines, the autoload constant
//!   index, the remaining autoload files, then the embedded stubs.  Each
//!   candidate name is looked for in the first two before the next, in the
//!   order PHP tries them, so a namespace's own constant wins over a global
//!   one; the remaining autoload files are parsed only when none turned
//!   up.  The first three are [`Backend::find_or_load_define`](crate::Backend::find_or_load_define),
//!   which go-to-definition shares.
//!
//! ## Name resolution ([`Backend::class_loader_with`](crate::Backend::class_loader_with), [`Backend::resolve_function_name`](crate::Backend::resolve_function_name))
//!
//!   These take a raw name as it appears in source code and resolve it to
//!   a concrete `ClassInfo` or `FunctionInfo` using the file's `use`
//!   statement mappings and namespace context.  They handle:
//!
//!   - Fully-qualified names (`\PDO`, `\Couchbase\Cluster`)
//!   - Unqualified names resolved via the import table or current namespace
//!   - Qualified names with alias expansion and namespace prefixing
//!
//!   A name the engine already resolved goes through
//!   [`Backend::resolved_class_loader_with`](crate::Backend::resolved_class_loader_with) instead.
//!
//! The work is split by job:
//!
//! - [`classes`]: [`Backend::find_or_load_class`](crate::Backend::find_or_load_class) and linking a loaded
//!   class.
//! - [`lazy_parse`]: parsing a file, stub, or phar entry on first lookup.
//! - [`inflight`]: making concurrent parses of one file wait for the
//!   first.
//! - [`functions`]: [`Backend::find_or_load_function`](crate::Backend::find_or_load_function) and name lookups
//!   against the index.
//! - [`constants`]: the constant counterpart,
//!   [`Backend::lookup_global_constant`](crate::Backend::lookup_global_constant).
//! - [`loaders`]: the loader closures handed to the type engine.
//! - [`external_stubs`]: loading what the stub paths declare.
//! - [`class_overrides`]: laying an override stub over the class it
//!   corrects, and the override stubs PHPantom ships.
//! - [`global_variables`]: the type `@global` tags give a global variable.
//! - [`project_scope`]: which Composer project's dependencies a lookup
//!   sees, in a workspace of several.

mod class_overrides;
mod classes;
mod constants;
mod external_stubs;
mod functions;
mod global_variables;
mod include_paths;
mod inflight;
mod lazy_parse;
mod loaders;
pub(crate) mod project_scope;

pub(crate) use class_overrides::ClassOverrides;
pub(crate) use classes::{
    ClassLoadHooks, anonymous_class_uri, framework_aliases_of, needs_linking,
};
pub(crate) use constants::{DefineSearch, environment_constant_type};
pub(crate) use include_paths::include_sites;
pub(crate) use inflight::ParseInflight;
pub(crate) use loaders::FileLoaders;
pub(crate) use project_scope::{ProjectScope, ProjectScopes};

#[cfg(test)]
mod project_scope_tests;
#[cfg(test)]
mod stub_patch_consistency_tests;
#[cfg(test)]
mod tests;
