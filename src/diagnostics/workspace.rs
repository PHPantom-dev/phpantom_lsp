//! Background workspace-wide diagnostics.
//!
//! After the initial startup indexing and the full background index
//! finish, PHPantom computes diagnostics for every user file in the
//! workspace — not just the files open in the editor — so project-wide
//! problems appear in the editor's problems panel.
//!
//! ## Ordering guarantees
//!
//! Nothing here runs before the server is usable.  The pass is chained
//! onto the end of the full background index task, which itself only
//! starts after the synchronous startup indexing in `initialized`
//! completes.  The pass additionally waits for `init_complete` so the
//! post-index cache clears in `initialized` cannot race with it.
//!
//! For pull-diagnostics clients the pass is additionally deferred until
//! the first `workspace/diagnostic` request arrives: its results are
//! only deliverable through workspace pull responses, so a client that
//! never pulls never pays for the scan.  Push clients get the pass
//! unconditionally since their results are published directly.
//!
//! 1. **Native pass** — the same fast + slow collectors that diagnose
//!    open files run over every unopened user file, on a throttled
//!    worker pool (half the cores) so interactive requests stay
//!    responsive.  The same walk of each file resolves the receivers Find
//!    References reads, so the pass stands in for the separate warm-up.
//!    Results stream to the editor as files finish.  A file whose analysis never returns is given up on and reported
//!    rather than stalling every file queued behind it, and the worker
//!    it wedged is replaced so the pool keeps its throughput; the pass
//!    is driven by `drive_native_pass`, which is where that happens.
//! 2. **External tools** — after the native pass, each configured
//!    external tool (PHPStan, PHPCS, PHPMD, Mago lint/analyze) runs once
//!    over the whole project.  A tool only runs when it is enabled,
//!    resolvable, and has its own project-level configuration file
//!    (`phpstan.neon`, `phpcs.xml`, `phpmd.yml`, `mago.toml`) so the tool itself
//!    decides which paths to analyse.  Tools run sequentially to avoid
//!    saturating the machine.
//!
//! After the pass, the closed files a save or a change on disk can affect
//! are diagnosed again (see [`refresh`]).
//!
//! ## Delivery
//!
//! Results for unopened files are stored in [`WorkspaceDiagnostics`]
//! and delivered through the `workspace/diagnostic` pull handler
//! (advertised via the `workspace_diagnostics` server capability) or
//! published directly via `textDocument/publishDiagnostics` for push
//! clients.  Open files are skipped: they are owned by the live
//! per-file pipeline.  When a file closes, its native diagnostics are
//! recomputed from disk and its external per-source results migrate
//! here so closed files keep accurate diagnostics.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use tower_lsp_server::gen_lsp_types::{Diagnostic, MessageType, ProgressToken};

use crate::Backend;
use crate::backend::eager_population::WarmUpUntil;
use crate::diagnostics::ignore_rules::{self, CompiledIgnoreRule};
use crate::progress::ScanProgress;

mod refresh;
mod results;
mod workers;

pub(crate) use refresh::ClosedFileRefresh;
pub(crate) use results::WorkspaceDiagnostics;
use workers::{FileWatchdog, NativePass, NativePassOutcome};

impl Backend {
    /// Wait until the client has sent its first `workspace/diagnostic`
    /// pull.  Returns immediately if one has already arrived, or when
    /// the server shuts down (the caller's pass is a no-op then).
    ///
    /// In pull mode the background workspace pass is gated on this:
    /// its results are only deliverable through workspace pull
    /// responses, so computing them before the client has ever asked
    /// is wasted work — and a client that never pulls never pays.
    pub(crate) async fn wait_for_first_workspace_pull(&self) {
        if self.diag.workspace_pull_seen.load(Ordering::Acquire) {
            return;
        }
        loop {
            self.diag.workspace_pull_notify.notified().await;
            if self.diag.workspace_pull_seen.load(Ordering::Acquire)
                || self.shutdown_flag.load(Ordering::Acquire)
            {
                return;
            }
        }
    }

    /// Start the pass when a live config reload has just switched it on.
    ///
    /// The full background index runs the pass from its own tail, and
    /// gives up on it when `[diagnostics] workspace` was off at the time,
    /// so without this the setting only took effect on the next restart.
    /// Called from [`Backend::reload_config`], which covers a project's
    /// own `.phpantom.toml` and the polled global config alike.
    ///
    /// Nothing happens while the index is still running: its tail reads
    /// the setting again when it gets there and starts the pass itself.
    /// The same is true of a workspace indexed under another strategy —
    /// the pass reads the whole index, so it only ever runs behind a
    /// `full` one.
    pub(crate) fn start_workspace_diagnostics_on_reload(&self) {
        if self.client.is_none() || !self.workspace_diagnostics_due_after_reload() {
            return;
        }
        // `reload_config` is synchronous, and runs on a blocking thread
        // for a watched-file batch and on the runtime for the global
        // config poller.  Both carry the runtime context; a unit test
        // calling it directly does not, and has no pass to start.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let backend = self.clone_for_blocking();
        runtime.spawn(async move {
            // The same gating the index tail applies: a pull client's
            // results are only deliverable through workspace pulls, so a
            // client that has never pulled does not pay for the scan.
            if backend.caps().pull_diagnostics {
                backend.wait_for_first_workspace_pull().await;
                if backend.shutdown_flag.load(Ordering::Acquire) {
                    return;
                }
            }
            backend.run_workspace_diagnostics().await;
        });
    }

    /// Stop the pass and drop its results when a live config reload has
    /// just switched `[diagnostics] workspace` off.
    ///
    /// Cancels a pass still running (both `drive_native_pass` and its
    /// workers check `workspace_diag_cancel`), marks the pass as no
    /// longer active so [`Self::start_workspace_diagnostics_on_reload`]
    /// can start a fresh one if the setting is switched back on later,
    /// and clears the stored results so the editor drops what it was
    /// shown instead of carrying it for the rest of the session.
    pub(crate) fn stop_workspace_diagnostics_on_reload(&self) {
        if self.config().diagnostics.workspace_enabled() {
            return;
        }
        if !self
            .diag
            .workspace_diag_pass_started
            .swap(false, Ordering::AcqRel)
        {
            // Wasn't active, so there is nothing running to cancel and
            // nothing stored to clear.
            return;
        }
        self.diag
            .workspace_diag_cancel
            .store(true, Ordering::Release);

        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let backend = self.clone_for_blocking();
        runtime.spawn(async move {
            backend.clear_workspace_diagnostics().await;
        });
    }

