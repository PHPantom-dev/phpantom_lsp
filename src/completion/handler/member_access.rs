//! Strategy: member access completion after `->`, `?->`, or `::`, plus
//! the related "suggest an overridable parent member" strategy that
//! fires when declaring a new method/constant/property in a class body.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionList, CompletionResponse,
    Position,
};

use crate::Backend;
use crate::class_lookup::find_class_at_offset;
use crate::inheritance::CallingScope;
use crate::symbol_map::SymbolKind;
use crate::text_position::position_to_offset;
use crate::type_engine::resolver::resolve_target_classes;
use crate::type_engine::variable::closure_resolution::closure_scope_classes;
use crate::types::{CompletionTarget, FileContext, ResolvedType};

impl Backend {
    // ─── Strategy: member access completion ──────────────────────────────

    /// Try to offer member completions after `->`, `?->`, or `::`.
    ///
    /// Resolves the subject to one or more `ClassInfo` values, merges
    /// inherited members, and builds completion items filtered by access
    /// kind and visibility.
    ///
    /// Returns `None` when there is no access operator before the cursor
    /// or when resolution produces no results.
    pub(super) fn try_member_access_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        ctx: &FileContext,
        completion_context: Option<&CompletionContext>,
    ) -> Option<CompletionResponse> {
        // ── Primary path: AST-based detection via symbol map ────────
        // The symbol map's `MemberAccess` correctly handles `(new Foo)->`,
        // call-result chains, array access chains, and null-safe chains.
        // Fall back to text scanning when the symbol map has no hit.
        let target = self
            .extract_completion_target_from_symbol_map(uri, content, position)
            .or_else(|| crate::completion::target::extract_completion_target(content, position))?;

        let cursor_offset = position_to_offset(content, position);
        let current_class = find_class_at_offset(&ctx.classes, cursor_offset);
        let prefix = if completion_context.is_some() {
            Self::member_completion_prefix(content, position)
        } else {
            String::new()
        };

        // Read before any class is, so that a change landing meanwhile keeps
        // the items out of the cache.
        let classes_generation = self.resolved_class_cache.generation();
        let loaders = self.file_loaders(ctx);
        let resolved_class_loader = loaders.resolved_class_loader();

        // `static::` in a final class is equivalent to `self::` but
        // suggests the class can be subclassed — which it can't.
        // Suppress suggestions to nudge the developer toward `self::`.
        let suppress = target.subject == "static" && current_class.is_some_and(|cc| cc.is_final);

        // ── Resolve subject to concrete types ───────────────────────
        // We resolve the subject BEFORE checking the cache so that the
        // cache key can include the actual resolved types. This prevents
        // stale results if a variable (e.g. `$model`) changes type
        // within the same file.
        let rctx = loaders.resolution_ctx_at(content, cursor_offset);
        let mut resolved = if suppress {
            vec![]
        } else {
            resolve_target_classes(&target.subject, target.access_kind, &rctx)
        };

        // ── Incomplete-expression retry ─────────────────────────────
        if resolved.is_empty() && !suppress && target.subject.starts_with('$') {
            let patched = Self::patch_incomplete_member_access(content, position);
            if patched != content {
                let patched_classes: Vec<Arc<crate::types::ClassInfo>> = self
                    .parse_php_resolved(&patched)
                    .into_iter()
                    .map(Arc::new)
                    .collect();
                let patched_offset = position_to_offset(&patched, position);
                let patched_current = find_class_at_offset(&patched_classes, patched_offset);
                let patched_rctx = self.resolution_ctx_at(
                    loaders
                        .file_ctx_at(&patched, cursor_offset)
                        .with_source(&patched, &patched_classes),
                    patched_current,
                    patched_offset,
                    loaders.ctx_loaders_at(cursor_offset),
                );
                resolved =
                    resolve_target_classes(&target.subject, target.access_kind, &patched_rctx);
            }
        }

        if resolved.is_empty() {
            return None;
        }

        let resolved_types: Vec<String> = resolved
            .iter()
            .map(|rt| rt.type_string.to_string())
            .collect();
        let is_write = super::assignment_follows_cursor(content, position);
        let scope = CallingScope::known(current_class, closure_scope_classes(&rctx));
        let cache_key =
            Self::member_completion_cache_key(uri, &target, is_write, &scope, &resolved_types);

        // Wrap resolution + inheritance merging in catch_unwind so
        // that a stack overflow (e.g. from deep trait/inheritance
        // resolution when the subject is a call expression like
        // `collect($x)->`) doesn't crash the LSP server process.
        let started = std::time::Instant::now();
        let cached_items = self.member_completion_cache.lock().get(&cache_key).cloned();
        let cache_hit = cached_items.is_some();
        let member_items = cached_items.or_else(|| {
            crate::util::catch_panic_unwind_safe(
                "member-access completion",
                uri,
                Some(position),
                || {
                    let mut candidates = ResolvedType::into_arced_classes(resolved);
                    if candidates.is_empty() {
                        return vec![];
                    }
                    // What Magento injects for an interface is the class
                    // `di.xml` prefers for it, whose methods come after the
                    // interface's own.
                    if target.access_kind == crate::AccessKind::Arrow {
                        candidates =
                            self.with_magento_preferred_classes(candidates, &resolved_class_loader);
                    }

                    // `parent::`, `self::`, and `static::` are syntactically
                    // `::` but semantically different from external static
                    // access.
                    let effective_access =
                        if matches!(target.subject.as_str(), "parent" | "self" | "static") {
                            crate::AccessKind::ParentDoubleColon
                        } else {
                            target.access_kind
                        };

                    crate::completion::builder::build_union_completion_items(
                        &candidates,
                        effective_access,
                        is_write,
                        &scope,
                        &resolved_class_loader,
                        &self.resolved_class_cache,
                        uri,
                    )
                },
            )
            .map(Arc::new)
            .inspect(|items| {
                if !items.is_empty() {
                    let mut cache = self.member_completion_cache.lock();
                    if self.resolved_class_cache.generation() != classes_generation {
                        return;
                    }
                    // Simple size limit: evict everything if the cache gets too big.
                    // This is crude but effective at preventing memory leaks
                    // in long-running sessions.
                    if cache.len() > 200 {
                        cache.clear();
                    }
                    cache.insert(cache_key.clone(), Arc::clone(items));
                }
            })
        });

        match member_items {
            Some(all_items) if !all_items.is_empty() => {
                let is_filtered = !prefix.is_empty();
                let unfiltered_count = all_items.len();
                let mut items = if is_filtered {
                    Self::filter_member_completion_items(&all_items, &prefix)
                } else {
                    Arc::unwrap_or_clone(all_items)
                };
                // Only a static property's name can follow `::$`.
                if Self::after_static_dollar(content, position) {
                    items.retain(|item| item.kind == Some(CompletionItemKind::Property));
                }

                // ── Suppress snippet parentheses when `(` already follows ──
                let items = if super::paren_follows_cursor(content, position) {
                    super::strip_snippet_parens(items)
                } else {
                    items
                };
                let returned_count = items.len();

                let elapsed = started.elapsed();
                if elapsed >= std::time::Duration::from_millis(20) || !cache_hit {
                    tracing::debug!(
                        target: "performance",
                        "PHPantom: member completion subject={} access={:?} prefix={} cache={} resolved=[{}] took {:?}, returned {}/{} items",
                        target.subject,
                        target.access_kind,
                        prefix,
                        if cache_hit { "hit" } else { "miss" },
                        resolved_types.join(","),
                        elapsed,
                        returned_count,
                        unfiltered_count
                    );
                }

                if is_filtered {
                    Some(CompletionResponse::CompletionList(CompletionList {
                        is_incomplete: false,
                        items,
                        apply_kind: None,
                        item_defaults: None,
                    }))
                } else {
                    Some(CompletionResponse::CompletionItemList(items))
                }
            }
            _ => None,
        }
    }

    fn member_completion_cache_key(
        uri: &str,
        target: &CompletionTarget,
        is_write: bool,
        scope: &CallingScope<'_>,
        resolved_types: &[String],
    ) -> String {
        format!(
            "{}\n{:?}\n{}\n{}\n{}\n{}",
            uri,
            target.access_kind,
            is_write,
            target.subject,
            scope
                .classes()
                .iter()
                .map(|c| c.fqn().to_string())
                .collect::<Vec<_>>()
                .join(","),
            resolved_types.join(",")
        )
    }

    fn member_completion_prefix(content: &str, position: Position) -> String {
        let cursor_offset = position_to_offset(content, position) as usize;
        let bytes = content.as_bytes();
        let start = crate::text_scan::scan_ident_backward(bytes, cursor_offset);

        let has_member_operator = (start >= 2
            && ((bytes[start - 2] == b'-' && bytes[start - 1] == b'>')
                || (bytes[start - 2] == b':' && bytes[start - 1] == b':')))
            || (start >= 3
                && bytes[start - 3] == b'?'
                && bytes[start - 2] == b'-'
                && bytes[start - 1] == b'>');
        if !has_member_operator {
            return String::new();
        }

        content[start..cursor_offset.min(content.len())].to_string()
    }

    /// Whether the word at `position` follows `::$`, as in `Book::$co`.
    fn after_static_dollar(content: &str, position: Position) -> bool {
        let cursor = position_to_offset(content, position) as usize;
        let start = crate::text_scan::scan_ident_backward(content.as_bytes(), cursor);
        content[..start].ends_with("::$")
    }

    fn filter_member_completion_items(
        items: &[CompletionItem],
        prefix: &str,
    ) -> Vec<CompletionItem> {
        if prefix.is_empty() {
            return items.to_vec();
        }

        let prefix_lower = prefix.to_ascii_lowercase();
        let started = std::time::Instant::now();
        let filtered: Vec<CompletionItem> = items
            .iter()
            .filter(|item| item.label.to_ascii_lowercase().starts_with(&prefix_lower))
            .cloned()
            .collect();
        let elapsed = started.elapsed();
        if elapsed >= std::time::Duration::from_micros(500) {
            tracing::debug!(
                target: "performance",
                "PHPantom: filter_member_completion_items (prefix: {}) took {:?}",
                prefix,
                elapsed
            );
        }
        filtered
    }

    /// Suggest parent/interface members to override when typing a member
    /// name in a class body (methods after `function`, constants after
    /// `const`, properties after `$`).
    pub(super) fn try_method_override_completion(
        &self,
        content: &str,
        position: Position,
        ctx: &FileContext,
    ) -> Option<Vec<CompletionItem>> {
        use crate::completion::context::override_completion::{
            OverrideCompletionOpts, build_constant_override_completions,
            build_magic_method_completions, build_override_completions,
            build_property_override_completions, collect_inherited_methods,
            collect_overridable_constants, collect_overridable_methods,
            collect_overridable_properties, declared_modifiers, enclosing_class_at_position,
            extract_method_name_partial, indent_for_position, is_after_const_keyword,
            is_after_function_keyword, is_directly_in_class_body,
            is_property_declaration_name_position, line_start_position,
        };

        let class = enclosing_class_at_position(&ctx.classes, content, position)?;
        if !matches!(
            class.kind,
            crate::types::ClassLikeKind::Class | crate::types::ClassLikeKind::Trait
        ) {
            return None;
        }
        // A function, constant or static variable declared inside a method
        // body is not a member.
        let cursor_offset = position_to_offset(content, position) as usize;
        if !is_directly_in_class_body(content, class.start_offset as usize, cursor_offset) {
            return None;
        }

        let (partial, range) = extract_method_name_partial(content, position)?;
        let php_version = self.php_version();
        let indent = indent_for_position(content, position, class);
        let opts = OverrideCompletionOpts {
            use_map: &ctx.use_map,
            file_namespace: &ctx.namespace,
            indent: &indent,
            replace_range: range,
            php_version,
            line_start: line_start_position(content, position),
            include_declaration: false,
        };

        if is_after_function_keyword(content, position) {
            let class_loader = self.resolved_class_loader(ctx);
            let modifiers = declared_modifiers(content, position);
            let mut items = Vec::new();
            if partial.starts_with('_') {
                items = build_magic_method_completions(
                    class,
                    &partial,
                    &collect_inherited_methods(class, &partial, &class_loader),
                    modifiers,
                    &opts,
                );
            }
            let methods = collect_overridable_methods(class, &partial, &class_loader);
            items.extend(build_override_completions(&methods, modifiers, &opts));
            return if items.is_empty() { None } else { Some(items) };
        }

        if class.parent_class.is_none()
            && class.interfaces.is_empty()
            && class.used_traits.is_empty()
        {
            return None;
        }

        let class_loader = self.resolved_class_loader(ctx);

        if is_after_const_keyword(content, position) {
            let constants =
                collect_overridable_constants(class, &partial, php_version, &class_loader);
            if constants.is_empty() {
                return None;
            }
            let items = build_constant_override_completions(&constants, &opts);
            return if items.is_empty() { None } else { Some(items) };
        }

        if is_property_declaration_name_position(content, position) {
            let props = collect_overridable_properties(class, &partial, &class_loader);
            if props.is_empty() {
                return None;
            }
            let items = build_property_override_completions(&props, &opts);
            return if items.is_empty() { None } else { Some(items) };
        }

        None
    }

    /// Suggest overridable parent/interface/trait members with their full
    /// declarations when the cursor is at the class-body root (a new
    /// member position where no modifier has been typed yet).
    ///
    /// Returns `None` when the cursor is not at a class-body member start,
    /// so the caller falls through to other strategies.  Returns
    /// `Some(items)` when it is — possibly with only keyword items —
    /// so the caller short-circuits and class/function/constant
    /// completions (which are invalid at this position) never appear.
    pub(super) fn try_class_root_member_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        ctx: &FileContext,
    ) -> Option<Vec<CompletionItem>> {
        use crate::completion::context::override_completion::{
            DeclaredModifiers, OverrideCompletionOpts, build_constant_override_completions,
            build_magic_method_completions, build_override_completions,
            build_property_override_completions, class_body_partial_starts_with_dollar,
            collect_inherited_methods, collect_overridable_constants, collect_overridable_methods,
            collect_overridable_properties, extract_method_name_partial, indent_for_position,
            is_class_body_member_start, line_start_position,
        };
        use crate::types::ClassLikeKind;

        let cursor_offset = position_to_offset(content, position);
        let class = find_class_at_offset(&ctx.classes, cursor_offset)?;
        // `find_class_at_offset` also matches the header and any leading
        // attributes; only the body counts.  A synthetic class has no
        // recorded braces.
        if class.start_offset == 0 || cursor_offset <= class.start_offset {
            return None;
        }
        // A statement start inside a method body (`foo(); ba|`) sits at a
        // brace depth of its own, but so does an anonymous class declared
        // inside that method.  The cursor is at a class-body root when the
        // innermost function-like scope around it opens *before* the class
        // body does — i.e. the body is not nested in the function.
        {
            let map = self.symbol_map_for(uri)?;
            if map.find_enclosing_scope(cursor_offset) >= class.start_offset {
                return None;
            }
        }
        if !is_class_body_member_start(content, class.start_offset as usize, cursor_offset as usize)
        {
            return None;
        }
        let dollar_prefixed =
            class_body_partial_starts_with_dollar(content, cursor_offset as usize);

        let (partial, mut range) = extract_method_name_partial(content, position)?;
        // A `$` prefix (`$on|`) means a property override; the inserted
        // declaration carries its own `$`, so the range must replace it.
        if dollar_prefixed {
            range.start.character = range.start.character.saturating_sub(1);
        }

        // Keywords that open a member declaration (`public`, `function`,
        // `const`, …) are the other valid tokens at this position.
        let mut items = if dollar_prefixed {
            Vec::new()
        } else {
            let keyword_ctx = {
                let map = self.symbol_map_for(uri);
                crate::completion::keyword_completion::build_keyword_context(
                    content,
                    position,
                    cursor_offset,
                    map.as_deref(),
                    &ctx.classes,
                )
            };
            crate::completion::keyword_completion::build_keyword_completions(
                &partial,
                crate::completion::class_completion::ClassNameContext::Any,
                keyword_ctx,
            )
        };

        // Interfaces redeclaring inherited members is unusual — offer
        // keywords only there.
        if matches!(class.kind, ClassLikeKind::Interface) {
            return Some(items);
        }

        let class_loader = self.resolved_class_loader(ctx);

        let indent = indent_for_position(content, position, class);
        let php_version = self.php_version();
        let opts = OverrideCompletionOpts {
            use_map: &ctx.use_map,
            file_namespace: &ctx.namespace,
            indent: &indent,
            replace_range: range,
            php_version,
            line_start: line_start_position(content, position),
            include_declaration: true,
        };

        if partial.starts_with('_')
            && !dollar_prefixed
            && matches!(class.kind, ClassLikeKind::Class | ClassLikeKind::Trait)
        {
            items.extend(build_magic_method_completions(
                class,
                &partial,
                &collect_inherited_methods(class, &partial, &class_loader),
                DeclaredModifiers::default(),
                &opts,
            ));
        }
        if class.parent_class.is_none()
            && class.interfaces.is_empty()
            && class.used_traits.is_empty()
        {
            return Some(items);
        }

        if !dollar_prefixed {
            let methods = collect_overridable_methods(class, &partial, &class_loader);
            items.extend(build_override_completions(
                &methods,
                DeclaredModifiers::default(),
                &opts,
            ));
        }

        // Enums cannot have properties, not even via traits.
        if !matches!(class.kind, ClassLikeKind::Enum) {
            let props = collect_overridable_properties(class, &partial, &class_loader);
            let mut prop_items = build_property_override_completions(&props, &opts);
            // The replace range covers the typed `$`, so the filter text
            // must include it for the client-side match to succeed.
            if dollar_prefixed {
                for item in &mut prop_items {
                    if let Some(ft) = &item.filter_text {
                        item.filter_text = Some(format!("${ft}"));
                    }
                }
            }
            items.extend(prop_items);
        }

        if !dollar_prefixed {
            let constants =
                collect_overridable_constants(class, &partial, php_version, &class_loader);
            items.extend(build_constant_override_completions(&constants, &opts));
        }

        Some(items)
    }

    /// Extract a [`CompletionTarget`] from the symbol map's precomputed
    /// `MemberAccess` data.
    ///
    /// Returns `None` when the symbol map has no `MemberAccess` at or
    /// just before the cursor (e.g. the AST is broken at the cursor
    /// position).  The caller should fall back to text-based extraction.
    fn extract_completion_target_from_symbol_map(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionTarget> {
        let map = self.symbol_map_for(uri)?;
        // The map's offsets describe the text it was extracted from; a
        // buffer edited since then is a different file as far as they are
        // concerned, and the caller's text-based extraction is the right
        // answer for it.
        let source = map.source(content)?;
        let cursor_offset = position_to_offset(content, position);

        // The cursor may be at the end of a partially-typed member name
        // (e.g. `$obj->get|`), so the MemberAccess span may end before
        // the cursor.  Walk backward through identifier characters from
        // the cursor to find where the member name starts, then look up
        // the span that starts at or contains the access operator.
        let bytes = content.as_bytes();
        let search_offset = crate::text_scan::scan_ident_backward(bytes, cursor_offset as usize);

        // Check for `->` or `?->` before the member name start
        let has_arrow = search_offset >= 2
            && bytes[search_offset - 2] == b'-'
            && bytes[search_offset - 1] == b'>';
        let has_nullsafe_arrow = search_offset >= 3
            && bytes[search_offset - 3] == b'?'
            && bytes[search_offset - 2] == b'-'
            && bytes[search_offset - 1] == b'>';
        let has_double_colon = search_offset >= 2
            && bytes[search_offset - 2] == b':'
            && bytes[search_offset - 1] == b':';

        if !has_arrow && !has_nullsafe_arrow && !has_double_colon {
            return None;
        }

        // Look up the operator position in the symbol map.  For `->` the
        // span covers the subject + operator + member, so the operator
        // byte is within the span.  We look up a byte inside the
        // operator to find the MemberAccess span.
        let operator_offset = if has_nullsafe_arrow {
            (search_offset - 3) as u32
        } else {
            (search_offset - 2) as u32
        };

        if let Some(span) = map.lookup(operator_offset)
            && let SymbolKind::MemberAccess {
                subject_text,
                is_static,
                ..
            } = &span.kind
        {
            return Some(CompletionTarget {
                access_kind: crate::AccessKind::of_member_access(*is_static),
                subject: subject_text.as_str(source).to_string(),
            });
        }

        None
    }
}
