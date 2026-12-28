//! Find References (`textDocument/references`).
//!
//! When the user invokes "Find All References" on a symbol, the LSP
//! collects every occurrence of that symbol across the project.
//!
//! **Same-file references** are answered from the precomputed
//! [`SymbolMap`] — we iterate all spans and collect those that match
//! the symbol under the cursor.
//!
//! **Cross-file references** iterate every `SymbolMap` stored in
//! `self.files` (one per opened / parsed file).  For files that
//! are in the workspace but have not been opened yet, we lazily parse
//! them on demand (via the fqn_uri_index, PSR-4, and workspace scan).
//!
//! **Variable references** (including `$this`) are strictly scoped to
//! the enclosing function / method / closure body within the current
//! file.
//!
//! **Member references** (methods, properties, constants) are filtered
//! by the class hierarchy of the target member.  When the user triggers
//! "Find References" on `MyClass::save()`, only accesses where the
//! subject resolves to a class in the same inheritance tree are returned.
//! Accesses on unrelated classes that happen to have a member with the
//! same name are excluded.
//!
//! The per-symbol-kind finders live in sibling submodules
//! ([`dispatch`], [`variables`], [`classes`], [`members`], [`labels`],
//! [`functions`]); this module retains the shared symbol-map snapshot
//! helpers, the workspace-indexing pipeline, and the free helpers those
//! finders share.

mod classes;
mod covers;
mod dispatch;
mod events;
mod functions;
mod labels;
pub(crate) mod member_scope;
pub(crate) mod members;
pub(crate) mod packages;
mod receivers;
mod string_keys;
pub(crate) mod unparsed;
mod variables;

pub(crate) use member_scope::{AccessReceiver, enclosing_class_for_member};
pub(crate) use members::{MemberDeclarationReferenceQuery, MemberRefKind};
use std::collections::HashSet;
use std::sync::Arc;
#[cfg(feature = "magento")]
pub(crate) use string_keys::extend_unique;
pub(crate) use string_keys::find_string_key_references;
#[cfg(feature = "laravel")]
pub(crate) use string_keys::find_string_key_usages;

use tower_lsp_server::gen_lsp_types::{Location, Position, Range, Uri};

use crate::Backend;
use crate::atom::Atom;
use crate::names::resolve_to_fqn;
use crate::reference_index::ReferenceIndexKey;
use crate::symbol_map::SymbolMap;
use crate::util::strip_fqn_prefix;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReferenceSearchMode {
    References,
    Rename,
}

impl ReferenceSearchMode {
    fn include_declaring_interfaces(self) -> bool {
        matches!(self, ReferenceSearchMode::References)
    }
}

impl Backend {
    /// Snapshot all symbol maps for user (non-library, non-stub) files. A
    /// vendor path that `[indexing] include` names is user code.
    ///
    /// Ensures the workspace is indexed first, then returns a cloned
    /// snapshot of every symbol map whose URI is not library code or the
    /// internal stub scheme.  The cross-file
    /// reference scanners use this to restrict results to user code.
    pub(crate) fn user_file_symbol_maps(&self) -> Vec<(String, Arc<SymbolMap>)> {
        self.ensure_workspace_index_ready_for_request();
        self.user_file_symbol_maps_matching(None)
    }

    /// Like [`user_file_symbol_maps`], but never blocks on (or
    /// triggers) workspace indexing. It snapshots whatever is already
    /// parsed. It still confirms what DQL names, which runs the type
    /// engine, so a build that the type engine itself can ask for must
    /// not take it.
    #[cfg(feature = "yii")]
    pub(crate) fn user_file_symbol_maps_nonblocking(&self) -> Vec<(String, Arc<SymbolMap>)> {
        self.user_file_symbol_maps_matching(None)
    }

