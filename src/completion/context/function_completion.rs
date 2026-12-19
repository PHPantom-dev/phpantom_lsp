//! Standalone function name completions.
//!
//! This module builds completion items for global and namespaced
//! functions (both user-defined and built-in PHP stubs).
use std::collections::{HashMap, HashSet};

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::types::FileContext;
use crate::util::{short_name, strip_fqn_prefix};

use crate::completion::builder::{build_callable_label, build_callable_snippet, deprecation_tag};
use crate::completion::context::symbol_ranking::{flat_symbol_sort_text, origin_sort_tier};
use crate::completion::resolve::CompletionItemData;
use crate::completion::use_edit::build_use_function_edit;

/// Builder for function `CompletionItem`s with the standard layout.
///
/// This is the single code path for all function completion items so
/// that the detail / label_details style stays consistent:
///
/// - `label`: function name with parameter list (when signature is known)
/// - `detail`: return type (when known), using short class names
struct FunctionItemBuilder {
    label: String,
    insert_text: String,
    filter_text: String,
    sort_text: String,
    /// The FQN used to look up the function during `completionItem/resolve`.
    fqn: String,
    /// The file URI where the completion was triggered.
    uri: String,
    return_type: Option<String>,
    insert_text_format: Option<InsertTextFormat>,
    is_deprecated: bool,
    additional_text_edits: Option<Vec<TextEdit>>,
    /// The range the insert text replaces, when it is more than the
    /// editor's word at the cursor.
    replace_range: Option<Range>,
}

impl FunctionItemBuilder {
    fn new(
        label: String,
        insert_text: String,
        filter_text: String,
        sort_text: String,
        fqn: String,
        uri: String,
    ) -> Self {
        Self {
            label,
            insert_text,
            filter_text,
            sort_text,
            fqn,
            uri,
            return_type: None,
            insert_text_format: None,
            is_deprecated: false,
            additional_text_edits: None,
            replace_range: None,
        }
    }

    fn replace_range(mut self, range: Option<Range>) -> Self {
        self.replace_range = range;
        self
    }

    fn return_type(mut self, rt: Option<String>) -> Self {
        self.return_type = rt;
        self
    }

    fn snippet(mut self) -> Self {
        self.insert_text_format = Some(InsertTextFormat::Snippet);
        self
    }

    fn deprecated(mut self, is_deprecated: bool) -> Self {
        self.is_deprecated = is_deprecated;
        self
    }

    fn additional_edits(mut self, edits: Option<Vec<TextEdit>>) -> Self {
        self.additional_text_edits = edits;
        self
    }

    fn build(self) -> CompletionItem {
        let detail = self.return_type;
        let data = serde_json::to_value(CompletionItemData {
            class_name: String::new(),
            member_name: self.fqn,
            kind: "function".to_string(),
            uri: self.uri,
            extra_class_names: vec![],
        })
        .ok();
        let text_edit = self.replace_range.map(|range| {
            CompletionItemTextEdit::TextEdit(TextEdit {
                range,
                new_text: self.insert_text.clone(),
            })
        });
        CompletionItem {
            label: self.label,
            kind: Some(CompletionItemKind::Function),
            detail,
            insert_text: Some(self.insert_text),
            text_edit,
            insert_text_format: self.insert_text_format,
            filter_text: Some(self.filter_text),
            sort_text: Some(self.sort_text),
            tags: deprecation_tag(self.is_deprecated),
            additional_text_edits: self.additional_text_edits,
            data,
            ..CompletionItem::default()
        }
    }
}

/// Build a minimal function item for use-import context where only
/// the FQN matters and no signature information is shown.
fn build_use_import_item(
    label: String,
    fqn: &str,
    sort_prefix: &str,
    is_deprecated: bool,
    uri: &str,
) -> CompletionItem {
    let data = serde_json::to_value(CompletionItemData {
        class_name: String::new(),
        member_name: fqn.to_string(),
        kind: "function".to_string(),
        uri: uri.to_string(),
        extra_class_names: vec![],
    })
    .ok();
    CompletionItem {
        label,
        kind: Some(CompletionItemKind::Function),
        insert_text: Some(fqn.to_string()),
        filter_text: Some(fqn.to_string()),
        sort_text: Some(format!("{}_{}", sort_prefix, fqn.to_lowercase())),
        tags: deprecation_tag(is_deprecated),
        data,
        ..CompletionItem::default()
    }
}

