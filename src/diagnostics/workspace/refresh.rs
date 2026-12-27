//! Keeping the diagnostics of closed files current after the pass.
//!
//! The pass diagnoses every file once.  From then on a save, a change on
//! disk, or a buffer closed without saving queues the closed files it can
//! affect (see [`cross_file`](crate::diagnostics::cross_file)), and a
//! background task diagnoses them on the pass's own worker pool.
//!
//! The pass and the refreshes behind it take turns, so an older result is
//! never stored over a newer one, and whatever is queued while one runs is
//! diagnosed after it.  A file being diagnosed while a change is applied
//! may have read either side of it, so it is queued again.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tower_lsp_server::gen_lsp_types::Diagnostic;

use crate::Backend;
use crate::atom::{Atom, atom};
use crate::diagnostics::cross_file::{DeclarationChange, FileDeclarations};
use crate::diagnostics::ignore_rules::CompiledIgnoreRule;
use crate::progress::ScanProgress;

/// How long the queue has to stay unchanged before a refresh starts, so
/// that saving several files at once is one refresh.
const REFRESH_DEBOUNCE: Duration = Duration::from_millis(250);

/// What the closed files' diagnostics were computed from, and which of
/// them are owed a new look.
#[derive(Default)]
pub(crate) struct ClosedFileRefresh {
    /// Held by the pass, and by the task draining `queue`.
    pub(super) running: tokio::sync::Mutex<()>,
    queue: Mutex<RefreshQueue>,
    /// Counts the changes files are queued for.  See
    /// [`Backend::diagnose_closed_file`].
    changes: AtomicU64,
    /// For each closed file, the other files whose function or method
    /// bodies its diagnostics read.  Files that read none have no entry.
    bodies_read_from: Mutex<HashMap<Atom, Box<[Atom]>>>,
    /// What open files declared in their buffers while closed files were
    /// being diagnosed, where that is not what they declared when last
    /// opened or saved.  The next save has to be compared with these too.
    unsaved_seen: Mutex<HashMap<String, Vec<Arc<FileDeclarations>>>>,
}

#[derive(Default)]
struct RefreshQueue {
    uris: HashSet<String>,
    /// Every closed file is queued, whatever `uris` holds.
    every_file: bool,
    /// Whether a task that will drain the queue exists.
    scheduled: bool,
    /// Moves whenever something is queued.
    revision: u64,
    /// Files whose analysis did not finish.  Each attempt costs a worker,
    /// so they are left out until they change themselves.
    given_up: HashSet<String>,
}

impl RefreshQueue {
    fn is_empty(&self) -> bool {
        self.uris.is_empty() && !self.every_file
    }
}

impl ClosedFileRefresh {
    /// The closed files whose diagnostics read a body in any of `uris`.
    pub(crate) fn readers_of(&self, uris: &[&str]) -> HashSet<String> {
        let uris: Vec<Atom> = uris.iter().map(|uri| atom(uri)).collect();
        self.bodies_read_from
            .lock()
            .iter()
            .filter(|(_, read)| read.iter().any(|uri| uris.contains(uri)))
            .map(|(reader, _)| reader.to_string())
            .collect()
    }

    /// Replace what the diagnostics of `uri` read.
    pub(super) fn record_bodies_read(&self, uri: &str, read: HashSet<String>) {
        let mut map = self.bodies_read_from.lock();
        if read.is_empty() {
            map.remove(&atom(uri));
        } else {
            map.insert(atom(uri), read.iter().map(|uri| atom(uri)).collect());
        }
    }

    /// Forget a file that no longer exists.
    pub(super) fn forget(&self, uri: &str) {
        self.bodies_read_from.lock().remove(&atom(uri));
        self.queue.lock().given_up.remove(uri);
    }

    /// Forget everything, when the pass is switched off.
    pub(super) fn clear(&self) {
        self.forget_queue();
        self.bodies_read_from.lock().clear();
        self.unsaved_seen.lock().clear();
    }