    /// Drop the workspace diagnostics of deleted files and tell the editor
    /// to drop what it was shown for them.
    pub(crate) fn forget_workspace_diagnostics(&self, uris: &[&str]) {
        for uri in uris {
            self.diag.closed_files.forget(uri);
        }
        let changed: Vec<String> = {
            let mut ws = self.diag.workspace_diags.lock();
            uris.iter()
                .filter(|uri| ws.clear_uri(uri))
                .map(|uri| uri.to_string())
                .collect()
        };
        if changed.is_empty() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let backend = self.clone_for_blocking();
        runtime.spawn(async move {
            backend.flush_workspace_diag_updates(changed).await;
        });
    }

    /// Drop the workspace diagnostics of files a `[diagnostics] exclude`
    /// edit has just put out of scope.
    ///
    /// The other direction needs nothing here: an edit to the project's
    /// `.phpantom.toml` queues every closed file, those a removed pattern
    /// brings back included.
    pub(crate) fn forget_newly_excluded_workspace_diagnostics(&self) {
        let excludes = self.diagnostic_excludes();
        if excludes.is_empty() {
            return;
        }
        let mut tracked = self.diag.workspace_diags.lock().tracked_uris();
        tracked.retain(|uri| excludes.is_excluded_uri(uri));
        let tracked: Vec<&str> = tracked.iter().map(String::as_str).collect();
        self.forget_workspace_diagnostics(&tracked);
    }

    /// Clear every stored workspace diagnostic and tell the editor to
    /// drop what it was shown.  Used when the setting is switched off
    /// mid-session; see [`Self::stop_workspace_diagnostics_on_reload`].
    async fn clear_workspace_diagnostics(&self) {
        self.diag.closed_files.clear();
        let changed = self.diag.workspace_diags.lock().clear_all();
        self.flush_workspace_diag_updates(changed).await;
    }

    /// Whether a config reload has left the workspace pass owed a run.
    ///
    /// Split out from [`Self::start_workspace_diagnostics_on_reload`] so
    /// the conditions can be checked without a client to deliver to.
    fn workspace_diagnostics_due_after_reload(&self) -> bool {
        let config = self.config();
        config.diagnostics.workspace_enabled()
            && config.indexing.strategy() == crate::config::IndexingStrategy::Full
            && self.workspace.workspace_root.read().is_some()
            && !self
                .diag
                .workspace_diag_pass_started
                .load(Ordering::Acquire)
            // The pass reads the whole index, so it waits for the full
            // background index to have finished.  While that is still
            // running, its own tail re-reads the setting and starts the
            // pass itself.
            && self.workspace_index.indexed.load(Ordering::Acquire)
            && !self.workspace_index.full_in_progress.load(Ordering::Acquire)
    }

    /// Whether the running workspace pass has been told to stop, either
    /// because the whole session is shutting down or because a live
    /// config reload just switched `[diagnostics] workspace` off.
    fn workspace_pass_stopping(&self) -> bool {
        self.shutdown_flag.load(Ordering::Acquire)
            || self.diag.workspace_diag_cancel.load(Ordering::Acquire)
    }

    /// Run the background workspace diagnostics pass.
    ///
    /// Called from the tail of the full background index task, so the
    /// whole workspace is already parsed when this starts, and from
    /// [`Self::start_workspace_diagnostics_on_reload`] when the setting
    /// is switched on mid-session.  Guarded against duplicate
    /// invocation; waits for `init_complete` so the post-index cache
    /// clears in `initialized` cannot race the pass.
    pub(crate) async fn run_workspace_diagnostics(&self) {
        if !self.config().diagnostics.workspace_enabled() {
            return;
        }
        if self.workspace.workspace_root.read().is_none() {
            return;
        }
        if self
            .diag
            .workspace_diag_pass_started
            .swap(true, Ordering::AcqRel)
        {
            return;
        }
        let running = self.diag.closed_files.running.lock().await;
        // A previous run may have been cancelled by the setting being
        // switched off mid-pass; clear that before this fresh one starts.
        self.diag
            .workspace_diag_cancel
            .store(false, Ordering::Release);

        // Wait for `initialized` to finish (it clears resolution caches
        // after the startup scan; starting before that would waste the
        // eager class population below).
        if !self.wait_for_init_complete().await {
            return;
        }

        let progress_token = self.progress_create("phpantom/workspace-diagnostics").await;
        if let Some(ref tok) = progress_token {
            self.progress_begin(
                tok,
                "PHPantom: Workspace diagnostics",
                Some("Starting".to_string()),
            )
            .await;
        }
        let progress = ScanProgress::new();
        let poller = progress_token
            .as_ref()
            .map(|tok| self.spawn_progress_poller(tok.clone(), Arc::clone(&progress)));

        let outcome = self.run_native_workspace_pass(&progress).await;
        drop(running);
        self.start_closed_file_refresh();

        // The pass recorded the receivers of the files it diagnosed.  This
        // takes the ones it left out: open files, excluded ones, and any it
        // was stopped before reaching.  Every native diagnostic is in by
        // now, so neither the external tools nor the end of the progress
        // bar wait for it.
        let catch_up = self.warm_member_reference_layer(WarmUpUntil::Done);
        let finish = self.finish_workspace_pass(outcome, &progress, poller, progress_token);
        tokio::join!(catch_up, finish);
    }

    /// What is left of the pass once the native collectors are done: say so
    /// if they stopped short, run the external tools, and end the progress.
    async fn finish_workspace_pass(
        &self,
        outcome: NativePassOutcome,
        progress: &ScanProgress,
        poller: Option<crate::progress::ProgressPoller>,
        progress_token: Option<ProgressToken>,
    ) {
        // Stopping short of the whole project is worth saying out loud:
        // the files it gave up on were logged as they happened, but the
        // ones behind them in the queue were never looked at, and a
        // silently short scan is what makes this look like a scan that
        // simply stopped.  A shutdown or the setting being switched off
        // cuts the pass off by design, so it is not reported either way.
        if outcome.unchecked() > 0 && !self.workspace_pass_stopping() {
            self.log(
                MessageType::Warning,
                format!(
                    "Workspace diagnostics stopped with {} of {} files unchecked, after giving \
                     up on every file it had in hand. Those files keep the diagnostics they \
                     already had, if any.",
                    outcome.unchecked(),
                    outcome.total
                ),
            )
            .await;
        }

        if self.config().diagnostics.workspace_external_enabled() && !self.workspace_pass_stopping()
        {
            self.run_workspace_external_tools(progress).await;
        }

        if let Some(poller) = poller {
            poller.finish().await;
        }
        if let Some(ref tok) = progress_token {
            self.progress_end(tok, Some(outcome.summary())).await;
        }
    }

