//! The stored results of the workspace pass, and the result ids that tell a
//! pull client which of them changed.

use std::collections::{HashMap, HashSet};

use tower_lsp_server::gen_lsp_types::Diagnostic;

/// Diagnostics for files that are not open in the editor.
///
/// Native results and each external tool's results are stored
/// separately so they can be updated independently; [`Self::merged`]
/// combines them per file.  Every update bumps a per-URI result id
/// (drawn from a session-global sequence) so the pull handler can
/// answer `Unchanged` cheaply.  Result ids are formatted as `ws{n}`,
/// which cannot collide with the numeric per-open-file result ids.
#[derive(Default)]
pub(crate) struct WorkspaceDiagnostics {
    /// Native diagnostics per file URI (only non-empty sets are kept).
    native: HashMap<String, Vec<Diagnostic>>,
    /// External tool diagnostics per source name per file URI.
    external: HashMap<&'static str, HashMap<String, Vec<Diagnostic>>>,
    /// Per-URI result id for pull `Unchanged` support.  A URI whose
    /// diagnostics clear stays in this map until the empty set has been
    /// delivered (see [`Self::retire`]).
    result_ids: HashMap<String, u64>,
    /// Session-global sequence feeding `result_ids`.
    seq: u64,
    /// The result id last delivered to the client for a URI, via either
    /// a `Full` or an `Unchanged` report. Lets [`Self::diff_for_pull`]
    /// answer `Unchanged` on its own record when the client never
    /// echoes an id back (see its docs).
    delivered: HashMap<String, String>,
}

impl WorkspaceDiagnostics {
    /// Give a URI a new result id, so its current set is delivered even
    /// when it is empty.
    pub(crate) fn bump(&mut self, uri: &str) {
        self.seq += 1;
        self.result_ids.insert(uri.to_string(), self.seq);
    }

    /// Store the native diagnostics for a file.  Returns `true` when
    /// the stored state changed (and the editor should be notified).
    pub(crate) fn set_native(&mut self, uri: &str, diags: Vec<Diagnostic>) -> bool {
        if diags.is_empty() {
            // Nothing stored and nothing new — the file was never
            // reported, so there is nothing to clear.
            if self.native.remove(uri).is_none() && !self.result_ids.contains_key(uri) {
                return false;
            }
        } else {
            self.native.insert(uri.to_string(), diags);
        }
        self.bump(uri);
        true
    }

    /// [`Self::set_native`] for a file the editor already has the stored
    /// set of, which it need not be sent again.
    pub(crate) fn update_native(&mut self, uri: &str, diags: Vec<Diagnostic>) -> bool {
        let stored = self.native.get(uri).map_or(&[][..], Vec::as_slice);
        stored != diags.as_slice() && self.set_native(uri, diags)
    }

    /// Replace one external tool's entire result set.  Returns the URIs
    /// whose diagnostics actually changed (old entries cleared by the new
    /// run are included so the editor drops them); URIs whose diagnostics
    /// are byte-for-byte identical between runs are left untouched so a
    /// re-run that changes nothing doesn't invalidate the client's cache
    /// for the whole project.
    pub(crate) fn set_external(
        &mut self,
        source: &'static str,
        results: HashMap<String, Vec<Diagnostic>>,
    ) -> Vec<String> {
        let entry = self.external.entry(source).or_default();
        let mut all: HashSet<&String> = entry.keys().collect();
        all.extend(results.keys());
        let updated: Vec<String> = all
            .into_iter()
            .filter(|uri| entry.get(*uri) != results.get(*uri))
            .cloned()
            .collect();
        *entry = results;
        for uri in &updated {
            self.bump(uri);
        }
        updated
    }

    /// Store one external tool's diagnostics for a single file (used
    /// when migrating live per-file results on `did_close`).
    pub(crate) fn set_external_for_uri(
        &mut self,
        source: &'static str,
        uri: &str,
        diags: Vec<Diagnostic>,
    ) {
        let entry = self.external.entry(source).or_default();
        if diags.is_empty() {
            if entry.remove(uri).is_none() {
                return;
            }
        } else {
            entry.insert(uri.to_string(), diags);
        }
        self.bump(uri);
    }

