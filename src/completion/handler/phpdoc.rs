//! Strategies for completion inside comments: PHPStan error identifiers
//! after `@phpstan-ignore`, and, inside a `/** … */` docblock, `@tag` name
//! completion and type/variable completion after a recognised tag
//! (`@param `, `@return `, `@throws `, `@var `).

use std::collections::BTreeSet;
use std::ops::ControlFlow;

use tower_lsp_server::gen_lsp_types::{
    Code, CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionList,
    CompletionResponse, Position, Range, TextEdit,
};

use crate::Backend;
use crate::completion::class_completion::{ClassCompletionParams, ClassNameContext};
use crate::docblock::type_strings::PHPDOC_TYPE_KEYWORDS;
use crate::php_type::PhpType;
use crate::types::FileContext;

use super::{CompletionSite, Stage};

impl Backend {
    /// Completion inside a comment: PHPStan error identifiers after
    /// `@phpstan-ignore`, docblock generation on `/**`, `@tag` names, and
    /// the type or variable after a tag.  Answers for every position
    /// inside a comment (a non-doc comment takes no completion), so
    /// comment text never completes as code.
    pub(super) fn comment_completion(&self, site: &CompletionSite) -> Stage {
        let CompletionSite {
            uri,
            content,
            position,
            ctx,
            ..
        } = site;
        let position = *position;

        // Scanning for a comment costs a pass over the file, so each
        // answer is taken once and reused by the checks below.
        let in_non_doc_comment =
            crate::completion::comment_position::is_inside_non_doc_comment(content, position);
        let in_docblock = !in_non_doc_comment
            && crate::completion::comment_position::is_inside_docblock(content, position);

        if (in_non_doc_comment || in_docblock)
            && let Some(prefix) =
                crate::phpstan_ignore::phpstan_ignore_code_prefix(content, position)
        {
            return ControlFlow::Break(Some(self.complete_phpstan_ignore_code(uri, &prefix)));
        }

        // ── Suppress completion inside non-doc comments ─────────
        if in_non_doc_comment {
            return ControlFlow::Break(None);
        }

        // ── PHPDoc block generation on `/**` ────────────────────
        // When the user types `/**` above a declaration, generate
        // a complete docblock skeleton as a single snippet item.
        // Must run before the docblock-interior checks below.
        {
            let open_trigger_ctx =
                crate::completion::phpdoc::generation::classes_around_open_trigger(
                    self, content, position,
                )
                .map(|classes| self.with_reparsed_classes(ctx, classes));
            let ctx = open_trigger_ctx.as_ref().unwrap_or(ctx);
            let class_loader = self.class_loader(ctx);
            let resolved_class_loader = self.resolved_class_loader(ctx);
            let function_loader = self.function_loader(ctx);
            if let Some(response) = crate::completion::phpdoc::generation::try_generate_docblock(
                content,
                position,
                &ctx.use_map,
                &ctx.namespace,
                &ctx.classes,
                &class_loader,
                &resolved_class_loader,
                Some(self),
                Some(&function_loader),
                uri,
            ) {
                return ControlFlow::Break(Some(response));
            }
        }

        // ── PHPDoc tag completion ────────────────────────────────
        // Always short-circuits when an `@` prefix is detected
        // inside a docblock — even when the item list is empty.
        if let Some(prefix) = crate::completion::phpdoc::extract_phpdoc_prefix(content, position) {
            return ControlFlow::Break(Some(
                self.complete_phpdoc_tag(content, &prefix, position, ctx, uri),
            ));
        }

        // ── Drupal entity type annotations ──────────────────────
        // `admin_permission = "|"` names a permission.
        if in_docblock
            && self.is_drupal_project()
            && let Some(response) =
                self.try_drupal_annotation_permission_completion(uri, content, position)
        {
            return ControlFlow::Break(Some(response));
        }

        // ── Magento data fixtures ───────────────────────────────
        // `@magentoDataFixture |` names a fixture file.
        if in_docblock
            && let Some(response) = self.magento_data_fixture_completion(content, position)
        {
            return ControlFlow::Break(Some(response));
        }

        // ── Docblock type / variable completion ─────────────────
        // Always short-circuits when inside a docblock.
        if in_docblock {
            return ControlFlow::Break(
                self.complete_docblock_type_or_variable(content, position, ctx, uri),
            );
        }

        ControlFlow::Continue(())
    }

