//! Shared request plumbing for the LSP handlers in [`crate::server`]:
//! open-file access behind a panic guard, the position/URI handler
//! wrappers, and the whole-file request coalescer.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use tower_lsp_server::gen_lsp_types::Position;
use tower_lsp_server::jsonrpc::Result;

use parking_lot::Mutex;

use crate::Backend;
use crate::server::run_blocking_cancel_safe;
use crate::symbol_map::SymbolMap;

/// The caches every LSP request resolves types under, held for the
/// request's lifetime.
///
/// Entered by [`Backend::with_file_content`], by the entry points that
/// fetch their own content (completion and its resolve, code-action
/// resolve), and by the `handle_*` methods that in-process callers reach
/// without a request (hover, code actions), so no feature answers with a
/// colder cache than the one next to it.  Each guard is re-entrant:
/// entering a scope inside another one keeps the outer caches.  Fields drop in declaration order, so the parse cache,
/// the most recently installed guard, is released first.
pub(crate) struct RequestScope<'a> {
    // Parse the document at most once per request.  The type engine
    // reaches the AST through `with_parsed_program` from many places
    // (variable resolution, closures, property narrowing, …); without the
    // cache each of those re-parses the whole file, so a hover or
    // completion that resolves a few expressions parses it several times
    // over while diagnostics parse it once.
    _parse: crate::parser::ParseCacheGuard<'a>,
    // Hand the workspace's resolved classes to the handler.  A class
    // resolution that is not given a cache builds a throwaway one, so
    // without this every call that reaches `resolve_class_fully` re-runs
    // the whole inheritance merge, virtual-member synthesis, and (on
    // Laravel) builder forwarding for a model that the diagnostic pass
    // resolved long ago.
    _resolved_classes: crate::virtual_members::ResolvedCacheGuard,
    _type_engine: crate::type_engine::call_resolution::TypeEngineCaches,
    // Shared chain prefixes (e.g. `$model->where(...)` in
    // `$model->where(...)->orderBy(...)`) are resolved once and reused.
    _chain: crate::type_engine::resolver::ChainCacheGuard,
    // Classes are looked up as the Composer project holding the file
    // sees them.  Entered first, so it outlives every cache filled
    // under it.
    _project: crate::resolution::project_scope::ProjectScopeGuard,
}

