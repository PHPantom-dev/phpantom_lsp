//! Fast byte-level PHP symbol scanners for early-stage file discovery.
//!
//! This module provides two single-pass state machines that extract
//! symbol names from PHP source without a full AST parse:
//!
//! - **PSR-4 scanner** ([`find_classes`]) — extracts fully-qualified
//!   class, interface, trait, and enum names.  Used by the PSR-4
//!   directory walker to build a classmap when Composer's
//!   `autoload_classmap.php` is missing or incomplete.
//!
//! - **Full-scan** ([`find_symbols`]) — extracts classes *plus*
//!   standalone function names, `define()` constants, and top-level
//!   `const` declarations.  Used for non-Composer projects (no
//!   `composer.json`) and for Composer autoload files
//!   (`autoload_files.php` and their `require_once` chains) to
//!   populate name-to-path indices without a full AST parse.
//!
//! These scanners serve three indexing scenarios:
//!
//! 1. **Optimized Composer** — the Composer classmap is parsed
//!    directly (not by this module).  Functions and constants from
//!    `autoload_files.php` are discovered by the full-scan during
//!    initialization, populating `autoload_function_index`,
//!    `autoload_constant_index`, and `fqn_uri_index`.  Lazy
//!    `update_ast` on first access provides complete details.
//!
//! 2. **Composer self-scan** — the PSR-4 scanner builds a classmap
//!    from `composer.json`'s autoload directories.  Functions and
//!    constants from `autoload_files.php` are discovered by the
//!    full-scan, same as scenario 1.
//!
//! 3. **No Composer** — the full-scan walks all workspace files,
//!    populating the classmap, `autoload_function_index`, and
//!    `autoload_constant_index` in one pass.  Lazy `update_ast`
//!    on first access provides complete `FunctionInfo`/`DefineInfo`.
//!
//! The implementation is modelled after Composer's `PhpFileParser` /
//! `PhpFileCleaner` pipeline and Libretto's `FastScanner`.  Both
//! scanners handle:
//!
//! - `class`, `interface`, `trait`, and `enum` declarations
//! - `namespace` declarations (including braced and semicolon forms)
//! - Single-quoted and double-quoted strings (with escape handling)
//! - Heredoc and nowdoc literals
//! - Line comments (`//`, `#`) and block comments (`/* ... */`)
//! - PHP attributes (`#[...]`) — not confused with `#` comments
//! - Property/nullsafe access like `$node->class` (not treated as a
//!   class declaration)
//! - `SomeClass::class` constant access (not treated as a declaration)
//!
//! The full-scan additionally handles:
//!
//! - `function` declarations (top-level only, not methods or closures)
//! - `define('NAME', ...)` calls (constant name from first string arg)
//! - `const NAME = ...` at top level (not class constants)
//!
//! # Performance
//!
//! Both scanners use `memchr` for SIMD-accelerated keyword
//! pre-screening.  Files that contain none of the relevant keywords
//! are rejected in a single fast pass without entering the state
//! machine.
//!
//! # Module layout
//!
//! - [`lexer`] — the SIMD byte-lexer fast path ([`find_classes`],
//!   [`find_symbols`], and the state-machine helpers they share).
//! - [`discovery`] — PSR-4, workspace and include-path discovery, and
//!   the parallel batch scanning built on top of the lexer.
//! - [`drupal`] — the Drupal web-root scan.
//! - [`vendor`] — the packages `installed.json` lists, and the autoload
//!   sources each one declares.
//! - [`walk`] — the `.gitignore`-aware directory walks.
//! - [`filters`] — the compiled `[indexing]` filters every walk applies.

use std::collections::HashMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use memmap2::Mmap;

mod discovery;
mod drupal;
mod filters;
mod lexer;
mod vendor;
mod walk;

