//! How far the workspace index has got.

use std::sync::atomic::AtomicBool;

use parking_lot::Mutex;

/// The state of the workspace index: whether it is built, the lock its
/// build holds, and the progress a request waiting on it reports.
pub(crate) struct WorkspaceIndexState {
    /// Whether the workspace directory has been fully scanned for PHP and
    /// resource files.
    ///
    /// Set to `true` after the initial `ensure_workspace_indexed` pass.
    /// Per-symbol consumers reuse that index, watched-file notifications
    /// update it incrementally, and an explicit reference search may refresh
    /// it once to discover filesystem changes the editor did not report.
    pub(crate) indexed: AtomicBool,
    /// Serializes whole-workspace indexing so a foreground request does not
    /// duplicate the background full-index parse.
    pub(crate) lock: Mutex<()>,
    /// Prevents duplicate background full-index tasks when initialization and
    /// a request both race to parse the whole workspace.
    pub(crate) full_in_progress: AtomicBool,
    /// Latest `(percentage, message)` published by the indexing pass that
    /// currently holds `workspace_index_lock`, or `None` when no pass is
    /// running.
    ///
    /// Requests that need a complete index (find references, rename,
    /// go-to-implementation, Laravel string keys) block on that lock while
    /// the background full index runs. They mirror this status into their
    /// own progress token so the wait reads as "the workspace is still
    /// indexing" rather than a stalled request.
    pub(crate) status: Mutex<Option<(u32, String)>>,
    /// Whether the class index of the initial discovery is in place:
    /// `false` from the start of the `initialized` handshake until its
    /// discovery pass has merged every class, function and constant.
    ///
    /// Vendor classes are found only through that index, so a request
    /// answered before it is built resolves nothing and answers empty.
    /// Requests wait on this instead. It starts `true`, so a backend that
    /// never runs the handshake (the CLI, tests) never waits.
    pub(crate) discovered: tokio::sync::watch::Sender<bool>,
    /// Whether the tables read from a Laravel project's service providers,
    /// and the Blade index built on them, are in place. They follow the
    /// class index, so a request that reads them earlier misses every view
    /// and component a package registers. Opens and closes like
    /// [`discovered`](Self::discovered).
    pub(crate) templates_indexed: tokio::sync::watch::Sender<bool>,
    /// Whether the background index has parsed the workspace and brought
    /// the templates' scopes up to date with it. Until then a template
    /// lacks what only another file says about it: the class whose
    /// `$view` property names it, and the variables a caller passes.
    /// Opens and closes like [`discovered`](Self::discovered).
    pub(crate) templates_inferred: tokio::sync::watch::Sender<bool>,
    /// Whether the client's file watchers report what a refresh walk of
    /// the finished index would find. See [`WatcherCoverage`].
    watchers: Mutex<WatcherCoverage>,
}

/// How far the client's file watchers can stand in for the walk a refresh
/// of the finished index makes to find files created behind the server's
/// back.
#[derive(Default)]
struct WatcherCoverage {
    /// The registration the client accepted that is in force, if any.
    accepted: Option<AcceptedWatchers>,
    /// How many registrations the client has accepted.
    registrations: u64,
}

#[derive(Clone, Copy)]
struct AcceptedWatchers {
    /// Which accepted registration this is.
    generation: u64,
    /// Whether a refresh walk has run since it was accepted. A file created
    /// before the client began watching is reported by no event, so the
    /// first refresh after a registration still walks.
    walked: bool,
}

/// What a refresh of the finished index should do about the walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefreshWalk {
    /// Walk the workspace, as without watchers.
    Walk,
    /// Walk once more, then let the watchers of registration `generation`
    /// take over.
    WalkThenTrust(u64),
    /// The watchers report every file the walk would find.
    Skip,
}

impl Default for WorkspaceIndexState {
    fn default() -> Self {
        Self {
            indexed: AtomicBool::default(),
            lock: Mutex::default(),
            full_in_progress: AtomicBool::default(),
            status: Mutex::default(),
            discovered: tokio::sync::watch::Sender::new(true),
            templates_indexed: tokio::sync::watch::Sender::new(true),
            templates_inferred: tokio::sync::watch::Sender::new(true),
            watchers: Mutex::default(),
        }
    }
}

impl WorkspaceIndexState {
    /// The client accepted a watcher registration.
    pub(crate) fn watchers_accepted(&self) {
        let mut watchers = self.watchers.lock();
        watchers.registrations += 1;
        watchers.accepted = Some(AcceptedWatchers {
            generation: watchers.registrations,
            walked: false,
        });
    }

    /// The watchers in force are being replaced, or the client refused
    /// them: until it accepts new ones, events may be missed.
    pub(crate) fn watchers_lost(&self) {
        self.watchers.lock().accepted = None;
    }

    /// What a refresh of the finished index should do about the walk.
    pub(crate) fn refresh_walk(&self) -> RefreshWalk {
        match self.watchers.lock().accepted {
            None => RefreshWalk::Walk,
            Some(AcceptedWatchers { walked: true, .. }) => RefreshWalk::Skip,
            Some(AcceptedWatchers { generation, .. }) => RefreshWalk::WalkThenTrust(generation),
        }
    }

    /// A refresh walk asked for by [`RefreshWalk::WalkThenTrust`] has
    /// finished. A registration replaced while it ran still needs its own.
    pub(crate) fn refresh_walked(&self, generation: u64) {
        if let Some(accepted) = &mut self.watchers.lock().accepted
            && accepted.generation == generation
        {
            accepted.walked = true;
        }
    }
}

/// Holds one of the startup gates of [`WorkspaceIndexState`] at `false`
/// while alive, so the requests waiting on it resume when the work behind
/// it ends, even when it ends in a panic.
pub(crate) struct StartupGuard(tokio::sync::watch::Sender<bool>);

impl StartupGuard {
    pub(crate) fn close(gate: &tokio::sync::watch::Sender<bool>) -> Self {
        gate.send_replace(false);
        Self(gate.clone())
    }
}

impl Drop for StartupGuard {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}