impl Backend {
    /// Enter a [`RequestScope`] for `content`, the text of `uri`, which
    /// the parse cache shares instead of copying.
    pub(crate) fn enter_request_scope(
        &self,
        uri: &str,
        content: Arc<String>,
    ) -> RequestScope<'static> {
        self.request_scope_with(uri, || self.enter_parse_cache(uri, content))
    }

    /// Activate the parse cache for a pass over `content`, the text `uri`
    /// is analysed as, reading the parse [`Self::kept_parse`] holds for it
    /// rather than parsing it again.
    pub(crate) fn enter_parse_cache(
        &self,
        uri: &str,
        content: Arc<String>,
    ) -> crate::parser::ParseCacheGuard<'static> {
        match self.kept_parse(uri, &content) {
            Some(parsed) => crate::parser::with_parsed_file_cache(parsed, content),
            None => crate::parser::with_parse_cache_arc(content),
        }
    }

    /// Keep `parsed`, the parse of the open file `uri`, for the passes over
    /// the same text, in place of whichever file's parse was kept before.
    pub(crate) fn keep_parse(&self, uri: &str, parsed: crate::parser::ParsedFile) {
        // The replaced parse is freed once the lock is released, or once
        // the last pass reading it ends.
        let _replaced = self
            .kept_parse
            .lock()
            .replace((uri.to_string(), Arc::new(parsed)));
    }

    /// The parse [`Self::keep_parse`] kept for `uri`, if it is a parse of
    /// `content`.
    ///
    /// A parse of other text stays: it is either newer than `content`, read
    /// by a request that raced the edit's parse, or an edit's parse is
    /// about to replace it.
    pub(crate) fn kept_parse(
        &self,
        uri: &str,
        content: &Arc<String>,
    ) -> Option<Arc<crate::parser::ParsedFile>> {
        let parsed = match self.kept_parse.lock().as_ref() {
            Some((kept, parsed)) if kept == uri => Arc::clone(parsed),
            _ => return None,
        };
        (Arc::ptr_eq(parsed.content(), content) || parsed.content() == content).then_some(parsed)
    }

    /// Drop the parse kept for `uri`, which has been closed.
    pub(crate) fn forget_kept_parse(&self, uri: &str) {
        let mut slot = self.kept_parse.lock();
        if slot.as_ref().is_some_and(|(kept, _)| kept == uri) {
            *slot = None;
        }
    }

    /// [`enter_request_scope`](Self::enter_request_scope) for a caller
    /// that only borrows the content.
    pub(crate) fn enter_request_scope_borrowed<'a>(
        &self,
        uri: &str,
        content: &'a str,
    ) -> RequestScope<'a> {
        self.request_scope_with(uri, || crate::parser::with_parse_cache(content))
    }

    fn request_scope_with<'a>(
        &self,
        uri: &str,
        parse: impl FnOnce() -> crate::parser::ParseCacheGuard<'a>,
    ) -> RequestScope<'a> {
        let _project = self.enter_project_scope(uri);
        let _chain = crate::type_engine::resolver::with_chain_resolution_cache();
        let _type_engine = crate::type_engine::call_resolution::activate_type_engine_caches();
        let _resolved_classes =
            crate::virtual_members::with_active_resolved_class_cache(&self.resolved_class_cache);
        RequestScope {
            _parse: parse(),
            _resolved_classes,
            _type_engine,
            _chain,
            _project,
        }
    }

    /// Fetch the open-file content for `uri`, run `f` inside a panic
    /// guard, and return the result.
    ///
    /// Returns `None` when the file is not open or when `f` panics.
    /// Most LSP handlers follow the pattern "get content, run handler
    /// with panic protection, return result" — this helper captures
    /// that boilerplate in one place.
    pub(crate) fn with_file_content<T>(
        &self,
        handler_name: &str,
        uri: &str,
        position: Option<Position>,
        f: impl FnOnce(&str, Option<Position>) -> T,
    ) -> Option<T> {
        self.with_shared_file_content(handler_name, uri, position, |content, pos| f(content, pos))
    }

    /// [`with_file_content`](Self::with_file_content) handing `f` the
    /// shared text, whose allocation tells which revision it is.
    fn with_shared_file_content<T>(
        &self,
        handler_name: &str,
        uri: &str,
        position: Option<Position>,
        f: impl FnOnce(&Arc<String>, Option<Position>) -> T,
    ) -> Option<T> {
        // A request can arrive before the file's first parse has published
        // a symbol map: an editor fires hover the instant it opens a file
        // (tower-lsp may run the request handler before `did_open` finishes
        // `update_ast`), and a raw LSP client may query a file it never
        // opened at all, ahead of background indexing.  Without the map the
        // handler answers null or falls back to poorer resolution, so the
        // same request succeeds or fails with the indexing timing.  Parse
        // now from the content we already fetched.  The parse publishes the
        // map, so a file passes through here once; a file the parser panics
        // on publishes nothing and is retried, which is the same work its
        // next keystroke would do anyway.
        if !self.is_resource_uri(uri) && self.published_symbol_map(uri).is_none() {
            let content = self.get_file_content(uri)?;
            self.update_ast(uri, &content);
        }

        // A template is analysed as the virtual PHP it lowers to, with the
        // position moved into it.
        let (content, pos) = match position {
            Some(position) => {
                let (content, pos) = self.analysable_content_at(uri, position)?;
                (content, Some(pos))
            }
            None => (self.analysable_content(uri)?, None),
        };

        let _scope = self.enter_request_scope(uri, Arc::clone(&content));
        crate::util::catch_panic_unwind_safe(handler_name, uri, pos, || f(&content, pos))
    }

    /// The lock a parse of the open file `uri`'s buffer holds, so that two
    /// parses of it never run at once and each can see whether the other
    /// already did its work.
    pub(crate) fn buffer_parse_lock(&self, uri: &str) -> Arc<Mutex<()>> {
        Arc::clone(
            self.did_change_parse_locks
                .lock()
                .entry(uri.to_owned())
                .or_default(),
        )
    }

    /// Run `f` holding the parse lock of `uri` (see
    /// [`Self::buffer_parse_lock`]), and drop the lock again once nobody
    /// uses it: files nobody has open are locked too, and would each leave
    /// one behind.
    ///
    /// The lock is not reentrant, and `f` must not take another file's:
    /// two updates each holding one and wanting the other would never
    /// finish.
    pub(crate) fn with_parse_lock<T>(&self, uri: &str, f: impl FnOnce() -> T) -> T {
        let lock = self.buffer_parse_lock(uri);
        let result = {
            let _guard = lock.lock();
            f()
        };
        drop(lock);
        // A lock someone still waits on has to stay the one the next update
        // finds.  It is only ever cloned under the map's own lock, so the
        // count cannot rise in between.
        let mut locks = self.did_change_parse_locks.lock();
        if locks
            .get(uri)
            .is_some_and(|lock| Arc::strong_count(lock) == 1)
        {
            locks.remove(uri);
        }
        result
    }

    /// Whether what `uri`'s last parse published was parsed from `buffer`.
    pub(crate) fn parsed_from_buffer(&self, uri: &str, buffer: &Arc<String>) -> bool {
        self.files
            .read()
            .get(uri)
            .is_some_and(|state| state.parsed_from(buffer))
    }

    /// Bring the parse of the open file `uri` up to its buffer.
    ///
    /// `did_change` stores the edited text at once but parses it on a
    /// background task, so a request arriving in between would read a
    /// symbol map, classes, and imports built from older text, whose
    /// offsets no longer point at the code the request is about.  A
    /// one-shot action (go to definition, rename, hover) has no refresh to
    /// re-ask later, so it waits for that parse instead: it takes the
    /// buffer's parse lock, which is held for the whole of a background
    /// parse already under way, and parses the buffer itself if that parse
    /// has not got to it.  The background task then finds its parse done.
    ///
    /// Costs two map lookups and a pointer comparison when the parse is
    /// current.  A file that
    /// is not open, or a resource document, is left as it is.
    pub(crate) fn parse_pending_edit(&self, uri: &str) {
        let Some(buffer) = self.open_files.read().get(uri).cloned() else {
            return;
        };
        if self.parsed_from_buffer(uri, &buffer) || self.is_resource_uri(uri) {
            return;
        }
        let lock = self.buffer_parse_lock(uri);
        let _guard = lock.lock();
        // Read again under the lock: the parse that held it may have been of
        // this text, and an edit since makes the newer text the one to parse.
        let Some(buffer) = self.open_files.read().get(uri).cloned() else {
            return;
        };
        if !self.parsed_from_buffer(uri, &buffer) {
            self.update_ast(uri, &buffer);
        }
    }

    /// Bring every open file with an edit still waiting for its background
    /// parse up to its buffer, and `uri`, the document a request is about,
    /// with them.
    ///
    /// A one-shot request reads more than its own document: completing on
    /// `$this` in a subclass reads the base class, which may be open and
    /// edited a moment ago too.  See [`Self::parse_pending_edit`] for the
    /// wait itself.
    ///
    /// Costs one more map lookup when no edit is waiting.  The files are
    /// taken one at a time, since no two parse locks may be held at once,
    /// and `uri` last, so that its parse is the one [`Self::keep_parse`]
    /// leaves for the request.
    pub(crate) fn parse_pending_edits(&self, uri: Option<&str>) {
        let waiting: Vec<(String, Arc<String>)> = self
            .diag
            .edits_awaiting_parse
            .lock()
            .iter()
            .map(|(waiting, text)| (waiting.clone(), Arc::clone(text)))
            .collect();
        for (waiting, text) in &waiting {
            if self.is_resource_uri(waiting) {
                self.index_resource_edit(waiting, text);
            } else if uri != Some(waiting.as_str()) {
                self.parse_pending_edit(waiting);
            }
        }
        if let Some(uri) = uri {
            self.parse_pending_edit(uri);
        }
    }

    /// Whether `map`, the symbol map published for `uri`, describes
    /// `content`, the text a request against `uri` analyses.
    ///
    /// An open file's buffer has to be the one its published state was
    /// parsed from, and `content` that buffer, or for a template the
    /// virtual PHP that parse lowered it to.  Any edit is a new revision,
    /// so this also catches one that keeps the length (`$a` to `$b`).  A
    /// file read from disk changes only through a parse of what is on disk,
    /// so there the map's length is enough.
    fn parse_describes(&self, uri: &str, content: &Arc<String>, map: Option<&SymbolMap>) -> bool {
        let buffer = self.open_files.read().get(uri).cloned();
        let Some(buffer) = buffer else {
            let lowering_current = !self.is_php_template(uri)
                || match (
                    self.template_source_map(uri),
                    self.get_file_content_arc(uri),
                ) {
                    (Some(lowering), Some(template)) => lowering.lowered_from(&template),
                    _ => true,
                };
            return lowering_current && map.is_none_or(|map| map.matches_source(content));
        };
        let files = self.files.read();
        let Some(state) = files.get(uri) else {
            return false;
        };
        state
            .text_read_from(&buffer)
            .is_some_and(|read| Arc::ptr_eq(read, content))
    }

    /// Whether the last parse of `uri` read `content` and found no syntax
    /// error in it.
    ///
    /// Code around an error that the reparse cannot keep leaves no trace in
    /// the symbol map, so a name only that code uses looks unused, and so
    /// does one that an edit the parse has not caught up with has just used.
    /// An edit that removes what looks unused needs both.
    pub(crate) fn parsed_without_errors(&self, uri: &str, content: &str) -> bool {
        let buffer = self.open_files.read().get(uri).cloned();
        self.file_state(uri).is_some_and(|state| {
            let current = match &buffer {
                Some(buffer) => state
                    .text_read_from(buffer)
                    .is_some_and(|read| read.as_str() == content),
                None => (state.symbol_map.as_ref()).is_some_and(|map| map.matches_source(content)),
            };
            current && state.parse_errors.is_empty()
        })
    }

    /// Position-based handler helper. Extracts the URI and position from
    /// the params, fetches file content, runs the closure inside a panic
    /// guard, and flattens the nested `Option`.
    ///
    /// Covers the majority of LSP handlers that take a
    /// `TextDocumentPositionParams` and return `Option<T>`.  The pending
    /// parses of this file and the other open ones are waited for first
    /// (see [`Self::parse_pending_edits`]).
    pub(crate) fn handle_with_position<T>(
        &self,
        handler_name: &str,
        uri: &str,
        position: Position,
        f: impl FnOnce(&str, Position) -> Option<T>,
    ) -> Result<Option<T>> {
        self.parse_pending_edits(Some(uri));
        Ok(self
            .with_file_content(
                handler_name,
                uri,
                Some(position),
                |content, pos| match pos {
                    Some(pos) => f(content, pos),
                    None => None,
                },
            )
            .flatten())
    }

    /// URI-only handler helper. Like [`handle_with_position`] but for
    /// handlers that only need the document URI (no cursor position).
    pub(crate) fn handle_with_uri<T>(
        &self,
        handler_name: &str,
        uri: &str,
        f: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>> {
        Ok(self
            .with_file_content(handler_name, uri, None, |content, _| f(content))
            .flatten())
    }

    /// [`with_file_content`](Self::with_file_content) for a feature that
    /// maps symbol-map offsets onto the buffer it answers for.
    ///
    /// `did_change` rebuilds the map on a background task, so a request
    /// arriving between a keystroke and that rebuild sees a map built from
    /// older text, whose offsets land a keystroke's worth away from their
    /// symbols.  Such a request answers `ContentModified` instead of a
    /// result: the client keeps what it shows until the refresh
    /// `did_change` sends once the new map commits, or, for a feature with
    /// no refresh, re-requests on the next cursor move.  Unlike the
    /// one-shot actions [`handle_with_position`](Self::handle_with_position)
    /// serves, these features are re-requested on every keystroke, so
    /// waiting for the parse would only queue them behind it.  When no
    /// background parse is coming to send that refresh, the request parses
    /// the buffer itself instead of declining.  A file with no map (the
    /// parser gave up on it, or a resource document) is not declined,
    /// since no re-request would fix that.
    ///
    /// A template's map is built from its virtual PHP, which is also the
    /// `content` analysed, so the two always agree.  What can lag is the
    /// lowering behind both, which the same check covers: the lowering is
    /// published with the map.
    pub(crate) fn with_current_symbol_map<T>(
        &self,
        handler_name: &str,
        uri: &str,
        position: Option<Position>,
        f: impl FnOnce(&str, Option<Position>) -> Option<T>,
    ) -> Result<Option<T>> {
        if !self.diag.edits_awaiting_parse.lock().contains_key(uri) {
            self.parse_pending_edit(uri);
        }
        let outcome = self.with_shared_file_content(handler_name, uri, position, |content, pos| {
            let checked = self.published_symbol_map(uri);
            if checked.is_some() && !self.parse_describes(uri, content, checked.as_deref()) {
                return None;
            }
            let result = f(content, pos);
            // A map committed while `f` ran may have handed it offsets into
            // text newer than `content`.  Holding `checked` keeps its
            // allocation alive, so an unchanged pointer means `f` read the
            // map that was checked.
            let unchanged = match (&checked, &self.published_symbol_map(uri)) {
                (Some(before), Some(after)) => Arc::ptr_eq(before, after),
                (before, after) => before.is_none() && after.is_none(),
            };
            unchanged.then_some(result)
        });
        match outcome {
            Some(Some(result)) => Ok(result),
            Some(None) => Err(content_modified(handler_name)),
            // Not readable, or the handler panicked.
            None => Ok(None),
        }
    }

    /// Run an expensive whole-file request (`kind`) for `uri` with coalescing.
    ///
    /// The `compute` closure runs on the blocking pool. At most one
    /// computation per `(kind, uri)` runs at a time; a request that is no
    /// longer the most recent of its kind when it acquires the slot returns
    /// the previous result instead of recomputing. This stops a keystroke
    /// burst from piling up dozens of un-cancellable full-file scans that
    /// would otherwise saturate every core and stall completion and hover.
    ///
    /// See [`WholeFileCoalesce`] for the rationale.
    pub(crate) async fn coalesced_whole_file<T, F>(
        &self,
        kind: &'static str,
        uri: &str,
        compute: F,
    ) -> Result<Option<T>>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce() -> Result<Option<T>> + Send + 'static,
    {
        let key = WholeFileCoalesce::key(kind, uri);
        let coalesce = &self.whole_file_coalesce;
        let seq = coalesce.stamp(&key);

        let lock = coalesce.key_lock(&key);
        let _guard = lock.lock().await;

        // A newer request of the same kind for this file arrived while we
        // waited: it will produce the fresh result, so skip the scan and hand
        // back the previous result. The editor superseded (and likely already
        // cancelled) this request, so it discards whatever we return — but the
        // cached value avoids any chance of a momentary empty result.
        if !coalesce.is_latest(&key, seq) {
            return Ok(coalesce
                .last_result(&key)
                .and_then(|any| any.downcast_ref::<T>().cloned()));
        }

        let result = run_blocking_cancel_safe(kind, compute)
            .await
            .unwrap_or(Ok(None))?;
        if let Some(value) = &result {
            coalesce.store_result(
                &key,
                Arc::new(value.clone()) as Arc<dyn std::any::Any + Send + Sync>,
            );
        }
        Ok(result)
    }
}