/// A namespace-qualified function name being typed in a call position,
/// such as `Vec\m` or `\Psl\Vec\m`.
///
/// PHP resolves a qualified function name through the file's class and
/// namespace imports (or the current namespace), never through a
/// `use function` import, so completing one inserts the qualified name
/// as typed and adds no import.
struct QualifiedFunctionPrefix {
    /// Each `(namespace, written)` pair is a namespace the typed
    /// qualifier can name (lowercase, with a trailing `\`) and how a
    /// name under it is spelled to reach it from here.
    roots: Vec<(String, String)>,
    /// The lowercase text after the last `\`.
    tail: String,
}

impl QualifiedFunctionPrefix {
    /// Recognise a qualified `prefix`; `None` for an unqualified one.
    fn parse(
        prefix: &str,
        use_map: &HashMap<String, String>,
        file_namespace: &Option<String>,
    ) -> Option<Self> {
        let fully_qualified = prefix.starts_with('\\');
        let normalized = strip_fqn_prefix(prefix);
        let (qualifier, tail) = normalized.rsplit_once('\\')?;
        let tail = tail.to_ascii_lowercase();
        let qualifier_lower = qualifier.to_ascii_lowercase();

        let mut roots = Vec::with_capacity(2);
        if fully_qualified {
            roots.push((format!("{qualifier_lower}\\"), format!("\\{qualifier}\\")));
        } else {
            let (first, rest) = match qualifier.split_once('\\') {
                Some((first, rest)) => (first, Some(rest)),
                None => (qualifier, None),
            };
            let imported = use_map
                .iter()
                .find(|(alias, _)| alias.eq_ignore_ascii_case(first))
                .map(|(_, fqn)| fqn);
            match (imported, file_namespace) {
                (Some(fqn), _) => {
                    let mut ns = fqn.to_ascii_lowercase();
                    if let Some(rest) = rest {
                        ns.push('\\');
                        ns.push_str(&rest.to_ascii_lowercase());
                    }
                    ns.push('\\');
                    roots.push((ns, format!("{qualifier}\\")));
                }
                (None, Some(file_ns)) => {
                    roots.push((
                        format!("{}\\{qualifier_lower}\\", file_ns.to_ascii_lowercase()),
                        format!("{qualifier}\\"),
                    ));
                    // Typed as if fully qualified: reachable with a
                    // leading `\`.
                    roots.push((format!("{qualifier_lower}\\"), format!("\\{qualifier}\\")));
                }
                (None, None) => {
                    roots.push((format!("{qualifier_lower}\\"), format!("{qualifier}\\")));
                }
            }
        }
        Some(Self { roots, tail })
    }

    /// The name `fqn` is written as from here, when it matches the typed
    /// prefix.  `folded` is `fqn` lowercased.
    fn written_name(&self, folded: &str, fqn: &str) -> Option<String> {
        self.roots.iter().find_map(|(ns, written)| {
            let rest = folded.strip_prefix(ns.as_str())?;
            if !rest.contains(&self.tail) {
                return None;
            }
            Some(format!("{written}{}", &fqn[ns.len()..]))
        })
    }
}

impl Backend {
    /// Maximum number of standalone function completions returned before truncating.
    const MAX_FUNCTION_COMPLETIONS: usize = 100;

    /// The lowercase FQNs the function calls in `uri` can reach, keeping
    /// only those containing `prefix_lower`.
    ///
    /// An unqualified call inside a namespace contributes both the
    /// namespaced name and the global one PHP falls back to, since either
    /// may be the function it calls.
    fn called_function_names(
        &self,
        uri: &str,
        file: &FileContext,
        prefix_lower: &str,
    ) -> HashSet<String> {
        let mut called = HashSet::new();
        let Some(symbol_map) = self.published_symbol_map(uri) else {
            return called;
        };
        for span in &symbol_map.spans {
            let crate::symbol_map::SymbolKind::FunctionCall {
                name,
                is_definition: false,
                is_docblock_reference: false,
                ..
            } = &span.kind
            else {
                continue;
            };
            let (resolved, fallback) = crate::names::function_lookup_names(
                name,
                file.use_map_at(span.start),
                &file.symbol_imports_at(span.start).functions,
                file.namespace_at(span.start),
            );
            for lookup in std::iter::once(resolved.as_str()).chain(fallback) {
                let folded = lookup.to_ascii_lowercase();
                if folded.contains(prefix_lower) {
                    called.insert(folded);
                }
            }
        }
        called
    }

