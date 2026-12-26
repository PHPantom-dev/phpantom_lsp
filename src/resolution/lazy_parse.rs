//! Parsing a file, stub, or phar entry the first time a lookup needs one
//! of its classes, and caching what it declares.

use std::path::Path;
use std::sync::Arc;

use crate::Backend;
use crate::indexing::batch_reads::ReadAt;
use crate::types::{ClassInfo, PhpVersion};
use crate::util::short_name;

use super::inflight::InflightGuard;

/// What a lookup parses to learn what the file at a path declares.
enum LookupSource {
    /// Nothing: the editor has the file open, and the parse of its buffer
    /// is published under this URI.
    Published(String),
    /// The buffer of an open file no parse has published yet, and the URI
    /// it is open under.
    Buffer(String, Arc<String>),
    /// The closed file on disk, whose URI is this.
    Disk(String),
}

impl Backend {
    /// Where a lookup reads the file at `path`.
    ///
    /// Every lazy parse asks this first.  What an open file declares is
    /// what its buffer says, published by the parse each edit makes.  A
    /// lookup that parsed the file on disk instead would publish over it,
    /// and a class renamed in the editor would be unknown under its new
    /// name until the next edit.
    fn lookup_source(&self, path: &Path) -> LookupSource {
        match self.open_file_at_path(path) {
            Some((uri, _)) if self.parsed_uris.read().contains(&uri) => {
                LookupSource::Published(uri)
            }
            Some((uri, buffer)) => LookupSource::Buffer(uri, buffer),
            None => LookupSource::Disk(crate::util::path_to_uri(path)),
        }
    }

    /// Parse the file at `path` in full, for the functions and constants a
    /// [`parse_and_cache_file`](Self::parse_and_cache_file) leaves out,
    /// unless it is open and its buffer has been (see
    /// [`lookup_source`](Self::lookup_source)).
    ///
    /// Returns the URI what it declares is published under, or `None` when
    /// the file cannot be read.
    pub(crate) fn update_ast_from_path(&self, path: &Path) -> Option<String> {
        let _batch = self.batch_reads.begin();
        loop {
            let read_at = self.batch_reads.now();
            let (uri, content) = match self.lookup_source(path) {
                LookupSource::Published(uri) => return Some(uri),
                LookupSource::Buffer(uri, buffer) => (uri, buffer),
                LookupSource::Disk(uri) => (uri, Arc::new(crate::util::read_php_source(path)?)),
            };
            if self.update_ast_if_current(&uri, content, read_at) {
                return Some(uri);
            }
        }
    }

    /// Publish the parse of `content`, which a lookup read at `read_at`,
    /// unless the file has changed on disk or was closed since.
    ///
    /// Whoever reports such a change withdraws what the file declared, and
    /// a parse published after that would stay until the next change.
    fn update_ast_if_current(&self, uri: &str, content: Arc<String>, read_at: ReadAt) -> bool {
        let publishing = self.batch_reads.publish();
        let current = publishing.is_current(read_at, uri);
        if current {
            self.update_ast_to_buffer(uri, content);
        }
        current
    }

    /// [`update_ast`](Self::update_ast) with what a lookup read, and again
    /// with the buffer when the file was opened or edited meanwhile.
    ///
    /// The parse of that edit may have been published first and replaced by
    /// this one.  The file's parse lock would order the two, but a lookup
    /// can run while another file's is held.
    fn update_ast_to_buffer(&self, uri: &str, mut content: Arc<String>) {
        loop {
            self.update_ast(uri, &content);
            let buffer = self.open_files.read().get(uri).cloned();
            match buffer {
                Some(buffer) if buffer != content => content = buffer,
                _ => return,
            }
        }
    }