/// The answer to a request whose result would describe a different
/// revision of the document than the one the client holds.
fn content_modified(handler_name: &str) -> tower_lsp_server::jsonrpc::Error {
    tower_lsp_server::jsonrpc::Error {
        code: tower_lsp_server::jsonrpc::ErrorCode::ContentModified,
        message: format!("{handler_name} is not current for this document version").into(),
        data: None,
    }
}

/// Request-coalescing state for expensive whole-file requests (semantic
/// tokens, code lens, document symbols, folding, links).
///
/// Editors re-issue these on every keystroke and cancel the superseded ones,
/// but a `spawn_blocking` computation cannot be aborted once it starts, so a
/// fast typist piles up many full-file scans (hundreds of ms each) that all
/// run to completion and saturate every CPU core, starving the cheap
/// interactive requests (completion, hover) until the user gives up waiting.
///
/// This coalesces by `(kind, uri)`: a global sequence stamps each request,
/// a per-key async lock serialises computation so at most one runs per kind
/// per file, and any request that finds itself no longer the latest when it
/// acquires the lock short-circuits to the previous result instead of redoing
/// the scan. A burst of N requests therefore performs at most two scans (the
/// one already running plus the newest) rather than N.
#[derive(Default)]
pub(crate) struct WholeFileCoalesce {
    /// Monotonic request counter shared across all keys.
    seq: AtomicU64,
    /// Latest request sequence seen per `"{kind}\0{uri}"` key.
    latest: Mutex<HashMap<String, u64>>,
    /// Per-key serialisation lock (async, held across the blocking compute).
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Last successfully computed result per key, returned to superseded
    /// requests so the editor never briefly sees an empty result.
    last: Mutex<HashMap<String, Arc<dyn std::any::Any + Send + Sync>>>,
}

