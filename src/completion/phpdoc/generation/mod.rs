//! PHPDoc block generation on `/**`.
//!
//! Two entry points:
//!
//! 1. **Completion** (`try_generate_docblock`) — fires when `/` is a
//!    trigger character and the cursor is right after `/**`.  Returns a
//!    snippet-format `CompletionItem` with tab stops.  Works in editors
//!    that do *not* auto-close `/**`.
//!
//! 2. **On-type formatting** (`try_generate_docblock_on_enter`) — fires
//!    on Enter (`\n`) via `textDocument/onTypeFormatting`.  Detects a
//!    freshly auto-generated empty `/** … */` block (the kind VS Code
//!    and Zed produce when you type `/**`), replaces it with a filled
//!    docblock, and positions the cursor on the summary line.  Works in
//!    editors that *do* auto-close `/**`.
//!
//! Both paths share the same declaration analysis (`parse_decl`) and
//! snippet/text building helpers (`build`) defined in the sibling
//! modules below. `trigger` detects the `/**` trigger position and the
//! declaration text that follows it.
//!
//! **Design choices:**
//!
//! - A docblock is always generated (at minimum a summary skeleton).
//! - `@param` / `@return` tags are only emitted when the native type
//!   hint cannot fully express the type: missing type, bare `array`,
//!   `Closure` / `callable`, union containing any of those, or a
//!   class that has `@template` parameters.
//! - `Closure` and `callable` get a callable-signature placeholder
//!   wrapped in parentheses: `(Closure(): mixed)`, `(callable(): mixed)`.
//! - Union types containing `array`, `Closure`, or `callable` echo
//!   the raw type string so the user can refine the relevant part.
//! - `@throws` tags are always added for uncaught exception types.
//! - No special treatment for overrides — the same rules apply.
//! - Class-like declarations get `@extends` / `@implements` tags when
//!   the parent or interface has `@template` parameters.
//! - Properties and constants always get `@var Type`.
//! - Tags are ordered `@param`, `@throws`, `@return` with a blank
//!   `*` separator line between different groups (not within a group,
//!   and not before the first group).  No summary line is emitted
//!   when tags are present.
//! - When there are no tags, a summary-only skeleton is generated.
//! - Parameter names within the `@param` block are space-aligned.

use std::collections::HashMap;
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use super::context::DocblockContext;
use crate::class_lookup::{ResolvedClassLoader, SourceClassLoader};
use crate::completion::source::throws_analysis::{self, ThrowsContext};
use crate::completion::use_edit::{analyze_use_block, build_use_edit};
use crate::types::{ClassInfo, FunctionLoader};

mod build;
mod parse_decl;
mod trigger;

pub(crate) use build::{
    enrichment_plain, enrichment_plain_typed, enrichment_snippet, infer_inline_variable_type,
};

/// The classes of the file with the `/**` being typed at `position`
/// blanked out, or `None` when the cursor is not at an unclosed trigger.
///
/// An unclosed `/**` swallows the code after it into a comment, so the
/// file parses to none of the classes around the declaration being
/// documented.  Blanking keeps every byte offset where it was, so these
/// classes stand in for the file's own when the docblock is generated.
pub(crate) fn classes_around_open_trigger(
    backend: &crate::Backend,
    content: &str,
    position: Position,
) -> Option<Vec<Arc<ClassInfo>>> {
    trigger::detect_docblock_trigger(content, position)?;
    let offset =
        crate::completion::source::comment_position::position_to_byte_offset(content, position)
            .min(content.len());
    match throws_analysis::with_open_docblock_blanked(content, offset) {
        std::borrow::Cow::Owned(blanked) => Some(
            backend
                .parse_php_resolved(&blanked)
                .into_iter()
                .map(Arc::new)
                .collect(),
        ),
        std::borrow::Cow::Borrowed(_) => None,
    }
}

/// Detect whether the cursor is immediately after a `/**` trigger and,
/// if so, generate a full docblock completion item.
///
/// Returns `None` when the cursor is not at a `/**` trigger position or
/// when the declaration below cannot be identified.
#[allow(clippy::too_many_arguments)]
pub fn try_generate_docblock(
    content: &str,
    position: Position,
    use_map: &HashMap<String, String>,
    file_namespace: &Option<String>,
    local_classes: &[Arc<ClassInfo>],
    class_loader: &SourceClassLoader<'_>,
    resolved_class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
    function_loader: FunctionLoader<'_>,
    uri: &str,
) -> Option<CompletionResponse> {
    let (trigger_range, _) = trigger::detect_docblock_trigger(content, position)?;

    // Find the declaration below and classify it.
    let remaining = trigger::get_text_after_trigger(content, position);
    let decl_offset = trigger::declaration_offset(content, Position::new(position.line + 1, 0));
    let context = parse_decl::classify_declaration(&remaining);

    // Inside a function body (Inline / Unknown) we don't generate a
    // full docblock — the `@` tag completion is more appropriate there
    // because the user might want @var, @throws, @todo, etc.
    if matches!(context, DocblockContext::Inline | DocblockContext::Unknown) {
        return None;
    }

    let mut sym = parse_decl::parse_declaration_info(&remaining);

    // For untyped properties, try to fill in the type from the parsed
    // class data (e.g. constructor-inferred `$this->prop = new Foo()`).
    if matches!(context, DocblockContext::Property) && sym.type_hint.is_none() {
        parse_decl::enrich_property_type_from_class(&mut sym, content, position, local_classes);
    }

    let snippet = build::build_docblock(
        &context,
        &sym,
        &mut build::DocForm::snippet(),
        content,
        position,
        decl_offset,
        use_map,
        file_namespace,
        local_classes,
        class_loader,
        resolved_class_loader,
        backend,
        function_loader,
    );

    if snippet.is_empty() {
        return None;
    }

    // Collect additional text edits (e.g. use imports for @throws).
    let additional_edits = if matches!(context, DocblockContext::FunctionOrMethod) {
        let throws_ctx = ThrowsContext {
            class_loader,
            resolved_class_loader,
            function_loader,
            use_map,
            local_classes,
            backend,
        };
        build_throws_import_edits(content, position, &throws_ctx, file_namespace, uri)
    } else {
        Vec::new()
    };

    let item = CompletionItem {
        label: "/** PHPDoc Block */".to_string(),
        kind: Some(CompletionItemKind::Snippet),
        detail: Some("Generate PHPDoc block".to_string()),
        insert_text_format: Some(InsertTextFormat::Snippet),
        text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
            range: trigger_range,
            new_text: snippet,
        })),
        filter_text: Some("/**".to_string()),
        sort_text: Some("0".to_string()),
        additional_text_edits: if additional_edits.is_empty() {
            None
        } else {
            Some(additional_edits)
        },
        // Pre-select so the user can just press Enter.
        preselect: Some(true),
        ..CompletionItem::default()
    };

    Some(CompletionResponse::CompletionItemList(vec![item]))
}