    pub(crate) fn user_file_symbol_maps_for_reference_keys(
        &self,
        keys: &[ReferenceIndexKey],
    ) -> Vec<(String, Arc<SymbolMap>)> {
        self.ensure_workspace_index_ready_for_request();
        let candidate_uris = self.reference_candidate_uris_for_keys(keys);
        self.user_file_symbol_maps_matching(candidate_uris.as_ref())
    }

    /// User-file symbol maps that mention a method in any PHP-valid casing.
    #[cfg(feature = "laravel")]
    pub(crate) fn user_file_symbol_maps_for_methods(
        &self,
        names: &[&str],
    ) -> Vec<(String, Arc<SymbolMap>)> {
        self.ensure_workspace_index_ready_for_request();
        let candidate_uris = self.reference_candidate_uris_for_methods(names);
        self.user_file_symbol_maps_matching(candidate_uris.as_ref())
    }

    /// The URIs `wanted` picks among the user files that have been parsed,
    /// those the index let go of since included, without confirming what
    /// their DQL names, waking any or waiting for the workspace index.
    /// Sorted, so that what a table is built from does not depend on which
    /// files are open.
    ///
    /// `wanted` runs for every parsed file with the file table locked, so it
    /// is a test of the URI's text, and only what it picks is copied.
    ///
    /// For a build that holds a lock and needs no symbol map: confirming
    /// runs the type engine, which may ask for the very thing being built.
    #[cfg(feature = "laravel")]
    pub(crate) fn user_file_uris_unconfirmed(&self, wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        let mut uris: Vec<String> = {
            // Both locks at once, in the order that moving a file between
            // the two takes them, or a file on its way would be in neither.
            let files = self.files.read();
            let dormant = self.dormant_files.read();
            let resident = files
                .iter()
                .filter(|(_, state)| state.symbol_map.is_some())
                .map(|(uri, _)| uri);
            // One whose latest parse failed is in both, without a map.
            let asleep = dormant.iter().filter(|uri| {
                files
                    .get(*uri)
                    .is_none_or(|state| state.symbol_map.is_none())
            });
            resident
                .chain(asleep)
                .filter(|uri| wanted(uri) && self.is_user_file_uri(uri, &vendor_prefixes))
                .cloned()
                .collect()
        };
        uris.sort_unstable();
        uris
    }

    /// Whether `uri` is neither a stub nor library code, judged against a
    /// copy of `vendor_uri_prefixes` the caller took once.
    pub(crate) fn is_user_file_uri(&self, uri: &str, vendor_prefixes: &[String]) -> bool {
        !crate::stubs::is_stub_uri(uri) && !self.is_library_uri_under(uri, vendor_prefixes)
    }

    /// The URIs of the files [`user_file_symbol_maps_for_methods`] answers
    /// for, without confirming what their DQL names (see
    /// [`user_file_uris_unconfirmed`]).
    ///
    /// [`user_file_symbol_maps_for_methods`]: Self::user_file_symbol_maps_for_methods
    /// [`user_file_uris_unconfirmed`]: Self::user_file_uris_unconfirmed
    #[cfg(feature = "laravel")]
    pub(crate) fn user_file_uris_for_methods_unconfirmed(&self, names: &[&str]) -> Vec<String> {
        self.ensure_workspace_index_ready_for_request();
        let candidate_uris = self.reference_candidate_uris_for_methods(names);
        self.parsed_user_files(candidate_uris.as_ref())
            .into_iter()
            .map(|(uri, _)| uri)
            .collect()
    }

    /// Like [`user_file_symbol_maps_for_reference_keys`], but never
    /// blocks on (or triggers) workspace indexing — it snapshots
    /// whatever is already parsed.  For callers on hot paths
    /// (`update_ast`) where waiting on the index lock would stall
    /// typing or deadlock a parse worker.  Before the reference index
    /// is built the candidate filter is unavailable, so this falls
    /// back to every parsed user file.
    #[cfg(feature = "laravel")]
    pub(crate) fn user_file_symbol_maps_for_reference_keys_nonblocking(
        &self,
        keys: &[ReferenceIndexKey],
    ) -> Vec<(String, Arc<SymbolMap>)> {
        let candidate_uris = self.reference_candidate_uris_for_keys(keys);
        self.user_file_symbol_maps_matching(candidate_uris.as_ref())
    }

