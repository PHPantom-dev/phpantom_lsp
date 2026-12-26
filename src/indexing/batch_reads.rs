//! Keeping a parse batch from publishing a file as it was before it
//! changed on disk.
//!
//! A batch publishes its parses together, long after it read some of the
//! files.  A file that changes in between is purged and indexed again on
//! its own, and what the batch still holds of it must not be published
//! over that.  A lookup that parses a whole file for one function counts as
//! a batch of one.

use std::collections::HashMap;

use parking_lot::{Condvar, Mutex};

/// Which files were superseded while parse batches were under way.
#[derive(Default)]
pub(crate) struct BatchReads {
    state: Mutex<State>,
    /// Notified when the last publication under way ends.
    published: Condvar,
}

#[derive(Default)]
struct State {
    /// How many batches are under way.
    batches: usize,
    /// How many publications are under way, which
    /// [`BatchReads::supersede`] waits for: they have already decided what
    /// to publish.
    publishing: usize,
    /// Moved by every [`BatchReads::supersede`] a batch has to know of.
    clock: u64,
    /// The files superseded since the first of the batches began, each with
    /// the clock at that time.
    superseded: HashMap<String, u64>,
}

/// Counts as a batch under way until it is dropped.
pub(crate) struct BatchGuard<'a>(&'a BatchReads);

impl Drop for BatchGuard<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock();
        state.batches -= 1;
        if state.batches == 0 {
            state.superseded = HashMap::new();
        }
    }
}

/// When a batch read a file, see [`BatchReads::now`].
#[derive(Clone, Copy)]
pub(crate) struct ReadAt(u64);

/// Lets one batch publish until it is dropped.
pub(crate) struct Publishing<'a>(&'a BatchReads);

impl Drop for Publishing<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock();
        state.publishing -= 1;
        if state.publishing == 0 {
            self.0.published.notify_all();
        }
    }
}

impl Publishing<'_> {
    /// Whether the file at `uri` was not superseded since `read_at`.
    pub(crate) fn is_current(&self, read_at: ReadAt, uri: &str) -> bool {
        let state = self.0.state.lock();
        state
            .superseded
            .get(uri)
            .is_none_or(|&superseded| superseded <= read_at.0)
    }

    /// Drop the entries of `parsed` whose file was superseded since it was
    /// read.
    pub(crate) fn retain_current<T>(
        &self,
        parsed: &mut Vec<(ReadAt, T)>,
        uri_of: impl Fn(&T) -> &str,
    ) {
        let state = self.0.state.lock();
        if state.superseded.is_empty() {
            return;
        }
        parsed.retain(|(read_at, item)| {
            state
                .superseded
                .get(uri_of(item))
                .is_none_or(|&superseded| superseded <= read_at.0)
        });
    }
}

impl BatchReads {
    /// Begin a batch, before it reads its first file.
    pub(crate) fn begin(&self) -> BatchGuard<'_> {
        self.state.lock().batches += 1;
        BatchGuard(self)
    }

    /// Whether a batch is under way, and so may hold a file that no index
    /// knows to be parsed yet.
    pub(crate) fn any_under_way(&self) -> bool {
        self.state.lock().batches > 0
    }

    /// The time to keep with a file, taken *before* reading it.
    pub(crate) fn now(&self) -> ReadAt {
        ReadAt(self.state.lock().clock)
    }

    /// Start publishing.  What is published has to pass
    /// [`Publishing::retain_current`] while the guard is held.
    ///
    /// Never blocks on a waiting [`Self::supersede`], as a fair `RwLock`
    /// would: publishing can resolve a class, which can wake a dormant file
    /// and so publish another batch inside this one.
    pub(crate) fn publish(&self) -> Publishing<'_> {
        self.state.lock().publishing += 1;
        Publishing(self)
    }

    /// Keep what running batches have read of `uris` so far from being
    /// published after this returns.  To be called once the files have
    /// changed, and before purging or indexing them again.
    ///
    /// Waits for batches that are publishing right now, so the caller must
    /// hold no lock a publication takes.
    pub(crate) fn supersede<'a>(&self, uris: impl IntoIterator<Item = &'a str>) {
        let mut state = self.state.lock();
        if state.batches == 0 {
            return;
        }
        state.clock += 1;
        let clock = state.clock;
        for uri in uris {
            state.superseded.insert(uri.to_owned(), clock);
        }
        while state.publishing > 0 {
            self.published.wait(&mut state);
        }
    }
}

#[cfg(test)]
#[path = "batch_reads_tests.rs"]
mod tests;
