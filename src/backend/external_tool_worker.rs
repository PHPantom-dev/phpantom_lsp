//! The state a background worker for one external diagnostic tool shares
//! with the `Backend`.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::Mutex;

/// Shared state for one external diagnostic tool's dedicated background
/// worker (PHPStan, PHPCS, PHPMD, Mago lint, Mago analyze).
///
/// Each worker runs as its own task so that a slow external process never
/// blocks native diagnostics or the other external tools. At most one
/// process per tool runs at a time; if the user edits while it is running,
/// the pending file is overwritten and the worker picks up the newest file
/// once the current run finishes (older requests are superseded, not
/// queued, since these tools are too slow to queue).
pub(crate) struct ExternalToolWorker {
    /// Wakes the worker task when a new URI is pending.
    pub(crate) notify: Arc<tokio::sync::Notify>,
    /// The files the worker should analyse next.
    pending: Arc<Mutex<PendingFiles>>,
    /// Last-published diagnostics per file URI, merged into fast/slow
    /// diagnostic publishes so results stay visible between tool runs.
    pub(crate) last_diags:
        Arc<Mutex<HashMap<String, Vec<tower_lsp_server::gen_lsp_types::Diagnostic>>>>,
    /// Per-URI write counter, bumped every time this worker stores a
    /// single-file result in [`last_diags`].
    ///
    /// A project-wide run of the same tool snapshots this map before it
    /// starts and compares each entry again just before writing, so its
    /// scan-time results can never clobber a fresher single-file result
    /// that landed while the project-wide run was still in flight.
    generations: Arc<Mutex<HashMap<String, u64>>>,
    /// The editor text each URI's single-file result was computed on.
    ///
    /// A result with no entry here, or whose text has since changed, may
    /// no longer hold for the file; see
    /// [`Backend::client_unions_published_sets`](crate::Backend::client_unions_published_sets).
    computed_on: Arc<Mutex<HashMap<String, Arc<String>>>>,
}

/// What an [`ExternalToolWorker`] still has to run.
#[derive(Default)]
struct PendingFiles {
    /// The file the user last opened or saved.  A newer one replaces it.
    latest: Option<String>,
    /// Files that each still need a run because they were skipped while
    /// the tool could not run yet (during startup, before a trust grant).
    /// Run in order once `latest` is empty.
    backlog: VecDeque<String>,
}