    /// The user files that access a member spelled as one of `names`, with
    /// their symbol maps as published.
    ///
    /// Waits for the workspace index, so that no file is missed.  A backend
    /// that skips the reference index asks each file it has parsed instead,
    /// and leaves the rest of the project to
    /// [`unparsed_files_accessing_members_in_closures`].
    ///
    /// [`unparsed_files_accessing_members_in_closures`]: Self::unparsed_files_accessing_members_in_closures
    pub(crate) fn user_files_accessing_members(
        &self,
        names: &[Atom],
    ) -> Vec<(String, Arc<SymbolMap>)> {
        if !self.skip_reference_index {
            self.ensure_workspace_index_ready_for_request();
        }
        let accesses_one = |map: &SymbolMap| {
            names
                .iter()
                .any(|name| map.member_access_indices.contains_key(name))
        };
        let keys: Vec<ReferenceIndexKey> = names
            .iter()
            .flat_map(|name| {
                [false, true].map(|is_static| ReferenceIndexKey::Member {
                    name: name.to_string(),
                    is_static,
                })
            })
            .collect();
        if let Some(uris) = self.reference_candidate_uris_for_keys(&keys) {
            let mut files = self.parsed_user_files(Some(&uris));
            // A declaration is filed under the same key as an access.
            files.retain(|(_, map)| accesses_one(map));
            return files;
        }
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        self.files
            .read()
            .iter()
            .filter_map(|(uri, state)| {
                let map = state.symbol_map.as_ref()?;
                (accesses_one(map) && self.is_user_file_uri(uri, &vendor_prefixes))
                    .then(|| (uri.clone(), Arc::clone(map)))
            })
            .collect()
    }

    fn user_file_symbol_maps_matching(
        &self,
        candidate_uris: Option<&HashSet<Arc<str>>>,
    ) -> Vec<(String, Arc<SymbolMap>)> {
        let mut snapshot = self.parsed_user_files(candidate_uris);
        // Confirming what a file's DQL names runs the type engine, which
        // reads `files`, so it waits for the lock to be released.
        for (uri, map) in &mut snapshot {
            if map.doctrine.has_dql_names() {
                *map = self.with_confirmed_dql(uri, Arc::clone(map));
            }
        }
        snapshot
    }

    /// The user files that have been parsed, limited to `candidate_uris`
    /// when given, with their symbol maps as published.
    fn parsed_user_files(
        &self,
        candidate_uris: Option<&HashSet<Arc<str>>>,
    ) -> Vec<(String, Arc<SymbolMap>)> {
        // A file the index let go of is read the way the editor would
        // have it, which takes its parse.
        if let Some(uris) = candidate_uris {
            self.wake_dormant_files(uris.iter().map(|uri| &**uri));
        }
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        let maps = self.files.read();
        let snapshot_entry = |(uri, state): (&String, &Arc<crate::file_state::FileState>)| {
            let map = state.symbol_map.as_ref()?;
            self.is_user_file_uri(uri, &vendor_prefixes)
                .then(|| (uri.clone(), Arc::clone(map)))
        };
        match candidate_uris {
            Some(uris) => uris
                .iter()
                .filter_map(|uri| maps.get_key_value(uri.as_ref()))
                .filter_map(snapshot_entry)
                .collect(),
            None => maps.iter().filter_map(snapshot_entry).collect(),
        }
    }

    pub(super) fn reference_file_content(&self, uri: &str) -> Option<String> {
        self.reference_file_content_arc(uri)
            .map(|content| String::clone(&content))
    }