    /// Drop what is queued, when every file is about to be diagnosed.
    pub(super) fn forget_queue(&self) {
        let mut queue = self.queue.lock();
        queue.uris.clear();
        queue.every_file = false;
        queue.given_up.clear();
    }

    /// Leave `uri` out of later refreshes: its analysis did not finish.
    pub(super) fn give_up_on(&self, uri: &str) {
        self.queue.lock().given_up.insert(uri.to_string());
    }

    /// Undo [`Self::give_up_on`] for files that changed themselves.
    fn give_another_try<S: AsRef<str>>(&self, uris: &[S]) {
        let mut queue = self.queue.lock();
        for uri in uris {
            queue.given_up.remove(uri.as_ref());
        }
    }

    pub(crate) fn note_unsaved_seen(&self, uri: &str, declarations: Arc<FileDeclarations>) {
        let mut seen = self.unsaved_seen.lock();
        let seen = seen.entry(uri.to_string()).or_default();
        if !seen.iter().any(|known| known.same_as(&declarations)) {
            seen.push(declarations);
        }
    }

    /// Take the unsaved declarations of `uri` closed files were diagnosed
    /// against.
    pub(crate) fn take_unsaved_seen(&self, uri: &str) -> Vec<Arc<FileDeclarations>> {
        self.unsaved_seen.lock().remove(uri).unwrap_or_default()
    }

    fn queue(&self, uris: impl IntoIterator<Item = String>) {
        let mut queue = self.queue.lock();
        let before = queue.uris.len();
        queue.uris.extend(uris);
        if queue.uris.len() != before {
            queue.revision += 1;
        }
    }

    fn revision(&self) -> u64 {
        self.queue.lock().revision
    }

    /// Whether the caller has to start the task that drains the queue.
    fn claim_scheduling(&self) -> bool {
        let mut queue = self.queue.lock();
        !queue.is_empty() && !std::mem::replace(&mut queue.scheduled, true)
    }

    /// Take what is queued, or `None`, ending the draining task's claim,
    /// when nothing is.
    fn take_queued(&self) -> Option<Queued> {
        let mut queue = self.queue.lock();
        if queue.is_empty() {
            queue.scheduled = false;
            return None;
        }
        let uris = std::mem::take(&mut queue.uris);
        Some(if std::mem::take(&mut queue.every_file) {
            Queued::EveryFile
        } else {
            Queued::Files(uris)
        })
    }
}

enum Queued {
    EveryFile,
    Files(HashSet<String>),
}

impl Backend {
    /// Whether closed files have diagnostics to keep current.
    pub(crate) fn keeps_closed_files_diagnosed(&self) -> bool {
        self.diag
            .workspace_diag_pass_started
            .load(Ordering::Acquire)
    }

    /// Diagnose the closed files that `change`, made to `uri` by a save or
    /// by discarding its buffer, can affect.
    ///
    /// Narrowing the project down to them reads the whole reference index,
    /// so it is left to a blocking thread.
    pub(crate) fn refresh_closed_files_after(&self, uri: &str, change: DeclarationChange) {
        if !self.keeps_closed_files_diagnosed() {
            return;
        }
        if self.sync_ast_updates || tokio::runtime::Handle::try_current().is_err() {
            self.queue_closed_files_affected_by(&[uri], &change);
            return;
        }
        let backend = self.clone_for_blocking();
        let uri = uri.to_string();
        crate::server::spawn_blocking_detached("closed file refresh", move || {
            backend.queue_closed_files_affected_by(&[&uri], &change);
        });
    }

    /// Queue the closed files that `change`, made to `changed_uris`, can
    /// affect.  The change has to be in the index already.
    pub(crate) fn queue_closed_files_affected_by(
        &self,
        changed_uris: &[&str],
        change: &DeclarationChange,
    ) {
        if !self.keeps_closed_files_diagnosed() {
            return;
        }
        // Before the bodies read are looked at: a file being diagnosed
        // either has its reads recorded by then or sees the count move.
        self.diag
            .closed_files
            .changes
            .fetch_add(1, Ordering::SeqCst);
        self.diag.closed_files.give_another_try(changed_uris);
        let readers = self.diag.closed_files.readers_of(changed_uris);
        let affected =
            self.narrow_to_affected(self.workspace_diagnostic_target_uris(), &readers, change);
        self.queue_closed_files(affected);
    }

