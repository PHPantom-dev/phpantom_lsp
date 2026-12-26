//! The workspace pass's worker pool: the queue of files, the workers that
//! drain it, and the watchdog that gives up on a file whose analysis never
//! returns.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tower_lsp_server::gen_lsp_types::{Diagnostic, MessageType};

use crate::Backend;
use crate::progress::ScanProgress;

/// Minimum time between streaming deliveries while the native pass is
/// running.  A `workspace/diagnostic/refresh` makes the editor re-pull
/// every file it knows about, so refreshing every time a file finishes
/// would be wasteful.
const DELIVERY_INTERVAL: Duration = Duration::from_secs(3);

/// How often the orchestrator harvests finished files, updates
/// progress, and checks whether a worker has stopped making progress.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Where to report a file the pass could not analyse.
const ISSUE_URL: &str = "https://github.com/PHPantom-dev/phpantom_lsp/issues";

/// How many retired workers one pass will replace.
///
/// Retiring a worker without replacing it shrinks the pool for the rest
/// of the session, and the pool is as small as two on a four-core
/// machine: two pathological files in a row would otherwise leave every
/// file still queued behind them unchecked until the editor restarts.
/// Replacements are budgeted rather than unlimited because a worker
/// whose file never returns keeps its thread (and its
/// [`crate::PARSE_WORKER_STACK_SIZE`] stack) for the rest of the
/// session, so a project that wedges everything it is handed stops
/// adding threads instead of accumulating them.
const MAX_WORKER_REPLACEMENTS: usize = 8;

/// How long one file may occupy a worker before the pass names it in
/// the progress message, and before it gives up on it altogether.
///
/// Both are measured against the budget for a whole project: a large
/// one is meant to come in around 15 seconds even on a debug build, so
/// a single file still going after ten has hit a bug in the type engine
/// rather than merely brought a lot of code.  Giving up that early is
/// safe because it is not permanent: opening the file diagnoses it
/// through the live pipeline, and closing it recomputes its entry, so a
/// file abandoned because the machine was thrashing rather than because
/// analysis wedged comes back on its own.
///
/// The thresholds live in a struct rather than as plain constants so the
/// give-up path can be tested without waiting out the real timeout.
#[derive(Clone, Copy)]
pub(super) struct FileWatchdog {
    /// How long before the progress message starts naming the file.
    notice: Duration,
    /// How long before the worker is retired and the file skipped.
    give_up: Duration,
}

impl Default for FileWatchdog {
    fn default() -> Self {
        Self {
            notice: Duration::from_secs(2),
            give_up: Duration::from_secs(10),
        }
    }
}

/// The work queue the native pass's workers drain.
struct NativeQueue {
    /// Index of the next file to claim.  Workers claim with a
    /// `fetch_add`, so each file is handed to exactly one worker.
    next: AtomicUsize,
    /// Files fully processed, whether or not they had diagnostics.
    done: AtomicUsize,
    /// Finished files waiting for the orchestrator to store and deliver.
    results: Mutex<Vec<(String, Vec<Diagnostic>)>>,
}

impl NativeQueue {
    fn new() -> Self {
        Self {
            next: AtomicUsize::new(0),
            done: AtomicUsize::new(0),
            results: Mutex::new(Vec::new()),
        }
    }
}

/// One worker's externally visible state.
///
/// The orchestrator polls this to drive progress and to notice a file
/// that has stopped making progress.  The in-flight file is published
/// as an index into the shared URI list rather than as a name, so a
/// worker allocates nothing to say what it is doing.
struct WorkerSlot {
    /// Index of the file being analysed, or [`Self::IDLE`].
    file: AtomicUsize,
    /// When that file was claimed, in milliseconds since the pass began.
    claimed_ms: AtomicU64,
    /// Set by the orchestrator to tell the worker to claim no more files.
    retired: AtomicBool,
    /// Set by the worker just before its loop exits.
    finished: AtomicBool,
}