    fn complete_phpstan_ignore_code(&self, uri: &str, prefix: &str) -> CompletionResponse {
        let prefix_lower = prefix.to_ascii_lowercase();
        let mut identifiers: BTreeSet<String> = BTreeSet::new();

        let cache = self.phpstan_tool.last_diags.lock();
        if let Some(diags) = cache.get(uri) {
            for diag in diags {
                let Some(Code::String(code)) = &diag.code else {
                    continue;
                };
                if code.is_empty() || code == "phpstan" || code.starts_with("ignore.unmatched") {
                    continue;
                }
                identifiers.insert(code.clone());
            }
        }

        let items = identifiers
            .into_iter()
            .filter(|id| id.to_ascii_lowercase().starts_with(&prefix_lower))
            .enumerate()
            .map(|(idx, id)| CompletionItem {
                label: id.clone(),
                kind: Some(CompletionItemKind::Value),
                detail: Some("PHPStan error identifier".to_string()),
                insert_text: Some(id),
                sort_text: Some(format!("0_{idx:03}")),
                ..CompletionItem::default()
            })
            .collect();

        CompletionResponse::CompletionItemList(items)
    }

    // ─── Strategy: PHPDoc tag completion ─────────────────────────────────

    /// Build completions for `@tag` names inside a `/** … */` docblock.
    ///
    /// Called when [`crate::completion::phpdoc::extract_phpdoc_prefix`]
    /// detects that the cursor follows an `@` sign inside a docblock.
    /// Always returns a response (possibly with an empty item list) so
    /// that partial tags like `@potato` never fall through to
    /// class/constant/function completion.
    pub(super) fn complete_phpdoc_tag(
        &self,
        content: &str,
        prefix: &str,
        position: Position,
        ctx: &FileContext,
        uri: &str,
    ) -> CompletionResponse {
        let context = crate::completion::phpdoc::detect_context(content, position);
        let class_loader = self.class_loader(ctx);
        let resolved_class_loader = self.resolved_class_loader(ctx);
        let function_loader = self.function_loader(ctx);

        // For inline variable assignments, try to infer the type from
        // the assignment RHS so that @var can be pre-filled.
        let inferred_var_type =
            if matches!(context, crate::completion::phpdoc::DocblockContext::Inline) {
                let sym = crate::completion::phpdoc::extract_symbol_info(content, position);
                crate::completion::phpdoc::generation::infer_inline_variable_type(
                    &sym,
                    position,
                    crate::type_engine::resolver::FileCtx::new(
                        content,
                        &ctx.classes,
                        &resolved_class_loader,
                        &class_loader,
                    )
                    .with_imports(Some(&ctx.use_map))
                    .with_backend(Some(self))
                    .with_uri(ctx.uri.as_deref()),
                    Some(
                        &function_loader
                            as &dyn Fn(&str, u32) -> Option<crate::types::FunctionInfo>,
                    ),
                )
            } else {
                None
            };

        let smart = crate::completion::phpdoc::SmartContext {
            inferred_inline_var_type: inferred_var_type,
            class_loader: Some(&class_loader),
            resolved_class_loader: Some(&resolved_class_loader),
            function_loader: Some(&function_loader),
            import_target: Some((self, uri)),
            local_classes: &ctx.classes,
        };
        let items = crate::completion::phpdoc::build_phpdoc_completions(
            content,
            prefix,
            context,
            position,
            &ctx.use_map,
            &ctx.namespace,
            &smart,
        );
        CompletionResponse::CompletionItemList(items)
    }

    // ─── Strategy: docblock type / variable completion ───────────────────