    /// Diagnose closed files that changed on disk, whatever they declare.
    pub(crate) fn queue_changed_closed_files(&self, uris: &[String]) {
        self.diag.closed_files.give_another_try(uris);
        self.queue_closed_files(uris.iter().cloned());
    }

    /// Diagnose `uris` again in the background.  Those that are open, or
    /// that the pass leaves alone, are skipped when their turn comes.
    pub(crate) fn queue_closed_files(&self, uris: impl IntoIterator<Item = String>) {
        if !self.keeps_closed_files_diagnosed() {
            return;
        }
        self.diag.closed_files.queue(uris);
        self.start_closed_file_refresh();
    }

    /// Diagnose every closed file again, after a change that cannot be
    /// narrowed to the files naming what it touched.
    pub(crate) fn queue_every_closed_file(&self) {
        if !self.keeps_closed_files_diagnosed() {
            return;
        }
        self.diag
            .closed_files
            .changes
            .fetch_add(1, Ordering::SeqCst);
        {
            let mut queue = self.diag.closed_files.queue.lock();
            queue.every_file = true;
            queue.revision += 1;
        }
        self.start_closed_file_refresh();
    }

    /// Start the task that drains the queue, unless there is one or
    /// nothing is queued.
    pub(super) fn start_closed_file_refresh(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if !self.diag.closed_files.claim_scheduling() {
            return;
        }
        let backend = self.clone_for_blocking();
        runtime.spawn(async move { backend.drain_closed_file_queue().await });
    }

    async fn drain_closed_file_queue(&self) {
        let closed_files = &self.diag.closed_files;
        let _running = closed_files.running.lock().await;
        loop {
            loop {
                let before = closed_files.revision();
                tokio::time::sleep(REFRESH_DEBOUNCE).await;
                if closed_files.revision() == before {
                    break;
                }
            }
            let Some(queued) = closed_files.take_queued() else {
                return;
            };
            if self.workspace_pass_stopping() {
                continue;
            }
            let mut uris = match queued {
                Queued::EveryFile => {
                    // Such a change usually cleared the resolved classes.
                    self.eager_populate_resolved_classes().await;
                    self.workspace_diagnostic_target_uris()
                }
                Queued::Files(uris) => {
                    let mut uris: Vec<String> = uris.into_iter().collect();
                    {
                        let open = self.open_files.read();
                        uris.retain(|uri| !open.contains_key(uri));
                    }
                    uris.retain(|uri| self.published_symbol_map(uri).is_some());
                    self.retain_workspace_diagnostic_uris(&mut uris);
                    uris
                }
            };
            {
                let queue = closed_files.queue.lock();
                uris.retain(|uri| !queue.given_up.contains(uri));
            }
            if uris.is_empty() {
                continue;
            }
            let count = uris.len();
            let started = std::time::Instant::now();
            self.diagnose_closed_files(uris, &ScanProgress::new()).await;
            tracing::debug!(
                target: "performance",
                "PHPantom: refreshed {count} closed files in {:?}",
                started.elapsed()
            );
        }
    }