    /// Read content in the coordinate space used by the file's symbol map.
    /// Blade maps describe generated PHP; locations are translated for the client later.
    pub(crate) fn reference_file_content_arc(&self, uri: &str) -> Option<Arc<String>> {
        if self.is_php_template(uri)
            && let Some(content) = self.template_virtual_php_arc(uri)
        {
            return Some(content);
        }
        self.get_file_content_arc(uri)
    }

    /// Enter the per-file scan window (80..100) of the current
    /// request's progress bar and register `total` files to scan.
    /// No-op when no progress sink is attached.
    pub(crate) fn begin_request_scan_window(&self, total: usize, label: &str) {
        if let Some(state) = self.request_progress.as_deref() {
            state.set_scope(80, 100, label);
            state.add_total(total as u64);
        }
    }

    /// Record one scanned file in the current request's progress bar.
    pub(crate) fn request_scan_file_done(&self) {
        if let Some(state) = self.request_progress.as_deref() {
            state.add_done(1);
        }
    }

    /// Run one Find References search over the files the reference index
    /// names as candidates for `candidate_keys`, and return what it found
    /// in reporting order.
    ///
    /// This owns what every per-kind search shares: the candidate snapshot,
    /// the progress window, one [`CandidateFile`] per file, and the final
    /// sort.  `scan` reports the matches in one file.  Beyond two files the
    /// scan runs on a worker pool, the way the reference-count lens batch
    /// does, since resolving a member access's receiver or a `new`
    /// expression's class walks the type engine over the file.
    ///
    /// When the target is declared in an installed package, `packages`
    /// names it, and the package's files are searched along with the
    /// project's (see [`packages`]).
    pub(super) fn scan_reference_candidates(
        &self,
        candidate_keys: &[ReferenceIndexKey],
        packages: Option<packages::PackageScope>,
        progress_label: &str,
        scan: impl Fn(&CandidateFile<'_>, &Arc<SymbolMap>, &mut Vec<Location>) + Sync,
    ) -> Vec<Location> {
        let mut snapshot = self.user_file_symbol_maps_for_reference_keys(candidate_keys);
        let _parses = packages.is_some().then(|| self.keep_package_parses());
        if let Some(scope) = packages {
            let found = {
                let known: HashSet<&str> = snapshot.iter().map(|(uri, _)| uri.as_str()).collect();
                self.package_symbol_maps(&scope, &known)
            };
            snapshot.extend(found);
        }
        let mut locations =
            self.scan_candidate_snapshot(snapshot, progress_label, |file, symbol_map| {
                let mut found = Vec::new();
                scan(file, symbol_map, &mut found);
                found
            });
        sort_locations_for_references(&mut locations);
        locations
    }

    /// Run `scan` over every file of a candidate snapshot and concatenate
    /// what it reports.
    ///
    /// The loop under every search: one progress window, one
    /// [`CandidateFile`] per file, serial for two files or fewer and a
    /// worker pool beyond that.  A search that needs more than a flat
    /// location list (the lens batch attributes each hit to one of several
    /// queries) builds its own snapshot and folds the results itself.
    pub(super) fn scan_candidate_snapshot<T: Send>(
        &self,
        snapshot: Vec<(String, Arc<SymbolMap>)>,
        progress_label: &str,
        scan: impl Fn(&CandidateFile<'_>, &Arc<SymbolMap>) -> Vec<T> + Sync,
    ) -> Vec<T> {
        self.begin_request_scan_window(snapshot.len(), progress_label);

        let scan_file = |(uri, symbol_map): &(String, Arc<SymbolMap>)| {
            self.request_scan_file_done();
            let file = CandidateFile::new(self, uri);
            scan(&file, symbol_map)
        };
        let mut results = Vec::new();
        if snapshot.len() <= 2 {
            for entry in &snapshot {
                results.extend(scan_file(entry));
            }
        } else {
            let found =
                crate::parallel::map_indexed("reference-scan", snapshot.len(), |_, index| {
                    let found = scan_file(&snapshot[index]);
                    (!found.is_empty()).then_some(found)
                });
            for (_, found) in found {
                results.extend(found);
            }
        }
        results
    }
}

/// What one file needs to turn a class, function or constant reference
/// span into a fully-qualified name.
///
/// The `use` map is loaded on the first span that needs it: most spans
/// are answered by the name resolver alone, and most files carry no span
/// the search is interested in at all.
pub(super) struct SpanFqnResolver<'a> {
    backend: &'a Backend,
    file_uri: &'a str,
    /// The file's namespace blocks, which a name the resolver does not
    /// track is resolved against.
    spans: Vec<crate::types::NamespaceSpan>,
    resolved_names: Option<Arc<crate::names::OwnedResolvedNames>>,
    use_map: std::cell::OnceCell<std::collections::HashMap<String, String>>,
}

impl<'a> SpanFqnResolver<'a> {
    pub(super) fn new(backend: &'a Backend, file_uri: &'a str) -> Self {
        Self {
            backend,
            file_uri,
            spans: backend.namespace_spans_for_uri(file_uri),
            resolved_names: backend
                .file_state(file_uri)
                .and_then(|state| state.resolved_names.clone()),
            use_map: std::cell::OnceCell::new(),
        }
    }