pub(crate) use discovery::{
    collect_include_files, is_phpstorm_stubs_checkout, scan_class_aliases, scan_roots_full,
    scan_stub_paths,
};
pub use discovery::{
    scan_directories, scan_include_paths, scan_psr4_directories, scan_psr4_directories_with_skip,
    scan_workspace_fallback, scan_workspace_fallback_full,
};
pub(crate) use drupal::DRUPAL_PHP_EXTENSIONS;
pub use drupal::{DrupalDeclarationFiles, scan_drupal_directories};
pub use filters::{
    DiagnosticExcludes, FollowedLinks, IndexFilters, LinkClaims, workspace_walk_builder,
};
pub use lexer::{find_class_aliases, find_class_headers, find_classes, find_symbols};
pub(crate) use vendor::vendor_package_roots;
pub use vendor::{scan_vendor_packages, scan_vendor_packages_with_skip};
pub(crate) use walk::{
    collect_php_files_gitignore, collect_workspace_files_gitignore,
    collect_workspace_index_files_gitignore,
};

// ─── File reading ────────────────────────────────────────────────────────────

/// Bytes of a file made available to the byte-level scanners.
///
/// [`read_for_scan`] prefers a memory-mapped view so the OS page cache
/// is shared without copying the file into the heap, falling back to a
/// heap read when mapping is not possible (empty files cannot be mapped,
/// and some filesystems do not support it).
pub(crate) enum FileBytes {
    /// A read-only memory map of the file's pages.
    Mapped(Mmap),
    /// A heap copy of the file's contents (mapping fallback).
    Owned(Vec<u8>),
}

impl Deref for FileBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            FileBytes::Mapped(map) => map,
            FileBytes::Owned(bytes) => bytes,
        }
    }
}

/// Read a file's bytes for scanning, preferring a memory-mapped view.
///
/// The scanners read the returned bytes synchronously and drop them
/// before returning, so the map never outlives the scan.
pub(crate) fn read_for_scan(path: &Path) -> std::io::Result<FileBytes> {
    use std::io::Read;

    let file = std::fs::File::open(path)?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len >= MMAP_MIN_BYTES {
        // SAFETY: The map is read synchronously and dropped before this
        // scan returns. A concurrent truncation could raise SIGBUS, but
        // index scanning does not run while the user is deleting files; the
        // heap-read fallback covers filesystems that reject mapping.
        if let Ok(map) = unsafe { Mmap::map(&file) } {
            return Ok(FileBytes::Mapped(map));
        }
    }
    let mut buf = Vec::with_capacity(len as usize);
    (&file).read_to_end(&mut buf)?;
    Ok(FileBytes::Owned(buf))
}

/// Below this size a file is copied to the heap instead of mapped.
const MMAP_MIN_BYTES: u64 = 256 * 1024;

// ─── Data structures ────────────────────────────────────────────────────────

/// All symbols discovered in a single PHP file by [`find_symbols`].
///
/// Contains fully-qualified names for classes, standalone functions,
/// and constants (`define()` and top-level `const`).
#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    /// Fully-qualified class, interface, trait, and enum names.
    pub classes: Vec<String>,
    /// Fully-qualified standalone function names.
    pub functions: Vec<String>,
    /// Constant names from `define('NAME', ...)` and top-level `const NAME`.
    pub constants: Vec<String>,
    /// Fully-qualified names `class_alias()` calls outside every function
    /// and class body give a class.  Filled by [`find_symbols`], not by
    /// [`find_classes`] (see [`find_class_aliases`]).
    pub class_aliases: Vec<String>,
    /// The global variables the file documents with an `@global` tag,
    /// with their `$`.  Filled by [`find_symbols_and_global_tags`], not by
    /// [`find_symbols`].
    pub globals: Vec<String>,
    /// Each class-like with the parents it names.  Filled by
    /// [`find_class_headers`] only.
    pub headers: Vec<ClassHeader>,
    /// The method names declared.  Filled by [`find_class_headers`] only.
    pub methods: Vec<String>,
}

/// What [`find_class_headers`] reads from a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileHeaders {
    /// Each class-like the file declares, with the parents it names.
    pub classes: Vec<ClassHeader>,
    /// The names of the methods the file declares, in code or by an
    /// `@method` tag, and the names its Eloquent scopes are called by.
    pub methods: Vec<String>,
}

