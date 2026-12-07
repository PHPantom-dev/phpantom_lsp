//! Document lifecycle: what the `did_open` / `did_change` / `did_save` /
//! `did_close` / `did_change_watched_files` notifications do.
//!
//! The `LanguageServer` trait methods in `server.rs` delegate straight here.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::server::{run_blocking_cancel_safe, spawn_blocking_detached};

impl Backend {
    pub(crate) async fn on_did_open(&self, params: DidOpenTextDocumentParams) {
        let doc = params.text_document;
        let uri = doc.uri.to_string();
        let text = Arc::new(doc.text);

        // Track files opened with languageId "blade" so they get
        // Blade preprocessing even without a .blade.php extension.
        if doc.language_id.as_str() == "blade" && !crate::blade::is_blade_file(&uri) {
            self.blade.uris.write().insert(uri.clone());
        }

        self.open_files
            .write()
            .insert(uri.clone(), Arc::clone(&text));

        // A template the workspace walk has not seen, one just created to
        // fix a name nothing declared, makes that name declared.
        let template_names = crate::twig::roots::is_candidate_uri(&uri)
            .then(|| self.twig_template_names())
            .flatten();

        // A file that can be a Twig template is one only once root
        // discovery has seen what it references.
        self.note_twig_source(&uri, &text);

        // Resource documents are not PHP source. Build a lightweight symbol
        // map so navigation, references, rename, and PHP declaration lenses
        // all consume the same indexed occurrences.
        if self.is_resource_uri(&uri) {
            self.update_resource_symbol_index(&uri, &text);
            self.rediagnose_template_namers(template_names);
            if self.has_resource_diagnostics(&uri) {
                self.schedule_diagnostics_on_open(uri.clone());
            }
            self.log(MessageType::Info, format!("Opened resource file: {}", uri))
                .await;
            return;
        }

        // Parse and update AST map, use map, and namespace map.  Under the
        // parse lock, so a re-parse from disk queued by closing the file
        // just before cannot publish over it.
        {
            let parse_lock = self.buffer_parse_lock(&uri);
            let _parse_guard = parse_lock.lock();
            self.update_ast(&uri, &text);
        }
        // An HTML file that is no template may still have moved the roots
        // the templates are named from.
        self.rediagnose_template_namers(template_names);

        // Opening a Blade template is the discrete point where its
        // call-site variable inference runs (update_ast itself only
        // reads the cached set).  On a blocking thread: inference
        // resolves passed-expression types in caller files, which can
        // lazily parse other files.
        if self.is_blade_file(&uri) {
            if self.sync_ast_updates {
                self.reinfer_blade_and_its_renders(&uri, &text);
            } else {
                let backend = self.clone_for_blocking();
                let blade_uri = uri.clone();
                let content = Arc::clone(&text);
                spawn_blocking_detached("did_open blade inference", move || {
                    backend.reinfer_blade_and_its_renders(&blade_uri, &content);
                });
            }
        }

        if self.affects_tempest_inference(&uri) {
            if self.sync_ast_updates {
                self.refresh_tempest_inference_after_edit(&uri);
            } else {
                let backend = self.clone_for_blocking();
                let uri = uri.clone();
                spawn_blocking_detached("did_open Tempest inference", move || {
                    backend.refresh_tempest_inference_after_edit(&uri);
                });
            }
        }

        // Baseline for the first save: without it, that save would have to
        // re-diagnose every open file to be safe.
        self.capture_declaration_baseline(&uri);

        // Schedule diagnostics asynchronously so that the first-open
        // response is not blocked by lazy stub parsing (which can take
        // tens of seconds when many class references trigger cache-miss
        // parses).
        self.schedule_diagnostics_on_open(uri.clone());

        // Opening a file is a discrete event (not a per-keystroke one),
        // and the buffer matches what is on disk, so it is a safe and
        // useful point to run the external tools.  Without this the user
        // would see no PHPStan/PHPCS/Mago diagnostics until the first
        // save.  (During editing they are gated to save only; see
        // `did_save`.)
        self.schedule_external_diagnostics(uri.clone());

        self.log(MessageType::Info, format!("Opened file: {}", uri))
            .await;
    }

