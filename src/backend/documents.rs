//! Document lifecycle: what the `did_open` / `did_change` / `did_save` /
//! `did_close` / `did_change_watched_files` notifications do.
//!
//! The `LanguageServer` trait methods in `server.rs` delegate straight here.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::diagnostics::cross_file::DeclarationChange;
use crate::server::{run_blocking_cancel_safe, spawn_blocking_detached};

impl Backend {
    pub(crate) async fn on_did_open(&self, params: DidOpenTextDocumentParams) {
        let doc = params.text_document;
        let uri = doc.uri.to_string();
        let text = Arc::new(doc.text);

        self.note_blade_language(&uri, doc.language_id.as_str());

        self.open_files
            .write()
            .insert(uri.clone(), Arc::clone(&text));

        // A template the workspace walk has not seen, one just created to
        // fix a name nothing declared, makes that name declared.
        let template_names = crate::twig::is_template_candidate_uri(&uri)
            .then(|| self.twig_template_names())
            .flatten();

        // A file that can be a Twig template is one only once root
        // discovery has seen what it references.
        self.note_opened_twig_source(&uri);

        // Resource documents are not PHP source. Build a lightweight symbol
        // map so navigation, references, rename, and PHP declaration lenses
        // all consume the same indexed occurrences.
        if self.is_resource_uri(&uri) {
            self.refresh_resource_symbol_index(&uri);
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
        self.with_parse_lock(&uri, || self.update_ast(&uri, &text));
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

        let text = {
            let current = self.open_files.read().get(&uri).cloned();
            Arc::new(crate::text_position::apply_content_changes(
                current.as_deref().map_or("", |s| s.as_str()),
                &params.content_changes,
            ))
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
                self.index_resource_edit(&uri, &text);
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
                    if !backend.index_resource_edit(&uri, &text) {
                        return false;
                    }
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

        let buffer = self.open_files.write().remove(&uri);
        self.clear_declaration_baseline(&uri);

        // Drop coalescing state for this file so the maps don't grow unbounded
        // across an editing session.
        self.whole_file_coalesce.forget_uri(&uri);

        // What is indexed of the file follows the disk again: unsaved edits
        // are discarded with the buffer, and the references a workspace file
        // makes keep counting.  The re-read goes to a blocking task, as
        // `did_change` does, so closing a file, or waiting for the scan of
        // its last edit, does not stall the service loop.
        if self.sync_ast_updates {
            self.index_closed_file(&uri, buffer.as_deref());
        } else {
            let backend = self.clone_for_blocking();
            let uri = uri.clone();
            spawn_blocking_detached("did_close parse", move || {
                backend.index_closed_file(&uri, buffer.as_deref());
            });
        }

        // Clear diagnostics so stale warnings don't linger after the file is closed
        self.clear_diagnostics_for_file(&uri).await;

        self.log(MessageType::Info, format!("Closed file: {}", uri))
            .await;
    }

    /// Index a file that was just closed as it is on disk, or forget it
    /// when there is no such file or the workspace index does not cover it.
    /// `buffer` is the text the editor held for it.
    fn index_closed_file(&self, uri: &str, buffer: Option<&String>) {
        if self.is_resource_uri(uri) {
            self.refresh_resource_symbol_index(uri);
            return;
        }
        // A parse batch may have read the file before it was last saved, or
        // read the buffer, and publishes it now that the file is not open.
        // Not under the parse lock below, since this can wait for a batch.
        // A class lookup may be parsing the buffer too, and is waited for.
        self.parse_inflight.wait_until_released(uri);
        self.batch_reads.supersede([uri]);
        let Some(path) = self.workspace_index_path(uri) else {
            let tempest = self.affects_tempest_inference(uri);
            // Forgetting a file keeps the classes last parsed from it, so
            // they are read from disk once more first.
            let disk = crate::util::uri_to_path(uri)
                .filter(|path| path.is_file())
                .and_then(|path| crate::util::read_php_source(&path));
            if let Some(disk) = disk {
                self.with_parse_lock(uri, || {
                    if !self.open_files.read().contains_key(uri) {
                        self.update_ast(uri, &disk);
                    }
                });
            }
            self.let_go_of_closed_file(uri);
            if tempest || self.affects_tempest_inference(uri) {
                self.refresh_tempest_inference_after_edit(uri);
            }
            return;
        };
        // Under the parse lock an edit's parse holds, so the parse of a
        // buffer edited just before closing it cannot publish over this
        // one, and a reopen parses after this one or makes it skip.
        let mut discarded = None;
        let tempest = self.with_parse_lock(uri, || {
            // The file was reopened before this ran; its buffer is the truth
            // now and `did_open` and `did_change` own the parse.
            if self.open_files.read().contains_key(uri) {
                return false;
            }
            let tempest = self.affects_tempest_inference(uri);
            let content = crate::util::read_php_source(&path);
            // Closed files may have been diagnosed against the buffer.
            if self.keeps_closed_files_diagnosed() {
                let mut before = self.diag.closed_files.take_unsaved_seen(uri);
                if content.as_ref() != buffer {
                    before.push(Arc::new(self.declarations_for_uri(uri)));
                }
                discarded = (!before.is_empty()).then_some(before);
            }
            match content {
                Some(content) => {
                    self.update_ast(uri, &content);
                }
                None => self.forget_closed_file(uri),
            }
            tempest || self.affects_tempest_inference(uri)
        });
        if let Some(before) = discarded {
            let after = Arc::new(self.declarations_for_uri(uri));
            self.refresh_closed_files_after(uri, DeclarationChange { before, after });
        }
        // Republishing a view takes its parse lock, so not under this one.
        if tempest {
            self.refresh_tempest_inference_after_edit(uri);
        }
        // After the refresh, which reads the parse this lets go of.
        self.with_parse_lock(uri, || self.put_to_sleep([uri]));
    }

    pub(crate) async fn on_did_save(&self, params: DidSaveTextDocumentParams) {
        let uri = params.text_document.uri.to_string();
        let is_resource = self.is_resource_uri(&uri);
        // An editor that does not watch files reports a saved package file
        // only here.
        self.forget_package_files_under(crate::util::uri_to_path(&uri).into_iter());

        if let Some(text) = params.text {
            let text = Arc::new(text);
            self.open_files
                .write()
                .insert(uri.clone(), Arc::clone(&text));
            if is_resource {
                self.refresh_resource_symbol_index(&uri);
                // An edit still waiting for its scan finds its text
                // replaced and leaves the pass it would queue to this.
                if self.has_resource_diagnostics(&uri) {
                    self.schedule_diagnostics(uri.clone());
                }
            } else {
                self.with_parse_lock(&uri, || self.update_ast(&uri, &text));
            }
        }

        if is_resource {
            return;
        }

        // A file that can be a Twig template but is none yet may have just
        // started naming one, which can make it a template.  Its edits are
        // only read for that once saved.
        if self.is_twig_project() && crate::twig::is_template_candidate_uri(&uri) {
            if self.open_files.read().contains_key(&uri) {
                self.refresh_resource_symbol_index(&uri);
            }
            return;
        }

        if uri.ends_with("/Pest.php") {
            self.invalidate_pest_config();
        }
        self.note_yii_config_change(&uri);
        // What a saved file declares can change what the code rendering a
        // WooCommerce template hands it.
        self.forget_wordpress_template_variables();

        // A save is a reliable sync point: re-diagnose the saved file
        // and all other open files.  This catches cross-file changes
        // (e.g. a function signature change in test2.php that affects
        // diagnostics in test.php) and provides a fallback for editors
        // (like Neovim) where didChange alone may not trigger a
        // visible diagnostic refresh.  The saved file gets a full slow
        // pass rather than one built on the last.
        self.request_full_slow_pass(std::slice::from_ref(&uri));
        self.schedule_diagnostics(uri.clone());
        self.schedule_diagnostics_after_save(&uri);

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