impl WorkerSlot {
    /// The [`Self::file`] value meaning "between files".
    const IDLE: usize = usize::MAX;

    fn new() -> Self {
        Self {
            file: AtomicUsize::new(Self::IDLE),
            claimed_ms: AtomicU64::new(0),
            retired: AtomicBool::new(false),
            finished: AtomicBool::new(false),
        }
    }

    /// Publish the file this worker just claimed.
    ///
    /// The timestamp is stored before the index so a reader that sees a
    /// new index can never pair it with the previous file's claim time.
    /// The opposite pairing is possible and harmless: it under-reports
    /// how long the new file has been running, which at worst delays a
    /// verdict by one poll.
    fn claim(&self, file: usize, claimed_ms: u64) {
        self.claimed_ms.store(claimed_ms, Ordering::Relaxed);
        self.file.store(file, Ordering::Release);
    }

    fn release(&self) {
        self.file.store(Self::IDLE, Ordering::Release);
    }

    /// The file this worker is on and how long it has been on it, or
    /// `None` when it is between files.
    fn in_flight(&self, now_ms: u64) -> Option<(usize, Duration)> {
        let file = self.file.load(Ordering::Acquire);
        if file == Self::IDLE {
            return None;
        }
        let claimed = self.claimed_ms.load(Ordering::Relaxed);
        Some((file, Duration::from_millis(now_ms.saturating_sub(claimed))))
    }

    fn retire(&self) {
        self.retired.store(true, Ordering::Release);
    }

    /// Retire the worker and report whether it is still on `file`.
    ///
    /// The watchdog reads a slot and acts on it a moment later, and in
    /// between the worker can finish the file it timed out on and claim
    /// the next one.  Retiring first and confirming afterwards is what
    /// makes the answer trustworthy: once the flag is set the worker can
    /// claim nothing further, so a slot still holding the same file is
    /// genuinely stuck inside it, while any other reading means the file
    /// completed and must not be blamed.
    ///
    /// The flag stays set either way.  It cannot be taken back without
    /// racing the worker's own read of it, and a worker retired on a
    /// false alarm costs only the thread it is replaced with.
    fn retire_on(&self, file: usize) -> bool {
        self.retire();
        self.file.load(Ordering::Acquire) == file
    }

    fn is_retired(&self) -> bool {
        self.retired.load(Ordering::Acquire)
    }

    fn finish(&self) {
        self.finished.store(true, Ordering::Release);
    }

    fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
}

/// What a native workspace pass got through.
#[derive(Default)]
pub(crate) struct NativePassOutcome {
    /// Files the pass set out to diagnose.
    pub(super) total: usize,
    /// Files fully diagnosed.
    diagnosed: usize,
    /// Files the pass gave up on, named for a user-facing message.  Each
    /// is a file whose analysis did not finish, so this pass produced
    /// nothing for it.
    skipped: Vec<String>,
}

impl NativePassOutcome {
    /// Files the pass never got to at all.
    ///
    /// Non-zero only when every worker was retired past the pass's
    /// replacement budget (or none could be spawned) with files still
    /// queued, which is the one case where the pass stops short of the
    /// whole project.
    pub(super) fn unchecked(&self) -> usize {
        self.total
            .saturating_sub(self.diagnosed)
            .saturating_sub(self.skipped.len())
    }

    /// The one-line summary for the progress end message.
    pub(super) fn summary(&self) -> String {
        let mut summary = format!("Diagnosed {} files", self.diagnosed);
        if !self.skipped.is_empty() {
            summary.push_str(&format!(", {} timed out", self.skipped.len()));
        }
        let unchecked = self.unchecked();
        if unchecked > 0 {
            summary.push_str(&format!(", {unchecked} not checked"));
        }
        summary
    }
}