    pub(crate) async fn on_did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params
            .text_document
            .text_document_identifier
            .uri
            .to_string();

        if params.content_changes.is_empty() {
            return;
        }

        // Apply incremental edits to the current content.
        // Each change event either has a range (incremental) or replaces
        // the entire document (range is None).
        let text = {
            let open_files = self.open_files.read();
            let mut current = open_files
                .get(&uri)
                .map(|s| s.to_string())
                .unwrap_or_default();
            drop(open_files);

            for change in &params.content_changes {
                match change {
                    TextDocumentContentChangeEvent::TextDocumentContentChangePartial(partial) => {
                        let range = partial.range;
                        let start =
                            crate::text_position::position_to_byte_offset(&current, range.start);
                        let end =
                            crate::text_position::position_to_byte_offset(&current, range.end);
                        // A range whose start lies after its end would panic
                        // `replace_range`, and this runs on the service loop
                        // where a panic takes the whole server down.
                        let (start, end) = (start.min(end), start.max(end));
                        current.replace_range(start..end, &partial.text);
                    }
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        whole,
                    ) => {
                        // Full content replacement (fallback)
                        current = whole.text.clone();
                    }
                }
            }
            Arc::new(current)
        };

        self.open_files
            .write()
            .insert(uri.clone(), Arc::clone(&text));

        // A resource document is re-scanned the same way a PHP file is
        // re-parsed: on a blocking task, and only if the buffer it was
        // queued for is still the current one.  Scanning a large XML on the
        // service loop for every keystroke would stall interactive
        // requests, and refreshing lenses per keystroke would make the
        // client re-pull them faster than it can render them.  A
        // template's names and a validation mapping's options are judged
        // against the scan, so their diagnostics follow it.
        if self.is_resource_uri(&uri) {
            if self.sync_ast_updates {
                self.update_resource_symbol_index(&uri, &text);
                if self.has_resource_diagnostics(&uri) {
                    self.schedule_diagnostics(uri);
                }
                return;
            }
            self.edit_awaiting_parse(&uri, &text);
            let backend = self.clone_for_blocking();
            tokio::spawn(async move {
                let refresh_backend = backend.clone_for_blocking();
                let (parsed_uri, parsed_text) = (uri.clone(), Arc::clone(&text));
                let committed = run_blocking_cancel_safe("did_change resource scan", move || {
                    let is_latest_text = backend
                        .open_files
                        .read()
                        .get(&uri)
                        .is_some_and(|current| Arc::ptr_eq(current, &text));
                    if !is_latest_text {
                        return false;
                    }
                    backend.update_resource_symbol_index(&uri, &text);
                    if backend.has_resource_diagnostics(&uri) {
                        backend.schedule_diagnostics(uri);
                    }
                    true
                })
                .await;
                refresh_backend.edit_parsed(&parsed_uri, &parsed_text);

                if committed == Some(true) {
                    refresh_backend.request_code_lens_refresh().await;
                }
            });
            return;
        }

        // Re-parse in a blocking background task so typing does not
        // monopolize the LSP service loop.
        //
        // Until this task completes, the published parse describes older
        // text.  A request that answers from it waits for this task, or
        // parses the buffer itself (`parse_pending_edit`); one the client
        // re-asks on every keystroke declines instead
        // (`with_current_symbol_map`) and is refreshed once this commits.
        if self.sync_ast_updates {
            self.update_ast(&uri, &text);
            if self.affects_tempest_inference(&uri) {
                self.refresh_tempest_inference_after_edit(&uri);
            }
            self.schedule_diagnostics(uri.clone());
        } else {
            self.edit_awaiting_parse(&uri, &text);
            let backend = self.clone_for_blocking();
            tokio::spawn(async move {
                let refresh_backend = backend.clone_for_blocking();
                let uri_for_diagnostics = uri.clone();
                let (parsed_uri, parsed_text) = (uri.clone(), Arc::clone(&text));
                let committed = run_blocking_cancel_safe("did_change parse", move || {
                    let parse_lock = backend.buffer_parse_lock(&uri);
                    let _parse_guard = parse_lock.lock();
                    let is_latest_text = backend
                        .open_files
                        .read()
                        .get(&uri)
                        .is_some_and(|current| Arc::ptr_eq(current, &text));
                    if !is_latest_text {
                        return false;
                    }

                    // A request that could not wait for this task may have
                    // parsed the text already (see `parse_pending_edit`).
                    // What follows the parse is still this task's to do.
                    if !backend.parsed_from_buffer(&uri, &text) {
                        let started = std::time::Instant::now();
                        backend.update_ast(&uri, &text);
                        let elapsed = started.elapsed();
                        if elapsed >= std::time::Duration::from_millis(100) {
                            tracing::debug!(
                                target: "performance",
                                "PHPantom: didChange parse took {:?}",
                                elapsed
                            );
                        }
                    }
                    // Republishing a view takes its parse lock, this one
                    // included, to parse the buffer as it is by then.
                    drop(_parse_guard);
                    if backend.affects_tempest_inference(&uri) {
                        backend.refresh_tempest_inference_after_edit(&uri);
                    }
                    backend.schedule_diagnostics(uri_for_diagnostics);
                    true
                })
                .await;
                refresh_backend.edit_parsed(&parsed_uri, &parsed_text);

                // A new symbol map was committed.  Tokens the editor already
                // holds were computed from the pre-edit map (the
                // semanticTokens request usually races ahead of this
                // background parse), so ask for a re-pull.
                if committed == Some(true) {
                    refresh_backend.request_semantic_tokens_refresh().await;
                    refresh_backend.request_inlay_hint_refresh().await;
                    refresh_backend.request_code_lens_refresh().await;
                }
            });
        }
    }

    pub(crate) async fn on_did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri.to_string();
        self.note_tempest_php_change(&uri);

        self.open_files.write().remove(&uri);
        self.clear_declaration_baseline(&uri);

        // Drop coalescing state for this file so the maps don't grow unbounded
        // across an editing session.
        self.whole_file_coalesce.forget_uri(&uri);

        if self.is_resource_uri(&uri) {
            if let Some(content) = self.get_file_content(&uri) {
                self.update_resource_symbol_index(&uri, &content);
            } else {
                // A buffer never saved leaves no file behind.
                self.note_drupal_config_document(&uri, None);
                self.clear_file_maps(&uri);
            }
        } else if let Some(path) = self.workspace_index_path(&uri) {
            // A workspace file stays in the index once closed, as the file
            // on disk rather than the buffer: unsaved edits are discarded
            // with the buffer, and the references it made keep counting.
            // The re-parse (and the Laravel refreshes `update_ast` runs
            // for a provider or config file) goes to a blocking task, as
            // `did_change` does, so closing a file does not stall the
            // service loop.
            let reparse =
                move |backend: &Backend, uri: &str| match crate::util::read_php_source(&path) {
                    Some(content) => {
                        backend.update_ast(uri, &content);
                        if backend.affects_tempest_inference(uri) {
                            backend.refresh_tempest_inference_after_edit(uri);
                        }
                        backend.put_to_sleep([uri]);
                    }
                    None => {
                        let tempest = backend.affects_tempest_inference(uri);
                        backend.forget_closed_file(uri);
                        if tempest {
                            backend.refresh_tempest_inference_after_edit(uri);
                        }
                    }
                };
            if self.sync_ast_updates {
                reparse(self, &uri);
                self.did_change_parse_locks.lock().remove(&uri);
            } else {
                let backend = self.clone_for_blocking();
                let uri = uri.clone();
                tokio::spawn(async move {
                    run_blocking_cancel_safe("did_close parse", move || {
                        // Under the parse lock an edit's parse holds, so the
                        // parse of a buffer edited just before closing it
                        // cannot publish over this one, and a reopen parses
                        // after this one or makes it skip.
                        let parse_lock = backend.buffer_parse_lock(&uri);
                        let _parse_guard = parse_lock.lock();
                        // The file was reopened before this ran; its buffer
                        // is the truth now and `did_change` owns the parse.
                        if backend.open_files.read().contains_key(&uri) {
                            return;
                        }
                        reparse(&backend, &uri);
                        backend.did_change_parse_locks.lock().remove(&uri);
                    })
                    .await;
                });
            }
        } else {
            self.did_change_parse_locks.lock().remove(&uri);
            let tempest = self.affects_tempest_inference(&uri);
            self.forget_closed_file(&uri);
            if tempest {
                self.refresh_tempest_inference_after_edit(&uri);
            }
        }

        // Clear diagnostics so stale warnings don't linger after the file is closed
        self.clear_diagnostics_for_file(&uri).await;

        self.log(MessageType::Info, format!("Closed file: {}", uri))
            .await;
    }

    pub(crate) async fn on_did_save(&self, params: DidSaveTextDocumentParams) {
        let uri = params.text_document.uri.to_string();
        let is_resource = self.is_resource_uri(&uri);

        if let Some(text) = params.text {
            let text = Arc::new(text);
            self.open_files
                .write()
                .insert(uri.clone(), Arc::clone(&text));
            if is_resource {
                self.update_resource_symbol_index(&uri, &text);
            } else {
                let parse_lock = self.buffer_parse_lock(&uri);
                let _parse_guard = parse_lock.lock();
                self.update_ast(&uri, &text);
            }
        }

        if is_resource {
            return;
        }

        // A file that can be a Twig template but is none yet may have just
        // started naming one, which can make it a template.  Its edits are
        // only read for that once saved.
        if self.is_twig_project() && crate::twig::roots::is_candidate_uri(&uri) {
            let content = self.open_files.read().get(&uri).cloned();
            if let Some(content) = content {
                self.update_resource_symbol_index(&uri, &content);
            }
            return;
        }

        if uri.ends_with("/Pest.php") {
            self.invalidate_pest_config();
        }
        self.note_yii_config_change(&uri);

        // A save is a reliable sync point: re-diagnose the saved file
        // and all other open files.  This catches cross-file changes
        // (e.g. a function signature change in test2.php that affects
        // diagnostics in test.php) and provides a fallback for editors
        // (like Neovim) where didChange alone may not trigger a
        // visible diagnostic refresh.  The saved file gets a full slow
        // pass rather than one built on the last.
        self.request_full_slow_pass(std::slice::from_ref(&uri));
        self.schedule_diagnostics(uri.clone());
        self.schedule_diagnostics_for_open_files(&uri);

        // If the saved file passes data to Blade templates, re-run
        // call-site inference for those templates so a changed `view()`
        // call is reflected without waiting for the template's next
        // parse.  Runs on a blocking thread: inference resolves the
        // passed expressions' types, which can parse other files.
        {
            let backend = self.clone_for_blocking();
            let caller_uri = uri.clone();
            spawn_blocking_detached("did_save blade inference", move || {
                backend.refresh_blade_inference_for_caller(&caller_uri);
                backend.refresh_tempest_inference();
            });
        }

        // External tools (PHPStan, PHPCS, Mago) are expensive and
        // serialized, so they are only triggered on save — not on
        // every keystroke.  This is the only place they are scheduled.
        self.schedule_external_diagnostics(uri);
    }

    pub(crate) async fn on_did_change_watched_files(&self, params: DidChangeWatchedFilesParams) {
        let workspace_root = self.workspace.workspace_root.read().clone();
        let Some(root) = workspace_root else {
            return;
        };

        // The whole batch is filtered and reindexed on a blocking thread.  A
        // refocused editor can deliver hundreds of KiB of events in one
        // notification; awaiting the blocking task yields to the LSP message
        // loop, so the server keeps draining hover, completion, and
        // diagnostic requests instead of freezing until the batch is handled.
        let backend = self.clone_for_blocking();
        let did_work = run_blocking_cancel_safe("did_change_watched_files", move || {
            backend.apply_watched_file_changes(&params, &root)
        })
        .await
        .unwrap_or(false);

        // The batch queued the open files it can affect for a fresh pass;
        // ask the editor to re-pull so it does not keep what it has.
        if did_work {
            self.request_diagnostic_refresh().await;
            self.request_code_lens_refresh().await;
        }
    }
}
