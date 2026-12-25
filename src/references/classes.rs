//! Class and constructor reference finders.
//!
//! [`Backend::find_class_references`] matches `ClassReference` /
//! `ClassDeclaration` / `self`/`static`/`parent` spans whose resolved
//! FQN equals the target.  [`Backend::find_constructor_references`]
//! resolves `new ClassName(...)` (and `parent::__construct()`) call
//! sites through the constructor's owning hierarchy.

use super::*;

use std::cell::OnceCell;

use tower_lsp_server::gen_lsp_types::Location;

use crate::atom::Atom;
use crate::class_lookup::Fqn;
use crate::symbol_map::{ClassRefContext, SelfStaticParentKind, SymbolKind};
use crate::types::ClassInfo;
use crate::util::build_fqn;

impl Backend {
    /// Find all references to a class/interface/trait/enum across all files.
    ///
    /// Matches `ClassReference` spans whose resolved FQN equals `target_fqn`,
    /// and optionally `ClassDeclaration` spans at the declaration site.  The
    /// uses of its [aliases](Self::class_aliases_of) are references too, but
    /// not for a rename, which leaves an alias with its name.
    pub(crate) fn find_class_references(
        &self,
        target_fqn: &str,
        include_declaration: bool,
        mode: ReferenceSearchMode,
    ) -> Vec<Location> {
        // Normalise: strip leading backslash if present.
        let target = strip_fqn_prefix(target_fqn);
        let target_short = crate::util::short_name(target);
        let aliases = match mode {
            ReferenceSearchMode::References => {
                self.class_aliases_of(&HashSet::from([fold_class_fqn(target)]))
            }
            ReferenceSearchMode::Rename => Vec::new(),
        };

        let candidate_keys = aliased_class_candidate_keys(target, &aliases);
        let packages = self.class_package_scope([target]).map(|scope| {
            let names = aliases.iter().map(|alias| crate::util::short_name(alias));
            scope.with_names(names.chain([target_short]))
        });
        self.scan_reference_candidates(
            &candidate_keys,
            packages,
            "Scanning for class references",
            |file, symbol_map, locations| {
                // Prefer mago-names resolved_names for FQN resolution
                // (byte-offset based, applies PHP's full name resolution
                // rules).  Falls back to the legacy use_map lazily for
                // identifiers not tracked by mago-names (e.g. docblock-sourced
                // references).
                let fqn_resolver = SpanFqnResolver::new(self, file.uri());

                // First pass: resolved-name check to avoid unnecessary content
                // work.  Aliased imports (`use Foo as Bar; new Bar`) must still
                // reach the full matching loop, because the textual span name
                // is the alias.
                let has_potential_match = symbol_map.spans.iter().any(|span| match &span.kind {
                    SymbolKind::ClassReference { name, .. } => {
                        if crate::util::short_name(name).eq_ignore_ascii_case(target_short) {
                            true
                        } else {
                            let resolved = fqn_resolver.fqn(name, false, span.start);
                            class_names_match(strip_fqn_prefix(&resolved), target, &aliases)
                        }
                    }
                    SymbolKind::ClassDeclaration { name } => {
                        include_declaration && name.eq_ignore_ascii_case(target_short)
                    }
                    SymbolKind::SelfStaticParent(ssp_kind) => {
                        *ssp_kind != SelfStaticParentKind::This
                    }
                    _ => false,
                });
                if !has_potential_match {
                    return;
                }

                // Content is loaded only once a true FQN match needs a position.
                for span in &symbol_map.spans {
                    let matched = match &span.kind {
                        SymbolKind::ClassReference {
                            name,
                            is_fqn,
                            context,
                        } => {
                            let resolved =
                                fqn_resolver.class_fqn(name, *is_fqn, *context, span.start);
                            class_names_match(strip_fqn_prefix(&resolved), target, &aliases)
                        }
                        SymbolKind::ClassDeclaration { name } if include_declaration => {
                            if !name.eq_ignore_ascii_case(target_short) {
                                false
                            } else {
                                let fqn = build_fqn(
                                    name,
                                    fqn_resolver.namespace_at(span.start).as_deref(),
                                );
                                class_names_match(&fqn, target, &aliases)
                            }
                        }
                        SymbolKind::SelfStaticParent(ssp_kind)
                            if *ssp_kind != SelfStaticParentKind::This =>
                        {
                            if let Some(fqn) =
                                self.resolve_keyword_to_fqn(ssp_kind, file.uri(), span.start)
                            {
                                class_names_match(&fqn, target, &aliases)
                            } else {
                                false
                            }
                        }
                        _ => false,
                    };

                    if matched && let Some(location) = file.location(span.start, span.end) {
                        locations.push(location);
                    }
                }
            },
        )
    }