impl WholeFileCoalesce {
    /// Get (or create) the per-key async serialisation lock. Held across the
    /// blocking compute so at most one computation per key runs at a time.
    pub(crate) fn key_lock(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock();
        Arc::clone(
            locks
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    }

    /// Stamp a request with the next sequence number and record it as the
    /// latest for `key`. Returns the stamped sequence.
    pub(crate) fn stamp(&self, key: &str) -> u64 {
        let seq = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.latest.lock().insert(key.to_string(), seq);
        seq
    }

    /// Whether `seq` is still the latest request stamped for `key`.
    pub(crate) fn is_latest(&self, key: &str, seq: u64) -> bool {
        self.latest.lock().get(key).copied() == Some(seq)
    }

    /// Read the cached last result for `key`, if any.
    pub(crate) fn last_result(&self, key: &str) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
        self.last.lock().get(key).cloned()
    }

    /// Store the last computed result for `key`.
    pub(crate) fn store_result(&self, key: &str, value: Arc<dyn std::any::Any + Send + Sync>) {
        self.last.lock().insert(key.to_string(), value);
    }

    /// Drop everything kept for `uri` (on `did_close`), so the maps do not
    /// grow across an editing session.
    pub(crate) fn forget_uri(&self, uri: &str) {
        let suffix = Self::key("", uri);
        self.latest.lock().retain(|k, _| !k.ends_with(&suffix));
        self.locks.lock().retain(|k, _| !k.ends_with(&suffix));
        self.last.lock().retain(|k, _| !k.ends_with(&suffix));
    }

