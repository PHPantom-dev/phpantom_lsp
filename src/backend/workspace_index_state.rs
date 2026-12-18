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
}

impl Default for WorkspaceIndexState {
    fn default() -> Self {
        Self {
            indexed: AtomicBool::default(),
            lock: Mutex::default(),
            full_in_progress: AtomicBool::default(),
            status: Mutex::default(),
            discovered: tokio::sync::watch::Sender::new(true),
        }
    }
}

/// Holds [`WorkspaceIndexState::discovered`] at `false` while alive, so
/// the requests waiting on it resume when discovery ends, even when it
/// ends in a panic.
pub(crate) struct DiscoveryGuard<'a>(&'a tokio::sync::watch::Sender<bool>);

impl<'a> DiscoveryGuard<'a> {
    pub(crate) fn close(gate: &'a tokio::sync::watch::Sender<bool>) -> Self {
        gate.send_replace(false);
        Self(gate)
    }
}

impl Drop for DiscoveryGuard<'_> {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}
