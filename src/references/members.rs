//! Member (method / property / constant) reference finding.
//!
//! Member references are filtered by the class hierarchy of the target
//! member so that an access on an unrelated class that merely shares a
//! member name is excluded.  Working out that hierarchy lives in
//! [`member_scope`](super::member_scope); this module runs the search,
//! including Laravel macros, which are invoked both statically and on
//! instances.  Resolving each access's receiver, and remembering the
//! answer, lives in [`receivers`](super::receivers).

use super::*;

use tower_lsp_server::gen_lsp_types::{Location, Range};

use crate::atom::{Atom, AtomMap};
use crate::class_lookup::Fqn;
use crate::definition::member::MemberKind;
use crate::laravel::EloquentMagicMember;
use crate::references::member_scope::MemberScope;
use crate::references::receivers::ReceiverWalk;
use crate::symbol_map::DocblockMemberRef;
use crate::symbol_map::SymbolKind;
use crate::symbol_map::SymbolMap;
use crate::symbol_map::SymbolSpan;

/// Which kind of member a reference search is after.
///
/// A method and a property can share a name (`$email` and `email()` on a
/// value object), so the name and static-ness alone do not say which one
/// an access or a declaration belongs to.  PHP also keeps class constants
/// and enum cases apart from both: `const path` and `static $path` are two
/// members, and code only reads the constant as `Foo::path`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MemberRefKind {
    Method,
    Property,
    /// A class constant or an enum case.
    Constant,
    /// A reference that names a member without saying which kind: a
    /// `@see` or `@uses` target written with neither `()` nor `$`, or a
    /// Symfony property path (which the property accessor reaches through a
    /// getter as readily as through the property).
    ///
    /// All but the property path stand for one member, which only the class
    /// can tell: see [`Backend::access_kind_on`].
    Either,
}

impl From<MemberKind> for MemberRefKind {
    fn from(kind: MemberKind) -> Self {
        match kind {
            MemberKind::Method => Self::Method,
            MemberKind::Property => Self::Property,
            MemberKind::Constant => Self::Constant,
        }
    }
}

impl MemberRefKind {
    /// The kind of member a `MemberDeclaration` span declares.  Property
    /// declarations are `Variable` spans except for `@property` tags, which
    /// are never static, so a static non-method declaration is a constant
    /// or an enum case.
    pub(crate) fn of_declaration(is_static: bool, is_method: bool) -> Self {
        if is_method {
            Self::Method
        } else if is_static {
            Self::Constant
        } else {
            Self::Property
        }
    }

    /// The kind of member an access span says it names, or `None` for any
    /// other span.
    ///
    /// A static property read (`Foo::$bar`) and a constant read
    /// (`Foo::BAR`) are both static non-call accesses, but the property's
    /// span covers the `$` its member name leaves out.  The `$` of a `@see`
    /// or coverage target says the same.
    pub(crate) fn of_access(span: &SymbolSpan) -> Option<Self> {
        let SymbolKind::MemberAccess {
            member_name,
            is_static,
            is_method_call,
            docblock_ref,
            ..
        } = &span.kind
        else {
            return None;
        };
        let is_bare = (span.end - span.start) as usize == member_name.len();
        Some(if *is_method_call {
            Self::Method
        } else if matches!(docblock_ref, DocblockMemberRef::YiiProperty { .. })
            || (matches!(
                docblock_ref,
                DocblockMemberRef::See | DocblockMemberRef::PhpUnit
            ) && !is_bare)
        {
            Self::Property
        } else if docblock_ref.is_reference() {
            Self::Either
        } else if *is_static && is_bare {
            Self::Constant
        } else {
            Self::Property
        })
    }

    /// Whether a member of kind `other` can be the one searched for.
    pub(crate) fn admits(self, other: Self) -> bool {
        self == other || self == Self::Either || other == Self::Either
    }

    /// Whether the access `span` can name the member searched for, as far
    /// as its spelling tells.
    pub(crate) fn admits_access(self, span: &SymbolSpan) -> bool {
        Self::of_access(span).is_some_and(|access| self.admits(access))
    }
}

/// The member [`push_member_access_matches`](Backend::push_member_access_matches)
/// collects the accesses of.
#[derive(Clone, Copy)]
struct SearchedMember {
    name: Atom,
    is_static: bool,
    kind: MemberRefKind,
}