/// A class-like declaration and the classes and interfaces it `extends`
/// and `implements`, as fully-qualified names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassHeader {
    pub fqn: String,
    pub parents: Vec<String>,
}

/// Combined workspace scan results for classes, functions, and constants.
///
/// Returned by [`scan_workspace_fallback_full`] and consumed during
/// server initialization to populate the classmap and autoload indices.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceScanResult {
    /// FQN → file path for classes, interfaces, traits, and enums.
    pub classmap: HashMap<String, PathBuf>,
    /// FQN → completion origin tier for classes, interfaces, traits, and
    /// enums. Populated from the package a file was collected under, so
    /// no second pass over the classmap is needed to classify origins.
    pub(crate) class_origins: HashMap<String, crate::ClassCompletionOrigin>,
    /// Other files found declaring a class `classmap` already places
    /// elsewhere, which a lookup falls back to when the declaration it
    /// resolved to turns out to sit behind a guard.
    pub(crate) class_alternates: Vec<(String, PathBuf)>,
    /// FQN → file path for standalone functions.
    pub function_index: HashMap<String, PathBuf>,
    /// FQN → completion origin tier for standalone functions.
    pub(crate) function_origins: HashMap<String, crate::ClassCompletionOrigin>,
    /// Constant name → file path for `define()` and top-level `const`.
    pub constant_index: HashMap<String, PathBuf>,
    /// Constant name → completion origin tier.
    pub(crate) constant_origins: HashMap<String, crate::ClassCompletionOrigin>,
    /// Alias FQN → the file whose `class_alias()` call declares it.
    pub(crate) class_aliases: HashMap<String, PathBuf>,
    /// Vendor package roots discovered while parsing `installed.json`
    /// during this scan (path, origin, package name), sorted
    /// longest-path-first for prefix-match origin lookups. Empty for
    /// scans that never touch a vendor tree.
    pub(crate) package_roots: Vec<(PathBuf, crate::ClassCompletionOrigin, String)>,
    /// Each scanned file that documents a global variable with an
    /// `@global` tag, with the names it documents, in scan order.
    pub(crate) globals: Vec<(PathBuf, Vec<String>)>,
}

impl WorkspaceScanResult {
    /// A result holding only `classmap`, with no origins.
    pub(crate) fn from_classmap(classmap: HashMap<String, PathBuf>) -> Self {
        Self {
            classmap,
            ..Default::default()
        }
    }

    /// The symbols one scanned file declares, all at `path`, with no
    /// origins.
    pub(crate) fn from_file(scan: ScanResult, path: &Path) -> Self {
        let at_path = |names: Vec<String>| {
            names
                .into_iter()
                .map(|name| (name, path.to_path_buf()))
                .collect()
        };
        let globals = if scan.globals.is_empty() {
            Vec::new()
        } else {
            vec![(path.to_path_buf(), scan.globals)]
        };
        Self {
            classmap: at_path(scan.classes),
            function_index: at_path(scan.functions),
            constant_index: at_path(scan.constants),
            class_aliases: at_path(scan.class_aliases),
            globals,
            ..Default::default()
        }
    }