    /// Find all references to a constructor (`__construct`).
    ///
    /// Unlike ordinary methods, constructors are not invoked through
    /// member-access syntax (`$obj->__construct()`); the call sites are
    /// `new ClassName(...)` instantiation expressions plus explicit
    /// `parent::__construct()` / `self::__construct()` style calls.
    ///
    /// `owner_fqns` are the class(es) that declare the constructor under
    /// the cursor.  A `new SubClass()` expression only invokes this
    /// constructor when `SubClass` inherits it (i.e. does not declare its
    /// own), so the search scope is expanded to inheriting descendants and
    /// pruned at overriding ones (see
    /// [`Self::collect_constructor_hierarchy`]).
    pub(super) fn find_constructor_references(
        &self,
        owner_fqns: &[String],
        include_declaration: bool,
    ) -> Vec<Location> {
        if owner_fqns.is_empty() {
            return Vec::new();
        }

        // Expand the owners to the set of classes whose instantiation
        // invokes this same constructor (inheriting descendants), pruning
        // at descendants that override it.
        let scoped = self.collect_constructor_hierarchy(owner_fqns);
        if scoped.is_empty() {
            return Vec::new();
        }

        // The names a `new` can spell those classes by.
        let mut names = scoped.clone();
        names.extend(
            self.class_aliases_of(&scoped)
                .iter()
                .map(|alias| fold_class_fqn(alias)),
        );

        let mut candidate_keys = Vec::new();
        for name in &names {
            candidate_keys.extend(aliased_class_candidate_keys(name, &[]));
        }
        candidate_keys.extend([
            ReferenceIndexKey::Member {
                name: "__construct".to_string(),
                is_static: true,
            },
            ReferenceIndexKey::Member {
                name: "__construct".to_string(),
                is_static: false,
            },
        ]);
        // The inheriting descendants are instantiated by name, so their
        // names are what a package file has to spell; the owners decide
        // which packages are read.
        let packages = self
            .class_package_scope(owner_fqns.iter().map(String::as_str))
            .map(|scope| scope.with_names(names.iter().map(|fqn| crate::util::short_name(fqn))));
        self.scan_reference_candidates(
            &candidate_keys,
            packages,
            "Scanning for constructor references",
            |file, symbol_map, locations| {
                let file_uri = file.uri();
                let fqn_resolver = SpanFqnResolver::new(self, file_uri);

                // `parent::__construct()` and its siblings are member
                // accesses, so their receivers go through the same pass (and
                // the same recorded answers) as every other member search.
                let receivers = OnceCell::new();
                let constructor_receivers = || {
                    receivers
                        .get_or_init(|| {
                            let names: Vec<Atom> = symbol_map
                                .member_access_indices
                                .keys()
                                .filter(|name| is_constructor_name(name))
                                .copied()
                                .collect();
                            self.member_receivers_for(file, symbol_map, &names)
                        })
                        .clone()
                };

                for (span_index, span) in symbol_map.spans.iter().enumerate() {
                    let matched = match &span.kind {
                        // `new ClassName(...)` carries `ClassRefContext::New`;
                        // `#[ClassName(...)]` attribute usages carry
                        // `ClassRefContext::Attribute`.  Both invoke the
                        // constructor.
                        SymbolKind::ClassReference {
                            name,
                            is_fqn,
                            context: ClassRefContext::New | ClassRefContext::Attribute,
                        } => {
                            let resolved = fqn_resolver.fqn(name, *is_fqn, span.start);
                            names.contains(&fold_class_fqn(&resolved))
                        }
                        // `new self()` / `new static()` / `new parent()` carry
                        // `SelfStaticParent` spans rather than `ClassReference`,
                        // so they need the same enclosing-class resolution as
                        // `self::__construct()` below.  The same span kind is
                        // also emitted for `parent::__construct()`'s subject
                        // (handled by the `MemberAccess` arm below), so this
                        // only fires when the keyword is actually the operand
                        // of `new`.
                        SymbolKind::SelfStaticParent(ssp_kind)
                            if *ssp_kind != SelfStaticParentKind::This =>
                        {
                            match file.content() {
                                Some(content) if is_new_operand(content, span.start) => {
                                    match self
                                        .resolve_keyword_to_fqn(ssp_kind, file_uri, span.start)
                                    {
                                        Some(fqn) => scoped.contains(&fold_class_fqn(&fqn)),
                                        None => false,
                                    }
                                }
                                _ => false,
                            }
                        }
                        // Explicit constructor delegation written as
                        // `parent::__construct()`, `self::__construct()`, or
                        // `Foo::__construct()` lands here.  Resolve the subject
                        // class and keep the call when it falls within the
                        // constructor's owning hierarchy.
                        SymbolKind::MemberAccess { member_name, .. }
                            if is_constructor_name(member_name) =>
                        {
                            constructor_receivers()
                                .and_then(|file| {
                                    file.resolved_access(span_index).map(|(_, targets)| {
                                        targets
                                            .iter()
                                            .any(|fqn| scoped.contains(&fold_class_fqn(fqn)))
                                    })
                                })
                                .unwrap_or(false)
                        }
                        _ => false,
                    };

                    if matched && let Some(location) = file.location(span.start, span.end) {
                        locations.push(location);
                    }
                }

                // Optionally include the constructor declaration site(s).
                if include_declaration && let Some(classes) = self.shared_classes_for_uri(file_uri)
                {
                    for class in &classes {
                        if !scoped.contains(&fold_class_fqn(&class.fqn())) {
                            continue;
                        }

                        for method in class.methods.iter() {
                            if is_constructor_name(&method.name) && method.name_offset != 0 {
                                let offset = method.name_offset;
                                let Some(location) =
                                    file.location(offset, offset + method.name.len() as u32)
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

    /// Expand the constructor owner class(es) into the full set of classes
    /// whose instantiation (`new X(...)`) invokes the same constructor.
    ///
    /// Starting from `owner_fqns` (the class(es) that declare the
    /// constructor under the cursor), walk down the inheritance tree and
    /// include every descendant that does *not* declare its own
    /// constructor (those inherit the owner's), pruning the walk at any
    /// descendant that overrides it.
    ///
    /// The returned FQNs are case-folded: they are only ever membership-
    /// tested against a call site's resolved class, and PHP lets that site
    /// spell the name in any casing.  The walk itself stays on the declared
    /// spelling, because the GTI index is keyed by the name each child
    /// writes in its `extends`/`implements` clause.
    fn collect_constructor_hierarchy(&self, owner_fqns: &[String]) -> HashSet<String> {
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_class(&name) };
        let declares_ctor = |fqn: &str| -> bool {
            class_loader(Fqn::new(fqn))
                .map(|c| c.methods.iter().any(|m| is_constructor_name(&m.name)))
                .unwrap_or(false)
        };

        let owners: Vec<String> = owner_fqns.iter().map(|f| normalize_fqn(f)).collect();
        let mut result: HashSet<String> = owners.iter().map(|f| fold_class_fqn(f)).collect();

        // Walk down from each owner, including inheriting descendants and
        // pruning at overrides.
        let mut queue: std::collections::VecDeque<String> = owners.iter().cloned().collect();
        let mut seen: HashSet<String> = owners.iter().map(|f| fold_class_fqn(f)).collect();
        while let Some(fqn) = queue.pop_front() {
            // Copied out rather than read under a guard held across the
            // loop: loading a descendant can parse a file, and publishing
            // that parse writes this index.
            let Some(descendants) = self.symbols.gti_index.read().get(&fqn).cloned() else {
                continue;
            };
            for desc in descendants {
                let normalized = normalize_fqn(&desc);
                if !seen.insert(fold_class_fqn(&normalized)) {
                    continue;
                }
                // A descendant that declares its own constructor uses a
                // different constructor — exclude it and stop walking
                // past it.
                if declares_ctor(&normalized) {
                    continue;
                }
                result.insert(fold_class_fqn(&normalized));
                queue.push_back(normalized);
            }
        }

        result
    }

    /// The class a `self`/`static`/`parent` keyword at `offset` names, by
    /// the enclosing class's own FQN.
    fn resolve_keyword_to_fqn(
        &self,
        ssp_kind: &SelfStaticParentKind,
        uri: &str,
        offset: u32,
    ) -> Option<String> {
        let current_class = self.class_at_offset(uri, offset);
        let keyword = match ssp_kind {
            SelfStaticParentKind::Parent => "parent",
            _ => "self",
        };
        crate::class_lookup::resolve_class_keyword(keyword, current_class.as_deref())
    }
}

/// Whether the `self`/`static`/`parent` keyword at `start` is the operand of
/// `new` (`new self()`) rather than the subject of a static access
/// (`self::__construct()`), which the same `SelfStaticParent` span kind is
/// also used for.
fn is_new_operand(content: &str, start: u32) -> bool {
    // The content is read after the symbol map was snapshotted, so a file
    // that shrank on disk in between can place `start` past its end.
    let Some(before) = content.get(..start as usize) else {
        return false;
    };
    let bytes = before.as_bytes();
    let mut i = bytes.len();
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i < 3 {
        return false;
    }
    let word_start = i - 3;
    if word_start > 0 {
        let prev = bytes[word_start - 1];
        if prev.is_ascii_alphanumeric() || prev == b'_' {
            return false;
        }
    }
    bytes[word_start..i].eq_ignore_ascii_case(b"new")
}