    /// The namespace in effect at `offset`.
    pub(super) fn namespace_at(&self, offset: u32) -> &Option<String> {
        const GLOBAL: &Option<String> = &None;
        crate::types::NamespaceSpan::containing(&self.spans, offset)
            .map_or(GLOBAL, |span| &span.namespace)
    }

    /// The fully-qualified name the class reference span at `span_start`
    /// refers to: [`Self::fqn`], except that a Drupal plugin's annotation
    /// no import names is found the way plugin discovery finds it.
    pub(super) fn class_fqn(
        &self,
        name: &str,
        is_fqn: bool,
        context: crate::symbol_map::ClassRefContext,
        span_start: u32,
    ) -> String {
        if context == crate::symbol_map::ClassRefContext::Annotation
            && !is_fqn
            && let Some(fqn) =
                self.backend
                    .drupal_annotation_class(self.file_uri, name, span_start, |first| {
                        let imports = match crate::types::NamespaceSpan::containing(
                            &self.spans,
                            span_start,
                        ) {
                            Some(block) if self.spans.len() > 1 => &block.use_map,
                            _ => self
                                .use_map
                                .get_or_init(|| self.backend.file_use_map(self.file_uri)),
                        };
                        crate::names::lookup_import(imports, first).is_some()
                    })
        {
            return fqn;
        }
        self.fqn(name, is_fqn, span_start)
    }

