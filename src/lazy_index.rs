//! An index built on first use and kept until something it was read from
//! changes.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::{Mutex, RwLock};

/// A value built by the first caller that asks for it and shared with the
/// rest, until [`clear`](Self::clear) drops it to be built again.
#[derive(Debug)]
pub(crate) struct LazyIndex<T> {
    value: RwLock<Option<Arc<T>>>,
    /// Held while the value is built, so that callers asking for it at once
    /// build it once between them.
    building: Mutex<()>,
    /// How many times the value was cleared, which tells a build that what
    /// it read may have changed since.
    clears: AtomicU64,
}

impl<T> Default for LazyIndex<T> {
    fn default() -> Self {
        Self {
            value: RwLock::new(None),
            building: Mutex::new(()),
            clears: AtomicU64::new(0),
        }
    }
}

impl<T> LazyIndex<T> {
    /// The value, when it is built already.
    pub(crate) fn get(&self) -> Option<Arc<T>> {
        self.value.read().clone()
    }

    /// The value, built with `build` when there is none.
    ///
    /// `build` must not ask for this same index: the lock held while it
    /// runs is not re-entrant.  Nor may it [`clear`](Self::clear) it, or the
    /// value would never be kept: one cleared while it is built goes to the
    /// caller that built it and is built again for the next.
    pub(crate) fn get_or_build(&self, build: impl FnOnce() -> T) -> Arc<T> {
        self.get_current_or_build(|_| true, build)
    }

    /// [`get_or_build`](Self::get_or_build) that also builds the value
    /// again when `is_current` rejects the one there is.
    pub(crate) fn get_current_or_build(
        &self,
        is_current: impl Fn(&T) -> bool,
        build: impl FnOnce() -> T,
    ) -> Arc<T> {
        let current = || self.get().filter(|value| is_current(value));
        if let Some(value) = current() {
            return value;
        }
        let _building = self.building.lock();
        if let Some(value) = current() {
            return value;
        }
        let clears = self.clears();
        let value = Arc::new(build());
        let mut kept = self.value.write();
        *kept = (self.clears() == clears).then(|| Arc::clone(&value));
        value
    }

    /// How many times the value was cleared.  A cache the value is built
    /// from compares it from before a read with after, to leave out what it
    /// read before a change.
    pub(crate) fn clears(&self) -> u64 {
        self.clears.load(Ordering::Acquire)
    }

    /// Drop the value, and keep one being built from being stored.  Whether
    /// there was either.
    ///
    /// Call it once what the value is built from has changed: a build that
    /// starts after it is kept.
    pub(crate) fn clear(&self) -> bool {
        // Counted before the value is looked at, so that a build either sees
        // the count or has stored a value for this to find.
        self.clears.fetch_add(1, Ordering::AcqRel);
        // Most clears find nothing built, and need not hold up the readers.
        let built = self.value.read().is_some() && self.value.write().take().is_some();
        built || self.building.is_locked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_built_once_until_it_is_cleared() {
        let index = LazyIndex::default();
        assert!(index.get().is_none());
        assert!(!index.clear());
        assert_eq!(*index.get_or_build(|| 1), 1);
        assert_eq!(*index.get_or_build(|| 2), 1);
        assert!(index.clear());
        assert!(index.get().is_none());
        assert_eq!(*index.get_or_build(|| 3), 3);
    }

    #[test]
    fn a_value_that_is_not_current_is_built_again() {
        let index = LazyIndex::default();
        index.get_or_build(|| 1);
        assert_eq!(*index.get_current_or_build(|value| *value == 1, || 2), 1);
        assert_eq!(*index.get_current_or_build(|value| *value == 2, || 2), 2);
        assert_eq!(index.get().as_deref(), Some(&2));
    }

    #[test]
    fn a_value_cleared_while_it_is_built_is_not_kept() {
        let index = LazyIndex::default();
        let built = index.get_or_build(|| {
            assert!(index.clear());
            1
        });
        assert_eq!(*built, 1);
        assert!(index.get().is_none());
        assert_eq!(*index.get_or_build(|| 2), 2);
        assert_eq!(index.get().as_deref(), Some(&2));
    }

    #[test]
    fn callers_asking_at_once_build_the_value_once() {
        let index = LazyIndex::default();
        let builds = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    index.get_or_build(|| {
                        builds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    })
                });
            }
        });
        assert_eq!(builds.into_inner(), 1);
    }
}