#[derive(Clone)]
pub(crate) struct MemberDeclarationReferenceQuery {
    pub(crate) uri: Arc<str>,
    pub(crate) offset: u32,
    pub(crate) member: Atom,
    pub(crate) is_static: bool,
    pub(crate) kind: MemberRefKind,
}

impl Backend {
    /// The kind of member the access `span` names on the class `fqn`, or
    /// `None` for any other span.
    ///
    /// A name that does not say its kind (`@see Order::total`) is the one
    /// member go-to-definition picks, and stays
    /// [`Either`](MemberRefKind::Either) only when the class has none.
    pub(crate) fn access_kind_on(&self, span: &SymbolSpan, fqn: &str) -> Option<MemberRefKind> {
        let kind = MemberRefKind::of_access(span)?;
        let SymbolKind::MemberAccess {
            member_name,
            docblock_ref,
            ..
        } = &span.kind
        else {
            return None;
        };
        if kind != MemberRefKind::Either || *docblock_ref == DocblockMemberRef::PropertyPath {
            return Some(kind);
        }
        let class_loader = |name: Fqn<'_>| self.find_or_load_receiver_class(&name);
        let settled = class_loader(Fqn::new(fqn))
            .and_then(|class| Self::bare_member_kind(&class, member_name, &class_loader));
        Some(settled.map_or(kind, MemberRefKind::from))
    }

    /// The kind of member the access `span` names on a receiver that
    /// resolved to `fqns`: what it is on the first class that settles it.
    pub(crate) fn access_kind_on_any(
        &self,
        span: &SymbolSpan,
        fqns: &[String],
    ) -> Option<MemberRefKind> {
        let kind = MemberRefKind::of_access(span)?;
        if kind != MemberRefKind::Either {
            return Some(kind);
        }
        fqns.iter()
            .filter_map(|fqn| self.access_kind_on(span, fqn))
            .find(|settled| *settled != MemberRefKind::Either)
            .or(Some(kind))
    }

    /// Whether the access `span`, whose receiver resolved to `targets`,
    /// reaches the member of `kind` that the classes in `hierarchy` have.
    fn access_reaches(
        &self,
        span: &SymbolSpan,
        targets: &[Atom],
        hierarchy: &MemberScope,
        kind: MemberRefKind,
    ) -> bool {
        kind.admits_access(span)
            && targets.iter().any(|fqn| {
                hierarchy.contains(self, fqn)
                    && self
                        .access_kind_on(span, fqn)
                        .is_some_and(|access| kind.admits(access))
            })
    }

    /// Find the references to a member declaration, scoped to the class
    /// hierarchy that declares it.
    ///
    /// This is the same search Find References runs on the declaration, so
    /// the number matches what the user sees when they follow the hint.
    pub(crate) fn member_declaration_references(
        &self,
        uri: &str,
        offset: u32,
        member_name: &str,
        is_static: bool,
        kind: MemberRefKind,
    ) -> Vec<Location> {
        self.member_declaration_references_batch(&[MemberDeclarationReferenceQuery {
            uri: Arc::from(uri),
            offset,
            member: crate::atom::atom(member_name),
            is_static,
            kind,
        }])
        .pop()
        .unwrap_or_default()
    }

    /// Find exact references for several member declarations in one semantic
    /// pass over the union of their candidate files.
    ///
    /// A viewport commonly queues many declarations at once. Resolving each
    /// declaration separately reopens the same files and repeats receiver
    /// inference for every same-named method in unrelated class hierarchies.
    /// This batch resolves each matching access once, then attributes it only
    /// to queries whose hierarchy contains the receiver class.
    pub(crate) fn member_declaration_references_batch(
        &self,
        queries: &[MemberDeclarationReferenceQuery],
    ) -> Vec<Vec<Location>> {
        self.member_declaration_references_batch_in(queries, None)
    }

