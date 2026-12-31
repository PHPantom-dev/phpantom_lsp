//! Find References for Laravel macros: the calls to a macro registered
//! with `Macroable::macro()`, and the registrations themselves.

use std::collections::HashSet;
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::Location;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::laravel::contract_concrete_mixin;
use crate::reference_index::ReferenceIndexKey;
use crate::references::member_scope::MemberScope;
use crate::references::{normalize_fqn, push_location, sort_locations_for_references};
use crate::symbol_map::SymbolKind;
use crate::text_position::offset_to_position;
use crate::types::ClassInfo;

impl Backend {
    pub(crate) fn find_laravel_macro_references(
        &self,
        uri: &str,
        span_start: u32,
        name: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let targets = {
            let index = self.laravel.macros.read();
            index.targets_at(uri, span_start, name)
        };
        if targets.is_empty() {
            return Vec::new();
        }

        let hierarchy = self.collect_hierarchy_for_fqns(&targets);

        // Macros are invoked both statically (`Widget::shine()`) and on
        // instances (`$widget->shine()`), so prune candidate files with
        // both member-key variants.
        let candidate_keys = [
            ReferenceIndexKey::Member {
                name: name.to_string(),
                is_static: false,
            },
            ReferenceIndexKey::Member {
                name: name.to_string(),
                is_static: true,
            },
        ];
        let mut locations = self.scan_reference_candidates(
            &candidate_keys,
            None,
            "Scanning for macro references",
            |file, symbol_map, locations| {
                if symbol_map.member_access_indices(name).is_empty() {
                    return;
                }

                // The rest of Find References reads a template as the
                // virtual PHP its symbol map describes, and
                // `try_translate_location` maps the results back; reading the
                // template's own bytes here would slice every span against
                // text the map knows nothing about.
                let Some(content) = file.content() else {
                    return;
                };
                let Some(source) = symbol_map.source(content) else {
                    return;
                };
                let file_ctx = self.file_context(file.uri());

                // Isolated for the same reason as the guard in
                // `resolve_member_receivers`: an outer request-level chain
                // cache can stay active across the whole scan, and `content`
                // is a fresh `Arc<String>` per file that is freed once this
                // file is done, so its address can be reused by a later file.
                // A fresh map per file keeps this file's entries from leaking
                // into (or answering for) the next one.
                let _chain_guard = crate::type_engine::resolver::with_isolated_chain_cache();

                for &span_idx in symbol_map.member_access_indices(name) {
                    let span = symbol_map.access(span_idx);
                    let SymbolKind::MemberAccess {
                        member_name,
                        subject_text,
                        is_static,
                        ..
                    } = &span.kind
                    else {
                        continue;
                    };
                    if member_name != name {
                        continue;
                    }

                    let matches_macro = if subject_text.as_str(source).contains('(') {
                        // Chained call receivers like
                        // `$query->pluck(...)->macroName()` are expensive to
                        // resolve precisely here and are the main real-world
                        // macro-registration rename case.
                        true
                    } else {
                        let subject_fqns = self.resolve_subject_to_fqns(
                            subject_text.as_str(source),
                            *is_static,
                            &file_ctx,
                            span.start,
                            content,
                        );
                        !subject_fqns.is_empty()
                            && subject_fqns.iter().any(|fqn| hierarchy.contains(self, fqn))
                    };
                    if !matches_macro {
                        continue;
                    }

                    if let Some(location) = file.location(span.start, span.end) {
                        locations.push(location);
                    }
                }
            },
        );

        if include_declaration {
            let macro_scope = MemberScope::exact(targets.iter().cloned().collect());
            self.append_laravel_macro_registration_locations(
                &mut locations,
                name,
                Some(&macro_scope),
            );
            sort_locations_for_references(&mut locations);
        }

        locations
    }

    pub(crate) fn append_laravel_macro_registration_locations(
        &self,
        locations: &mut Vec<Location>,
        name: &str,
        targets: Option<&MemberScope>,
    ) {
        let Some(targets) = targets else {
            return;
        };
        let index = self.laravel.macros.read();
        for target in targets.indexed() {
            if !index.has_macro(target, name) {
                continue;
            }
            let Some((uri, offset)) = index.definition(target, name) else {
                continue;
            };
            let Some(content) = self.get_file_content_arc(uri) else {
                continue;
            };
            let Some(parsed_uri) = crate::util::parse_url(uri) else {
                continue;
            };
            let start = offset_to_position(&content, offset as usize + 1);
            let end = offset_to_position(&content, offset as usize + 1 + name.len());
            push_location(locations, &parsed_uri, start, end);
        }
    }

    pub(crate) fn append_unique_laravel_macro_registration_location(
        &self,
        locations: &mut Vec<Location>,
        name: &str,
    ) {
        let index = self.laravel.macros.read();
        let Some((uri, offset)) = index.unique_definition_for_name(name) else {
            return;
        };
        let Some(content) = self.get_file_content_arc(uri) else {
            return;
        };
        let Some(parsed_uri) = crate::util::parse_url(uri) else {
            return;
        };
        let start = offset_to_position(&content, offset as usize + 1);
        let end = offset_to_position(&content, offset as usize + 1 + name.len());
        push_location(locations, &parsed_uri, start, end);
    }

    /// The classes among `seed_fqns` and their ancestors that a Laravel macro
    /// named `member_name` is registered on, or `None` when there are none.
    ///
    /// A contract also has the macros of the framework's concrete class.
    pub(crate) fn collect_macro_declaring_targets(
        &self,
        seed_fqns: &[String],
        member_name: &str,
    ) -> Option<Vec<String>> {
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_class(&name) };
        let mut candidates = HashSet::new();
        let concretes = seed_fqns
            .iter()
            .filter_map(|seed| contract_concrete_mixin(&normalize_fqn(seed)));
        for seed in seed_fqns.iter().map(String::as_str).chain(concretes) {
            let normalized = normalize_fqn(seed);
            if candidates.insert(normalized.clone()) {
                self.collect_ancestors(&normalized, &class_loader, &mut candidates);
            }
        }
        // Read only once the walk is done: loading a class reads the macro
        // index too, and a reader queues behind a waiting writer, so a
        // rebuild arriving mid-walk would wait on a guard held here while
        // the walk waited on the rebuild.
        let index = self.laravel.macros.read();
        let targets: Vec<String> = candidates
            .into_iter()
            .filter(|candidate| index.has_macro(candidate, member_name))
            .collect();
        (!targets.is_empty()).then_some(targets)
    }
}