impl ExternalToolWorker {
    pub(crate) fn new() -> Self {
        Self {
            notify: Arc::new(tokio::sync::Notify::new()),
            pending: Arc::new(Mutex::new(PendingFiles::default())),
            last_diags: Arc::new(Mutex::new(HashMap::new())),
            generations: Arc::new(Mutex::new(HashMap::new())),
            computed_on: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Make `uri` the next file to run, superseding the previous request.
    pub(crate) fn schedule(&self, uri: String) {
        {
            let mut pending = self.pending.lock();
            pending.backlog.retain(|queued| *queued != uri);
            pending.latest = Some(uri);
        }
        self.notify.notify_one();
    }

    /// Queue each of `uris` for its own run, behind whatever file the user
    /// opens or saves meanwhile.
    pub(crate) fn schedule_each(&self, uris: impl IntoIterator<Item = String>) {
        {
            let mut pending = self.pending.lock();
            for uri in uris {
                if pending.latest.as_ref() != Some(&uri) && !pending.backlog.contains(&uri) {
                    pending.backlog.push_back(uri);
                }
            }
        }
        self.notify.notify_one();
    }

    /// Take the next file to run, if any.
    pub(crate) fn take_next(&self) -> Option<String> {
        let mut pending = self.pending.lock();
        pending
            .latest
            .take()
            .or_else(|| pending.backlog.pop_front())
    }

    /// Whether a file is waiting to be run.
    pub(crate) fn has_pending(&self) -> bool {
        let pending = self.pending.lock();
        pending.latest.is_some() || !pending.backlog.is_empty()
    }

    /// Store a single-file run's result and mark the URI as freshly
    /// written, superseding any project-wide run still in flight.
    ///
    /// `computed_on` is the editor text the tool was run on, if known.
    pub(crate) fn store_file_result(
        &self,
        uri: &str,
        diags: Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
        computed_on: Option<Arc<String>>,
    ) {
        let mut cache = self.last_diags.lock();
        cache.insert(uri.to_string(), diags);
        *self.generations.lock().entry(uri.to_string()).or_insert(0) += 1;
        let mut texts = self.computed_on.lock();
        match computed_on {
            Some(text) => texts.insert(uri.to_string(), text),
            None => texts.remove(uri),
        };
    }

    /// Whether `uri`'s cached result was computed on `text`.
    pub(crate) fn computed_on(&self, uri: &str, text: &Arc<String>) -> bool {
        self.computed_on
            .lock()
            .get(uri)
            .is_some_and(|known| Arc::ptr_eq(known, text) || known == text)
    }

    /// Snapshot the per-URI write counters, to be handed back to
    /// [`store_scan_result`](Self::store_scan_result) once a
    /// project-wide run of this tool finishes.
    pub(crate) fn generation_snapshot(&self) -> HashMap<String, u64> {
        self.generations.lock().clone()
    }

    /// Store a project-wide run's result for one URI, unless a
    /// single-file run has written to that URI since `snapshot` was
    /// taken.  Returns whether the write happened.
    ///
    /// Both locks are taken in the same order as `store_file_result`,
    /// which makes the check-then-write atomic against it.
    pub(crate) fn store_scan_result(
        &self,
        snapshot: &HashMap<String, u64>,
        uri: &str,
        diags: Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
    ) -> bool {
        let mut cache = self.last_diags.lock();
        if self.generations.lock().get(uri).copied() != snapshot.get(uri).copied() {
            return false;
        }
        cache.insert(uri.to_string(), diags);
        self.computed_on.lock().remove(uri);
        true
    }

    /// Drop a URI's cached result and write counter (on `did_close`).
    pub(crate) fn forget(&self, uri: &str) {
        self.last_diags.lock().remove(uri);
        self.generations.lock().remove(uri);
        self.computed_on.lock().remove(uri);
    }
}

impl Clone for ExternalToolWorker {
    fn clone(&self) -> Self {
        Self {
            notify: Arc::clone(&self.notify),
            pending: Arc::clone(&self.pending),
            last_diags: Arc::clone(&self.last_diags),
            generations: Arc::clone(&self.generations),
            computed_on: Arc::clone(&self.computed_on),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(tool: &ExternalToolWorker) -> Vec<String> {
        std::iter::from_fn(|| tool.take_next()).collect()
    }

    #[test]
    fn a_newer_file_supersedes_the_previous_one() {
        let tool = ExternalToolWorker::new();
        tool.schedule("a".into());
        tool.schedule("b".into());
        assert_eq!(drain(&tool), ["b"]);
        assert!(!tool.has_pending());
    }

    #[test]
    fn queued_files_each_run_after_the_latest_one() {
        let tool = ExternalToolWorker::new();
        tool.schedule_each(["a".to_string(), "b".to_string(), "c".to_string()]);
        tool.schedule("x".into());
        tool.schedule("y".into());
        assert_eq!(drain(&tool), ["y", "a", "b", "c"]);
    }

    #[test]
    fn a_file_is_never_queued_twice() {
        let tool = ExternalToolWorker::new();
        tool.schedule("b".into());
        tool.schedule_each(["a".to_string(), "b".to_string(), "a".to_string()]);
        tool.schedule_each(["c".to_string(), "a".to_string()]);
        // Saving a queued file runs it now instead of again later.
        tool.schedule("c".into());
        assert_eq!(drain(&tool), ["c", "a"]);
    }
}