    /// Run the native collectors over every unopened user file.
    ///
    /// Results stream to the editor as workers finish files, throttled
    /// by [`DELIVERY_INTERVAL`].
    pub(crate) async fn run_native_workspace_pass(
        &self,
        progress: &ScanProgress,
    ) -> NativePassOutcome {
        // ── Eager class population ──────────────────────────────────
        // Resolve every known class in dependency-first order so the
        // per-file collectors below hit a warm cache instead of
        // recursing into class resolution.  The full-index task already
        // ran this; classes it populated are skipped, so this only
        // resolves classes loaded since (or everything, if the pass was
        // triggered another way).
        progress.set_percentage(1, "Resolving classes");
        self.eager_populate_resolved_classes().await;

        // What is queued so far is in the index, so the pass covers it.
        self.diag.closed_files.forget_queue();
        self.diagnose_closed_files(self.workspace_diagnostic_target_uris(), progress)
            .await
    }

    /// Run the native collectors over `uris`, files that are not open, and
    /// store and deliver the results.
    async fn diagnose_closed_files(
        &self,
        mut uris: Vec<String>,
        progress: &ScanProgress,
    ) -> NativePassOutcome {
        uris.sort();
        if uris.is_empty() {
            return NativePassOutcome::default();
        }
        self.note_unsaved_declarations();

        let ignore_rules = ignore_rules::compile_ignore_rules(&self.config().diagnostics.ignore);
        let backend = self.clone_for_blocking();
        let work = Arc::new(move |uri: &str| backend.diagnose_closed_file(uri, &ignore_rules));

        // Half the available cores, so interactive requests (hover,
        // completion) stay responsive while the pass runs in the
        // background.  Never fewer than two: giving up on a file retires
        // the worker that was on it, and a pool of one would take the
        // rest of the queue down with it.
        let workers = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).max(2))
            .unwrap_or(2)
            .min(uris.len());

        let mut pass = NativePass::new(
            uris,
            Arc::clone(&self.shutdown_flag),
            Arc::clone(&self.diag.workspace_diag_cancel),
            work,
        );
        pass.spawn_workers(workers);

        let outcome = self
            .drive_native_pass(&mut pass, FileWatchdog::default(), progress)
            .await;
        // Again for the edits typed while the files were being checked.
        self.note_unsaved_declarations();
        outcome
    }

    /// The URIs the workspace pass should diagnose: every parsed user
    /// file that is not currently open in the editor and that
    /// [`Self::retain_workspace_diagnostic_uris`] keeps.
    pub(crate) fn workspace_diagnostic_target_uris(&self) -> Vec<String> {
        let open_uris: HashSet<String> = self.open_files.read().keys().cloned().collect();
        let mut uris = self.uris_with_symbol_maps();
        uris.retain(|uri| !open_uris.contains(uri.as_str()));
        self.retain_workspace_diagnostic_uris(&mut uris);
        uris
    }

    /// Keep only the URIs the workspace pass diagnoses: not a stub, not
    /// library code (a vendor path that `[indexing] include` names is project
    /// code), and not under a `[diagnostics] exclude` path.
    fn retain_workspace_diagnostic_uris(&self, uris: &mut Vec<String>) {
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        let excludes = self.diagnostic_excludes();
        uris.retain(|uri| {
            !crate::stubs::is_stub_uri(uri)
                && !self.is_library_uri_under(uri, &vendor_prefixes)
                && !excludes.is_excluded_uri(uri)
        });
    }

    /// Compute the full native diagnostic set for one file from disk.
    ///
    /// Runs the same fast + slow collectors as the live per-file
    /// pipeline and applies the same post-processing (overlap
    /// suppression, `@phpantom-ignore` comments, config ignore rules).
    /// Returns `None` when the file cannot be read or the collectors
    /// panic.
    ///
    /// The receivers of the file's member accesses are resolved and
    /// recorded for Find References on the way, from the scopes the
    /// collectors walked, so nothing has to walk the file again for them.
    pub(crate) fn collect_workspace_file_diagnostics(
        &self,
        uri: &str,
        ignore_rules: &[CompiledIgnoreRule],
    ) -> Option<Vec<Diagnostic>> {
        // Blade files are diagnosed on their preprocessed virtual PHP
        // content (produced by `update_ast` during indexing).
        let content = self.analysable_content(uri)?;
        let effective: &str = &content;
        let generation = self.diag.epoch.generation();

        crate::util::catch_panic_unwind_safe("workspace_diagnostics", uri, None, || {
            let _project_guard = self.enter_project_scope(uri);
            let _parse_guard = crate::parser::with_parse_cache(effective);
            let _cache_guard = crate::virtual_members::with_active_resolved_class_cache(
                &self.resolved_class_cache,
            );

            let reads = crate::type_engine::body_reads::record_body_reads();
            let mut out = Vec::new();
            self.collect_fast_diagnostics(uri, effective, &mut out);
            let _scope_guard =
                crate::type_engine::variable::forward_walk::with_consulted_scope_cache();
            self.collect_slow_diagnostics(uri, effective, &mut out);
            self.diag
                .closed_files
                .record_bodies_read(uri, reads.files_other_than(uri));
            drop(reads);

            // An edit published since the scopes were walked has already
            // dropped the entries it affects, so one built from those scopes
            // would outlive it.  The warm-up behind the pass takes the file.
            if generation.is_some()
                && generation == self.diag.epoch.generation()
                && let Some(symbol_map) = self.symbol_map_awaiting_receivers(uri)
            {
                crate::util::catch_panic_unwind_safe("member_warmup", uri, None, || {
                    self.warm_member_receivers_in(uri, &symbol_map, &content)
                });
            }

            super::suppression::suppress_imprecise_overlaps(&mut out);
            super::suppression::filter_ignored_by_comment(&mut out, effective);
            if !ignore_rules.is_empty()
                && let Some(relative) = self.workspace_relative_path(uri)
            {
                ignore_rules::filter_ignored_by_config(&mut out, &relative, ignore_rules);
            }
            out
        })
    }

    /// The `/`-separated path of `uri` relative to the workspace root, for
    /// matching `[[diagnostics.ignore]]` path globs and for naming a file in
    /// hover text.
    ///
    /// The path may be spelled canonically (as package and Magento module
    /// folders are) while the root is spelled as the client sent it, so
    /// when it is not below the root as written, both are compared
    /// canonically.
    pub(crate) fn workspace_relative_path(&self, uri: &str) -> Option<String> {
        let path = crate::util::uri_to_path(uri)?;
        let root = self.workspace.workspace_root.read().clone()?;
        let relative = match path.strip_prefix(&root) {
            Ok(relative) => relative.to_path_buf(),
            Err(_) => crate::util::canonical_path_for_comparison(&path)
                .strip_prefix(crate::util::canonical_path_for_comparison(&root))
                .map_or_else(|_| path.clone(), Path::to_path_buf),
        };
        Some(relative.to_string_lossy().replace('\\', "/"))
    }

    /// Deliver updated workspace diagnostics to the editor.
    ///
    /// Pull mode: one `workspace/diagnostic/refresh` covers all
    /// updates.  Push mode: publish each file's merged set directly
    /// (skipping files that opened since the update was recorded —
    /// those are owned by the live pipeline).
    pub(crate) async fn flush_workspace_diag_updates(&self, updated: Vec<String>) {
        if updated.is_empty() {
            return;
        }
        let Some(client) = &self.client else {
            return;
        };

        if self.caps().pull_diagnostics {
            self.request_diagnostic_refresh().await;
            return;
        }

        for uri_str in updated {
            if self.open_files.read().contains_key(&uri_str) {
                continue;
            }
            let Ok(uri) = uri_str.parse::<tower_lsp_server::gen_lsp_types::Uri>() else {
                continue;
            };
            let diags = self.diag.workspace_diags.lock().take_for_publish(&uri_str);
            client.publish_diagnostics(uri, diags, None).await;
        }
    }

    /// Recompute one file's workspace diagnostics from disk.
    ///
    /// Called after `did_close` so the closed file's entry reflects the
    /// on-disk state instead of the startup snapshot.  A file that can
    /// no longer be read (deleted) has its entry cleared.
    pub(crate) async fn recompute_workspace_diags_for_closed_file(&self, uri: &str) {
        if !self
            .diag
            .workspace_diag_pass_started
            .load(Ordering::Acquire)
        {
            return;
        }
        // Only user files participate in workspace diagnostics.
        let mut participating = vec![uri.to_string()];
        self.retain_workspace_diagnostic_uris(&mut participating);
        if participating.is_empty() {
            return;
        }

        let backend = self.clone_for_blocking();
        let uri_owned = uri.to_string();
        let diags =
            crate::server::run_blocking_cancel_safe("workspace file diagnostics", move || {
                let rules =
                    ignore_rules::compile_ignore_rules(&backend.config().diagnostics.ignore);
                backend.diagnose_closed_file(&uri_owned, &rules)
            })
            .await
            .flatten()
            .unwrap_or_default();
        self.start_closed_file_refresh();

        // The file may have been reopened while we were computing; the
        // live pipeline owns it again in that case.
        if self.open_files.read().contains_key(uri) {
            return;
        }

        let changed = self.diag.workspace_diags.lock().set_native(uri, diags);
        if changed {
            self.flush_workspace_diag_updates(vec![uri.to_string()])
                .await;
        }
    }

    // ── External tools ──────────────────────────────────────────────

    /// [`Backend::may_run_project_tools`] for the workspace pass, which
    /// remembers a refusal so that granting trust later can run the
    /// pass's external tools after all.
    fn may_run_workspace_tool(&self) -> bool {
        let allowed = self.may_run_project_tools();
        if !allowed {
            self.workspace_trust.defer_workspace_tools();
        }
        allowed
    }

    /// Run the workspace pass's external tools on their own, once a pass
    /// that skipped them for want of trust has been granted it.
    pub(crate) fn rerun_workspace_external_tools(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let backend = self.clone_for_blocking();
        runtime.spawn(async move {
            if backend.config().diagnostics.workspace_external_enabled()
                && !backend.workspace_pass_stopping()
            {
                backend
                    .run_workspace_external_tools(&ScanProgress::new())
                    .await;
            }
        });
    }

    /// Run each enabled external tool once over the whole project and
    /// store the results, delivering after each tool completes.
    async fn run_workspace_external_tools(&self, progress: &ScanProgress) {
        let Some(root) = self.workspace.workspace_root.read().clone() else {
            return;
        };
        let config = self.config();
        let composer_pkg = crate::composer::read_composer_package(&root);
        let bin_dir: Option<String> = composer_pkg.as_ref().map(crate::composer::get_bin_dir);

        // ── PHPStan ─────────────────────────────────────────────────
        if !config.phpstan.is_disabled()
            && crate::phpstan::has_project_config(&root)
            && let Some(resolved) = crate::phpstan::resolve_phpstan(
                Some(&root),
                &config.phpstan,
                bin_dir.as_deref(),
                composer_pkg.as_ref(),
            )
            && self.may_run_workspace_tool()
        {
            progress.set_percentage(80, "Running PHPStan (project-wide)");
            let phpstan_config = config.phpstan.clone();
            let shutdown = Arc::clone(&self.shutdown_flag);
            let root_clone = root.clone();
            let generations = self.phpstan_tool.generation_snapshot();
            let result = crate::server::run_blocking_cancel_safe("workspace phpstan", move || {
                crate::phpstan::run_phpstan_workspace(
                    &resolved,
                    &root_clone,
                    &phpstan_config,
                    &[],
                    &shutdown,
                )
            })
            .await;
            if let Some(Ok(map)) = result {
                self.store_workspace_external_results("phpstan", map, generations)
                    .await;
            }
        }

        if self.workspace_pass_stopping() {
            return;
        }

        // ── PHPCS ───────────────────────────────────────────────────
        if !config.phpcs.is_disabled()
            && crate::phpcs::has_project_config(&root)
            && let Some(resolved) = crate::phpcs::resolve_phpcs(
                Some(&root),
                &config.phpcs,
                bin_dir.as_deref(),
                composer_pkg.as_ref(),
            )
            && self.may_run_workspace_tool()
        {
            progress.set_percentage(85, "Running PHPCS (project-wide)");
            let phpcs_config = config.phpcs.clone();
            let shutdown = Arc::clone(&self.shutdown_flag);
            let root_clone = root.clone();
            let generations = self.phpcs_tool.generation_snapshot();
            let result = crate::server::run_blocking_cancel_safe("workspace phpcs", move || {
                crate::phpcs::run_phpcs_workspace(&resolved, &root_clone, &phpcs_config, &shutdown)
            })
            .await;
            if let Some(Ok(map)) = result {
                self.store_workspace_external_results("phpcs", map, generations)
                    .await;
            }
        }

        if self.workspace_pass_stopping() {
            return;
        }

        // ── PHPMD ───────────────────────────────────────────────────
        if !config.phpmd.is_disabled()
            && crate::phpmd::has_project_config(&root)
            && let Some(resolved) =
                crate::phpmd::resolve_phpmd(Some(&root), &config.phpmd, bin_dir.as_deref())
            && self.may_run_workspace_tool()
        {
            progress.set_percentage(87, "Running PHPMD (project-wide)");
            let phpmd_config = config.phpmd.clone();
            let shutdown = Arc::clone(&self.shutdown_flag);
            let root_clone = root.clone();
            let generations = self.phpmd_tool.generation_snapshot();
            let result = crate::server::run_blocking_cancel_safe("workspace phpmd", move || {
                crate::phpmd::run_phpmd_workspace(&resolved, &root_clone, &phpmd_config, &shutdown)
            })
            .await;
            if let Some(Ok(map)) = result {
                self.store_workspace_external_results("phpmd", map, generations)
                    .await;
            }
        }

        if self.workspace_pass_stopping() {
            return;
        }

        // ── Mago lint + analyze ─────────────────────────────────────
        let laravel = composer_pkg
            .as_ref()
            .is_some_and(crate::composer::is_laravel_project);
        let mago_extensions = config.trust.allows_mago_extensions();
        let mago_services =
            crate::mago::enabled_services(&root, &config.mago, laravel, mago_extensions);
        if !mago_services.none_enabled()
            && let Some(resolved) = crate::mago::resolve_mago(
                Some(&root),
                &config.mago,
                bin_dir.as_deref(),
                composer_pkg.as_ref(),
                mago_extensions,
            )
            && self.may_run_workspace_tool()
        {
            if mago_services.lint {
                progress.set_percentage(90, "Running Mago lint (project-wide)");
                let mago_config = config.mago.clone();
                let shutdown = Arc::clone(&self.shutdown_flag);
                let root_clone = root.clone();
                let resolved_clone = resolved.clone();
                let generations = self.mago_lint_tool.generation_snapshot();
                let result =
                    crate::server::run_blocking_cancel_safe("workspace mago lint", move || {
                        crate::mago::run_mago_lint_workspace(
                            &resolved_clone,
                            &root_clone,
                            &mago_config,
                            &shutdown,
                        )
                    })
                    .await;
                if let Some(Ok(map)) = result {
                    self.store_workspace_external_results("mago-lint", map, generations)
                        .await;
                }

                if self.workspace_pass_stopping() {
                    return;
                }
            }

            if mago_services.analyze {
                progress.set_percentage(95, "Running Mago analyze (project-wide)");
                let mago_config = config.mago.clone();
                let shutdown = Arc::clone(&self.shutdown_flag);
                let root_clone = root.clone();
                let generations = self.mago_analyze_tool.generation_snapshot();
                let result =
                    crate::server::run_blocking_cancel_safe("workspace mago analyze", move || {
                        crate::mago::run_mago_analyze_workspace(
                            &resolved,
                            &root_clone,
                            &mago_config,
                            &shutdown,
                        )
                    })
                    .await;
                if let Some(Ok(map)) = result {
                    self.store_workspace_external_results("mago-analyze", map, generations)
                        .await;
                }
            }
        }
    }

    /// The single-file worker that shares a source's per-file cache.
    fn external_tool_for_source(
        &self,
        source: &str,
    ) -> Option<&crate::backend::external_tool_worker::ExternalToolWorker> {
        Some(match source {
            "phpstan" => &self.phpstan_tool,
            "phpcs" => &self.phpcs_tool,
            "phpmd" => &self.phpmd_tool,
            "mago-lint" => &self.mago_lint_tool,
            "mago-analyze" => &self.mago_analyze_tool,
            _ => return None,
        })
    }

    /// Store a project-wide external tool run's results and deliver.
    ///
    /// Results for files currently open feed the live per-file source
    /// caches instead (so the open buffer shows them immediately);
    /// everything else goes into the workspace store.  Config ignore
    /// rules are applied per file.
    ///
    /// `generations` is the source's write-counter snapshot taken before
    /// the run started; any open file the single-file worker has written
    /// to since then keeps that fresher result.
    async fn store_workspace_external_results(
        &self,
        source: &'static str,
        results: HashMap<PathBuf, Vec<Diagnostic>>,
        generations: HashMap<String, u64>,
    ) {
        let Some(worker) = self.external_tool_for_source(source) else {
            return;
        };
        let cache = &worker.last_diags;

        let rules = ignore_rules::compile_ignore_rules(&self.config().diagnostics.ignore);
        let root = self.workspace.workspace_root.read().clone();

        let mut workspace_results: HashMap<String, Vec<Diagnostic>> = HashMap::new();
        let mut open_results: HashMap<String, Vec<Diagnostic>> = HashMap::new();
        {
            let open = self.open_files.read();
            for (path, mut diags) in results {
                if !rules.is_empty()
                    && let Some(ref root) = root
                {
                    let relative = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    ignore_rules::filter_ignored_by_config(&mut diags, &relative, &rules);
                }
                let uri = crate::util::path_to_uri(&path);
                if open.contains_key(&uri) {
                    // Insert even when empty so a file whose diagnostics
                    // just cleared up still gets its per-file cache
                    // cleared below, matching the per-file external-tool
                    // workers, which always write their result.
                    open_results.insert(uri, diags);
                } else if !diags.is_empty() {
                    workspace_results.insert(uri, diags);
                }
            }

            // An open file this source previously reported on but that
            // didn't turn up in this scan at all (not merely filtered
            // to empty) has had its issues fixed; clear its cache entry
            // too, matching how `set_external` below clears a closed
            // file that drops out of the workspace results.
            for uri in cache.lock().keys() {
                if open.contains_key(uri) && !open_results.contains_key(uri) {
                    open_results.insert(uri.clone(), Vec::new());
                }
            }
        }

        let updated = self
            .diag
            .workspace_diags
            .lock()
            .set_external(source, workspace_results);
        self.flush_workspace_diag_updates(updated).await;

        // Feed open files through the live per-file pipeline so the
        // results appear in the open buffers immediately.
        if open_results.is_empty() {
            return;
        }
        let mut changed = false;
        for (uri, diags) in open_results {
            // The file may have closed while awaiting
            // `flush_workspace_diag_updates` above, in which case
            // `clear_diagnostics_for_file` already purged its caches.
            // Re-check immediately before writing, matching the
            // per-file external-tool workers, so scan-time results
            // don't resurrect diagnostics for a now-closed file.
            if !self.open_files.read().contains_key(&uri) {
                continue;
            }
            // Likewise, a single-file run of this same tool may have
            // finished for the file in the meantime; its result is
            // based on newer content, so leave it alone.
            if !worker.store_scan_result(&generations, &uri, diags) {
                continue;
            }
            changed |= self.assemble_and_push(&uri).await;
        }
        // One refresh covers every file the tool touched, and only when
        // at least one of them actually changed.
        if changed {
            self.request_diagnostic_refresh().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::{
        Code, DiagnosticSeverity, PartialResultParams, Position, PreviousResultId, Range,
        WorkDoneProgressParams, WorkspaceDiagnosticParams, WorkspaceDocumentDiagnosticReport,
    };

    /// A file outside any workspace, as the URI it is opened under and the
    /// absolute path a tool reports it by, on every platform.
    fn absolute_file(name: &str) -> (String, PathBuf) {
        let path = std::env::temp_dir().join(name);
        (crate::util::path_to_uri(&path), path)
    }

    pub(super) fn diag(code: &str, line: u32) -> Diagnostic {
        Diagnostic {
            range: Range::new(Position::new(line, 0), Position::new(line, 5)),
            severity: Some(DiagnosticSeverity::Error),
            code: Some(Code::String(code.to_string())),
            message: format!("test {code}").into(),
            ..Default::default()
        }
    }

    /// Switching `[diagnostics] workspace` on through a live config
    /// reload must leave the pass owed a run: the index tail that
    /// normally starts it has already returned by then, so the setting
    /// used to do nothing until the editor restarted.
    #[test]
    fn a_reload_that_enables_workspace_diagnostics_leaves_the_pass_due() {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = dir.path().join(crate::config::CONFIG_FILE_NAME);
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        // Stand in for a finished full background index.
        backend
            .workspace_index
            .indexed
            .store(true, Ordering::Release);

        std::fs::write(&config, "[diagnostics]\nworkspace = false\n").expect("write config");
        backend.reload_config(dir.path());
        assert!(!backend.workspace_diagnostics_due_after_reload());

        std::fs::write(&config, "[diagnostics]\nworkspace = true\n").expect("write config");
        backend.reload_config(dir.path());
        assert!(
            backend.workspace_diagnostics_due_after_reload(),
            "enabling the setting mid-session must start the pass"
        );

        // An index that is still running starts the pass from its own
        // tail, so a reload must not start a second one.
        backend
            .workspace_index
            .full_in_progress
            .store(true, Ordering::Release);
        assert!(!backend.workspace_diagnostics_due_after_reload());
        backend
            .workspace_index
            .full_in_progress
            .store(false, Ordering::Release);

        // Nor may a pass that has already run be run again.
        backend
            .diag
            .workspace_diag_pass_started
            .store(true, Ordering::Release);
        assert!(!backend.workspace_diagnostics_due_after_reload());
    }

    /// The pass leaves a file under a `[diagnostics] exclude` path alone,
    /// and a reload that excludes a file it already diagnosed drops what
    /// it stored for that file.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn native_pass_skips_diagnostic_excludes() {
        let dir = tempfile::tempdir().expect("temp dir");
        let broken = "<?php\nnamespace App;\nclass Broken { public function f(): void { $x = new MissingClass(); } }\n";
        for path in [
            "lib/thirdparty/Broken.php",
            "lib/Broken.php",
            "src/Broken.php",
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).expect("dir");
            std::fs::write(path, broken).expect("file");
        }
        let config = dir.path().join(crate::config::CONFIG_FILE_NAME);
        std::fs::write(&config, "[diagnostics]\nexclude = [\"lib/thirdparty/\"]\n")
            .expect("write config");

        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        backend.reload_config(dir.path());
        backend.ensure_workspace_indexed();
        backend
            .run_native_workspace_pass(&ScanProgress::new())
            .await;

        let uri = |path: &str| crate::util::path_to_uri(&dir.path().join(path));
        let tracked = |path: &str| {
            !backend
                .diag
                .workspace_diags
                .lock()
                .merged(&uri(path))
                .is_empty()
        };
        assert!(!tracked("lib/thirdparty/Broken.php"));
        assert!(tracked("lib/Broken.php"));
        assert!(tracked("src/Broken.php"));

        std::fs::write(&config, "[diagnostics]\nexclude = [\"lib/\"]\n").expect("write config");
        backend.reload_config(dir.path());
        assert!(!tracked("lib/Broken.php"));
        assert!(tracked("src/Broken.php"));
    }

    const SERVICE: &str =
        "<?php\nclass Service {\n    public function part(): Part { return new Part(); }\n}\n";
    const PART: &str = "<?php\nclass Part {\n    public function save(): void {}\n}\n";
    const CONSUMER: &str = "<?php\nclass Consumer {\n    public function run(Service $service): void {\n        $part = $service->part();\n        $part->save();\n        missing();\n    }\n}\n";

    /// An indexed workspace of [`SERVICE`], [`PART`] and [`CONSUMER`], and
    /// the consumer's URI.
    fn receiver_workspace() -> (tempfile::TempDir, Backend, String) {
        let dir = tempfile::tempdir().expect("temp dir");
        for (name, text) in [
            ("Service.php", SERVICE),
            ("Part.php", PART),
            ("Consumer.php", CONSUMER),
        ] {
            std::fs::write(dir.path().join(name), text).expect("file");
        }
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        backend.ensure_workspace_indexed();
        let uri = crate::util::path_to_uri(&dir.path().join("Consumer.php"));
        (dir, backend, uri)
    }

    /// The receivers recorded for `uri`, if any.
    fn recorded(
        backend: &Backend,
        uri: &str,
    ) -> Option<Arc<crate::reference_index::ResolvedMemberFile>> {
        backend.resolved_member_file(uri, &backend.symbol_map_for(uri)?)
    }

    /// Diagnosing a file records what the separate warm-up would have, the
    /// names it depends on included, without walking the file again.
    #[test]
    fn diagnosing_a_file_records_its_receivers_from_the_same_walk() {
        use crate::type_engine::variable::forward_walk::{reset_test_body_walks, test_body_walks};
        let (_dir, warmed, uri) = receiver_workspace();
        reset_test_body_walks();
        assert!(warmed.warm_member_receivers(&uri));
        let walks = test_body_walks();
        assert!(walks > 0);
        let expected = recorded(&warmed, &uri).expect("the warm-up left an entry");

        let (_dir, backend, uri) = receiver_workspace();
        reset_test_body_walks();
        let diagnostics = backend
            .collect_workspace_file_diagnostics(&uri, &[])
            .expect("diagnostics");
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(test_body_walks(), walks, "one walk serves both");

        let entry = recorded(&backend, &uri).expect("the pass left an entry");
        assert_eq!(entry.covered(), expected.covered());
        assert_eq!(
            entry.resolutions().collect::<Vec<_>>(),
            expected.resolutions().collect::<Vec<_>>()
        );
        for name in ["service", "part"] {
            assert!(entry.deps().contains(&crate::atom::atom(name)), "{name}");
        }
        assert_eq!(entry.deps(), expected.deps());
        assert!(
            !backend.warm_member_receivers(&uri),
            "nothing is left to do"
        );

        // `Service` is only named by the scopes the collectors walked, and
        // no receiver of `save` mentions it once they answer.
        backend.retain_resolved_member_files(&[crate::atom::atom("service")]);
        assert!(recorded(&backend, &uri).is_none());
    }

    /// The pass leaves open files to the live pipeline, and their receivers
    /// are recorded all the same.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_pass_records_the_receivers_of_open_files_too() {
        let (_dir, backend, uri) = receiver_workspace();
        backend.set_config(toml::from_str("[diagnostics]\nworkspace = true\n").unwrap());
        backend.init_complete.store(true, Ordering::Release);
        backend
            .open_files
            .write()
            .insert(uri.clone(), Arc::new(CONSUMER.to_string()));

        backend.run_workspace_diagnostics().await;

        assert!(backend.diag.workspace_diags.lock().merged(&uri).is_empty());
        assert!(recorded(&backend, &uri).is_some());
    }

    /// A pull client's first workspace pull starts the pass, which records
    /// the receivers itself, so the warm-up running until then stops.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_first_workspace_pull_ends_the_separate_warm_up() {
        let (_dir, backend, uri) = receiver_workspace();
        backend
            .diag
            .workspace_pull_seen
            .store(true, Ordering::Release);
        backend
            .warm_member_reference_layer(WarmUpUntil::FirstWorkspacePull)
            .await;
        assert!(recorded(&backend, &uri).is_none());

        backend
            .diag
            .workspace_pull_seen
            .store(false, Ordering::Release);
        backend
            .warm_member_reference_layer(WarmUpUntil::FirstWorkspacePull)
            .await;
        assert!(recorded(&backend, &uri).is_some());
    }

    /// A config reload that switches `[diagnostics] workspace` off while
    /// the pass is active must cancel it and mark it inactive, so a
    /// running pass stops instead of finishing and publishing results
    /// for files the user just said not to diagnose, and a later
    /// re-enable can start a fresh pass rather than being blocked
    /// forever by the one-shot guard.
    #[test]
    fn a_reload_that_disables_workspace_diagnostics_cancels_and_deactivates_the_pass() {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = dir.path().join(crate::config::CONFIG_FILE_NAME);
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        backend
            .diag
            .workspace_diag_pass_started
            .store(true, Ordering::Release);

        std::fs::write(&config, "[diagnostics]\nworkspace = false\n").expect("write config");
        backend.reload_config(dir.path());

        assert!(
            !backend
                .diag
                .workspace_diag_pass_started
                .load(Ordering::Acquire),
            "the pass must be marked inactive so a later re-enable can start a fresh one"
        );
        assert!(
            backend.diag.workspace_diag_cancel.load(Ordering::Acquire),
            "a config reload that disables the setting must cancel a running pass"
        );

        // A pass that was never active (or already stopped) has nothing
        // to cancel, so a reload while still off must be a no-op.
        backend
            .diag
            .workspace_diag_cancel
            .store(false, Ordering::Release);
        backend.reload_config(dir.path());
        assert!(!backend.diag.workspace_diag_cancel.load(Ordering::Acquire));
    }

    /// Clearing must drop every stored result so the editor is not left
    /// carrying stale diagnostics, but keep the URI tracked so a pull
    /// client that asks again is told it is now empty rather than
    /// hearing nothing about it at all.
    #[tokio::test]
    async fn clear_workspace_diagnostics_drops_results_but_keeps_tracking_the_uri() {
        let backend = Backend::new_test();
        backend
            .diag
            .workspace_diags
            .lock()
            .set_native("file:///w.php", vec![diag("unknown_class", 1)]);

        backend.clear_workspace_diagnostics().await;

        let ws = backend.diag.workspace_diags.lock();
        assert!(
            ws.merged("file:///w.php").is_empty(),
            "stored diagnostics must be cleared"
        );
        assert!(
            ws.tracked_uris().contains(&"file:///w.php".to_string()),
            "the uri must stay tracked so a pull client is told it is now empty"
        );
    }

    /// Deleted files are reported empty in the next pull and left out of
    /// the ones after it, so responses do not grow with the files a session
    /// has seen.
    #[tokio::test]
    async fn pulls_stop_reporting_a_deleted_file() {
        let backend = Backend::new_test();
        let pull = async |previous: Vec<PreviousResultId>| {
            backend
                .workspace_diagnostic(WorkspaceDiagnosticParams {
                    identifier: None,
                    previous_result_ids: previous,
                    work_done_progress_params: WorkDoneProgressParams::default(),
                    partial_result_params: PartialResultParams::default(),
                })
                .await
                .expect("workspace diagnostic")
                .items
        };
        // The one full report a pull answered with, as the id to echo
        // and the number of diagnostics in it.
        let only_full = |items: Vec<WorkspaceDocumentDiagnosticReport>| match &items[..] {
            [WorkspaceDocumentDiagnosticReport::WorkspaceFullDocumentDiagnosticReport(full)] => {
                let report = &full.full_document_diagnostic_report;
                let previous = PreviousResultId {
                    uri: full.uri.clone(),
                    value: report.result_id.clone().expect("result id"),
                };
                (previous, report.items.len())
            }
            other => panic!("expected one full report, got {other:?}"),
        };

        for echo in [true, false] {
            let echoed = |id: &PreviousResultId| if echo { vec![id.clone()] } else { Vec::new() };
            // The last round recreates the first one's file.
            for name in ["a", "b", "a"] {
                let uri = format!("file:///{name}.php");
                backend
                    .diag
                    .workspace_diags
                    .lock()
                    .set_native(&uri, vec![diag("unknown_class", 1)]);
                let (shown, count) = only_full(pull(Vec::new()).await);
                assert_eq!(count, 1);

                backend.forget_workspace_diagnostics(&[uri.as_str()]);
                let (cleared, count) = only_full(pull(echoed(&shown)).await);
                assert_eq!(count, 0, "the stale diagnostics must be cleared");

                let items = pull(echoed(&cleared)).await;
                assert!(items.is_empty(), "nothing left to report, got {items:?}");
            }
        }
    }

    /// A pull client may still show what the live pipeline gave it for a
    /// file that closes with unsaved problems, so the clean file on disk is
    /// reported even though the workspace pass never had anything for it.
    #[tokio::test]
    async fn closing_a_file_with_live_diagnostics_reports_it_once_more() {
        let backend = Backend::new_test();
        backend
            .diag
            .workspace_diag_pass_started
            .store(true, Ordering::Release);
        backend.client_caps.write().pull_diagnostics = true;
        for (uri, live) in [
            ("file:///broken.php", vec![diag("unknown_class", 1)]),
            ("file:///clean.php", Vec::new()),
        ] {
            backend.diag.result_ids.lock().insert(uri.to_string(), 1);
            backend.diag.last_full.lock().insert(uri.to_string(), live);
            backend.clear_diagnostics_for_file(uri).await;
        }

        let tracked = backend.diag.workspace_diags.lock().tracked_uris();
        assert_eq!(tracked, vec!["file:///broken.php".to_string()]);
    }

    /// Closing a file migrates its live external tool results into the
    /// workspace store so they keep being reported for the closed file.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn did_close_migrates_external_results() {
        let backend = Backend::new_test();
        backend
            .diag
            .workspace_diag_pass_started
            .store(true, std::sync::atomic::Ordering::Release);

        let uri = "file:///closed.php";
        backend
            .phpstan_tool
            .last_diags
            .lock()
            .insert(uri.to_string(), vec![diag("argument.type", 3)]);

        backend.clear_diagnostics_for_file(uri).await;

        let merged = backend.diag.workspace_diags.lock().merged(uri);
        assert_eq!(
            merged.len(),
            1,
            "PHPStan results should migrate to the workspace store on close"
        );
        assert!(
            backend.phpstan_tool.last_diags.lock().get(uri).is_none(),
            "the per-file cache entry should still be purged"
        );
    }

    /// A project-wide scan that no longer reports diagnostics for an
    /// open file (the file is absent from the results map entirely, not
    /// merely reported with an empty list) must still clear that file's
    /// stale per-file cache entry.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn store_workspace_external_results_clears_open_file_dropped_from_scan() {
        let backend = Backend::new_test();
        let uri = "file:///open.php";
        backend
            .open_files
            .write()
            .insert(uri.to_string(), Arc::new("<?php\n".to_string()));
        backend
            .phpstan_tool
            .last_diags
            .lock()
            .insert(uri.to_string(), vec![diag("argument.type", 3)]);

        let generations = backend.phpstan_tool.generation_snapshot();
        backend
            .store_workspace_external_results("phpstan", HashMap::new(), generations)
            .await;

        assert!(
            backend
                .phpstan_tool
                .last_diags
                .lock()
                .get(uri)
                .is_some_and(Vec::is_empty),
            "the open file's stale phpstan entry must clear once the tool stops reporting it"
        );
    }

    /// The write-time check for `open_files` must apply per file, not
    /// just at partition time: a file that is still open when results
    /// are written gets its cache updated.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn store_workspace_external_results_updates_open_file_cache() {
        let backend = Backend::new_test();
        let (uri_owned, open_path) = absolute_file("open.php");
        let uri_str = uri_owned.as_str();
        backend
            .open_files
            .write()
            .insert(uri_str.to_string(), Arc::new("<?php\n".to_string()));

        let mut results = HashMap::new();
        results.insert(open_path.clone(), vec![diag("argument.type", 5)]);
        let generations = backend.phpstan_tool.generation_snapshot();
        backend
            .store_workspace_external_results("phpstan", results, generations)
            .await;

        let cached = backend.phpstan_tool.last_diags.lock().get(uri_str).cloned();
        assert_eq!(
            cached.map(|d| d.len()),
            Some(1),
            "an open file's results should feed the live per-file cache"
        );
    }

    /// A single-file run that finishes while a project-wide run of the
    /// same tool is still in flight wins: the scan's older results must
    /// not overwrite the fresher per-file ones for a file that stayed
    /// open the whole time.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn store_workspace_external_results_keeps_fresher_per_file_result() {
        let backend = Backend::new_test();
        let (uri_owned, open_path) = absolute_file("open.php");
        let uri_str = uri_owned.as_str();
        backend
            .open_files
            .write()
            .insert(uri_str.to_string(), Arc::new("<?php\n".to_string()));

        // The project-wide run starts here.
        let generations = backend.phpstan_tool.generation_snapshot();

        // While it is running, the user edits the file and the per-file
        // worker writes a corrected (empty) result.
        backend
            .phpstan_tool
            .store_file_result(uri_str, Vec::new(), None);

        // The project-wide run now lands with its scan-time findings.
        let mut results = HashMap::new();
        results.insert(open_path.clone(), vec![diag("argument.type", 5)]);
        backend
            .store_workspace_external_results("phpstan", results, generations)
            .await;

        assert!(
            backend
                .phpstan_tool
                .last_diags
                .lock()
                .get(uri_str)
                .is_some_and(Vec::is_empty),
            "the stale scan result must not resurrect a diagnostic the per-file run cleared"
        );
    }

    /// The freshness check is per file: a single-file run for one open
    /// file must not stop the same scan from updating a different open
    /// file that nothing else has touched.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn store_workspace_external_results_skips_only_the_superseded_file() {
        let backend = Backend::new_test();
        let (edited_uri, edited_path) = absolute_file("edited.php");
        let (untouched_uri, untouched_path) = absolute_file("untouched.php");
        let (edited, untouched) = (edited_uri.as_str(), untouched_uri.as_str());
        {
            let mut open = backend.open_files.write();
            open.insert(edited.to_string(), Arc::new("<?php\n".to_string()));
            open.insert(untouched.to_string(), Arc::new("<?php\n".to_string()));
        }

        let generations = backend.phpstan_tool.generation_snapshot();
        backend
            .phpstan_tool
            .store_file_result(edited, Vec::new(), None);

        let mut results = HashMap::new();
        results.insert(edited_path, vec![diag("argument.type", 5)]);
        results.insert(untouched_path, vec![diag("argument.type", 7)]);
        backend
            .store_workspace_external_results("phpstan", results, generations)
            .await;

        let cache = backend.phpstan_tool.last_diags.lock();
        assert!(
            cache.get(edited).is_some_and(Vec::is_empty),
            "the edited file keeps its fresher per-file result"
        );
        assert_eq!(
            cache.get(untouched).map(Vec::len),
            Some(1),
            "the untouched file still receives the scan's results"
        );
    }

    /// The workspace pass diagnoses a vendor path listed under
    /// `[indexing] include`, which is project code, and leaves the other
    /// installed packages and the stubs alone.
    #[test]
    fn workspace_pass_covers_an_included_vendor_path() {
        let dir = tempfile::tempdir().unwrap();
        let vendor = dir.path().join("vendor");
        std::fs::create_dir_all(vendor.join("acme/lib")).unwrap();
        let backend = Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
        backend.add_vendor_dir(&vendor);
        backend
            .set_config(toml::from_str("[indexing]\ninclude = [\"vendor/acme/lib\"]\n").unwrap());
        let included = crate::util::path_to_uri(&vendor.join("acme/lib/A.php"));
        let other = crate::util::path_to_uri(&vendor.join("other/B.php"));
        let own = crate::util::path_to_uri(&dir.path().join("src/C.php"));

        let stub = "phpantom-stub://core.php".to_string();

        let mut uris = vec![included.clone(), other, stub, own.clone()];
        backend.retain_workspace_diagnostic_uris(&mut uris);

        assert_eq!(uris, [included, own]);
    }
}