    /// Fold `other`'s classes, functions and constants into `self`,
    /// keeping `self`'s entry when both define the same name, unless
    /// `other`'s function file [outranks](crate::wordpress::function_file_outranks)
    /// `self`'s, and add its `@global` tags.  A class file that loses is
    /// kept among the [`class_alternates`](Self::class_alternates).
    ///
    /// Origins ride alongside the winning path: one is only recorded for
    /// an entry of `other` that actually wins, so a symbol's recorded
    /// origin always matches the file it resolves to. `other`'s
    /// `package_roots` are dropped.
    pub(crate) fn absorb_missing(&mut self, other: WorkspaceScanResult) {
        fn absorb(
            into: &mut HashMap<String, PathBuf>,
            into_origins: &mut HashMap<String, crate::ClassCompletionOrigin>,
            from: HashMap<String, PathBuf>,
            from_origins: &HashMap<String, crate::ClassCompletionOrigin>,
            outranks: impl Fn(&Path, &Path) -> bool,
        ) {
            use std::collections::hash_map::Entry;
            for (name, path) in from {
                match into.entry(name) {
                    Entry::Vacant(e) => {
                        if let Some(&origin) = from_origins.get(e.key()) {
                            into_origins.insert(e.key().clone(), origin);
                        }
                        e.insert(path);
                    }
                    Entry::Occupied(mut e) => {
                        if outranks(&path, e.get()) {
                            match from_origins.get(e.key()) {
                                Some(&origin) => into_origins.insert(e.key().clone(), origin),
                                None => into_origins.remove(e.key()),
                            };
                            e.insert(path);
                        }
                    }
                }
            }
        }
        let never = |_: &Path, _: &Path| false;
        self.class_alternates.extend(other.class_alternates);
        for (name, path) in &other.classmap {
            if self.classmap.get(name).is_some_and(|kept| kept != path) {
                self.class_alternates.push((name.clone(), path.clone()));
            }
        }
        absorb(
            &mut self.classmap,
            &mut self.class_origins,
            other.classmap,
            &other.class_origins,
            never,
        );
        absorb(
            &mut self.function_index,
            &mut self.function_origins,
            other.function_index,
            &other.function_origins,
            crate::wordpress::function_file_outranks,
        );
        absorb(
            &mut self.constant_index,
            &mut self.constant_origins,
            other.constant_index,
            &other.constant_origins,
            never,
        );
        for (alias, path) in other.class_aliases {
            self.class_aliases.entry(alias).or_insert(path);
        }
        self.globals.extend(other.globals);
    }
}

// ─── Public API ─────────────────────────────────────────────────────────────

/// Scan a single PHP file and return the fully-qualified class names it
/// defines.
///
/// Returns an empty `Vec` when the file cannot be read, is empty, or
/// contains no class-like declarations.
pub fn scan_file(path: &Path) -> Vec<String> {
    let Ok(content) = read_for_scan(path) else {
        return Vec::new();
    };
    if content.is_empty() {
        return Vec::new();
    }
    find_classes(&content)
}

/// Scan already-loaded file content and return the fully-qualified class
/// names it defines.
///
/// This avoids a redundant `fs::read` when the caller already has the
/// bytes in memory (e.g. from a parallel batch read).
pub fn scan_content(content: &[u8]) -> Vec<String> {
    if content.is_empty() {
        return Vec::new();
    }
    find_classes(content)
}

/// Scan a single PHP file and return all discovered symbols (classes,
/// functions, and constants).
///
/// Returns an empty [`ScanResult`] when the file cannot be read or is
/// empty.
pub fn scan_file_full(path: &Path) -> ScanResult {
    let Ok(content) = read_for_scan(path) else {
        return ScanResult::default();
    };
    if content.is_empty() {
        return ScanResult::default();
    }
    find_symbols_and_global_tags(&content)
}

/// [`find_symbols`], with the global variables the source documents with
/// an `@global` tag in [`ScanResult::globals`].
///
/// Only the names are read here. A tag's type is written against its
/// file's imports, which only a parse of the file knows.
pub(crate) fn find_symbols_and_global_tags(content: &[u8]) -> ScanResult {
    let mut scan = find_symbols(content);
    scan.globals = find_global_tags(content);
    scan
}

/// The global variables the file at `path` documents with an `@global`
/// tag, empty when it cannot be read.
pub(crate) fn scan_global_tags(path: &Path) -> Vec<String> {
    read_for_scan(path)
        .map(|content| find_global_tags(&content))
        .unwrap_or_default()
}

/// The global variables `content` documents with an `@global` tag, each
/// once, with its `$`.
fn find_global_tags(content: &[u8]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if memchr::memmem::find(content, b"@global").is_none() {
        return names;
    }
    let content = String::from_utf8_lossy(content);
    for (_, doc) in crate::docblock::docblocks_with_global_tags(&content) {
        for (name, _) in crate::docblock::extract_global_tags(doc) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}
