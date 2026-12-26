//! Diagnostic scheduling and pull-model cache state.
//!
//! Grouped out of `Backend` so the diagnostic subsystem's fields live
//! together. All fields are `Arc`-wrapped, so `#[derive(Clone)]` shares
//! them with a cloned `Backend` (the same semantics the per-request clone
//! had when these were individual `Backend` fields).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};

use parking_lot::Mutex;
use tokio::sync::Notify;
use tower_lsp_server::gen_lsp_types::Diagnostic;

use crate::diagnostics::workspace::{ClosedFileRefresh, WorkspaceDiagnostics};

/// Diagnostic debouncing state and the pull-model diagnostic caches.
#[derive(Clone)]
pub(crate) struct DiagnosticState {
    /// Monotonically increasing version counter for diagnostic debouncing.
    pub(crate) version: Arc<AtomicU64>,
    /// Notification handle used to wake the diagnostic worker task.
    pub(crate) notify: Arc<Notify>,
    /// Set when the queued work comes from a one-off event (opening a
    /// file) rather than a burst of edits, so the worker starts its pass
    /// without waiting out the debounce.  Consumed by the worker.
    pub(crate) skip_debounce: Arc<AtomicBool>,
    /// File URIs that need a diagnostic pass, drained by the worker.
    pub(crate) pending_uris: Arc<Mutex<HashSet<String>>>,
    /// Open files whose latest edit is still being parsed, with that
    /// edit's text.  The parse queues the file's diagnostic pass, so until
    /// it has, the file is owed a pass that `pending_uris` does not show
    /// yet.  The entry is removed only after the pass is queued, and only
    /// by the parse of the text it holds.
    pub(crate) edits_awaiting_parse: Arc<Mutex<HashMap<String, Arc<String>>>>,
    /// Files saved while their latest edit was still being parsed.  What
    /// the save affects is worked out once the parse is in the index.
    /// Locked after `edits_awaiting_parse`.
    pub(crate) saves_awaiting_parse: Arc<Mutex<HashSet<String>>>,
    /// File URIs the worker has drained from `pending_uris` and is still
    /// diagnosing.  A URI moves here under the `pending_uris` guard, so
    /// it is never missing from both while its pass is outstanding.
    pub(crate) in_flight_uris: Arc<Mutex<HashSet<String>>>,
    /// The URIs in `in_flight_uris` whose pass has delivered its fast
    /// phase.  A held pull can answer from then on in a client that pulls
    /// the document again on a refresh (see
    /// `Backend::await_fresh_diagnostics`).  Always a subset of
    /// `in_flight_uris`, locked after it.
    pub(crate) fast_delivered: Arc<Mutex<HashSet<String>>>,
    /// Wakes held document pulls (with `notify_waiters`) whenever startup
    /// completes, the worker finishes a URI's pass, a newer document pull
    /// supersedes a held one, the worker stops, or the server shuts down.
    pub(crate) pass_done: Arc<Notify>,
    /// Whether the diagnostic worker is running.  Cleared when it stops,
    /// on shutdown or a panic, so pulls stop waiting on a queue nothing
    /// drains any more.
    pub(crate) worker_alive: Arc<AtomicBool>,
    /// The latest `textDocument/diagnostic` request held per URI, drawn
    /// from `pull_seq`, so a held pull can tell that a newer one for the
    /// same document replaced it.  The newest pull removes its entry when
    /// it answers.
    pub(crate) pull_generations: Arc<Mutex<HashMap<String, u64>>>,
    /// Session-global sequence feeding `pull_generations`, so an entry
    /// removed and re-created never reuses a value a straggler holds.
    pub(crate) pull_seq: Arc<AtomicU64>,
    /// Last-published slow diagnostics per file URI.
    pub(crate) last_slow: Arc<Mutex<HashMap<String, Vec<Diagnostic>>>>,
    /// The text each file's `last_slow` entry was computed on.
    pub(crate) slow_computed_on: Arc<Mutex<HashMap<String, Arc<String>>>>,
    /// What each open file's next slow pass can start from instead of
    /// diagnosing the whole file again.  See
    /// [`crate::diagnostics::incremental`].
    pub(crate) slow_baselines:
        Arc<Mutex<HashMap<String, Arc<crate::diagnostics::incremental::SlowBaseline>>>>,
    /// Open files whose next slow pass must diagnose the whole file
    /// (they were saved, or something they depend on was).  Consumed by
    /// the pass that starts next, so a pass already running when the
    /// request lands cannot satisfy it.
    pub(crate) full_slow_pass_requested: Arc<Mutex<HashSet<String>>>,
    /// Counts publications to the workspace index, so a slow pass can tell
    /// its own file's edits from every other change.
    pub(crate) epoch: Arc<crate::diagnostics::incremental::epoch::PublicationEpoch>,
    /// Last-computed fast diagnostics per file URI.
    pub(crate) last_fast: Arc<Mutex<HashMap<String, Vec<Diagnostic>>>>,
    /// Per-file `resultId` for pull diagnostics, drawn from
    /// `result_id_seq` so a value is never reused within the session
    /// even after `did_close` drops a file's entry (a reopened file
    /// starting back at 0 could otherwise land on an id the client
    /// still holds from before the close).
    pub(crate) result_ids: Arc<Mutex<HashMap<String, u64>>>,
    /// Session-global sequence feeding `result_ids`.
    pub(crate) result_id_seq: Arc<AtomicU64>,
    /// Combined diagnostic cache (fast + slow + external tools) per file URI.
    pub(crate) last_full: Arc<Mutex<HashMap<String, Vec<Diagnostic>>>>,
    /// Diagnostics to suppress from the next publish cycle.
    pub(crate) suppressed: Arc<Mutex<Vec<Diagnostic>>>,
    /// Diagnostics for files not open in the editor (background pass).
    pub(crate) workspace_diags: Arc<Mutex<WorkspaceDiagnostics>>,
    /// Whether the background workspace diagnostics pass is currently
    /// active (started and not since switched off by a config reload).
    /// Also prevents duplicate concurrent passes.
    pub(crate) workspace_diag_pass_started: Arc<AtomicBool>,
    /// Set to stop a running native pass and its workers when a live
    /// config reload switches `[diagnostics] workspace` off mid-pass.
    /// Cleared again before a later pass starts.
    pub(crate) workspace_diag_cancel: Arc<AtomicBool>,
    /// Which closed files are owed new workspace diagnostics.  See
    /// [`ClosedFileRefresh`].
    pub(crate) closed_files: Arc<ClosedFileRefresh>,
    /// Wakes the diagnostic-refresh pump (see
    /// [`crate::Backend::request_diagnostic_refresh`]).  `Notify` holds at
    /// most one stored permit, so refresh requests signalled while one is
    /// in flight coalesce into a single follow-up refresh.
    pub(crate) refresh_notify: Arc<Notify>,
    /// Whether the refresh pump task has been spawned yet.
    pub(crate) refresh_pump_started: Arc<AtomicBool>,
    /// Whether the client has sent at least one `workspace/diagnostic`
    /// pull.  In pull mode the background workspace pass waits for this:
    /// its results are only deliverable through workspace pull responses,
    /// so computing them for a client that never asks is wasted work.
    pub(crate) workspace_pull_seen: Arc<AtomicBool>,
    /// Wakes the deferred background workspace pass when the first
    /// `workspace/diagnostic` pull arrives.
    pub(crate) workspace_pull_notify: Arc<Notify>,
    /// What each open file declared when it was last opened or saved, used
    /// to work out which other files a save can affect.  See
    /// [`crate::diagnostics::cross_file`].
    pub(crate) decl_baselines: Arc<Mutex<crate::diagnostics::cross_file::DeclarationBaselines>>,
    /// For each open file, the other files whose function or method
    /// bodies its slow passes read, so saving one of those re-diagnoses
    /// it.  See [`crate::type_engine::body_reads`].
    pub(crate) bodies_read_from: Arc<Mutex<HashMap<String, HashSet<String>>>>,
    /// Per-URI locks serializing `assemble_and_push`'s read-merge-write
    /// across the six per-source diagnostic caches.
    ///
    /// Each source cache is locked and released independently, so without
    /// this, two calls completing around the same time (e.g. a fast-phase
    /// native worker and an external tool) can each read a different
    /// snapshot and the one that started reading first can still finish
    /// writing last, clobbering a fresher merge with a stale one.
    pub(crate) assemble_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
}