    /// Build completion items for standalone functions matching `prefix`, from
    /// all known sources.
    ///
    /// Sources (in priority order):
    ///   1. Functions discovered from parsed files (`global_functions`)
    ///   2. Functions from the autoload index (`autoload_function_index`,
    ///      non-Composer projects only — not yet parsed, name only)
    ///   3. Built-in PHP functions from embedded stubs (`stub_function_index`)
    ///
    /// For user-defined functions (source 1), the full signature is shown in
    /// the label because we already have a parsed `FunctionInfo`.  For
    /// autoload index functions (source 2) and stub functions (source 3),
    /// only the function name is shown to avoid the cost of parsing every
    /// matching file at completion time.
    ///
    /// When `for_use_import` is `true` the items are tailored for a
    /// `use function` statement: the insert text is the FQN (so that
    /// `use function FQN;` is produced) and no parentheses are appended.
    ///
    /// When `for_use_import` is `false`, namespaced functions get an
    /// `additional_text_edits` entry that inserts `use function FQN;`
    /// at the correct position, mirroring how class auto-import works.
    /// The `content` and `file` parameters are required for this
    /// auto-import; pass `None` / an empty context when not needed.
    ///
    /// A namespace-qualified prefix (`Vec\m`, `\Psl\Vec\m`) instead
    /// matches the functions under the namespace it names, resolved
    /// through the file's imports and namespace as PHP resolves it,
    /// and inserts the qualified name with no import.
    ///
    /// Returns `(items, is_incomplete)`.  When the total number of
    /// matching functions exceeds [`MAX_FUNCTION_COMPLETIONS`], the result
    /// is truncated and `is_incomplete` is `true`.
    pub(crate) fn build_function_completions(
        &self,
        prefix: &str,
        for_use_import: bool,
        content: Option<&str>,
        file: &FileContext,
        uri: &str,
        position: Position,
    ) -> (Vec<CompletionItem>, bool) {
        let qualified = if for_use_import {
            None
        } else {
            QualifiedFunctionPrefix::parse(prefix, &file.use_map, &file.namespace)
        };
        let prefix_lower = match &qualified {
            Some(q) => q.tail.clone(),
            None => strip_fqn_prefix(prefix).to_ascii_lowercase(),
        };
        // The editor may stop its word at a `\`, so a qualified name
        // replaces the whole typed prefix explicitly.
        let replace_range = qualified.as_ref().map(|_| Range {
            start: Position {
                line: position.line,
                character: position
                    .character
                    .saturating_sub(prefix.encode_utf16().count() as u32),
            },
            end: position,
        });
        // Whether a function matches the typed prefix, and for a
        // qualified prefix, the name it is written as.
        let matches = |folded: &str, fqn: &str| -> Option<Option<String>> {
            match &qualified {
                Some(q) => q.written_name(folded, fqn).map(Some),
                None => folded.contains(&prefix_lower).then_some(None),
            }
        };
        // A function the file already calls is the likeliest next one, so
        // it outranks the rest of its match tier.  Otherwise a parsed or
        // built-in function ranks above one only the autoload index knows.
        let called = if for_use_import {
            HashSet::new()
        } else {
            self.called_function_names(uri, file, &prefix_lower)
        };
        let source_tier = |folded: &str, parsed: bool| -> char {
            if called.contains(folded) {
                '0'
            } else if parsed {
                '1'
            } else {
                '2'
            }
        };
        let mut seen: HashSet<String> = HashSet::new();
        let mut items: Vec<CompletionItem> = Vec::new();

        let file_namespace = &file.namespace;

        // Pre-compute use-block info for auto-import insertion.
        let use_block = content.map(|content| self.use_block_at(uri, content, position));

        // ── 1. User-defined functions (from parsed files) ───────────
        {
            let fmap = self.symbols.global_functions.read();
            for (folded, key, (_uri, info)) in fmap.iter_folded() {
                // The Blade lowering's own functions resolve, but the
                // user never writes one: they are not completions.
                if crate::blade::is_synthetic_function(&info.name) {
                    continue;
                }
                // The key is the FQN, which ends with the short name, so
                // typing either finds the function.
                let Some(written) = matches(folded, key) else {
                    continue;
                };
                // Deduplicate on the map key (FQN for namespaced
                // functions, bare name for global ones).  User-defined
                // functions run first, so they shadow same-named stubs.
                if !seen.insert(key.to_owned()) {
                    continue;
                }

                let is_namespaced = info.namespace.is_some();
                let fqn = key.to_owned();
                let is_deprecated = info.deprecation_message.is_some();

                let return_type = info
                    .return_type
                    .as_ref()
                    .or(info.native_return_type.as_ref())
                    .map(crate::hover::shorten_php_type);

                if for_use_import {
                    let label = if is_namespaced {
                        fqn.clone()
                    } else {
                        build_callable_label(&info.name, &info.parameters)
                    };
                    items.push(build_use_import_item(label, &fqn, "4", is_deprecated, uri));
                } else if let Some(written) = written {
                    let origin_tier = origin_sort_tier(self.completion_origin_for_uri(_uri));
                    items.push(
                        FunctionItemBuilder::new(
                            build_callable_label(&info.name, &info.parameters),
                            build_callable_snippet(&written, &info.parameters),
                            written,
                            flat_symbol_sort_text(
                                &info.name,
                                &prefix_lower,
                                origin_tier,
                                source_tier(folded, true),
                            ),
                            fqn,
                            uri.to_string(),
                        )
                        .return_type(return_type)
                        .snippet()
                        .deprecated(is_deprecated)
                        .replace_range(replace_range)
                        .build(),
                    );
                } else {
                    let label = build_callable_label(&info.name, &info.parameters);

                    // No import needed when the function lives in the
                    // same namespace as the current file.
                    let same_ns = file_namespace
                        .as_ref()
                        .zip(info.namespace.as_ref())
                        .is_some_and(|(file_ns, func_ns)| file_ns.eq_ignore_ascii_case(func_ns));

                    // Check for import conflict: another function with
                    // the same short name is already imported.
                    let has_conflict = is_namespaced
                        && !same_ns
                        && use_block
                            .as_ref()
                            .is_some_and(|ub| ub.function_import_conflicts(&fqn));

                    let additional_text_edits = if is_namespaced && !same_ns && !has_conflict {
                        use_block
                            .as_ref()
                            .and_then(|ub| build_use_function_edit(&fqn, ub))
                    } else {
                        None
                    };

                    // When there's a conflict, use the leading-backslash
                    // FQN so the call resolves without an import.
                    let (insert_text, filter_text) = if has_conflict {
                        let fqn_snippet =
                            format!("\\{}", build_callable_snippet(&fqn, &info.parameters));
                        (fqn_snippet, format!("\\{}", fqn))
                    } else {
                        (
                            build_callable_snippet(&info.name, &info.parameters),
                            info.name.to_string(),
                        )
                    };

                    let origin_tier = origin_sort_tier(self.completion_origin_for_uri(_uri));
                    items.push(
                        FunctionItemBuilder::new(
                            label,
                            insert_text,
                            filter_text,
                            flat_symbol_sort_text(
                                &info.name,
                                &prefix_lower,
                                origin_tier,
                                source_tier(folded, true),
                            ),
                            fqn.clone(),
                            uri.to_string(),
                        )
                        .return_type(return_type)
                        .snippet()
                        .deprecated(is_deprecated)
                        .additional_edits(additional_text_edits)
                        .build(),
                    );
                }
            }
        }

        // ── 2. Autoload function index (full-scan discovered functions) ──
        // The lightweight `find_symbols` byte-level scan discovers
        // function names at startup without a full AST parse, for both
        // non-Composer projects (workspace scan) and Composer projects
        // (autoload_files.php scan).  Show them in completion so the
        // user sees cross-file functions even before they're lazily
        // parsed.  Only the name is available; full signatures appear
        // after the first use triggers a lazy `update_ast` call.
        {
            let idx = self.symbols.autoload_function_index.read();
            for (folded, fqn, _path) in idx.iter_folded() {
                let Some(written) = matches(folded, fqn) else {
                    continue;
                };
                if !seen.insert(fqn.to_owned()) {
                    continue;
                }

                let is_namespaced = fqn.contains('\\');
                let sn = if is_namespaced { short_name(fqn) } else { fqn };

                let origin_tier = || {
                    origin_sort_tier(
                        self.symbols
                            .autoload_function_origin_index
                            .read()
                            .get(fqn)
                            .copied()
                            .unwrap_or(crate::ClassCompletionOrigin::Project),
                    )
                };

                if for_use_import {
                    items.push(build_use_import_item(fqn.to_owned(), fqn, "4", false, uri));
                } else if let Some(written) = written {
                    items.push(
                        FunctionItemBuilder::new(
                            sn.to_string(),
                            format!("{written}()$0"),
                            written,
                            flat_symbol_sort_text(
                                sn,
                                &prefix_lower,
                                origin_tier(),
                                source_tier(folded, false),
                            ),
                            fqn.to_owned(),
                            uri.to_string(),
                        )
                        .snippet()
                        .replace_range(replace_range)
                        .build(),
                    );
                } else {
                    let has_conflict = is_namespaced
                        && use_block
                            .as_ref()
                            .is_some_and(|ub| ub.function_import_conflicts(fqn));

                    let additional_text_edits = if is_namespaced && !has_conflict {
                        use_block
                            .as_ref()
                            .and_then(|ub| build_use_function_edit(fqn, ub))
                    } else {
                        None
                    };

                    let (insert_text, filter_text) = if has_conflict {
                        (format!("\\{fqn}()$0"), format!("\\{fqn}"))
                    } else {
                        (format!("{sn}()$0"), sn.to_string())
                    };

                    items.push(
                        FunctionItemBuilder::new(
                            sn.to_string(),
                            insert_text,
                            filter_text,
                            flat_symbol_sort_text(
                                sn,
                                &prefix_lower,
                                origin_tier(),
                                source_tier(folded, false),
                            ),
                            fqn.to_owned(),
                            uri.to_string(),
                        )
                        .snippet()
                        .additional_edits(additional_text_edits)
                        .build(),
                    );
                }
            }
        }

        // ── 3. Built-in PHP functions from stubs ────────────────────
        // A built-in the target PHP version does not have yet is left out.
        let stub_fn_idx = self.stub_function_index.read();
        let newer = self.newer_stubs.read();
        for (folded, name, _) in stub_fn_idx.iter_folded() {
            if newer.functions.contains_key(name) {
                continue;
            }
            let Some(written) = matches(folded, name) else {
                continue;
            };
            if crate::blade::is_synthetic_function(name) {
                continue;
            }
            if !seen.insert(name.to_string()) {
                continue;
            }

            let is_namespaced = name.contains('\\');
            let sn = if is_namespaced {
                short_name(name)
            } else {
                name
            };

            if for_use_import {
                items.push(build_use_import_item(
                    name.to_string(),
                    name,
                    "5",
                    false,
                    uri,
                ));
            } else if let Some(written) = written {
                items.push(
                    FunctionItemBuilder::new(
                        sn.to_string(),
                        format!("{written}()$0"),
                        written,
                        flat_symbol_sort_text(
                            sn,
                            &prefix_lower,
                            origin_sort_tier(crate::ClassCompletionOrigin::CoreStub),
                            source_tier(folded, true),
                        ),
                        name.to_string(),
                        uri.to_string(),
                    )
                    .snippet()
                    .replace_range(replace_range)
                    .build(),
                );
            } else {
                let additional_text_edits = if is_namespaced {
                    use_block
                        .as_ref()
                        .and_then(|ub| build_use_function_edit(name, ub))
                } else {
                    None
                };

                items.push(
                    FunctionItemBuilder::new(
                        sn.to_string(),
                        format!("{sn}()$0"),
                        sn.to_string(),
                        flat_symbol_sort_text(
                            sn,
                            &prefix_lower,
                            origin_sort_tier(crate::ClassCompletionOrigin::CoreStub),
                            source_tier(folded, true),
                        ),
                        name.to_string(),
                        uri.to_string(),
                    )
                    .snippet()
                    .additional_edits(additional_text_edits)
                    .build(),
                );
            }
        }

        let is_incomplete = items.len() > Self::MAX_FUNCTION_COMPLETIONS;
        if is_incomplete {
            items.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
            items.truncate(Self::MAX_FUNCTION_COMPLETIONS);
        }

        (items, is_incomplete)
    }
}
