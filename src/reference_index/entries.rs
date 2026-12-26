//! The entries one file contributes to the reference index.

use super::{FxMap, ReferenceEntries, ReferenceIndexKey, string_key_reference_key};
use crate::Backend;
use crate::backend::file_access::FileView;
use crate::names::resolve_to_fqn;
use crate::symbol_map::{
    ReceiverFrameworks, SelfStaticParentKind, StringKeyKind, SymbolKind, SymbolMap,
};
use crate::util::{build_fqn, short_name, strip_fqn_prefix};

impl Backend {
    /// Build the `(key, reference_count)` pairs a file contributes to the
    /// index, one per distinct key in the order the file first names it.
    /// The caller interns the URI once per file and shares it across every
    /// key, rather than allocating a fresh `String` per span.
    ///
    /// A span joins the index under every name it could be searched by,
    /// but only one of those names is the symbol it actually names: a
    /// reference to `App\Widget` is a candidate under `Widget` too, and
    /// counting it there would credit a global `\Widget` with it.  So the
    /// count rides on the resolved name alone, and a declaration counts
    /// under no name at all.
    ///
    /// Everything the file itself says is read from `file`, so the
    /// entries can be built from a parse before it is published.
    pub(crate) fn reference_entries_for_symbol_map(
        &self,
        file: FileView<'_>,
        symbol_map: &SymbolMap,
    ) -> ReferenceEntries {
        if !self.is_reference_indexable_uri(file.uri) {
            return Vec::new();
        }

        let mut entries: Vec<(ReferenceIndexKey, bool)> = Vec::new();
        for span in symbol_map.spans.iter().chain(&symbol_map.implicit_accesses) {
            let is_declaration = matches!(
                &span.kind,
                SymbolKind::ClassDeclaration { .. }
                    | SymbolKind::FunctionCall {
                        is_definition: true,
                        ..
                    }
                    | SymbolKind::ConstantReference {
                        is_definition: true,
                        ..
                    }
                    | SymbolKind::MemberDeclaration { .. }
            );

            for (key, counts_as_reference) in self.reference_keys_for_span(file, span) {
                entries.push((key, counts_as_reference && !is_declaration));
            }
        }

        // A key behind a typed receiver is only settled lazily, and whoever
        // wants the answer has to find the file before it can be asked for.
        // The candidate joins the index unconfirmed, under every kind it
        // could turn out to be: this index narrows a workspace scan to the
        // files that *might* hold a key, and every consumer of it re-checks
        // what it found. Outside the framework a candidate belongs to it can
        // never be confirmed, so skip it there.
        let frameworks = ReceiverFrameworks {
            laravel: self.resolved_class_cache.read().is_laravel_enabled(),
            symfony: self.is_symfony_project(),
            service_container: self.reads_service_container(),
            twig: self.is_twig_project(),
            yii: self.is_yii_project(),
            drupal: self.is_drupal_project(),
            magento: self.is_magento_project(),
        };
        let enabled = |kind| frameworks.enables(kind);
        let mut indexed_queue_sites = false;
        for site in &symbol_map.typed_receiver_sites {
            if site.receiver == crate::symbol_map::ReceiverClass::LaravelQueueName {
                if frameworks.laravel {
                    if !indexed_queue_sites {
                        entries.push((ReferenceIndexKey::QueueNameSites, false));
                        indexed_queue_sites = true;
                    }
                    entries.push((
                        string_key_reference_key(StringKeyKind::QueueName, &site.key),
                        false,
                    ));
                }
                continue;
            }
            if !site.receiver.names_any(enabled) {
                continue;
            }
            let mut kinds: Vec<StringKeyKind> = Vec::with_capacity(2);
            for (_, kind) in site.receiver.targets() {
                if enabled(*kind) && !kinds.contains(kind) {
                    kinds.push(*kind);
                }
            }
            for kind in kinds {
                entries.push((string_key_reference_key(kind, &site.key), false));
            }
        }
        for site in &symbol_map.morph_column_sites {
            entries.push((
                ReferenceIndexKey::StringKey {
                    kind: crate::symbol_map::StringKeyKind::MorphAlias,
                    key: site.key.clone(),
                },
                false,
            ));
        }

        for class in file.classes {
            for prop in &class.properties {
                if prop.name_offset == 0 {
                    continue;
                }
                entries.push((
                    ReferenceIndexKey::Member {
                        name: prop
                            .name
                            .strip_prefix('$')
                            .unwrap_or(&prop.name)
                            .to_string(),
                        is_static: prop.is_static,
                    },
                    true,
                ));
            }
        }

        aggregate_entries(entries)
    }