    /// The fully-qualified name the span at `span_start` refers to.
    ///
    /// A name written fully qualified already is one; otherwise the name
    /// resolver's answer for that offset wins, and failing that (a
    /// docblock-sourced reference, which the resolver does not track) the
    /// file's `use` map and namespace decide.
    pub(super) fn fqn(&self, name: &str, is_fqn: bool, span_start: u32) -> String {
        if is_fqn {
            return name.to_string();
        }
        if let Some(fqn) = self
            .resolved_names
            .as_deref()
            .and_then(|rn| rn.get(span_start))
        {
            return fqn.to_string();
        }
        // A file with several blocks keeps each block's imports on its span.
        if self.spans.len() > 1
            && let Some(span) = crate::types::NamespaceSpan::containing(&self.spans, span_start)
        {
            return resolve_to_fqn(name, &span.use_map, &span.namespace);
        }
        let use_map = self
            .use_map
            .get_or_init(|| self.backend.file_use_map(self.file_uri));
        resolve_to_fqn(name, use_map, self.namespace_at(span_start))
    }
}

/// Normalise a class FQN: strip leading `\` if present.
pub(crate) fn normalize_fqn(fqn: &str) -> String {
    strip_fqn_prefix(fqn).to_string()
}

/// [`normalize_fqn`] plus ASCII case folding, for the sets that decide
/// whether two spellings name the same class.  PHP resolves class names
/// case-insensitively, so `App\WIDGET` and `App\Widget` have to compare
/// equal; only use this for membership tests, never for a name that is
/// shown to the user or written back into source.
pub(super) fn fold_class_fqn(fqn: &str) -> String {
    strip_fqn_prefix(fqn).to_ascii_lowercase()
}

pub(super) fn static_call_root(
    expr: &crate::type_engine::subject_expr::SubjectExpr,
) -> Option<(&str, &str)> {
    match expr {
        crate::type_engine::subject_expr::SubjectExpr::CallExpr { callee, .. } => {
            static_call_root(callee)
        }
        crate::type_engine::subject_expr::SubjectExpr::MethodCall { base, .. } => {
            static_call_root(base)
        }
        crate::type_engine::subject_expr::SubjectExpr::StaticMethodCall { class, method } => {
            Some((class.as_str(), method.as_str()))
        }
        _ => None,
    }
}

pub(super) fn is_laravel_builder_static_entrypoint(method_name: &str) -> bool {
    matches!(
        method_name.to_ascii_lowercase().as_str(),
        "query"
            | "newquery"
            | "where"
            | "wherein"
            | "wherenull"
            | "wherenotnull"
            | "orderby"
            | "select"
            | "with"
            | "without"
            | "latest"
            | "oldest"
    )
}

/// Whether a member name is the PHP constructor (`__construct`).
///
/// PHP method names are case-insensitive, so `__CONSTRUCT` matches too.
pub(super) fn is_constructor_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("__construct")
}

/// Put the locations a Find References answer carries into the order an
/// editor lists them: by file, then by position within it, with the
/// locations that start at the same place collapsed to the first one found.
///
/// This is the one place a search de-duplicates. Checking every hit
/// against every location found so far is quadratic in the hit count, and
/// a widely used name has thousands of them.
pub(crate) fn sort_locations_for_references(locations: &mut Vec<Location>) {
    locations.sort_by(|a, b| {
        a.uri
            .as_str()
            .cmp(b.uri.as_str())
            .then(a.range.start.line.cmp(&b.range.start.line))
            .then(a.range.start.character.cmp(&b.range.start.character))
    });
    locations.dedup_by(|later, earlier| {
        later.uri == earlier.uri && later.range.start == earlier.range.start
    });
}

/// Check whether a resolved class name is the target FQN, or one of the
/// target's [aliases](Backend::class_aliases_of) when their uses count too.
///
/// PHP resolves class names case-insensitively, so `WIDGET` and `Widget`
/// are the same class and the comparisons here fold case.
pub(super) fn class_names_match(resolved: &str, target: &str, aliases: &[String]) -> bool {
    resolved.eq_ignore_ascii_case(target)
        || aliases
            .iter()
            .any(|alias| resolved.eq_ignore_ascii_case(alias))
}

/// The keys of the files that name `target` or one of its `aliases`.
pub(super) fn aliased_class_candidate_keys(
    target: &str,
    aliases: &[String],
) -> Vec<ReferenceIndexKey> {
    std::iter::once(target)
        .chain(aliases.iter().map(String::as_str))
        .flat_map(|name| class_candidate_keys(name, crate::util::short_name(name)))
        .collect()
}

fn class_candidate_keys(target: &str, target_short: &str) -> Vec<ReferenceIndexKey> {
    symbol_candidate_names(target, target_short)
        .into_iter()
        .map(ReferenceIndexKey::class_owned)
        .collect()
}

pub(super) fn function_candidate_keys(target: &str, target_short: &str) -> Vec<ReferenceIndexKey> {
    symbol_candidate_names(target, target_short)
        .into_iter()
        .map(ReferenceIndexKey::function_owned)
        .collect()
}