    /// The same search, optionally narrowed to `restrict_to`.
    ///
    /// An edit moves the accesses in the files it reparsed and leaves every
    /// other file's alone, so a declaration whose locations are still cached
    /// only has to be searched again in those files.  Passing `None` searches
    /// every candidate file, which is what a first computation needs.
    pub(crate) fn member_declaration_references_batch_in(
        &self,
        queries: &[MemberDeclarationReferenceQuery],
        restrict_to: Option<&HashSet<Arc<str>>>,
    ) -> Vec<Vec<Location>> {
        struct PreparedQuery {
            member: Atom,
            is_static: bool,
            kind: MemberRefKind,
            hierarchy: Option<MemberScope>,
        }

        if queries.is_empty() {
            return Vec::new();
        }

        let mode = ReferenceSearchMode::References;
        let prepared: Vec<_> = queries
            .iter()
            .map(|query| PreparedQuery {
                member: query.member,
                is_static: query.is_static,
                kind: query.kind,
                hierarchy: self
                    .resolve_member_declaration_scopes(
                        &query.uri,
                        query.offset,
                        &query.member,
                        query.is_static,
                        query.kind,
                        mode,
                    )
                    .map(|(hierarchy, _)| hierarchy),
            })
            .collect();

        let mut by_member: AtomMap<Vec<usize>> = AtomMap::default();
        let mut candidate_keys = HashSet::new();
        for (query_index, query) in prepared.iter().enumerate() {
            by_member.entry(query.member).or_default().push(query_index);
            candidate_keys.extend(member_candidate_keys(
                &query.member,
                query.is_static,
                query.hierarchy.as_ref(),
            ));
        }

        let candidate_keys: Vec<_> = candidate_keys.into_iter().collect();
        let mut snapshot = self.user_file_symbol_maps_for_reference_keys(&candidate_keys);
        if let Some(files) = restrict_to {
            snapshot.retain(|(uri, _)| files.contains(uri.as_str()));
        }

        // Only a query that filters by hierarchy can rule a file out; the
        // name-only fallback accepts any receiver, so one such query in the
        // batch keeps every candidate.
        let filtered: Option<Vec<(Atom, &MemberScope, MemberRefKind)>> = prepared
            .iter()
            .map(|query| {
                query
                    .hierarchy
                    .as_ref()
                    .map(|h| (query.member, h, query.kind))
            })
            .collect();
        if let Some(filtered) = filtered {
            snapshot.retain(|(uri, symbol_map)| {
                !self.member_accesses_ruled_out(uri, symbol_map, &filtered)
            });
        }

        let scan_accesses =
            |file: &CandidateFile<'_>, symbol_map: &Arc<SymbolMap>| -> Vec<(usize, Location)> {
                let file_uri = file.uri();
                let mut span_indices = Vec::new();
                for member in by_member.keys() {
                    span_indices.extend_from_slice(symbol_map.member_access_indices(member));
                }
                if span_indices.is_empty() {
                    return Vec::new();
                }
                span_indices.sort_unstable();
                span_indices.dedup();

                let Some(parsed_uri) = file.url() else {
                    return Vec::new();
                };

                // A warm entry that answers for every name being searched records
                // both the receiver and the range of each access it resolved, so
                // the file's text is not needed at all.  An access it holds
                // nothing for resolved to nothing, which only a query filtering by
                // hierarchy can decide without a range — hence the `all`.
                let hierarchy_only = prepared.iter().all(|query| query.hierarchy.is_some());
                let warm = hierarchy_only
                    .then(|| self.resolved_member_file(file_uri, symbol_map))
                    .flatten()
                    .filter(|file| file.covers(by_member.keys().copied()));
                if let Some(warm) = warm {
                    let mut matches = Vec::new();
                    for span_index in span_indices {
                        let span = symbol_map.access(span_index);
                        let SymbolKind::MemberAccess { member_name, .. } = &span.kind else {
                            continue;
                        };
                        let Some(query_indices) = by_member.get(member_name) else {
                            continue;
                        };
                        let Some((range, subject_fqns)) = warm.resolved_access(span_index) else {
                            continue;
                        };
                        for &query_index in query_indices {
                            let query = &prepared[query_index];
                            let Some(hierarchy) = query.hierarchy.as_ref() else {
                                continue;
                            };
                            if self.access_reaches(span, subject_fqns, hierarchy, query.kind) {
                                matches.push((
                                    query_index,
                                    Location {
                                        uri: parsed_uri.clone(),
                                        range,
                                    },
                                ));
                            }
                        }
                    }
                    return matches;
                }

                let Some(content) = file.content() else {
                    return Vec::new();
                };
                let Some(source) = symbol_map.source(content) else {
                    return Vec::new();
                };
                let position = |offset: u32| file.position(offset).unwrap_or_default();
                let needs_receiver = prepared.iter().any(|query| query.hierarchy.is_some());
                let resolved_file = needs_receiver.then(|| {
                    // Only the accesses this search asks about are worth
                    // resolving: a receiver walk costs a pass of the type engine
                    // over the whole file, and a file that holds one `->save()`
                    // among two hundred other member accesses would otherwise pay
                    // for all of them.  What an earlier search resolved is carried
                    // over rather than walked again.
                    let searched: Vec<Atom> = by_member.keys().copied().collect();
                    self.resolve_member_receivers(
                        file_uri,
                        symbol_map,
                        content,
                        source,
                        &position,
                        ReceiverWalk::Names(&searched),
                    )
                });

                let mut matches = Vec::new();
                for span_index in span_indices {
                    let span = symbol_map.access(span_index);
                    let SymbolKind::MemberAccess {
                        member_name,
                        is_static,
                        ..
                    } = &span.kind
                    else {
                        continue;
                    };
                    let Some(query_indices) = by_member.get(member_name) else {
                        continue;
                    };

                    let is_invocation = symbol_map.is_implicit_access(span_index);
                    let resolved = resolved_file
                        .as_ref()
                        .and_then(|resolved| resolved.resolved_access(span_index));
                    let (subject_fqns, range) = match resolved {
                        Some((range, targets)) => (targets, range),
                        None => (
                            &[][..],
                            Range::new(position(span.start), position(span.end)),
                        ),
                    };

                    for &query_index in query_indices {
                        let query = &prepared[query_index];
                        let reaches = match &query.hierarchy {
                            Some(hierarchy) => {
                                self.access_reaches(span, subject_fqns, hierarchy, query.kind)
                            }
                            None => {
                                query.kind.admits_access(span)
                                    && !is_invocation
                                    && query.is_static == *is_static
                            }
                        };
                        if !reaches {
                            continue;
                        }

                        matches.push((
                            query_index,
                            Location {
                                uri: parsed_uri.clone(),
                                range,
                            },
                        ));
                    }
                }
                matches
            };