    /// The key a `kind` request for `uri` is coalesced under.
    fn key(kind: &str, uri: &str) -> String {
        format!("{kind}\u{0}{uri}")
    }
}

#[cfg(test)]
mod request_scope_tests {
    use crate::Backend;

    /// Every handler resolves classes against the workspace's own store.
    ///
    /// A resolution that is handed no store builds a throwaway one, so a
    /// handler that runs without this re-merges the inheritance, virtual
    /// members, and framework synthesis of every class it touches, however
    /// many times the project has already resolved them.
    #[test]
    fn a_request_resolves_against_the_workspaces_class_store() {
        let backend = Backend::new_test();
        let uri = "file:///Widget.php";
        let source = "<?php\nclass Widget {}\n";
        backend
            .open_files
            .write()
            .insert(uri.to_string(), std::sync::Arc::new(source.to_string()));
        backend.update_ast(uri, source);

        let active = backend
            .handle_with_uri("test", uri, |_| {
                Some(crate::virtual_members::active_resolved_class_cache().map(std::ptr::from_ref))
            })
            .expect("the handler runs")
            .expect("the file is readable");

        assert_eq!(
            active,
            Some(std::ptr::from_ref(&backend.resolved_class_cache)),
            "the handler must see this backend's store, not a throwaway"
        );
    }
}