impl DiagnosticState {
    pub(crate) fn new() -> Self {
        Self {
            version: Arc::new(AtomicU64::new(0)),
            notify: Arc::new(Notify::new()),
            skip_debounce: Arc::new(AtomicBool::new(false)),
            pending_uris: Arc::new(Mutex::new(HashSet::new())),
            edits_awaiting_parse: Arc::new(Mutex::new(HashMap::new())),
            saves_awaiting_parse: Arc::new(Mutex::new(HashSet::new())),
            in_flight_uris: Arc::new(Mutex::new(HashSet::new())),
            fast_delivered: Arc::new(Mutex::new(HashSet::new())),
            pass_done: Arc::new(Notify::new()),
            worker_alive: Arc::new(AtomicBool::new(false)),
            pull_generations: Arc::new(Mutex::new(HashMap::new())),
            pull_seq: Arc::new(AtomicU64::new(0)),
            last_slow: Arc::new(Mutex::new(HashMap::new())),
            slow_computed_on: Arc::new(Mutex::new(HashMap::new())),
            slow_baselines: Arc::new(Mutex::new(HashMap::new())),
            full_slow_pass_requested: Arc::new(Mutex::new(HashSet::new())),
            epoch: Arc::default(),
            last_fast: Arc::new(Mutex::new(HashMap::new())),
            result_ids: Arc::new(Mutex::new(HashMap::new())),
            result_id_seq: Arc::new(AtomicU64::new(0)),
            last_full: Arc::new(Mutex::new(HashMap::new())),
            suppressed: Arc::new(Mutex::new(Vec::new())),
            workspace_diags: Arc::new(Mutex::new(WorkspaceDiagnostics::default())),
            workspace_diag_pass_started: Arc::new(AtomicBool::new(false)),
            workspace_diag_cancel: Arc::new(AtomicBool::new(false)),
            closed_files: Arc::default(),
            refresh_notify: Arc::new(Notify::new()),
            refresh_pump_started: Arc::new(AtomicBool::new(false)),
            workspace_pull_seen: Arc::new(AtomicBool::new(false)),
            workspace_pull_notify: Arc::new(Notify::new()),
            decl_baselines: Arc::new(Mutex::new(HashMap::new())),
            bodies_read_from: Arc::new(Mutex::new(HashMap::new())),
            assemble_locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}