    /// Build completions at a type or variable position inside a docblock.
    ///
    /// When the cursor is inside a `/** … */` docblock at a recognised tag
    /// position (e.g. after `@param `, `@return `, `@throws `, `@var `),
    /// offer class-name or `$variable` completions as appropriate.  At all
    /// other docblock positions (descriptions, unknown tags) return `None`
    /// so that random words don't trigger class/variable suggestions.
    pub(super) fn complete_docblock_type_or_variable(
        &self,
        content: &str,
        position: Position,
        ctx: &FileContext,
        uri: &str,
    ) -> Option<CompletionResponse> {
        use crate::completion::phpdoc::{
            DocblockTypingContext, detect_docblock_typing_position, extract_symbol_info,
        };

        match detect_docblock_typing_position(content, position) {
            Some(DocblockTypingContext::Type { partial, tag }) => {
                // For @throws, use Throwable-filtered completion with
                // the same ordering as `throw new` so that exception
                // classes appear at the top.
                if tag == "throws" {
                    let (class_items, class_incomplete) =
                        self.build_class_name_completions(ClassCompletionParams {
                            file_use_map: &ctx.use_map,
                            file_namespace: &ctx.namespace,
                            prefix: &partial,
                            content,
                            context: ClassNameContext::Catch,
                            position,
                            affinity_table_override: None,
                            uri,
                        });
                    return if class_items.is_empty() {
                        None
                    } else {
                        Some(CompletionResponse::CompletionList(CompletionList {
                            is_incomplete: class_incomplete,
                            items: class_items,
                            apply_kind: None,
                            item_defaults: None,
                        }))
                    };
                }

                // Offer scalar / built-in types first, then class
                // / interface / enum names from the project.
                let partial_lower = partial.to_lowercase();
                let mut items: Vec<CompletionItem> = PHPDOC_TYPE_KEYWORDS
                    .iter()
                    .filter(|t| t.to_lowercase().starts_with(&partial_lower))
                    .enumerate()
                    .map(|(idx, t)| CompletionItem {
                        label: t.to_string(),
                        kind: Some(CompletionItemKind::Keyword),
                        detail: Some("PHP built-in type".to_string()),
                        insert_text: Some(t.to_string()),
                        filter_text: Some(t.to_string()),
                        sort_text: Some(format!("0_scalar_{:03}", idx)),
                        ..CompletionItem::default()
                    })
                    .collect();

                let (class_items, class_incomplete) =
                    self.build_class_name_completions(ClassCompletionParams {
                        file_use_map: &ctx.use_map,
                        file_namespace: &ctx.namespace,
                        prefix: &partial,
                        content,
                        context: ClassNameContext::TypeHint,
                        position,
                        affinity_table_override: None,
                        uri,
                    });
                items.extend(class_items);

                if items.is_empty() {
                    None
                } else {
                    Some(CompletionResponse::CompletionList(CompletionList {
                        is_incomplete: class_incomplete,
                        items,
                        apply_kind: None,
                        item_defaults: None,
                    }))
                }
            }
            Some(DocblockTypingContext::Variable { partial }) => {
                // Offer $parameter names from the function declaration.
                let sym = extract_symbol_info(content, position);
                let partial_lower = partial.to_lowercase();

                // Compute an explicit replacement range covering the typed
                // `$…` prefix.  Using `text_edit` with a range prevents
                // the double-dollar problem in editors (Helix, Neovim) that
                // don't treat `$` as a word character — the same fix that
                // was applied to regular variable completion.
                let prefix_char_len = partial.chars().count() as u32;
                let replace_range = Range {
                    start: Position {
                        line: position.line,
                        character: position.character.saturating_sub(prefix_char_len),
                    },
                    end: position,
                };

                let items: Vec<CompletionItem> = sym
                    .params
                    .iter()
                    .filter(|(_, name)| {
                        partial_lower.is_empty() || name.to_lowercase().starts_with(&partial_lower)
                    })
                    .map(|(type_hint, name)| {
                        let detail = type_hint
                            .as_ref()
                            .map(|t| t.to_string())
                            .unwrap_or_else(|| PhpType::mixed().to_string());
                        CompletionItem {
                            label: name.clone(),
                            kind: Some(CompletionItemKind::Variable),
                            detail: Some(detail),
                            text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                                range: replace_range,
                                new_text: name.clone(),
                            })),
                            filter_text: Some(name.clone()),
                            sort_text: Some(format!("0_{}", name.to_lowercase())),
                            ..CompletionItem::default()
                        }
                    })
                    .collect();
                if items.is_empty() {
                    None
                } else {
                    Some(CompletionResponse::CompletionItemList(items))
                }
            }
            None => {
                // Description text or unrecognised position — no
                // completions.
                None
            }
        }
    }
}