#[cfg(test)]
mod current_symbol_map_tests {
    use std::sync::Arc;

    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::*;

    use crate::Backend;

    const URI: &str = "file:///test/lagging_map.php";
    const SOURCE: &str = "<?php\nclass Widget {\n    public function run(): void {}\n}\n\
                          function useWidget(Widget $widget): void { $widget->run(); }\n";

    /// A backend whose buffer is one keystroke ahead of the symbol map
    /// describing it, the state a background `did_change` parse leaves
    /// behind until it commits.
    fn backend_with_lagging_map() -> Backend {
        backend_with_edit(|source| source.replace("class Widget", "\nclass Widget"))
    }

    /// A backend whose buffer holds `edit` of [`SOURCE`] while the parse
    /// describing it is still of `SOURCE`, with that edit's background
    /// parse pending.
    fn backend_with_edit(edit: impl FnOnce(&str) -> String) -> Backend {
        let backend = Backend::new_test();
        backend
            .open_files
            .write()
            .insert(URI.to_string(), Arc::new(SOURCE.to_string()));
        backend.update_ast(URI, SOURCE);
        backend.mark_workspace_indexed();
        let edited = Arc::new(edit(SOURCE));
        backend
            .open_files
            .write()
            .insert(URI.to_string(), Arc::clone(&edited));
        backend.edit_awaiting_parse(URI, &edited);
        backend
    }

    fn position_params(line: u32, character: u32) -> TextDocumentPositionParams {
        TextDocumentPositionParams {
            text_document: document(),
            position: Position::new(line, character),
        }
    }