    /// Try to load a class from the embedded stub index only.
    ///
    /// This is the in-memory-only counterpart of [`find_or_load_class`].
    /// It checks the `uri_classes_index` first (O(1) via the FQN index), and if
    /// the class hasn't been parsed yet, looks it up in the in-memory
    /// `stub_index`.  When found there, it parses and caches the stub
    /// under a `phpantom-stub://` URI so subsequent lookups are free.
    ///
    /// **No disk I/O is performed** beyond reading a stub path that
    /// declares the name.  Classes that live on disk (class index, PSR-4,
    /// vendor) are not resolved — callers that need those should use
    /// [`find_or_load_class`] instead.
    pub(crate) fn load_stub_class(&self, class_name: &str) -> Option<Arc<ClassInfo>> {
        // A stub path's declaration of a built-in replaces the embedded
        // one wherever the embedded one would have been read.
        if let Some(cls) = self.load_external_stub_class(class_name) {
            return Some(cls);
        }

        // Fast path: already parsed and cached.
        if let Some(cls) = self.find_class_in_uri_classes_index(class_name) {
            return Some(cls);
        }
        self.load_embedded_stub_class(class_name)
    }

    /// The class `class_name` names in the embedded stubs, whatever else
    /// declares it.
    pub(super) fn load_embedded_stub_class(&self, class_name: &str) -> Option<Arc<ClassInfo>> {
        let last_segment = short_name(class_name);
        // Look up in the in-memory stub index: a namespaced name (e.g.
        // "BcMath\\Number") by its FQN, a global one (e.g. "PDO") by its
        // short name, so `Demo\PDO` never matches the global `PDO` stub.
        // The stub URI is keyed by the index's spelling so that
        // differently-cased lookups share one cache entry, and the guard
        // is released before the parse instead of being held across it.
        let key = if class_name.contains('\\') {
            class_name
        } else {
            last_segment
        };
        let (stub_uri, content) = {
            let stub_idx = self.stub_index.read();
            let (canonical_name, &content) = stub_idx.get_key_value(key)?;
            (
                format!("{}{}", crate::stubs::STUB_URI_PREFIX, canonical_name),
                content,
            )
        };

        // Parsed already when a stub path's declaration holds the name.
        let classes = match self.shared_classes_for_uri(&stub_uri) {
            Some(classes) => classes,
            None => self.parse_and_cache_stub(content, &stub_uri, Some(self.php_version()))?,
        };
        classes
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(last_segment))
            .map(Arc::clone)
    }

    /// Parse the file a `fqn_uri_index` URI names, cache the results, and
    /// return the extracted classes.
    ///
    /// Besides `file://` URIs this accepts the `phar://` URIs that
    /// [`scan_phar_archive`](crate::Backend::scan_phar_archive) registers
    /// and that a parse of a phar entry caches its classes under, reading
    /// the entry out of [`phar_archives`](crate::Backend::phar_archives).
    pub(crate) fn parse_and_cache_uri(&self, uri: &str) -> Option<Vec<Arc<ClassInfo>>> {
        if uri.starts_with("phar://") {
            return self.parse_and_cache_phar_entry(uri);
        }
        let file_path = crate::util::uri_to_path(uri)?;
        self.parse_and_cache_file(&file_path)
    }

    /// Parse the phar entry at `uri` (see [`crate::util::phar_entry_uri`]).
    fn parse_and_cache_phar_entry(&self, uri: &str) -> Option<Vec<Arc<ClassInfo>>> {
        // Deduplicate concurrent parses of the same phar entry.
        if !self.parse_inflight.try_claim(uri) {
            return self.wait_for_cached_result(uri);
        }
        // Remove the inflight entry even if the work below unwinds.
        let _guard = InflightGuard {
            inflight: &self.parse_inflight,
            uri: uri.to_owned(),
        };
        // Read the entry before parsing so the archive map is not locked
        // for the duration of a parse.
        let bytes = {
            let entry = uri.strip_prefix("phar://")?;
            let archives = self.phar_archives.read();
            archives.iter().find_map(|(phar_path, archive)| {
                let internal_path = entry.strip_prefix(phar_path.to_str()?)?.strip_prefix('/')?;
                archive.read_file(internal_path)
            })?
        };
        let content = std::str::from_utf8(&bytes).ok()?;
        self.parse_and_cache_content(content, uri)
    }

    /// Parse the file at `path`, whose URI is `uri`, unless it has been,
    /// so that its [`file_context`](Self::file_context) holds its classes.
    /// The namespaces and imports a lazy parse does not keep come from
    /// [`file_context_in`](Self::file_context_in).
    pub(crate) fn ensure_parsed(&self, path: &Path, uri: &str) {
        if !self.parsed_uris.read().contains(uri) {
            self.parse_and_cache_file(path);
        }
    }

    /// Parse the PHP file at `file_path`, cache the results, and return the
    /// extracted classes.  An open file whose buffer has been parsed gives
    /// the classes that parse published (see
    /// [`lookup_source`](Self::lookup_source)).
    ///
    /// Convenience wrapper around [`parse_and_cache_content`] that reads
    /// the file and derives a URI from the path.  Used by
    /// [`find_or_load_class`] (Phases 1 and 2) and by the
    /// go-to-implementation scanner.
    pub(crate) fn parse_and_cache_file(&self, file_path: &Path) -> Option<Vec<Arc<ClassInfo>>> {
        let (uri, buffer) = match self.lookup_source(file_path) {
            LookupSource::Published(uri) => {
                return Some(self.symbols.classes_declared_by(&uri));
            }
            LookupSource::Buffer(uri, buffer) => (uri, Some(buffer)),
            LookupSource::Disk(uri) => (uri, None),
        };

        // Deduplicate concurrent parses of the same file.
        if !self.parse_inflight.try_claim(&uri) {
            return self.wait_for_cached_result(&uri);
        }
        // Remove the inflight entry even if the work below unwinds.
        let _guard = InflightGuard {
            inflight: &self.parse_inflight,
            uri: uri.clone(),
        };
        // A stub path is as likely as the embedded stubs to be
        // phpstorm-stubs, whose declarations are filtered by PHP version.
        let php_version = self.is_external_stub_uri(&uri).then(|| self.php_version());
        let content = match buffer {
            Some(buffer) => buffer,
            None => Arc::new(crate::util::read_php_source(file_path)?),
        };
        self.parse_and_cache_to_buffer(&uri, content, php_version)
    }

    /// Parse and cache the `content` a class lookup read, and again with the
    /// buffer when the file was opened or edited meanwhile.
    ///
    /// As in [`update_ast_to_buffer`](Self::update_ast_to_buffer), the parse
    /// of that edit may have been published first.  A change on disk needs
    /// no such check: whoever reports it waits for this lookup's claim on
    /// the file before withdrawing what it declared.
    fn parse_and_cache_to_buffer(
        &self,
        uri: &str,
        mut content: Arc<String>,
        php_version: Option<PhpVersion>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        let mut replaced = Vec::new();
        loop {
            let classes =
                self.parse_and_cache_content_replacing(&content, uri, php_version, &replaced)?;
            let buffer = self.open_files.read().get(uri).cloned();
            match buffer {
                Some(buffer) if buffer != content => content = buffer,
                _ => return Some(classes),
            }
            replaced.extend(classes);
        }
    }

    /// Parse an embedded stub under its `phpantom-stub://` URI, sharing
    /// the work with any thread that is already parsing the same stub.
    ///
    /// Stubs bypass [`parse_and_cache_file`] (they have no on-disk path),
    /// so they need their own claim on `parse_inflight`.  Without one, two
    /// workers that both miss the same stub parse it twice, and whichever
    /// finishes second sees the URI already in `parsed_uris` and takes the
    /// re-parse branch: it evicts every resolved class that depends on the
    /// stub's classes, discarding work the other workers had already
    /// finished.  Which dependants survived then came down to thread
    /// timing, and the discarded ones were re-resolved later against a
    /// different cache state, so the same file could report different
    /// diagnostics from one run to the next.
    pub(super) fn parse_and_cache_stub(
        &self,
        content: &'static str,
        uri: &str,
        php_version: Option<PhpVersion>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        if !self.parse_inflight.try_claim(uri) {
            return self.wait_for_cached_result(uri);
        }
        let _guard = InflightGuard {
            inflight: &self.parse_inflight,
            uri: uri.to_owned(),
        };
        self.parse_and_cache_content_versioned(content, uri, php_version)
    }

    /// Block until another thread finishes parsing a file, then return
    /// the cached result from `uri_classes_index`.
    ///
    /// The wait must not give up while the parse is still running:
    /// returning early makes the caller conclude the class does not
    /// exist, and that conclusion is cached in `class_not_found_cache`
    /// — one slow parse under heavy thread contention would permanently
    /// poison resolution of every class in the file for the rest of the
    /// process (nondeterministic "type could not be resolved"
    /// diagnostics in full-project runs).  The wait is bounded by the
    /// owning thread's single parse, which never parses another file
    /// and releases its claim via RAII even on panic; see
    /// [`ParseInflight::wait_until_released`] for the abnormal-hang
    /// escape hatch.
    fn wait_for_cached_result(&self, uri: &str) -> Option<Vec<Arc<ClassInfo>>> {
        self.parse_inflight.wait_until_released(uri);
        self.symbols.uri_classes_index.read().get(uri).cloned()
    }

    /// Parse PHP source text, cache the results in
    /// `uri_classes_index`/`use_map`/`namespace_map`, and return the extracted
    /// classes.
    ///
    /// This is the single canonical implementation of the "parse → cache"
    /// pipeline.  All code paths that need to parse PHP content and store
    /// the results (file-based resolution, stub resolution, implementation
    /// scanning) funnel through here so the caching logic stays consistent.
    pub(crate) fn parse_and_cache_content(
        &self,
        content: &str,
        uri: &str,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        self.parse_and_cache_content_versioned(content, uri, None)
    }

    /// Version-aware variant of [`parse_and_cache_content`].
    ///
    /// When `php_version` is `Some`, elements annotated with
    /// `#[PhpStormStubsElementAvailable]` whose version range excludes
    /// the target version are filtered out during extraction.  Used when
    /// parsing phpstorm-stubs so that only the correct variant of each
    /// function, method, or parameter is presented.
    ///
    /// # Consistency model
    ///
    /// The five maps (`uri_classes_index`, `use_map`, `namespace_map`, `fqn_index`,
    /// `resolved_class_cache`) are written sequentially, not under a
    /// single lock.  A concurrent reader could briefly observe a state
    /// where some maps reflect the new parse while others still hold
    /// stale data for the same URI.  This is acceptable because:
    ///
    /// - All writes complete within microseconds.
    /// - Every consumer clones the data it needs from each map
    ///   independently and does not rely on cross-map atomicity.
    /// - An audit of all read sites (completion, diagnostics, hover,
    ///   definition, references, highlighting) confirmed that none
    ///   requires a consistent snapshot across multiple maps.
    ///
    /// If a future change adds a reader that checks two of these maps
    /// for consistency within the same request, the writes here must
    /// be batched under a single coordination mechanism.
    pub(crate) fn parse_and_cache_content_versioned(
        &self,
        content: &str,
        uri: &str,
        php_version: Option<PhpVersion>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        self.parse_and_cache_content_replacing(content, uri, php_version, &[])
    }

    /// [`parse_and_cache_content_versioned`](Self::parse_and_cache_content_versioned)
    /// for a lookup that has already published `replaced` from an outdated
    /// text of the file.  Another parse of the file may have overwritten the
    /// record of those classes without withdrawing them.
    fn parse_and_cache_content_replacing(
        &self,
        content: &str,
        uri: &str,
        php_version: Option<PhpVersion>,
        replaced: &[Arc<ClassInfo>],
    ) -> Option<Vec<Arc<ClassInfo>>> {
        // The three helpers below each parse `content`; share one AST.
        let _parse_guard = crate::parser::with_parse_cache(content);
        let file_use_map = self.parse_use_statements(content);
        let constant_imports = self.parse_symbol_imports(content).constants;
        let file_namespace = self.parse_namespace(content);
        let class_aliases =
            crate::parser::with_parsed_program(content, "class_aliases", |program, _| {
                crate::class_aliases::extract_class_aliases(program.statements.iter())
            });

        // Parse classes with per-class namespace tracking so that
        // multi-namespace files (e.g. PDO.php with both `namespace { }`
        // and `namespace Pdo { }`) resolve parent names correctly.
        let (mut classes_with_ns, blocks) = Self::parse_php_classes_by_block(content, php_version);

        // Resolve parent names against each class's own namespace block
        // (namespace and imports), mirroring the logic in `update_ast_inner`,
        // so that classes in `namespace { }` are not polluted by a sibling
        // `namespace Pdo { }` block.
        Self::resolve_parent_class_names_by_block(
            &mut classes_with_ns,
            &blocks,
            &file_use_map,
            &constant_imports,
            &file_namespace,
        );
        let single_namespace = {
            let mut namespaces = classes_with_ns.iter().map(|(_, ns, _)| ns);
            let first = namespaces.next();
            namespaces.all(|ns| Some(ns) == first)
        };
        let mut classes: Vec<ClassInfo> = Vec::with_capacity(classes_with_ns.len());
        let mut class_namespaces: Vec<Option<String>> = Vec::with_capacity(classes_with_ns.len());
        for (cls, ns, _) in classes_with_ns {
            classes.push(cls);
            class_namespaces.push(ns);
        }

        // Set the per-class file_namespace so that classes loaded via
        // PSR-4 / class index carry their namespace.  This mirrors the
        // same assignment done in `update_ast_inner` for files opened
        // through `did_open` / `did_change`.
        //
        // In a file with several namespace blocks the per-class namespace is
        // authoritative, including when it is `None`: a class in an anonymous
        // `namespace { }` block (as in the bundled `PDO/PDO.php`, which pairs
        // one with a `namespace Pdo { }` block) is global, and falling back to
        // the file-level namespace would label it `Pdo\PDO`.  The fallback is
        // only meaningful for single-namespace files, where a missing
        // per-class value means the namespace simply was not tracked.
        for (i, cls) in classes.iter_mut().enumerate() {
            if cls.file_namespace.is_none() {
                let class_ns = class_namespaces[i].as_deref();
                cls.file_namespace = if single_namespace {
                    class_ns.or(file_namespace.as_deref())
                } else {
                    class_ns
                }
                .map(crate::atom::atom);
            }
            crate::parser::expand_class_file_constants(cls, uri);
            cls.cache_fqn_in_uri(uri);
        }

        // Apply class stub patches for phpstorm-stubs deficiencies
        // (e.g. ArrayIterator missing @template parameters), to the
        // embedded copy and to a checkout under a stub path alike.
        // Only patch classes loaded from phpstorm-stubs to avoid touching
        // user code.
        if self.is_phpstorm_stubs_uri(uri) {
            let unbundled = crate::stubs::is_unbundled_extension_stub(uri, content);
            for class in &mut classes {
                crate::stub_patches::apply_class_stub_patches(class);
                class.from_unbundled_extension = unbundled;
            }
        } else if !self.is_external_stub_uri(uri) {
            // A stub path says what its classes are, so it is left as
            // written.
            // A handful of third-party classes make a promise their own
            // docblocks leave undeclared.  Keyed by FQN, so everything
            // else passes through on one string compare.
            for class in &mut classes {
                crate::stub_patches::apply_third_party_class_patches(class);
            }
        }

        let arc_classes: Vec<Arc<ClassInfo>> = crate::types::into_arcs(classes);

        // The file may have been opened, or edited, while this ran.  Its
        // buffer has a parse of its own, which this one must not replace.
        let outdated = self
            .open_files
            .read()
            .get(uri)
            .is_some_and(|buffer| buffer.as_str() != content);
        if outdated {
            return Some(self.shared_classes_for_uri(uri).unwrap_or(arc_classes));
        }

        // Used below to decide whether resolved-class cache eviction
        // is needed (only on re-parse, not first load).
        let was_already_parsed = !replaced.is_empty() || self.parsed_uris.read().contains(uri);

        // When re-parsing a previously loaded URI, capture the prior FQN
        // set (still available in uri_classes_index before the overwrite
        // below) so stale entries for renamed or removed classes can be
        // evicted.  Mirrors `update_ast_inner`, which computes `old_fqns`
        // and evicts fqn_class_index, fqn_uri_index, and gti_index.
        // Without this, a class deleted or renamed on re-parse (vendor
        // change, phar refresh, re-open after did_close) leaves ghost
        // entries that keep resolving from stale state and pollute
        // find_implementors / type hierarchy.
        let mut old_fqns: Vec<String> = if was_already_parsed {
            self.symbols
                .uri_classes_index
                .read()
                .get(uri)
                .map(|v| {
                    v.iter()
                        .filter(|c| !c.name.starts_with("__anonymous@"))
                        .map(|c| c.fqn().to_string())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        if !replaced.is_empty() {
            // The parse of a half-typed buffer may hold one of them.
            let held = self.symbols.held_classes.read();
            let held = held.get(uri).map(Vec::as_slice).unwrap_or_default();
            for class in replaced {
                let fqn = class.fqn();
                if !class.name.starts_with("__anonymous@")
                    && !old_fqns.iter().any(|old| *old == fqn.as_str())
                    && !held.iter().any(|held| held.fqn() == fqn)
                {
                    old_fqns.push(fqn.to_string());
                }
            }
        }

        self.parsed_uris.write().insert(uri.to_owned());

        // Store in uri_classes_index for wait_for_cached_result (concurrent
        // parse deduplication) and for consumers that iterate classes
        // by URI.  The memory cost is negligible (just Arc pointers).
        let old_classes = self
            .symbols
            .uri_classes_index
            .write()
            .insert(uri.to_owned(), arc_classes.clone())
            .unwrap_or_default();
        // NOTE: use_map and namespace_map are intentionally NOT stored
        // for lazily-loaded files (vendor, stubs, PSR-4).  These maps
        // are only needed for files open in the editor (populated by
        // update_ast_inner).  Skipping them reduces memory usage across
        // thousands of vendor files.

        // Populate the fqn_index so that `find_class_in_uri_classes_index` can
        // resolve these classes via O(1) hash lookup.  Also populate
        // fqn_uri_index (FQN → URI) so that go-to-definition can locate
        // the source file even after the uri_classes_index entry is
        // cleared by didClose.
        //
        // The declarations go through the same bookkeeping the editor path
        // (`apply_ast_index_updates_batch`) uses, so a class name two files
        // declare settles on the same one of them whichever path indexed
        // it, and the two indexes cannot end up describing different files.
        let (winning_classes, reowned_fqns) = {
            // Build the new entries outside the lock so the FQN-string
            // formatting and Arc clones don't serialize concurrent readers.
            // Only the brief update below holds the `.write()` guards.
            let new_entries: Vec<(String, Arc<ClassInfo>)> = arc_classes
                .iter()
                .filter(|cls| !cls.name.starts_with("__anonymous@"))
                .map(|cls| (cls.fqn().to_string(), Arc::clone(cls)))
                .collect();

            self.symbols.with_class_declarations(|decls| {
                // The method store and the reverse-inheritance index are
                // keyed by fqn, so they must be repopulated from whichever
                // declaration won rather than from this file's copy of a
                // duplicated name.
                let mut winners: Vec<Arc<ClassInfo>> = Vec::with_capacity(arc_classes.len());

                // On re-parse, withdraw the classes this file no longer
                // defines, so a renamed or deleted class stops resolving
                // from the old ClassInfo.  A name another file also
                // declares is handed to that file instead of vanishing.
                for old_fqn in &old_fqns {
                    if new_entries.iter().any(|(fqn, _)| fqn == old_fqn) {
                        continue;
                    }
                    decls.withdraw(old_fqn, uri);
                    if let Some(promoted) = decls.winner(old_fqn) {
                        winners.push(Arc::clone(promoted));
                    }
                }

                let mut reowned: Vec<String> = Vec::new();
                for (fqn, cls) in &new_entries {
                    let declared = decls.declare(fqn, uri, cls);
                    if declared.reowned {
                        reowned.push(fqn.clone());
                    }
                    if declared.won {
                        winners.push(Arc::clone(cls));
                    } else if let Some(other) = decls.winner(fqn) {
                        winners.push(Arc::clone(other));
                    }
                }

                winners.extend(
                    arc_classes
                        .iter()
                        .filter(|cls| cls.name.starts_with("__anonymous@"))
                        .map(Arc::clone),
                );
                (winners, reowned)
            })
        };
        // On re-parse, evict the gti_index entries for the classes this
        // file previously defined before re-populating.  Evicting the *old*
        // FQN set (rather than the new one) clears stale
        // reverse-inheritance edges of classes that were deleted or
        // renamed, so find_implementors / type hierarchy stop serving
        // children that no longer extend a parent.  For a first-time load
        // `old_fqns` is empty and the call early-returns.
        self.symbols.withdraw_inheritance(&old_fqns);
        // Same for a name this parse took over from another file: those
        // entries describe the declaration that just lost.
        self.symbols.withdraw_inheritance(&reowned_fqns);
        self.symbols.index_inheritance(&winning_classes);
        self.publish_class_aliases(uri, class_aliases);

        // Remove newly-discovered FQNs from the negative-result cache.
        let mut appeared = Vec::new();
        {
            let nf_cache = self.symbols.class_not_found_cache.read();
            if !nf_cache.is_empty() {
                drop(nf_cache);
                let mut nf_cache = self.symbols.class_not_found_cache.write();
                for cls in &arc_classes {
                    if cls.name.starts_with("__anonymous@") {
                        continue;
                    }
                    let fqn = cls.fqn().to_string();
                    if nf_cache.remove(&fqn) {
                        appeared.push(crate::resolution_deps::dep_key(&fqn));
                    }
                }
            }
        }

        // Retire memoised lookups now that the index has these classes, has
        // dropped any the file no longer declares, and has un-cached their
        // negatives.  It has to come after all three, or a lookup that read
        // the new generation could still see a negative about to be cleared
        // and memoise it as fresh.
        self.symbols.note_class_lookup_change();

        // Selectively invalidate the resolved-class cache for the
        // classes defined in this file.
        //
        // This function is only reached when the class was NOT found
        // in uri_classes_index (find_class_in_uri_classes_index / fqn_index returned None).
        // That means the class has never been parsed — so it cannot
        // have a direct entry in the resolved-class cache, unless another
        // file declares the same name (the reowned names below).
        //
        // Dependents (e.g. a child class resolved before this parent
        // was available) *could* hold stale entries, but the transitive
        // evict_fqn scan is O(cache_size) per class and is called for
        // every vendor class loaded from class index / PSR-4 / stubs.
        // With thousands of classes this becomes O(N²) and dominates
        // total analysis time.
        //
        // Instead, only evict when the URI was already present in
        // uri_classes_index (i.e. a re-parse of a previously loaded file, which
        // can happen in the LSP editing path).  For first-time loads
        // the cost/benefit is strongly negative.
        if was_already_parsed {
            let mut cache = self.resolved_class_cache.write();
            let mut new_fqns: std::collections::HashSet<String> =
                std::collections::HashSet::with_capacity(arc_classes.len());
            for cls in &arc_classes {
                let fqn = cls.fqn();
                new_fqns.insert(fqn.to_string());
                let _ = crate::virtual_members::evict_fqn(&mut cache, &fqn);
            }
            // Also evict classes this file previously defined but no longer
            // does (renames / removals) so they stop resolving from a stale
            // resolved-class cache entry.
            for old_fqn in &old_fqns {
                if !new_fqns.contains(old_fqn) {
                    let _ = crate::virtual_members::evict_fqn(&mut cache, old_fqn);
                }
            }
            drop(cache);
            // A first load only adds what a lookup would have found on disk
            // anyway, but a re-parse can change what open files resolve to.
            self.diag.epoch.note_change();
        } else if !reowned_fqns.is_empty() {
            // A name this first load took over was resolved from the other
            // file's declaration, so what open files resolve to changes too.
            let mut cache = self.resolved_class_cache.write();
            for fqn in &reowned_fqns {
                let _ = crate::virtual_members::evict_fqn(&mut cache, fqn);
            }
            drop(cache);
            self.diag.epoch.note_change();
        }

        if was_already_parsed || !reowned_fqns.is_empty() || !appeared.is_empty() {
            let mut changed = appeared;
            let unchanged = old_classes.len() == arc_classes.len()
                && old_classes
                    .iter()
                    .zip(&arc_classes)
                    .all(|(old, new)| old.fqn() == new.fqn() && old.signature_eq(new));
            if !unchanged {
                changed.extend(
                    old_classes
                        .iter()
                        .map(|class| crate::resolution_deps::dep_key(&class.fqn())),
                );
            }
            if was_already_parsed && !unchanged {
                changed.extend(
                    arc_classes
                        .iter()
                        .map(|class| crate::resolution_deps::dep_key(&class.fqn())),
                );
            }
            changed.extend(
                reowned_fqns
                    .iter()
                    .map(|fqn| crate::resolution_deps::dep_key(fqn)),
            );
            let reparsed = was_already_parsed.then(|| crate::atom::atom(uri));
            self.static_writes.evict(
                &reparsed.into_iter().collect(),
                &changed.into_iter().collect(),
            );
        }

        Some(arc_classes)
    }
}

#[cfg(test)]
#[path = "lazy_parse_tests.rs"]
mod tests;
