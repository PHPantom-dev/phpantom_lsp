//! The entity classes, fields and variables DQL names, kept only where the
//! calls giving the DQL are Doctrine ORM's.
//!
//! The symbol map picks DQL out of a call by its method name, before any
//! types are known, and DBAL's query builder shares the names `from()`,
//! `innerJoin()`, `leftJoin()` and `where()` with the ORM's.  So the class
//! names the extractor reads there may be DBAL table names, the variables
//! table aliases and the fields columns.  It records each with the calls
//! its meaning depends on (see [`SymbolMap::dql_spans`] and
//! [`SymbolMap::dql_aliases`]), and the map [`Backend::symbol_map_for`]
//! hands out drops the ones with a call the type engine does not confirm
//! is made on the class it has to be, so that every feature reading them
//! sees the same answer.
//!
//! The answer is worked out once per file, the first time its map is asked
//! for, and kept until the file is re-parsed or a change elsewhere may
//! retype a receiver (see [`Backend::retire_typed_receiver_spans`]).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use crate::Backend;
use crate::doctrine::sites::DqlCallRef;
use crate::symbol_map::{ClassRefContext, DocblockMemberRef, SymbolKind, SymbolMap};

/// One file's symbol map with what its unconfirmed DQL names dropped.
pub(crate) struct ConfirmedDqlMap {
    /// [`TypedReceiverState::epoch`] as it read before the
    /// receivers were resolved.
    ///
    /// [`TypedReceiverState::epoch`]: crate::symbol_map::TypedReceiverState::epoch
    epoch: u64,
    /// The map as the parse published it.  Held weakly, only to tell
    /// whether the file has been re-parsed since: the allocation outlives
    /// the map, so its address cannot be reused by a newer one.
    published: Weak<SymbolMap>,
    map: Arc<SymbolMap>,
}

thread_local! {
    /// The files whose DQL receivers are being resolved on this thread.
    static CONFIRMING: std::cell::RefCell<HashSet<String>> = std::cell::RefCell::default();
}

/// Marks one file as being confirmed for as long as it lives.
struct ConfirmingGuard {
    uri: String,
}

impl ConfirmingGuard {
    fn enter(uri: &str) -> Option<Self> {
        CONFIRMING
            .with(|confirming| confirming.borrow_mut().insert(uri.to_string()))
            .then(|| Self {
                uri: uri.to_string(),
            })
    }
}

impl Drop for ConfirmingGuard {
    fn drop(&mut self) {
        CONFIRMING.with(|confirming| confirming.borrow_mut().remove(&self.uri));
    }
}

impl Backend {
    /// `published`, the symbol map a parse published for `uri`, without the
    /// DQL class names, fields and variables that have a call not confirmed
    /// to be Doctrine ORM's.
    ///
    /// `published` itself, without any work, for a file whose DQL names
    /// none, which is every file outside a Doctrine project.  Also
    /// `published` while the file's own receivers are being resolved, which
    /// reads its map, and when its text no longer matches the map.
    pub(crate) fn with_confirmed_dql(
        &self,
        uri: &str,
        published: Arc<SymbolMap>,
    ) -> Arc<SymbolMap> {
        if !published.doctrine.has_dql_names() {
            return published;
        }
        // Read before resolving: a change that retypes a receiver while
        // they are being resolved retires the answer instead of it being
        // cached as current.
        let epoch = self.typed_receivers.epoch.load(Ordering::Acquire);
        if let Some(entry) = self.doctrine_confirmed_maps.read().get(uri)
            && entry.epoch == epoch
            && std::ptr::eq(entry.published.as_ptr(), Arc::as_ptr(&published))
        {
            return Arc::clone(&entry.map);
        }

        let Some(_confirming) = ConfirmingGuard::enter(uri) else {
            return published;
        };
        let Some(content) = self.effective_content(uri) else {
            return published;
        };
        if !published.matches_source(&content) {
            return published;
        }

        let receivers: HashMap<u32, &'static str> = published
            .doctrine
            .spans
            .iter()
            .flat_map(|site| site.calls.iter())
            .chain(
                published
                    .doctrine
                    .aliases
                    .iter()
                    .flat_map(|site| site.calls.iter()),
            )
            .map(|call| (call.call, call.receiver))
            .collect();
        let confirmed = {
            let _project = self.enter_project_scope(uri);
            let _resolver_guard =
                crate::type_engine::call_resolution::activate_type_engine_caches();
            let _cache_guard = crate::virtual_members::with_active_resolved_class_cache(
                &self.resolved_class_cache,
            );
            let file = self.file_context(uri);
            crate::doctrine::dql_diagnostics::confirmed_receiver_calls(
                self, &file, &content, &receivers,
            )
        };
        let is_confirmed =
            |calls: &[DqlCallRef]| calls.iter().all(|call| confirmed.contains(&call.call));
        let rejected: HashSet<u32> = published
            .doctrine
            .spans
            .iter()
            .filter(|site| !is_confirmed(&site.calls))
            .map(|site| site.start)
            .collect();
        let aliases_rejected = !published
            .doctrine
            .aliases
            .iter()
            .all(|site| is_confirmed(&site.calls));

        let map = if rejected.is_empty() && !aliases_rejected {
            Arc::clone(&published)
        } else {
            let mut map = SymbolMap::clone(&published);
            if !rejected.is_empty() {
                map.spans.retain(|span| {
                    !(matches!(
                        span.kind,
                        SymbolKind::ClassReference {
                            context: ClassRefContext::Dql,
                            ..
                        } | SymbolKind::MemberAccess {
                            docblock_ref: DocblockMemberRef::EntityField,
                            ..
                        }
                    ) && rejected.contains(&span.start))
                });
                map.doctrine
                    .spans
                    .retain(|site| !rejected.contains(&site.start));
                map.rebuild_span_indices();
            }
            map.doctrine
                .aliases
                .retain(|site| is_confirmed(&site.calls));
            Arc::new(map)
        };

        let mut cache = self.doctrine_confirmed_maps.write();
        if self.typed_receivers.epoch.load(Ordering::Acquire) == epoch {
            cache.insert(
                uri.to_string(),
                ConfirmedDqlMap {
                    epoch,
                    published: Arc::downgrade(&published),
                    map: Arc::clone(&map),
                },
            );
        }
        map
    }

    /// Drop every file's confirmed map, for a change that may retype a
    /// receiver anywhere.
    pub(crate) fn retire_confirmed_dql_maps(&self) {
        if !self.doctrine_confirmed_maps.read().is_empty() {
            self.doctrine_confirmed_maps.write().clear();
        }
    }
}