    /// Go-to-definition waits for the pending parse instead of reading the
    /// class's old offset against the new text, where it lands a line
    /// above the class.
    #[tokio::test]
    async fn definition_waits_for_the_pending_parse() {
        let backend = backend_with_lagging_map();
        // `Widget` in `useWidget(Widget $widget)`, one line lower now.
        let answer = backend
            .goto_definition(DefinitionParams {
                text_document_position_params: position_params(5, 21),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let Ok(Some(DefinitionResponse::Definition(Definition::Location(location)))) = answer
        else {
            panic!("expected one location, got {answer:?}");
        };
        assert_eq!(location.range.start.line, 2, "{location:?}");
    }

    /// Rename waits for the pending parse instead of declining an edit
    /// planned against offsets the text has moved away from.
    #[tokio::test]
    async fn rename_waits_for_the_pending_parse() {
        let backend = backend_with_lagging_map();
        let answer = backend
            .rename(RenameParams {
                text_document_position_params: position_params(5, 28),
                new_name: "$thing".to_string(),
                work_done_progress_params: Default::default(),
            })
            .await;
        let edits = answer
            .expect("rename answers")
            .and_then(|edit| edit.changes)
            .and_then(|mut changes| changes.remove(&Uri::parse(URI).unwrap()))
            .expect("rename edits the file");
        assert_eq!(edits.len(), 2, "{edits:?}");
        let edited = backend.get_file_content(URI).unwrap();
        let line = edited.lines().nth(5).unwrap();
        for edit in &edits {
            assert_eq!(edit.range.start.line, 5, "{edit:?}");
            let (start, end) = (
                edit.range.start.character as usize,
                edit.range.end.character as usize,
            );
            assert!(
                matches!(&line[start..end], "$widget" | "widget"),
                "{edit:?} covers {:?}",
                &line[start..end]
            );
        }
    }

    /// An edit that keeps the length still leaves the map describing other
    /// text: the map names a `$widget` the buffer no longer has.
    #[tokio::test]
    async fn a_same_length_edit_is_not_current() {
        let backend = backend_with_edit(|source| source.replace("$widget", "$wodget"));
        let answer = backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: position_params(4, 21),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        assert_content_modified("document highlight", answer);
    }

    /// With no background parse coming to refresh it, a range feature
    /// parses the buffer itself rather than declining for good.
    #[tokio::test]
    async fn a_range_feature_parses_when_no_parse_is_pending() {
        let backend = backend_with_lagging_map();
        let edited = backend.get_file_content_arc(URI).unwrap();
        backend.edit_parsed(URI, &edited);
        let answer = backend
            .semantic_tokens_full(SemanticTokensParams {
                text_document: document(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        assert!(
            matches!(answer, Ok(Some(ref tokens)) if !tokens.data.is_empty()),
            "{answer:?}"
        );
    }

    fn assert_content_modified<T: std::fmt::Debug>(
        feature: &str,
        answer: tower_lsp_server::jsonrpc::Result<T>,
    ) {
        match answer {
            Err(error) => assert_eq!(
                error.code,
                tower_lsp_server::jsonrpc::ErrorCode::ContentModified,
                "{feature}: a decline must be ContentModified, not any other error"
            ),
            Ok(answer) => panic!("{feature} answered {answer:?} from a lagging map"),
        }
    }

    fn document() -> TextDocumentIdentifier {
        TextDocumentIdentifier {
            uri: Uri::parse(URI).unwrap(),
        }
    }

    #[tokio::test]
    async fn semantic_tokens_decline_while_the_map_lags_the_buffer() {
        let backend = backend_with_lagging_map();
        let answer = backend
            .semantic_tokens_full(SemanticTokensParams {
                text_document: document(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        assert_content_modified("semantic tokens", answer);
    }

    #[tokio::test]
    async fn code_lens_declines_while_the_map_lags_the_buffer() {
        let backend = backend_with_lagging_map();
        let answer = backend
            .code_lens(CodeLensParams {
                text_document: document(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        assert_content_modified("code lens", answer);
    }

    #[tokio::test]
    async fn document_highlight_declines_while_the_map_lags_the_buffer() {
        let backend = backend_with_lagging_map();
        let answer = backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: document(),
                    position: Position::new(2, 9),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        assert_content_modified("document highlight", answer);
    }

    /// Once the parse commits, the same requests answer normally.
    #[tokio::test]
    async fn a_committed_map_answers_again() {
        let backend = backend_with_lagging_map();
        let edited = backend.get_file_content(URI).unwrap();
        backend.update_ast(URI, &edited);

        let tokens = backend
            .semantic_tokens_full(SemanticTokensParams {
                text_document: document(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        assert!(
            matches!(tokens, Ok(Some(ref tokens)) if !tokens.data.is_empty()),
            "{tokens:?}"
        );

        // `Widget` in `useWidget(Widget $widget)`, one line lower now.
        let highlights = backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: document(),
                    position: Position::new(5, 21),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        assert!(
            matches!(highlights, Ok(Some(ref h)) if h.len() == 2),
            "{highlights:?}"
        );
    }
}

/// Requests that read another open file whose last edit is still waiting
/// for its background parse.
#[cfg(test)]
mod other_file_edit_tests {
    use std::sync::Arc;

    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::*;

    use crate::Backend;

    const BASE: &str = "file:///test/Base.php";
    const CHILD: &str = "file:///test/Child.php";
    const BASE_SOURCE: &str = "<?php\nclass Base {\n    public function before(): void {}\n}\n";
    const CHILD_SOURCE: &str = "<?php\nclass Child extends Base {\n    \
                                public function run(): void {\n        $this->after();\n    }\n}\n";

    /// Both files open and parsed, then the base class's method renamed
    /// from `before` to `after` a line further down, with that edit's
    /// parse pending.
    fn backend_with_edited_base() -> Backend {
        let backend = Backend::new_test();
        for (uri, source) in [(BASE, BASE_SOURCE), (CHILD, CHILD_SOURCE)] {
            backend
                .open_files
                .write()
                .insert(uri.to_string(), Arc::new(source.to_string()));
            backend.update_ast(uri, source);
        }
        backend.mark_workspace_indexed();
        let edited = Arc::new(
            BASE_SOURCE
                .replace("class Base", "\nclass Base")
                .replace("before", "after"),
        );
        backend
            .open_files
            .write()
            .insert(BASE.to_string(), Arc::clone(&edited));
        backend.edit_awaiting_parse(BASE, &edited);
        backend
    }

    /// `$this->after()` in the child, `character` columns into its line.
    fn at_call(character: u32) -> TextDocumentPositionParams {
        TextDocumentPositionParams {
            text_document: TextDocumentIdentifier {
                uri: Uri::parse(CHILD).unwrap(),
            },
            position: Position::new(3, character),
        }
    }

    #[tokio::test]
    async fn completion_offers_a_method_just_added_to_an_open_base_class() {
        let backend = backend_with_edited_base();
        let answer = backend
            .completion(CompletionParams {
                text_document_position_params: at_call(15),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: None,
            })
            .await
            .expect("completion answers");
        let items = match answer {
            Some(CompletionResponse::CompletionItemList(items)) => items,
            Some(CompletionResponse::CompletionList(list)) => list.items,
            None => panic!("completion offered nothing"),
        };
        let offers = |name: &str| items.iter().any(|item| item.label.starts_with(name));
        assert!(offers("after"), "{items:?}");
        assert!(!offers("before"), "{items:?}");
    }

    #[tokio::test]
    async fn definition_goes_to_where_an_open_base_class_now_declares_the_method() {
        let backend = backend_with_edited_base();
        let answer = backend
            .goto_definition(DefinitionParams {
                text_document_position_params: at_call(17),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let Ok(Some(DefinitionResponse::Definition(Definition::Location(location)))) = answer
        else {
            panic!("expected one location, got {answer:?}");
        };
        assert_eq!(location.uri.as_str(), BASE);
        assert_eq!(location.range.start.line, 3, "{location:?}");
    }

    /// A request about no document waits for the open files' edits too.
    #[tokio::test]
    async fn workspace_symbols_list_a_class_just_renamed() {
        let backend = backend_with_edited_base();
        let edited = Arc::new(BASE_SOURCE.replace("Base", "Foundation"));
        backend
            .open_files
            .write()
            .insert(BASE.to_string(), Arc::clone(&edited));
        backend.edit_awaiting_parse(BASE, &edited);
        let answer = backend
            .symbol(WorkspaceSymbolParams {
                query: "Foundation".to_string(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("workspace symbols answer");
        assert!(
            matches!(&answer, Some(WorkspaceSymbolResponse::SymbolInformationList(symbols))
                if symbols.iter().any(|symbol| symbol.base_symbol_information.name.contains("Foundation"))),
            "{answer:?}"
        );
    }
}

#[cfg(test)]
#[path = "requests_stress_tests.rs"]
mod stress_tests;

#[cfg(test)]
mod coalesce_tests {
    use crate::Backend;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    /// A burst of concurrent whole-file requests for the same `(kind, uri)`
    /// must coalesce: only a small number actually compute, and the rest
    /// short-circuit. This is the mechanism that stops a keystroke burst from
    /// piling up un-cancellable full-file scans and starving completion.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn coalesced_whole_file_collapses_a_burst() {
        const N: usize = 20;

        let backend = Arc::new(Backend::new_test());
        let computes = Arc::new(AtomicUsize::new(0));

        // Fire N concurrent requests for the same kind+uri. Each "computation"
        // is deliberately slow so the whole burst arrives while the first one
        // is still running — exactly the editor's keystroke-burst pattern.
        let mut handles = Vec::new();
        for _ in 0..N {
            let b = Arc::clone(&backend);
            let c = Arc::clone(&computes);
            handles.push(tokio::spawn(async move {
                b.coalesced_whole_file("test_kind", "file:///burst.php", move || {
                    let n = c.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(100));
                    Ok(Some(n))
                })
                .await
            }));
        }

        let mut results = Vec::new();
        for h in handles {
            results.push(h.await.unwrap().unwrap());
        }

        let computed = computes.load(Ordering::SeqCst);
        assert!(computed >= 1, "at least one request must actually compute");
        assert!(
            computed < N,
            "burst should coalesce: {computed} of {N} requests computed (no coalescing)"
        );
        // The latest request always gets a freshly computed value; superseded
        // ones get either the cached value or None, but never block forever.
        assert!(
            results.iter().any(|r| r.is_some()),
            "at least one request must return a result"
        );
    }

    /// Requests for *different* files are not serialised against each other:
    /// distinct `(kind, uri)` keys each compute independently.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn coalesced_whole_file_is_per_uri() {
        let backend = Arc::new(Backend::new_test());
        let computes = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for i in 0..4 {
            let b = Arc::clone(&backend);
            let c = Arc::clone(&computes);
            let uri = format!("file:///file{i}.php");
            handles.push(tokio::spawn(async move {
                b.coalesced_whole_file("test_kind", &uri, move || {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok(Some(i))
                })
                .await
            }));
        }
        for h in handles {
            let _ = h.await.unwrap().unwrap();
        }

        assert_eq!(
            computes.load(Ordering::SeqCst),
            4,
            "each distinct file must compute independently"
        );
    }
}