        // A promoted property is also written as a label at the call that
        // fills its constructor parameter, a spelling no receiver walk of
        // `scan_accesses` ever sees, so a file's labels are gathered beside
        // the accesses it holds.
        let scan_file = |file: &CandidateFile<'_>, symbol_map: &Arc<SymbolMap>| {
            let mut matches = scan_accesses(file, symbol_map);
            let label_queries = prepared
                .iter()
                .enumerate()
                .filter_map(|(query_index, query)| {
                    let worth_resolving = query.kind.admits(MemberRefKind::Property)
                        && symbol_map
                            .named_argument_indices(query.member.as_str())
                            .iter()
                            .any(|&index| symbol_map.label_constructs(index));
                    worth_resolving.then_some((query_index, query.member, query.hierarchy.as_ref()))
                });
            matches.extend(self.label_matches_for_queries(file, symbol_map, label_queries));
            matches
        };

        let mut locations = vec![Vec::new(); queries.len()];
        for (query_index, location) in
            self.scan_candidate_snapshot(snapshot, "Scanning for member references", scan_file)
        {
            locations[query_index].push(location);
        }

        // A model method used under a magic name (a scope, an accessor) is
        // referenced under that name too.
        let magic: Vec<(usize, EloquentMagicMember)> = queries
            .iter()
            .enumerate()
            .filter_map(|(query_index, query)| {
                self.eloquent_magic_member_at(&query.uri, query.offset, &query.member)
                    .map(|magic| (query_index, magic))
            })
            .collect();
        if !magic.is_empty() {
            let members: Vec<&EloquentMagicMember> = magic.iter().map(|(_, m)| m).collect();
            let found = self.eloquent_magic_references_batch(&members, restrict_to);
            for ((query_index, _), magic_locations) in magic.iter().zip(found) {
                locations[*query_index].extend(magic_locations);
            }
        }

        for query_locations in &mut locations {
            sort_locations_for_references(query_locations);
        }

        locations
    }

    /// Find all references to a member (method, property, or constant)
    /// across all files.
    ///
    /// When `hierarchy` is `Some`, only references where the subject
    /// resolves to a class in the given set of FQNs are returned.  When
    /// the subject cannot be resolved (e.g. a complex expression or an
    /// untyped variable), the reference is skipped; accepting every
    /// unresolved `$x->method()` makes common names such as `find` unusably
    /// noisy in large projects.
    ///
    /// When `hierarchy` is `None`, all references with a matching member
    /// name and static-ness are returned (the v1 behaviour, kept as a
    /// fallback when the target class cannot be determined).
    ///
    /// Either way, only accesses and declarations that `target_kind`
    /// admits count, so a property's search skips the method of its name.
    pub(crate) fn find_member_references(
        &self,
        target_member: &str,
        target_is_static: bool,
        target_kind: MemberRefKind,
        include_declaration: bool,
        hierarchy: Option<&MemberScope>,
        declaration_scope: Option<&MemberScope>,
    ) -> Vec<Location> {
        let candidate_keys = member_candidate_keys(target_member, target_is_static, hierarchy);
        let member = crate::atom::atom(target_member);
        let target_name = target_member.strip_prefix('$').unwrap_or(target_member);
        // The packages of the classes that declare the member, or of the
        // hierarchy when the declaring classes are not known.
        let packages = declaration_scope.or(hierarchy).and_then(|scope| {
            self.class_package_scope(scope.indexed().iter().map(String::as_str))
                .map(|scope| scope.with_names([target_name]))
        });
        self.scan_reference_candidates(
            &candidate_keys,
            packages,
            "Scanning for member references",
            |file, symbol_map, locations| {
                let file_uri = file.uri();
                // First pass: name-only check to avoid unnecessary work.
                // When a hierarchy is present (e.g. Laravel), we allow static
                // mismatch.
                let names_the_member =
                    symbol_map
                        .member_access_indices(target_member)
                        .iter()
                        .any(|&idx| {
                            let span = symbol_map.access(idx);
                            match &span.kind {
                                SymbolKind::MemberAccess { is_static, .. } => {
                                    (hierarchy.is_some() || *is_static == target_is_static)
                                        && target_kind.admits_access(span)
                                }
                                _ => false,
                            }
                        });
                // A label that fills a promoted property is a reference to
                // the member under a spelling no receiver walk speaks for, so
                // one keeps the file worth reading.
                let names_a_property_label = target_kind.admits(MemberRefKind::Property)
                    && symbol_map
                        .named_argument_indices(target_member)
                        .iter()
                        .any(|&index| symbol_map.label_constructs(index));
                // A file whose accesses to the name all settle on a class
                // outside the hierarchy is answered here rather than read.
                let has_member_access_match = (names_the_member || names_a_property_label)
                    && hierarchy.is_none_or(|hier| {
                        !self.member_accesses_ruled_out(
                            file_uri,
                            symbol_map,
                            &[(member, hier, target_kind)],
                        )
                    });

                if has_member_access_match {
                    self.push_member_access_matches(
                        file,
                        symbol_map,
                        SearchedMember {
                            name: member,
                            is_static: target_is_static,
                            kind: target_kind,
                        },
                        hierarchy,
                        locations,
                    );
                }

                if !include_declaration {
                    return;
                }

                // Lazily resolved file context — only computed when we need
                // to find a declaration's enclosing class.
                let file_ctx_cell: std::cell::OnceCell<crate::types::FileContext> =
                    std::cell::OnceCell::new();

                for span in &symbol_map.spans {
                    match &span.kind {
                        SymbolKind::MemberDeclaration {
                            name,
                            is_static,
                            is_method,
                        } if name == target_member
                            && target_kind
                                .admits(MemberRefKind::of_declaration(*is_static, *is_method)) =>
                        {
                            if *is_static != target_is_static && hierarchy.is_none() {
                                continue;
                            }

                            let declaration_filter = if *is_static == target_is_static {
                                declaration_scope.or(hierarchy)
                            } else {
                                hierarchy
                            };
                            if let Some(hier) = declaration_filter {
                                let ctx = file_ctx_cell.get_or_init(|| self.file_context(file_uri));
                                let enclosing = super::member_scope::enclosing_class_for_member(
                                    &ctx.classes,
                                    span.start,
                                );
                                if let Some(enclosing) = enclosing
                                    && !hier.contains(self, &enclosing.fqn())
                                {
                                    continue;
                                }
                            }

                            let Some(location) = file.location(span.start, span.end) else {
                                break;
                            };
                            locations.push(location);
                        }
                        _ => {}
                    }
                }

                // Property declarations use Variable spans (not
                // MemberDeclaration) because GTD relies on the Variable
                // kind to jump to the type hint.  Scan the uri_classes_index
                // to pick up property declaration sites.
                if !target_kind.admits(MemberRefKind::Property) {
                    return;
                }
                if let Some(classes) = self.shared_classes_for_uri(file_uri) {
                    let scope = declaration_scope.or(hierarchy);
                    for class in &classes {
                        if let Some(hier) = scope
                            && !hier.contains(self, &class.fqn())
                        {
                            continue;
                        }

                        for prop in &class.properties {
                            let prop_name = prop.name.strip_prefix('$').unwrap_or(&prop.name);
                            // A comment names an instance property as
                            // `Foo::$bar` too, so the static-ness only
                            // counts where no scope tells the classes apart.
                            if prop_name == target_name
                                && (scope.is_some() || prop.is_static == target_is_static)
                                && prop.name_offset != 0
                            {
                                // `name_offset` points at the `$` sigil while
                                // `prop.name` excludes it, so the range must
                                // span the `$` plus the name (`$name`, not
                                // `$nam`).
                                let offset = prop.name_offset;
                                let Some(location) =
                                    file.location(offset, offset + 1 + prop.name.len() as u32)
                                else {
                                    break;
                                };
                                locations.push(location);
                            }
                        }
                    }
                }
            },
        )
    }

    /// The accesses to `member` in one file that Find References reports.
    ///
    /// With a hierarchy, each receiver is resolved through
    /// [`resolve_member_receivers`](Self::resolve_member_receivers), the
    /// same pass the reference-count lens runs: an earlier search's entry
    /// answers without the file being opened, and this search's walk is
    /// recorded for the next one.  An access whose receiver resolves to
    /// nothing is skipped, since accepting every unresolved
    /// `$x->method()` makes common names such as `find` unusably noisy in
    /// large projects.
    ///
    /// Without one, every access of the right static-ness matches, except
    /// the calls of a value, which may as well be of a closure.  An access of
    /// a kind the searched member's does not admit never does.
    fn push_member_access_matches(
        &self,
        file: &CandidateFile<'_>,
        symbol_map: &Arc<SymbolMap>,
        searched: SearchedMember,
        hierarchy: Option<&MemberScope>,
        locations: &mut Vec<Location>,
    ) {
        let SearchedMember {
            name: member,
            is_static: target_is_static,
            kind: target_kind,
        } = searched;
        let access_indices = symbol_map.member_access_indices(&member);

        // A promoted property is also written as a label at the call that
        // fills its constructor parameter, which no receiver resolution
        // finds.
        if target_kind.admits(MemberRefKind::Property) {
            self.push_property_label_matches(file, symbol_map, &member, hierarchy, locations);
        }

        let Some(hierarchy) = hierarchy else {
            for &span_index in access_indices {
                let span = symbol_map.access(span_index);
                let SymbolKind::MemberAccess { is_static, .. } = &span.kind else {
                    continue;
                };
                if *is_static != target_is_static
                    || !target_kind.admits_access(span)
                    || symbol_map.is_implicit_access(span_index)
                {
                    continue;
                }
                let Some(location) = file.location(span.start, span.end) else {
                    return;
                };
                locations.push(location);
            }
            return;
        };

        // A static-ness mismatch is allowed here: for Laravel custom
        // builders `Model::active()` is static while `UserBuilder->active()`
        // is not, and the hierarchy is what shows they are related.
        let Some(resolved) = self.member_receivers_for(file, symbol_map, &[member]) else {
            return;
        };
        for &span_index in access_indices {
            let Some((range, targets)) = resolved.resolved_access(span_index) else {
                continue;
            };
            let span = symbol_map.access(span_index);
            if self.access_reaches(span, targets, hierarchy, target_kind)
                && let Some(uri) = file.url()
            {
                locations.push(Location { uri, range });
            }
        }
    }
}