    /// The view names a file renders, which is all a backend that skips
    /// the reference index files (see
    /// [`Backend::skip_reference_index`]).
    ///
    /// A candidate behind a typed receiver joins unconfirmed, as it does in
    /// [`Self::reference_entries_for_symbol_map`].
    #[cfg(feature = "laravel")]
    pub(super) fn view_entries_for_symbol_map(
        &self,
        uri: &str,
        symbol_map: &SymbolMap,
    ) -> ReferenceEntries {
        if !symbol_map.renders_named_view() || !self.is_reference_indexable_uri(uri) {
            return Vec::new();
        }
        let named = symbol_map.spans.iter().filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::View,
                key,
                ..
            } => Some((key, true)),
            _ => None,
        });
        let candidates = symbol_map
            .typed_receiver_sites
            .iter()
            .filter(|site| site.receiver.names_views())
            .map(|site| (&site.key, false));
        aggregate_entries(
            named
                .chain(candidates)
                .map(|(key, counts)| (string_key_reference_key(StringKeyKind::View, key), counts))
                .collect(),
        )
    }

    /// The keys a span joins the index under, each paired with whether the
    /// span counts as a reference to that key (see
    /// [`reference_entries_for_symbol_map`]).
    fn reference_keys_for_span(
        &self,
        file: FileView<'_>,
        span: &crate::symbol_map::SymbolSpan,
    ) -> Vec<(ReferenceIndexKey, bool)> {
        match &span.kind {
            SymbolKind::ClassReference { name, is_fqn, .. } => {
                // A resource document only ever records fully-qualified
                // names, so the short-name candidate key `class_keys` adds
                // for a source spelling that could differ from the resolved
                // FQN can never apply.  Skipping it keeps a large generated
                // XML from adding one index entry per distinct class it
                // names on top of the one that answers lookups.
                if *is_fqn && self.is_resource_uri(file.uri) {
                    return vec![(
                        ReferenceIndexKey::class_owned(normalize_symbol_name(name)),
                        true,
                    )];
                }
                let resolved = if *is_fqn {
                    normalize_symbol_name(name)
                } else if let Some(fqn) = file.resolved_name_at(span.start) {
                    normalize_symbol_name(fqn)
                } else {
                    let (use_map, namespace) = file.use_map_and_namespace_at(span.start);
                    normalize_symbol_name(resolve_to_fqn(name, &use_map, &namespace))
                };
                class_keys(&resolved, name)
            }
            SymbolKind::ClassDeclaration { name } => {
                let fqn = build_fqn(name, file.namespace_at(span.start));
                class_keys(&fqn, name)
            }
            SymbolKind::SelfStaticParent(kind) if *kind != SelfStaticParentKind::This => {
                let Some(current_class) = file.class_at_offset(span.start) else {
                    return Vec::new();
                };
                let fqn = match kind {
                    SelfStaticParentKind::Parent => {
                        current_class.parent_class.map(normalize_symbol_name)
                    }
                    _ => Some(current_class.fqn().to_string()),
                };
                fqn.map(|name| class_keys(&name, short_name(&name)))
                    .unwrap_or_default()
            }
            SymbolKind::FunctionCall { name, .. } => {
                let resolved = function_fqn_in(file, span.start, name);
                let global_fallback = names_global_fallback(file, span.start, name, &resolved);
                function_keys(&resolved, name, global_fallback)
            }
            SymbolKind::ConstantReference { name, .. } => {
                let resolved = constant_fqn_in(file, span.start, name);
                let global_fallback = names_global_fallback(file, span.start, name, &resolved);
                constant_keys(&resolved, name, global_fallback)
            }
            SymbolKind::MemberAccess {
                member_name,
                is_static,
                ..
            }
            | SymbolKind::MemberDeclaration {
                name: member_name,
                is_static,
                ..
            } => {
                vec![(
                    ReferenceIndexKey::Member {
                        name: member_name.to_string(),
                        is_static: *is_static,
                    },
                    true,
                )]
            }
            // A named-argument label is an occurrence of the name a
            // parameter or a promoted property is known by, so it makes its
            // file a candidate for a search for that name.  Never an access:
            // which parameter a label names is decided by the callee, and
            // only the exact search can read that — which is also why it
            // counts as a reference here rather than registering the key with
            // a zero: a promoted property whose only other spelling is a
            // label has to reach the exact search, not be answered as having
            // nothing to find.
            SymbolKind::NamedArgument { name, .. } | SymbolKind::ServiceArgument { name, .. } => {
                vec![(
                    ReferenceIndexKey::Member {
                        name: name.to_string(),
                        is_static: false,
                    },
                    true,
                )]
            }
            SymbolKind::StringKey { kind, key, .. } => {
                vec![(string_key_reference_key(*kind, key), true)]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn is_reference_indexable_uri(&self, uri: &str) -> bool {
        if crate::stubs::is_stub_uri(uri) {
            return false;
        }
        !self.is_library_uri(uri)
    }

    /// Every name a function call written `source_name` at `offset` can
    /// invoke, in the order PHP looks them up: the one the file's imports and
    /// namespace resolve to, then the global one, which an unqualified call
    /// reaches whenever the namespace declares nothing of that name.
    ///
    /// A helper file called from namespaced code is the usual arrangement, so
    /// a consumer that reads the callee's declaration has to try both spellings
    /// before concluding that the call names no function.
    pub(crate) fn function_lookup_candidates_at(
        &self,
        uri: &str,
        offset: u32,
        source_name: &str,
    ) -> Vec<String> {
        let published = self.published_names(uri);
        let file = published.view(uri);
        let resolved = function_fqn_in(file, offset, source_name);
        let mut candidates = vec![resolved.clone()];
        if names_global_fallback(file, offset, source_name, &resolved) {
            candidates.push(normalize_symbol_name(source_name));
        }
        candidates
    }

    /// The key a function named at `offset` in `uri` is indexed under.
    ///
    /// Resolution lives here rather than at the asking end so a caller
    /// counting references cannot key the function differently from the
    /// way its call sites were keyed on the way in.
    pub(crate) fn function_reference_key(
        &self,
        uri: &str,
        offset: u32,
        name: &str,
    ) -> ReferenceIndexKey {
        ReferenceIndexKey::function(&self.function_fqn_at(uri, offset, name))
    }

    /// The fully-qualified name of the function named at `offset` in
    /// `uri`, with any leading `\` stripped.
    ///
    /// mago-names answers first because it resolves the way PHP does,
    /// including across a file's separate namespace blocks; the use-map
    /// and namespace are the fallback for a file it has no entry for.
    pub(crate) fn function_fqn_at(&self, uri: &str, offset: u32, name: &str) -> String {
        function_fqn_in(self.published_names(uri).view(uri), offset, name)
    }

    /// The fully-qualified name of the constant named at `offset` in
    /// `uri`, with any leading `\` stripped.
    ///
    /// Unlike a function, a constant falls back to the name as written
    /// rather than to a use-map guess.  The use-map is untyped -- it
    /// holds class, function, and const imports together -- and PHP
    /// resolves an unqualified constant by looking in the current
    /// namespace and then the global one, not through a class import.
    /// Guessing through it would key a constant under a name that names
    /// something else.
    pub(crate) fn constant_fqn_at(&self, uri: &str, offset: u32, name: &str) -> String {
        constant_fqn_in(self.published_names(uri).view(uri), offset, name)
    }
}

/// [`Backend::function_fqn_at`], read from `file`.
fn function_fqn_in(file: FileView<'_>, offset: u32, name: &str) -> String {
    match file.resolved_name_at(offset) {
        Some(fqn) => normalize_symbol_name(fqn),
        None => {
            let (use_map, namespace) = file.use_map_and_namespace_at(offset);
            normalize_symbol_name(resolve_to_fqn(name, &use_map, &namespace))
        }
    }
}

/// [`Backend::constant_fqn_at`], read from `file`.
fn constant_fqn_in(file: FileView<'_>, offset: u32, name: &str) -> String {
    normalize_symbol_name(file.resolved_name_at(offset).unwrap_or(name))
}

/// Whether an unqualified function or constant name at `offset` in
/// `file` also names the *global* symbol of that name.
///
/// PHP resolves an unqualified function or constant by looking in the
/// current namespace first and falling back to the global namespace
/// when nothing is declared there, and mago-names always reports the
/// namespace-qualified guess.  So `helper()` written inside
/// `namespace App;` resolves to `App\helper` but calls the global
/// `helper()` whenever `App\helper` does not exist -- which is the
/// usual arrangement, since a global helper file is exactly what
/// namespaced code calls into.  Both spellings therefore have to be
/// credited with the reference; whether the namespaced one exists is
/// not knowable here (the file that would declare it may not be
/// parsed yet).
///
/// A name reached through an import (`use function Foo\bar;`) or an
/// alias is *not* a fallback: it resolves to the imported symbol
/// outright.  Those are excluded by requiring that the resolved name
/// is the source name qualified with the namespace it was written in.
fn names_global_fallback(
    file: FileView<'_>,
    offset: u32,
    source_name: &str,
    resolved: &str,
) -> bool {
    if source_name.contains('\\') || !resolved.contains('\\') {
        return false;
    }
    let Some(namespace) = file.namespace_at(offset) else {
        return false;
    };
    build_fqn(source_name, Some(namespace)) == resolved
}

/// Fold the pairs a file's spans produced into one entry per key, carrying
/// how many of them count as a reference, so the serial publication makes
/// one index insert per key rather than one per span.
fn aggregate_entries(raw: Vec<(ReferenceIndexKey, bool)>) -> ReferenceEntries {
    let mut counts = vec![0u32; raw.len()];
    let mut first_seen = vec![false; raw.len()];
    {
        let mut first: FxMap<&ReferenceIndexKey, usize> = FxMap::default();
        first.reserve(raw.len());
        for (idx, (key, counts_as_reference)) in raw.iter().enumerate() {
            let first_idx = *first.entry(key).or_insert_with(|| {
                first_seen[idx] = true;
                idx
            });
            counts[first_idx] += u32::from(*counts_as_reference);
        }
    }
    raw.into_iter()
        .enumerate()
        .filter(|(idx, _)| first_seen[*idx])
        .map(|(idx, (key, _))| (key, counts[idx]))
        .collect()
}

fn normalize_symbol_name(name: impl AsRef<str>) -> String {
    strip_fqn_prefix(name.as_ref()).to_string()
}

fn class_keys(resolved: &str, source_name: &str) -> Vec<(ReferenceIndexKey, bool)> {
    // A class has no global fallback: an unqualified `Widget` inside
    // `namespace App;` names `App\Widget` and nothing else.
    symbol_name_keys(resolved, source_name, false)
        .into_iter()
        .map(|(name, counts)| (ReferenceIndexKey::class_owned(name), counts))
        .collect()
}

fn function_keys(
    resolved: &str,
    source_name: &str,
    global_fallback: bool,
) -> Vec<(ReferenceIndexKey, bool)> {
    symbol_name_keys(resolved, source_name, global_fallback)
        .into_iter()
        .map(|(name, counts)| (ReferenceIndexKey::function_owned(name), counts))
        .collect()
}

fn constant_keys(
    resolved: &str,
    source_name: &str,
    global_fallback: bool,
) -> Vec<(ReferenceIndexKey, bool)> {
    symbol_name_keys(resolved, source_name, global_fallback)
        .into_iter()
        .map(|(name, counts)| (ReferenceIndexKey::Constant(name), counts))
        .collect()
}

/// Every name a symbol reference can be searched by, each flagged with
/// whether the reference counts towards that name's reference count.
///
/// The resolved name always counts.  The alias keys normally do not (a
/// reference to `App\Widget` is searchable under `Widget`, but counting it
/// there would credit a global `\Widget` with it) -- except for the short
/// name of a symbol PHP would fall back to globally, which the reference
/// genuinely names as well; see
/// [`names_global_fallback`].
fn symbol_name_keys(
    resolved: &str,
    source_name: &str,
    global_fallback: bool,
) -> Vec<(String, bool)> {
    let resolved = normalize_symbol_name(resolved);
    let mut keys = vec![
        normalize_symbol_name(source_name),
        short_name(&resolved).to_string(),
    ];
    keys.sort();
    keys.dedup();
    keys.retain(|name| *name != resolved);
    let mut keys: Vec<(String, bool)> = keys
        .into_iter()
        .map(|name| {
            let counts = global_fallback && name == short_name(&resolved);
            (name, counts)
        })
        .collect();
    keys.push((resolved, true));
    keys
}