    /// Merge all sources for a file into one diagnostic set.
    ///
    /// Imprecise full-line diagnostics (external tools) are suppressed
    /// when a precise native diagnostic covers the same line, matching
    /// the behaviour of the live per-file pipeline.
    pub(crate) fn merged(&self, uri: &str) -> Vec<Diagnostic> {
        let mut out = self.native.get(uri).cloned().unwrap_or_default();
        for map in self.external.values() {
            if let Some(diags) = map.get(uri) {
                out.extend(diags.iter().cloned());
            }
        }
        crate::diagnostics::suppression::suppress_imprecise_overlaps(&mut out);
        crate::diagnostics::phpstan_equivalents::drop_phpstan_duplicates(&mut out);
        out
    }

    /// The result id for a URI, formatted for the wire (`ws{n}`).
    pub(crate) fn result_id(&self, uri: &str) -> Option<String> {
        self.result_ids.get(uri).map(|n| format!("ws{n}"))
    }

    /// All URIs with diagnostics, and those whose cleared set the editor
    /// has yet to be told about.
    pub(crate) fn tracked_uris(&self) -> Vec<String> {
        self.result_ids.keys().cloned().collect()
    }

    /// Whether any source has diagnostics stored for a file.
    fn has_results(&self, uri: &str) -> bool {
        self.native.contains_key(uri) || self.external.values().any(|map| map.contains_key(uri))
    }

    /// Forget a URI whose empty set the editor has been given.
    ///
    /// Without this, every file that was ever reported would keep its
    /// entries here, and a report in every pull, for the rest of the
    /// session.  Result ids come from a session-global sequence, so a file
    /// that is diagnosed again never repeats an id it had before.
    fn retire(&mut self, uri: &str) {
        self.result_ids.remove(uri);
        self.delivered.remove(uri);
    }

    /// The merged set of a file that is about to be published, retiring
    /// the file when the set is empty.
    pub(crate) fn take_for_publish(&mut self, uri: &str) -> Vec<Diagnostic> {
        if !self.has_results(uri) {
            self.retire(uri);
        }
        self.merged(uri)
    }

    /// Clear the stored native and external results for one file, e.g.
    /// when it is deleted.
    ///
    /// The file stays tracked, like in [`Self::clear_all`], until the
    /// editor has been told the set is now empty.  Returns whether anything
    /// was stored and so needs republishing.
    pub(crate) fn clear_uri(&mut self, uri: &str) -> bool {
        let mut changed = self.native.remove(uri).is_some();
        for map in self.external.values_mut() {
            changed |= map.remove(uri).is_some();
        }
        if changed {
            self.bump(uri);
        }
        changed
    }

    /// Clear every stored native and external result, e.g. when
    /// `[diagnostics] workspace` is switched off mid-session.
    ///
    /// Keeps the result-id bookkeeping (so `tracked_uris` still lists
    /// these URIs and the next pull is told they are now empty) rather
    /// than dropping the struct back to its default.
    /// Returns the URIs whose stored diagnostics were non-empty and so
    /// need republishing to the editor.
    pub(crate) fn clear_all(&mut self) -> Vec<String> {
        let mut changed: HashSet<String> = self.native.keys().cloned().collect();
        for map in self.external.values() {
            changed.extend(map.keys().cloned());
        }
        self.native.clear();
        self.external.clear();
        for uri in &changed {
            self.bump(uri);
        }
        changed.into_iter().collect()
    }