pub(super) fn constant_candidate_keys(target: &str, target_short: &str) -> Vec<ReferenceIndexKey> {
    symbol_candidate_names(target, target_short)
        .into_iter()
        .map(ReferenceIndexKey::Constant)
        .collect()
}

fn symbol_candidate_names(target: &str, target_short: &str) -> Vec<String> {
    let mut keys = vec![
        strip_fqn_prefix(target).to_string(),
        strip_fqn_prefix(target_short).to_string(),
    ];
    keys.sort();
    keys.dedup();
    keys
}

pub(super) fn member_candidate_keys(
    target_member: &str,
    target_is_static: bool,
    hierarchy: Option<&member_scope::MemberScope>,
) -> Vec<ReferenceIndexKey> {
    let mut keys = vec![ReferenceIndexKey::Member {
        name: target_member.to_string(),
        is_static: target_is_static,
    }];
    if hierarchy.is_some() {
        keys.push(ReferenceIndexKey::Member {
            name: target_member.to_string(),
            is_static: !target_is_static,
        });
    }
    keys
}

/// A candidate file of a reference search, read only once a hit in it
/// needs the text.
///
/// Most candidate files turn out to hold nothing, so reading one up front
/// is wasted. Once one is read, every hit in it shares one line table:
/// converting each hit with [`offset_to_position`] rescans the file from
/// the top, which makes a busy file quadratic in its own size.
///
/// [`offset_to_position`]: crate::text_position::offset_to_position
pub(crate) struct CandidateFile<'a> {
    backend: &'a Backend,
    uri: &'a str,
    url: std::cell::OnceCell<Option<Uri>>,
    content: std::cell::OnceCell<Option<Arc<String>>>,
    line_starts: std::cell::OnceCell<Vec<usize>>,
}

impl<'a> CandidateFile<'a> {
    pub(super) fn new(backend: &'a Backend, uri: &'a str) -> Self {
        Self {
            backend,
            uri,
            url: std::cell::OnceCell::new(),
            content: std::cell::OnceCell::new(),
            line_starts: std::cell::OnceCell::new(),
        }
    }

    /// The URI the symbol map is keyed by.
    pub(super) fn uri(&self) -> &'a str {
        self.uri
    }

    /// The file's URI as a location carries it, or `None` when it does not
    /// parse.
    pub(super) fn url(&self) -> Option<Uri> {
        self.url
            .get_or_init(|| crate::util::parse_url(self.uri))
            .clone()
    }

    /// The location between two byte offsets in [`Self::content`], or
    /// `None` when the file cannot be read or its URI does not parse.
    pub(super) fn location(&self, start: u32, end: u32) -> Option<Location> {
        let range = self.range(start, end)?;
        Some(Location {
            uri: self.url()?,
            range,
        })
    }

    /// The text Find References reads the file as (the virtual PHP of a
    /// Blade template), or `None` when it cannot be read.
    pub(super) fn content(&self) -> Option<&Arc<String>> {
        self.content
            .get_or_init(|| self.backend.reference_file_content_arc(self.uri))
            .as_ref()
    }

    /// The position of a byte offset in [`Self::content`].
    pub(super) fn position(&self, offset: u32) -> Option<Position> {
        let content = self.content()?;
        let line_starts = self
            .line_starts
            .get_or_init(|| crate::text_position::line_starts(content));
        Some(crate::text_position::position_in(
            content,
            line_starts,
            offset as usize,
        ))
    }

    /// The range between two byte offsets in [`Self::content`].
    pub(super) fn range(&self, start: u32, end: u32) -> Option<Range> {
        Some(Range::new(self.position(start)?, self.position(end)?))
    }
}

/// Record a location. Duplicates are collapsed once, by
/// [`sort_locations_for_references`], when the search is done.
pub(crate) fn push_location(
    locations: &mut Vec<Location>,
    uri: &Uri,
    start: Position,
    end: Position,
) {
    locations.push(Location {
        uri: uri.clone(),
        range: Range { start, end },
    });
}

#[cfg(test)]
mod tests;