    /// [`Backend::collect_workspace_file_diagnostics`], queueing the file
    /// again when a change was applied meanwhile: the result may predate
    /// it, and what the file read was not recorded yet when the files the
    /// change affects were worked out.
    ///
    /// The caller sees to it that the queue is drained: the workers this
    /// runs on have no runtime to start that from.
    pub(super) fn diagnose_closed_file(
        &self,
        uri: &str,
        ignore_rules: &[CompiledIgnoreRule],
    ) -> Option<Vec<Diagnostic>> {
        let closed_files = &self.diag.closed_files;
        let before = closed_files.changes.load(Ordering::SeqCst);
        let diagnostics = self.collect_workspace_file_diagnostics(uri, ignore_rules);
        if closed_files.changes.load(Ordering::SeqCst) != before {
            closed_files.queue([uri.to_string()]);
        }
        diagnostics
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::*;

    /// An indexed workspace of `files` whose pass has run.
    async fn diagnosed(files: &[(&str, &str)]) -> (tempfile::TempDir, Backend) {
        let dir = tempfile::tempdir().expect("temp dir");
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text).expect("file");
        }
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        backend.set_config(
            toml::from_str("[diagnostics]\nworkspace = true\nworkspace-external = false\n")
                .unwrap(),
        );
        backend.ensure_workspace_indexed();
        backend.init_complete.store(true, Ordering::Release);
        backend.run_workspace_diagnostics().await;
        (dir, backend)
    }

    fn uri(dir: &tempfile::TempDir, name: &str) -> String {
        crate::util::path_to_uri(&dir.path().join(name))
    }

    fn codes(backend: &Backend, uri: &str) -> Vec<String> {
        let merged = backend.diag.workspace_diags.lock().merged(uri);
        merged
            .into_iter()
            .filter_map(|diagnostic| match diagnostic.code {
                Some(Code::String(code)) => Some(code),
                _ => None,
            })
            .collect()
    }

    /// Wait until nothing is queued or running.
    async fn settle(backend: &Backend) {
        let settled = async {
            while backend.diag.closed_files.queue.lock().scheduled {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(60), settled)
            .await
            .expect("the refresh ends");
    }

    async fn open(backend: &Backend, uri: &str, text: &str) {
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.parse().unwrap(),
                    language_id: LanguageKind::from("php"),
                    version: 1,
                    text: text.to_string(),
                },
            })
            .await;
    }

    async fn edit(backend: &Backend, uri: &str, text: &str) {
        backend
            .did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    version: 2,
                    text_document_identifier: TextDocumentIdentifier {
                        uri: uri.parse().unwrap(),
                    },
                },
                content_changes: vec![
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        TextDocumentContentChangeWholeDocument {
                            text: text.to_string(),
                        },
                    ),
                ],
            })
            .await;
    }

    async fn save(backend: &Backend, uri: &str) {
        backend
            .did_save(DidSaveTextDocumentParams {
                text_document: TextDocumentIdentifier {
                    uri: uri.parse().unwrap(),
                },
                text: None,
            })
            .await;
    }

    async fn close(backend: &Backend, uri: &str) {
        backend
            .did_close(DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier {
                    uri: uri.parse().unwrap(),
                },
            })
            .await;
    }

    async fn changed_on_disk(backend: &Backend, dir: &tempfile::TempDir, names: &[&str]) {
        backend
            .did_change_watched_files(DidChangeWatchedFilesParams {
                changes: names
                    .iter()
                    .map(|name| FileEvent {
                        uri: uri(dir, name).parse().unwrap(),
                        kind: FileChangeType::Changed,
                    })
                    .collect(),
            })
            .await;
    }

    const SHAPE: &str = "<?php\ninterface Shape { public function area(): int; }\n";
    const RENAMED: &str = "<?php\ninterface Shape { public function size(): int; }\n";
    const CALLER: &str =
        "<?php\nclass Caller { public function run(Shape $s): int { return $s->area(); } }\n";

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn saving_a_renamed_method_reports_and_clears_its_closed_callers() {
        let (dir, backend) = diagnosed(&[("Shape.php", SHAPE), ("Caller.php", CALLER)]).await;
        let (shape, caller) = (uri(&dir, "Shape.php"), uri(&dir, "Caller.php"));
        assert!(codes(&backend, &caller).is_empty());

        open(&backend, &shape, SHAPE).await;
        edit(&backend, &shape, RENAMED).await;
        save(&backend, &shape).await;
        settle(&backend).await;
        assert_eq!(codes(&backend, &caller), ["unknown_member"]);

        edit(&backend, &shape, SHAPE).await;
        save(&backend, &shape).await;
        settle(&backend).await;
        assert!(codes(&backend, &caller).is_empty());
    }

    /// `wrap()` declares a bare `Box`, so its body is read for the type
    /// argument: a save that leaves every declaration alone still reaches
    /// the closed file that calls it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn saving_a_body_reaches_the_closed_files_that_read_it() {
        let service = |class: &str| {
            format!(
                "<?php\nclass Service {{\n    public function wrap(int $n): Box {{ return new Box(new {class}()); }}\n}}\n"
            )
        };
        let caller = "<?php\nclass Caller {\n    public function build(Service $s) { return $s->wrap(1); }\n    public function run(Service $s): void { $this->build($s)->get()->ring(); }\n}\n";
        let (dir, backend) = diagnosed(&[
            (
                "Box.php",
                "<?php\n/** @template T */\nclass Box {\n    /** @param T $item */\n    public function __construct(private $item) {}\n    /** @return T */\n    public function get() { return $this->item; }\n}\n",
            ),
            (
                "Bell.php",
                "<?php\nclass Bell { public function ring(): void {} }\n",
            ),
            ("Drum.php", "<?php\nclass Drum {}\n"),
            ("Service.php", &service("Bell")),
            ("Caller.php", caller),
        ])
        .await;
        let (service_uri, caller_uri) = (uri(&dir, "Service.php"), uri(&dir, "Caller.php"));
        assert!(codes(&backend, &caller_uri).is_empty());
        assert!(
            backend
                .diag
                .closed_files
                .readers_of(&[&service_uri])
                .contains(&caller_uri)
        );

        open(&backend, &service_uri, &service("Bell")).await;
        edit(&backend, &service_uri, &service("Drum")).await;
        save(&backend, &service_uri).await;
        settle(&backend).await;
        assert_eq!(codes(&backend, &caller_uri), ["unknown_member"]);
    }

    /// A save can arrive before the edit it saves is parsed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_save_ahead_of_its_edits_parse_waits_for_it() {
        let (dir, backend) = diagnosed(&[("Shape.php", SHAPE), ("Caller.php", CALLER)]).await;
        let (shape, caller) = (uri(&dir, "Shape.php"), uri(&dir, "Caller.php"));
        open(&backend, &shape, SHAPE).await;

        let text = Arc::new(RENAMED.to_string());
        backend
            .open_files
            .write()
            .insert(shape.clone(), Arc::clone(&text));
        backend.edit_awaiting_parse(&shape, &text);
        save(&backend, &shape).await;
        backend.update_ast(&shape, &text);
        backend.edit_parsed(&shape, &text);
        settle(&backend).await;
        assert_eq!(codes(&backend, &caller), ["unknown_member"]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn files_changed_on_disk_are_diagnosed_with_the_files_they_affect() {
        let (dir, backend) = diagnosed(&[
            ("Shape.php", SHAPE),
            ("Caller.php", CALLER),
            ("Other.php", "<?php\nclass Other {}\n"),
        ])
        .await;
        std::fs::write(dir.path().join("Shape.php"), RENAMED).unwrap();
        std::fs::write(
            dir.path().join("Other.php"),
            "<?php\nclass Other { public function f(): void { new Missing(); } }\n",
        )
        .unwrap();
        changed_on_disk(&backend, &dir, &["Shape.php", "Other.php"]).await;
        settle(&backend).await;
        assert_eq!(
            codes(&backend, &uri(&dir, "Caller.php")),
            ["unknown_member"]
        );
        assert!(codes(&backend, &uri(&dir, "Other.php")).contains(&"unknown_class".to_string()));
    }

    /// A save made while the pass, or an earlier refresh, holds the workers
    /// is diagnosed once they are free.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_save_while_a_pass_runs_is_diagnosed_after_it() {
        let (dir, backend) = diagnosed(&[("Shape.php", SHAPE), ("Caller.php", CALLER)]).await;
        let (shape, caller) = (uri(&dir, "Shape.php"), uri(&dir, "Caller.php"));
        let running = backend.diag.closed_files.running.lock().await;
        open(&backend, &shape, SHAPE).await;
        edit(&backend, &shape, RENAMED).await;
        save(&backend, &shape).await;
        tokio::time::sleep(REFRESH_DEBOUNCE * 2).await;
        assert!(codes(&backend, &caller).is_empty());

        drop(running);
        settle(&backend).await;
        assert_eq!(codes(&backend, &caller), ["unknown_member"]);
    }

    /// A refresh reads open files as they are in the editor.  When an edit
    /// it saw is thrown away, or undone before the save, the files judged
    /// by it are diagnosed again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_unsaved_edit_a_refresh_saw_is_taken_back() {
        for discard in [true, false] {
            let (dir, backend) = diagnosed(&[("Shape.php", SHAPE), ("Caller.php", CALLER)]).await;
            let (shape, caller) = (uri(&dir, "Shape.php"), uri(&dir, "Caller.php"));
            open(&backend, &shape, SHAPE).await;
            edit(&backend, &shape, RENAMED).await;
            backend.queue_closed_files([caller.clone()]);
            settle(&backend).await;
            assert_eq!(codes(&backend, &caller), ["unknown_member"]);

            if discard {
                close(&backend, &shape).await;
            } else {
                edit(&backend, &shape, SHAPE).await;
                save(&backend, &shape).await;
            }
            settle(&backend).await;
            assert!(codes(&backend, &caller).is_empty(), "discard: {discard}");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_change_applied_while_a_file_is_diagnosed_queues_it_again() {
        let (dir, backend) = diagnosed(&[("Caller.php", CALLER)]).await;
        let caller = uri(&dir, "Caller.php");
        let queued = |backend: &Backend| backend.diag.closed_files.queue.lock().uris.clone();

        backend.diagnose_closed_file(&caller, &[]);
        assert!(queued(&backend).is_empty());

        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(Ordering::Acquire) {
                    backend
                        .diag
                        .closed_files
                        .changes
                        .fetch_add(1, Ordering::SeqCst);
                }
            });
            while backend.diag.closed_files.changes.load(Ordering::SeqCst) == 0 {
                std::thread::yield_now();
            }
            // One pass can finish between two changes on a busy machine.
            for _ in 0..1000 {
                backend.diagnose_closed_file(&caller, &[]);
                if !queued(&backend).is_empty() {
                    break;
                }
            }
            stop.store(true, Ordering::Release);
        });
        assert_eq!(queued(&backend), HashSet::from([caller]));
    }

    /// Without the setting nothing is recorded, narrowed, or queued.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn nothing_is_queued_while_the_pass_is_off() {
        let (dir, backend) = diagnosed(&[("Shape.php", SHAPE), ("Caller.php", CALLER)]).await;
        std::fs::write(
            dir.path().join(crate::config::CONFIG_FILE_NAME),
            "[diagnostics]\nworkspace = false\n",
        )
        .unwrap();
        backend.reload_config(dir.path());
        let shape = uri(&dir, "Shape.php");
        open(&backend, &shape, SHAPE).await;
        edit(&backend, &shape, RENAMED).await;
        save(&backend, &shape).await;
        backend.queue_every_closed_file();
        let queue = backend.diag.closed_files.queue.lock();
        assert!(queue.is_empty() && !queue.scheduled);
    }

    /// A file that wedged its worker is not handed to another one until it
    /// changes itself.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_file_given_up_on_waits_for_its_own_change() {
        let (dir, backend) = diagnosed(&[("Shape.php", SHAPE), ("Caller.php", CALLER)]).await;
        let caller = uri(&dir, "Caller.php");
        backend.diag.closed_files.give_up_on(&caller);
        std::fs::write(dir.path().join("Shape.php"), RENAMED).unwrap();
        changed_on_disk(&backend, &dir, &["Shape.php"]).await;
        settle(&backend).await;
        assert!(codes(&backend, &caller).is_empty());

        changed_on_disk(&backend, &dir, &["Caller.php"]).await;
        settle(&backend).await;
        assert_eq!(codes(&backend, &caller), ["unknown_member"]);
    }
}