    /// Decide whether to answer `Unchanged` or resend full diagnostics
    /// for a tracked `uri`, given the id (if any) the client echoed back
    /// as its previous result for this URI. Returns the current result
    /// id plus `Some(diagnostics)` when a full report is needed, or
    /// `None` when `Unchanged` suffices.
    ///
    /// The client's echoed id is trusted first. Otherwise this falls
    /// back to the id it last delivered itself: some clients (editors
    /// with monorepo path dependencies outside the opened project) have
    /// nowhere to store diagnostics for a file outside their workspace
    /// root and so never echo an id for it, which would otherwise force
    /// a full re-serialization of that file on every single pull for
    /// the rest of the session. Reusing the server's own delivery record
    /// bounds that cost to one full report per change instead.
    ///
    /// An empty set is reported once, and the file is then retired, so
    /// later pulls leave it out.
    pub(crate) fn diff_for_pull(
        &mut self,
        uri: &str,
        client_previous: Option<&str>,
    ) -> (String, Option<Vec<Diagnostic>>) {
        let result_id = self
            .result_id(uri)
            .expect("diff_for_pull called with an untracked uri");
        if !self.has_results(uri) {
            self.retire(uri);
            return (result_id, Some(Vec::new()));
        }
        let unchanged = client_previous == Some(result_id.as_str())
            || self.delivered.get(uri) == Some(&result_id);
        self.delivered.insert(uri.to_string(), result_id.clone());
        let diags = if unchanged {
            None
        } else {
            Some(self.merged(uri))
        };
        (result_id, diags)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::diag;
    use super::*;

    #[test]
    fn set_native_tracks_and_clears() {
        let mut ws = WorkspaceDiagnostics::default();

        // An empty set for a never-reported file is a no-op.
        assert!(!ws.set_native("file:///a.php", Vec::new()));
        assert!(ws.result_id("file:///a.php").is_none());

        // Storing diagnostics tracks the file and bumps the id.
        assert!(ws.set_native("file:///a.php", vec![diag("unknown_class", 1)]));
        let first_id = ws.result_id("file:///a.php").expect("tracked");
        assert_eq!(ws.merged("file:///a.php").len(), 1);

        // Clearing a tracked file keeps it tracked with a new id so the
        // editor receives the (now empty) set.
        assert!(ws.set_native("file:///a.php", Vec::new()));
        let second_id = ws.result_id("file:///a.php").expect("still tracked");
        assert_ne!(first_id, second_id);
        assert!(ws.merged("file:///a.php").is_empty());
    }

    #[test]
    fn update_native_leaves_an_unchanged_set_alone() {
        let mut ws = WorkspaceDiagnostics::default();
        let set = || vec![diag("unknown_class", 1)];
        assert!(!ws.update_native("file:///a.php", Vec::new()));
        assert!(ws.update_native("file:///a.php", set()));
        let id = ws.result_id("file:///a.php");
        assert!(!ws.update_native("file:///a.php", set()));
        assert_eq!(ws.result_id("file:///a.php"), id);
        assert!(ws.update_native("file:///a.php", Vec::new()));
        assert!(ws.merged("file:///a.php").is_empty());
    }

    #[test]
    fn set_external_reports_cleared_uris() {
        let mut ws = WorkspaceDiagnostics::default();

        let mut first = HashMap::new();
        first.insert("file:///a.php".to_string(), vec![diag("phpstan", 1)]);
        first.insert("file:///b.php".to_string(), vec![diag("phpstan", 2)]);
        let updated = ws.set_external("phpstan", first);
        assert_eq!(updated.len(), 2);

        // The second run fixed a.php: it must appear in the updated set
        // so the editor drops its stale diagnostics.
        let mut second = HashMap::new();
        second.insert("file:///b.php".to_string(), vec![diag("phpstan", 2)]);
        let updated = ws.set_external("phpstan", second);
        assert!(updated.contains(&"file:///a.php".to_string()));
        assert!(
            !updated.contains(&"file:///b.php".to_string()),
            "b.php's diagnostics did not change, so it must not be re-bumped"
        );
        assert!(ws.merged("file:///a.php").is_empty());
        assert_eq!(ws.merged("file:///b.php").len(), 1);
    }

    #[test]
    fn set_external_leaves_unchanged_uris_alone() {
        let mut ws = WorkspaceDiagnostics::default();

        let mut first = HashMap::new();
        first.insert("file:///a.php".to_string(), vec![diag("phpstan", 1)]);
        ws.set_external("phpstan", first.clone());
        let id_before = ws.result_id("file:///a.php").expect("tracked");

        // Re-running the tool with byte-for-byte identical results must
        // not bump the result id: nothing changed, so the client's cached
        // result for this (and every other untouched) file stays valid.
        let updated = ws.set_external("phpstan", first);
        assert!(updated.is_empty());
        assert_eq!(ws.result_id("file:///a.php"), Some(id_before));
    }

    #[test]
    fn merged_combines_native_and_external_sources() {
        let mut ws = WorkspaceDiagnostics::default();
        ws.set_native("file:///a.php", vec![diag("unknown_class", 1)]);
        let mut phpstan = HashMap::new();
        phpstan.insert("file:///a.php".to_string(), vec![diag("argument.type", 7)]);
        ws.set_external("phpstan", phpstan);

        let merged = ws.merged("file:///a.php");
        assert_eq!(merged.len(), 2);
    }

    /// A deleted file's stored results go, native and external alike, but
    /// it stays tracked so a pull client is told its set is now empty.
    #[test]
    fn clear_uri_drops_every_source_and_keeps_tracking() {
        let mut ws = WorkspaceDiagnostics::default();
        ws.set_native("file:///a.php", vec![diag("unknown_class", 1)]);
        let mut phpstan = HashMap::new();
        phpstan.insert("file:///a.php".to_string(), vec![diag("argument.type", 7)]);
        ws.set_external("phpstan", phpstan);
        let id_before = ws.result_id("file:///a.php").expect("tracked");

        assert!(ws.clear_uri("file:///a.php"));
        assert!(ws.merged("file:///a.php").is_empty());
        assert!(ws.tracked_uris().contains(&"file:///a.php".to_string()));
        assert_ne!(ws.result_id("file:///a.php"), Some(id_before));
        assert!(!ws.clear_uri("file:///a.php"), "nothing left to clear");
    }

    /// Files that come and go must not add up: a cleared file is reported
    /// empty once, whether or not the client echoes ids, and then leaves
    /// nothing behind.
    #[test]
    fn a_cleared_file_is_reported_empty_once_and_then_forgotten() {
        for echo in [true, false] {
            let mut ws = WorkspaceDiagnostics::default();
            let mut seen_ids = HashSet::new();
            for round in 0..5 {
                // The second file is recreated under the same name.
                for uri in [format!("file:///f{round}.php"), "file:///same.php".into()] {
                    ws.set_native(&uri, vec![diag("unknown_class", 1)]);
                    let (id, diags) = ws.diff_for_pull(&uri, None);
                    assert_eq!(diags.map(|d| d.len()), Some(1));
                    assert!(seen_ids.insert(id.clone()), "{id} was used before");

                    assert!(ws.clear_uri(&uri));
                    let previous = echo.then_some(id.as_str());
                    let (id, diags) = ws.diff_for_pull(&uri, previous);
                    assert_eq!(diags, Some(Vec::new()), "the stale set must be cleared");
                    assert!(seen_ids.insert(id));

                    assert!(ws.tracked_uris().is_empty());
                    assert!(ws.result_ids.is_empty() && ws.delivered.is_empty());
                }
            }
        }
    }

    /// A push client never pulls, so publishing is what retires a file.
    #[test]
    fn publishing_an_empty_set_retires_the_file() {
        let mut ws = WorkspaceDiagnostics::default();
        ws.set_native("file:///a.php", vec![diag("unknown_class", 1)]);
        assert_eq!(ws.take_for_publish("file:///a.php").len(), 1);
        assert_eq!(ws.tracked_uris().len(), 1);

        ws.clear_uri("file:///a.php");
        assert!(ws.take_for_publish("file:///a.php").is_empty());
        assert!(ws.tracked_uris().is_empty());
    }

    #[test]
    fn diff_for_pull_falls_back_to_its_own_delivery_record() {
        let mut ws = WorkspaceDiagnostics::default();
        ws.set_native("file:///a.php", vec![diag("unknown_class", 1)]);

        // First pull: no previous id from the client, so a full report
        // is sent and the server records what it delivered.
        let (first_id, diags) = ws.diff_for_pull("file:///a.php", None);
        assert!(diags.is_some(), "first pull must send a full report");

        // A client that has nowhere to store this file's diagnostics
        // (e.g. it sits outside the opened workspace root) never echoes
        // an id back. Without server-side tracking this would resend
        // the full report forever; it must now answer Unchanged.
        let (second_id, diags) = ws.diff_for_pull("file:///a.php", None);
        assert_eq!(second_id, first_id);
        assert!(
            diags.is_none(),
            "a repeat pull with no client echo but no server-side change must be Unchanged"
        );

        // Once the diagnostics actually change, a full report is due
        // again even though the client still never echoes an id.
        ws.set_native("file:///a.php", vec![diag("unknown_class", 2)]);
        let (third_id, diags) = ws.diff_for_pull("file:///a.php", None);
        assert_ne!(third_id, second_id);
        assert!(diags.is_some(), "changed diagnostics must be re-sent");
    }
}