/// Handle `textDocument/onTypeFormatting` after Enter inside a freshly
/// auto-generated `/** */` or `/**\n * \n */` block.
///
/// Most editors (VS Code, Zed, Neovim with auto-pairs) expand `/**`
/// into a closed block before the LSP sees anything.  The user then
/// presses Enter, and `onTypeFormatting` fires with `ch = "\n"`.
///
/// This function detects that pattern, finds the declaration below the
/// docblock, and returns `TextEdit`s that replace the empty block with
/// a filled one.  Returns `None` when the cursor is not inside a fresh
/// empty docblock.
#[allow(clippy::too_many_arguments)]
pub fn try_generate_docblock_on_enter(
    content: &str,
    position: Position,
    use_map: &HashMap<String, String>,
    file_namespace: &Option<String>,
    local_classes: &[Arc<ClassInfo>],
    class_loader: &SourceClassLoader<'_>,
    resolved_class_loader: &ResolvedClassLoader<'_>,
    backend: Option<&crate::Backend>,
    function_loader: FunctionLoader<'_>,
    uri: &str,
) -> Option<Vec<TextEdit>> {
    let (block_range, _block_indent, after_block) =
        trigger::detect_empty_docblock(content, position)?;

    // Use the declaration's indentation rather than the `/**` line's.
    // Some editors (e.g. Zed) place the auto-closed `/** */` at the
    // wrong indent level inside constructor parameter lists.  The
    // declaration line is always at the correct level.
    let indent = trigger::declaration_indent(&after_block);
    let decl_offset = trigger::declaration_offset(content, block_range.end);

    let context = parse_decl::classify_declaration(&after_block);

    // Inside a function body (Inline / Unknown) we don't generate a
    // full docblock — the `@` tag completion is more appropriate there.
    if matches!(context, DocblockContext::Inline | DocblockContext::Unknown) {
        return None;
    }

    let mut sym = parse_decl::parse_declaration_info(&after_block);

    // For untyped properties, try to fill in the type from the parsed
    // class data (e.g. constructor-inferred `$this->prop = new Foo()`).
    if matches!(context, DocblockContext::Property) && sym.type_hint.is_none() {
        parse_decl::enrich_property_type_from_class(&mut sym, content, position, local_classes);
    }

    // Build the docblock as plain text (no snippet tab stops).
    let plain = build::build_docblock(
        &context,
        &sym,
        &mut build::DocForm::Plain { indent: &indent },
        content,
        position,
        decl_offset,
        use_map,
        file_namespace,
        local_classes,
        class_loader,
        resolved_class_loader,
        backend,
        function_loader,
    );

    if plain.is_empty() {
        return None;
    }

    let mut edits = vec![TextEdit {
        range: block_range,
        new_text: plain,
    }];

    // Auto-import edits for @throws.
    if matches!(context, DocblockContext::FunctionOrMethod) {
        let throws_ctx = ThrowsContext {
            class_loader,
            resolved_class_loader,
            function_loader,
            use_map,
            local_classes,
            backend,
        };
        edits.extend(build_throws_import_edits(
            content,
            position,
            &throws_ctx,
            file_namespace,
            uri,
        ));
    }

    let eol = crate::text_position::line_ending(content);
    for edit in &mut edits {
        crate::text_position::match_line_ending(&mut edit.new_text, eol);
    }
    Some(edits)
}

// ─── Import Edits ───────────────────────────────────────────────────────────

/// Build additional text edits for auto-importing exception types
/// referenced in `@throws` tags.
fn build_throws_import_edits(
    content: &str,
    position: Position,
    throws_ctx: &ThrowsContext<'_>,
    file_namespace: &Option<String>,
    uri: &str,
) -> Vec<TextEdit> {
    let uncaught = throws_analysis::find_uncaught_throw_types_with_context(
        content,
        position,
        Some(throws_ctx),
    );
    if uncaught.is_empty() {
        return Vec::new();
    }

    let use_block = match throws_ctx.backend {
        Some(backend) => backend.use_block_at(uri, content, position),
        None => analyze_use_block(content),
    };
    let mut edits = Vec::new();

    for exc in &uncaught {
        // Exception types are already resolved to FQNs by
        // `find_uncaught_throw_types_with_context` — do not re-resolve.
        let fqn = exc.to_string();
        if !throws_analysis::has_use_import(content, &fqn)
            && let Some(edit) = build_use_edit(&fqn, &use_block, file_namespace)
        {
            edits.extend(edit);
        }
    }

    edits
}