/// The state one native pass shares with its workers, and everything
/// needed to spawn another one mid-pass.
pub(super) struct NativePass<F> {
    /// The files to diagnose, indexed by the slot's in-flight file.
    uris: Arc<Vec<String>>,
    /// The queue every worker drains.
    queue: Arc<NativeQueue>,
    shutdown: Arc<AtomicBool>,
    /// Cancels this pass specifically, separately from `shutdown` (the
    /// whole session ending). Set when a live config reload switches
    /// `[diagnostics] workspace` off mid-pass.
    cancel: Arc<AtomicBool>,
    /// When the pass began; claim times are measured against it.
    started: Instant,
    /// The per-file analysis, shared by every worker.
    work: Arc<F>,
    /// One slot per worker spawned, retired ones included, in spawn
    /// order.  A worker only ever appends to this, so a slot's index is
    /// stable for the life of the pass.
    slots: Vec<Arc<WorkerSlot>>,
    /// Replacements spawned so far, capped at [`MAX_WORKER_REPLACEMENTS`].
    replacements: usize,
}

impl<F> NativePass<F>
where
    F: Fn(&str) -> Option<Vec<Diagnostic>> + Send + Sync + 'static,
{
    pub(super) fn new(
        uris: Vec<String>,
        shutdown: Arc<AtomicBool>,
        cancel: Arc<AtomicBool>,
        work: Arc<F>,
    ) -> Self {
        Self {
            uris: Arc::new(uris),
            queue: Arc::new(NativeQueue::new()),
            shutdown,
            cancel,
            started: Instant::now(),
            work,
            slots: Vec::new(),
            replacements: 0,
        }
    }

    /// Spawn the pass's initial pool.
    pub(super) fn spawn_workers(&mut self, count: usize) {
        for _ in 0..count {
            self.spawn_worker();
        }
    }

    /// Spawn one worker that drains the queue by running the pass's work
    /// over each file it claims, and record its slot.
    ///
    /// The workers are detached rather than scoped because a worker that
    /// wedges on one file must not be able to hold up the rest of the
    /// scan.  A scope has to join every thread it spawned, so a single
    /// file whose analysis never returns would block the whole pass, and
    /// with it every file still queued behind it, for the rest of the
    /// session.  A detached worker can instead be retired by the
    /// orchestrator, which stops counting it and carries on.  Nothing
    /// can kill the wedged thread from outside, so it keeps running
    /// until its file finishes (if it ever does), then sees the flag and
    /// exits without claiming another.
    ///
    /// Each worker gets a [`crate::PARSE_WORKER_STACK_SIZE`] stack
    /// because it parses and walks PHP ASTs.  A worker that fails to
    /// spawn reports itself finished, so the pass runs with the workers
    /// it did get rather than failing outright.
    fn spawn_worker(&mut self) {
        let id = self.slots.len();
        let slot = Arc::new(WorkerSlot::new());
        let worker = Arc::clone(&slot);
        let uris = Arc::clone(&self.uris);
        let queue = Arc::clone(&self.queue);
        let shutdown = Arc::clone(&self.shutdown);
        let cancel = Arc::clone(&self.cancel);
        let work = Arc::clone(&self.work);
        let started = self.started;
        let spawned = std::thread::Builder::new()
            .name(format!("ws-diag-worker-{id}"))
            .stack_size(crate::PARSE_WORKER_STACK_SIZE)
            .spawn(move || {
                while !worker.is_retired()
                    && !shutdown.load(Ordering::Acquire)
                    && !cancel.load(Ordering::Acquire)
                {
                    let file = queue.next.fetch_add(1, Ordering::Relaxed);
                    if file >= uris.len() {
                        break;
                    }
                    worker.claim(file, started.elapsed().as_millis() as u64);
                    let diags = work(&uris[file]);
                    worker.release();
                    if let Some(diags) = diags {
                        queue.results.lock().push((uris[file].clone(), diags));
                    }
                    queue.done.fetch_add(1, Ordering::Relaxed);
                }
                worker.finish();
            });
        match spawned {
            // Dropping the handle detaches the thread, which is what
            // lets a wedged one be abandoned.
            Ok(_) => {}
            Err(err) => {
                tracing::warn!("PHPantom: workspace diagnostics worker {id} not spawned: {err}");
                slot.finish();
            }
        }
        self.slots.push(slot);
    }

    /// Take over from a worker the watchdog just retired, so the pool
    /// keeps the size it started with.
    ///
    /// Returns `false` once the pass has spent its replacement budget,
    /// from which point retiring a worker does shrink the pool.
    fn replace_retired_worker(&mut self) -> bool {
        if self.replacements >= MAX_WORKER_REPLACEMENTS {
            return false;
        }
        self.replacements += 1;
        self.spawn_worker();
        true
    }
}

impl Backend {
    /// Poll the running workers until each has finished or been retired,
    /// storing and delivering results as they arrive.
    ///
    /// This is where the pass survives a file it cannot get through.  A
    /// worker that has spent [`FileWatchdog::give_up`] on one file is
    /// retired: the file is recorded as skipped and named in the log,
    /// the worker claims nothing further, a replacement takes its place
    /// (see [`NativePass::replace_retired_worker`]) and the pass carries
    /// on with the rest of the queue rather than waiting on it forever.
    /// A file merely past [`FileWatchdog::notice`] is named in the
    /// progress message first, so slow analysis is visible as slow
    /// analysis instead of looking like a scan that died.
    ///
    /// Progress is reported per file rather than per batch of them, so
    /// the count keeps moving while the pass does.
    pub(super) async fn drive_native_pass<F>(
        &self,
        pass: &mut NativePass<F>,
        watchdog: FileWatchdog,
        progress: &ScanProgress,
    ) -> NativePassOutcome
    where
        F: Fn(&str) -> Option<Vec<Diagnostic>> + Send + Sync + 'static,
    {
        let total = pass.uris.len();
        let mut outcome = NativePassOutcome {
            total,
            ..Default::default()
        };
        // Indexed like `pass.slots`, and grown with it: a worker is only
        // counted retired once the watchdog has confirmed it was stuck on
        // the file it timed out.
        let mut retired = vec![false; pass.slots.len()];
        let mut budget_reported = false;
        let mut pending_updates: Vec<String> = Vec::new();
        let mut last_delivery = Instant::now();
        let mut last_message = String::new();

        loop {
            // Read this before harvesting: a worker pushes its result
            // before marking itself finished, so a harvest that follows
            // an all-stopped reading is guaranteed to see every result.
            let all_stopped = pass
                .slots
                .iter()
                .enumerate()
                .all(|(id, slot)| retired[id] || slot.is_finished());
            self.store_native_results(&pass.queue, &mut pending_updates);

            // ── Watchdog ────────────────────────────────────────────
            let now_ms = pass.started.elapsed().as_millis() as u64;
            let mut longest: Option<(usize, Duration)> = None;
            for id in 0..pass.slots.len() {
                if retired[id] {
                    continue;
                }
                let Some((file, elapsed)) = pass.slots[id].in_flight(now_ms) else {
                    continue;
                };
                if elapsed < watchdog.give_up {
                    if longest.is_none_or(|(_, worst)| elapsed > worst) {
                        longest = Some((file, elapsed));
                    }
                    continue;
                }
                let name = self.message_path(&pass.uris[file]);
                let secs = elapsed.as_secs();
                if pass.slots[id].retire_on(file) {
                    retired[id] = true;
                    tracing::warn!(
                        "PHPantom: workspace diagnostics gave up on {name} after {secs}s"
                    );
                    self.log(
                        MessageType::Warning,
                        format!(
                            "Workspace diagnostics gave up on {name} after {secs}s and moved on \
                             to the rest of the project. Open the file to have it diagnosed on \
                             its own. Please report it at {ISSUE_URL}"
                        ),
                    )
                    .await;
                    outcome.skipped.push(name);
                    self.diag.closed_files.give_up_on(&pass.uris[file]);
                } else {
                    // The worker finished the file as the deadline
                    // passed, so it is not a file the pass gave up on.
                    // It is still retired (the flag cannot be taken
                    // back), and it stays uncounted here so the pass
                    // waits for whatever it claimed next.
                    tracing::debug!(
                        "PHPantom: workspace diagnostics worker {id} finished {name} as its \
                         {secs}s deadline passed"
                    );
                }
                if !pass.replace_retired_worker() && !budget_reported {
                    budget_reported = true;
                    tracing::warn!(
                        "PHPantom: workspace diagnostics has replaced {MAX_WORKER_REPLACEMENTS} \
                         workers and will run with a smaller pool from here"
                    );
                }
                retired.resize(pass.slots.len(), false);
            }

            let done = pass.queue.done.load(Ordering::Relaxed);
            outcome.diagnosed = done;
            let message = match longest {
                Some((file, elapsed)) if elapsed >= watchdog.notice => format!(
                    "Checking files ({done}/{total}), still analysing {} ({}s)",
                    self.message_path(&pass.uris[file]),
                    elapsed.as_secs()
                ),
                _ => format!("Checking files ({done}/{total})"),
            };
            // The native pass maps into 1..80 of the progress bar; the
            // external tool runs that follow use the remaining 80..100.
            // Reporting only on a changed message keeps the poller from
            // sending a notification every poll, since this loop runs
            // far more often than a file finishes.
            if message != last_message {
                progress.set_percentage((1 + done * 79 / total) as u32, message.clone());
                last_message = message;
            }

            let stopping = all_stopped || self.workspace_pass_stopping();
            if !pending_updates.is_empty()
                && (stopping || last_delivery.elapsed() >= DELIVERY_INTERVAL)
            {
                self.flush_workspace_diag_updates(std::mem::take(&mut pending_updates))
                    .await;
                last_delivery = Instant::now();
            }
            if stopping {
                return outcome;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Move finished files out of the queue into the workspace store,
    /// collecting the URIs whose diagnostics changed.
    ///
    /// Files opened while the pass ran are dropped: the live per-file
    /// pipeline owns them now.
    fn store_native_results(&self, queue: &NativeQueue, updated: &mut Vec<String>) {
        let finished = std::mem::take(&mut *queue.results.lock());
        if finished.is_empty() {
            return;
        }
        let open = self.open_files.read();
        let mut ws = self.diag.workspace_diags.lock();
        for (uri, diags) in finished {
            if open.contains_key(&uri) {
                continue;
            }
            if ws.update_native(&uri, diags) {
                updated.push(uri);
            }
        }
    }

    /// A file's workspace-relative path for a progress or log message,
    /// falling back to the URI when it sits outside the workspace root.
    fn message_path(&self, uri: &str) -> String {
        self.workspace_relative_path(uri)
            .unwrap_or_else(|| uri.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::diag;
    use super::*;

    #[test]
    fn worker_slot_reports_the_file_it_is_on() {
        let slot = WorkerSlot::new();
        assert!(
            slot.in_flight(1_000).is_none(),
            "a worker between files has nothing in flight"
        );

        slot.claim(7, 400);
        let (file, elapsed) = slot.in_flight(1_000).expect("claimed");
        assert_eq!(file, 7);
        assert_eq!(elapsed, Duration::from_millis(600));

        // A clock reading older than the claim (the orchestrator's
        // snapshot can predate it by a poll) must not underflow into a
        // huge elapsed time and trip the watchdog.
        assert_eq!(
            slot.in_flight(100).expect("claimed").1,
            Duration::ZERO,
            "elapsed must saturate rather than wrap"
        );

        slot.release();
        assert!(slot.in_flight(1_000).is_none());
    }

    /// The watchdog reads a slot and retires it a moment later, so the
    /// retirement only counts as "this file timed out" when the worker
    /// is still on the file that was read.
    #[test]
    fn retiring_a_slot_only_blames_the_file_it_is_still_on() {
        let stuck = WorkerSlot::new();
        stuck.claim(3, 0);
        assert!(stuck.retire_on(3), "a worker still inside file 3 is stuck");
        assert!(stuck.is_retired());

        // Finished the file between the watchdog's read and its retire:
        // its diagnostics were published, so it is not a file the pass
        // gave up on.
        let finished = WorkerSlot::new();
        finished.claim(3, 0);
        finished.release();
        assert!(!finished.retire_on(3));
        assert!(
            finished.is_retired(),
            "the flag cannot be taken back without racing the worker"
        );

        // Same, but it had already claimed the next file.
        let moved_on = WorkerSlot::new();
        moved_on.claim(4, 0);
        assert!(!moved_on.retire_on(3));
    }

    /// Retiring every worker in the pool must not take the rest of the
    /// project down with it: each one is replaced, so the files queued
    /// behind two wedged ones are still diagnosed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn native_pass_replaces_every_worker_it_retires() {
        let backend = Backend::new_test();
        let uris: Vec<String> = (0..6).map(|i| format!("file:///w{i}.php")).collect();
        // The first two files are claimed by the whole pool and never
        // return within the watchdog's budget, so without a replacement
        // the four behind them are never looked at.
        let work = Arc::new(|uri: &str| {
            if uri.ends_with("w0.php") || uri.ends_with("w1.php") {
                std::thread::sleep(Duration::from_secs(5));
            }
            Some(vec![diag("unknown_class", 1)])
        });

        let mut pass = NativePass::new(
            uris,
            Arc::clone(&backend.shutdown_flag),
            Arc::clone(&backend.diag.workspace_diag_cancel),
            work,
        );
        pass.spawn_workers(2);

        let watchdog = FileWatchdog {
            notice: Duration::from_millis(100),
            give_up: Duration::from_secs(1),
        };
        let outcome = tokio::time::timeout(
            Duration::from_secs(20),
            backend.drive_native_pass(&mut pass, watchdog, &ScanProgress::new()),
        )
        .await
        .expect("the pass must return without waiting for the wedged files");

        // Which worker claimed which of the two wedged files is up to
        // the queue, so only the set of them is fixed.
        let mut skipped = outcome.skipped.clone();
        skipped.sort();
        assert_eq!(
            skipped,
            vec!["file:///w0.php".to_string(), "file:///w1.php".to_string()],
            "both wedged files should be reported as skipped"
        );
        assert_eq!(
            outcome.unchecked(),
            0,
            "the replacement workers should have drained the queue"
        );
        assert_eq!(outcome.diagnosed, 4);
        assert_eq!(
            pass.replacements, 2,
            "one replacement per retired worker, and no more"
        );

        let ws = backend.diag.workspace_diags.lock();
        for i in 2..6 {
            let uri = format!("file:///w{i}.php");
            assert_eq!(ws.merged(&uri).len(), 1, "{uri} should be stored");
        }
    }

    /// The replacement budget is finite: a project that wedges every
    /// worker it is handed stops accumulating threads.
    #[test]
    fn worker_replacements_are_budgeted() {
        let mut pass = NativePass::new(
            Vec::new(),
            Arc::new(AtomicBool::new(true)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(|_: &str| None),
        );
        for _ in 0..MAX_WORKER_REPLACEMENTS {
            assert!(pass.replace_retired_worker());
        }
        assert!(
            !pass.replace_retired_worker(),
            "the pool shrinks rather than growing without bound"
        );
    }

    #[test]
    fn outcome_summary_reports_files_it_gave_up_on() {
        let mut outcome = NativePassOutcome {
            total: 12,
            diagnosed: 12,
            skipped: Vec::new(),
        };
        assert_eq!(outcome.summary(), "Diagnosed 12 files");
        assert_eq!(outcome.unchecked(), 0);

        // One file timed out, and the whole project is still accounted
        // for: 11 diagnosed plus the one given up on.
        outcome.diagnosed = 11;
        outcome.skipped.push("src/Huge.php".to_string());
        assert_eq!(outcome.summary(), "Diagnosed 11 files, 1 timed out");
        assert_eq!(outcome.unchecked(), 0);

        // Every worker was retired before the queue drained, so the rest
        // of the project was never looked at and must be reported.
        outcome.diagnosed = 4;
        assert_eq!(
            outcome.summary(),
            "Diagnosed 4 files, 1 timed out, 7 not checked"
        );
        assert_eq!(outcome.unchecked(), 7);
    }

    /// A file whose analysis never returns must not take the rest of the
    /// project down with it: the pass gives up on that one file, reports
    /// it, and still diagnoses everything else.
    ///
    /// The work function stands in for the collectors so the wedge is
    /// deterministic; everything else here is the production pass.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn native_pass_gives_up_on_a_wedged_file_and_finishes_the_rest() {
        let backend = Backend::new_test();
        let uris: Vec<String> = (0..4).map(|i| format!("file:///f{i}.php")).collect();
        let work = Arc::new(|uri: &str| {
            if uri.ends_with("f0.php") {
                // Far longer than the watchdog below allows, so the
                // pass has to abandon this worker to make progress.
                std::thread::sleep(Duration::from_secs(5));
            }
            Some(vec![diag("unknown_class", 1)])
        });

        let mut pass = NativePass::new(
            uris,
            Arc::clone(&backend.shutdown_flag),
            Arc::clone(&backend.diag.workspace_diag_cancel),
            work,
        );
        pass.spawn_workers(2);

        let watchdog = FileWatchdog {
            notice: Duration::from_millis(100),
            give_up: Duration::from_secs(1),
        };
        let progress = ScanProgress::new();
        let outcome = tokio::time::timeout(
            Duration::from_secs(20),
            backend.drive_native_pass(&mut pass, watchdog, &progress),
        )
        .await
        .expect("the pass must return without waiting for the wedged file");

        assert_eq!(
            outcome.skipped,
            vec!["file:///f0.php".to_string()],
            "the wedged file should be reported as skipped"
        );
        assert_eq!(
            outcome.diagnosed, 3,
            "the other three files should still be diagnosed"
        );
        assert_eq!(
            outcome.unchecked(),
            0,
            "the surviving worker should have drained the queue"
        );

        // Their results must have reached the workspace store, not just
        // the completed counter.
        let ws = backend.diag.workspace_diags.lock();
        for i in 1..4 {
            let uri = format!("file:///f{i}.php");
            assert_eq!(ws.merged(&uri).len(), 1, "{uri} should be stored");
        }
        assert!(
            ws.result_id("file:///f0.php").is_none(),
            "the wedged file never finished, so it has no results"
        );
    }

    /// Shutdown mid-pass returns promptly instead of draining the queue.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn native_pass_stops_on_shutdown() {
        let backend = Backend::new_test();
        let uris = (0..64)
            .map(|i| format!("file:///s{i}.php"))
            .collect::<Vec<_>>();
        backend
            .shutdown_flag
            .store(true, std::sync::atomic::Ordering::Release);

        let mut pass = NativePass::new(
            uris,
            Arc::clone(&backend.shutdown_flag),
            Arc::clone(&backend.diag.workspace_diag_cancel),
            Arc::new(|_: &str| Some(Vec::new())),
        );
        pass.spawn_workers(2);

        let outcome = tokio::time::timeout(
            Duration::from_secs(20),
            backend.drive_native_pass(&mut pass, FileWatchdog::default(), &ScanProgress::new()),
        )
        .await
        .expect("shutdown must end the pass");
        assert!(
            outcome.skipped.is_empty(),
            "a clean shutdown is not a file the pass gave up on"
        );
    }
}
