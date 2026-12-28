//! Array callable method completion.
//!
//! Detects when the cursor is inside the method-name string of a PHP
//! array callable — `[Class::class, '|']`, `[new Class(), '|']` or
//! `[$object, '|']` — and offers method name completions from the
//! resolved class.
//!
//! This fires before the `InStringLiteral` suppression in the completion
//! pipeline, alongside array shape and Eloquent string completions.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::inheritance::CallingScope;
use crate::text_position::position_to_offset;
use crate::type_engine::variable::closure_resolution::closure_scope_classes;
use crate::types::{AccessKind, ClassInfo, FileContext};

// ─── Context ────────────────────────────────────────────────────────────────

/// Context extracted when the cursor is inside the method-name string
/// of an array callable.
#[derive(Debug)]
pub(crate) struct ArrayCallableContext {
    /// The subject from the first array element.
    /// For `Class::class` and `new Class()` this is the class name (e.g.
    /// `"SortableController"`).
    /// For `$var` this is the variable (e.g. `"$this"`).
    pub subject: String,
    /// Whether the first element names its class (a `::class` constant or
    /// a `new` expression) rather than holding a value in a variable.
    pub is_static: bool,
    /// The partial method name the user has typed so far.
    pub prefix: String,
}

// ─── Detection ──────────────────────────────────────────────────────────────

/// Detect whether the cursor is inside the method-name string of an
/// array callable pattern.
///
/// Recognises patterns like:
///   - `[Controller::class, '|']`         — class constant, empty prefix
///   - `[Controller::class, 'ind|']`      — class constant, partial prefix
///   - `[$this, '|']`                     — variable, empty prefix
///   - `[$obj, 'han|']`                   — variable, partial prefix
///   - `[new Sorter(), 'c|']`             — instantiation, partial prefix
///
/// Also works without a closing quote (user is still typing):
///   - `[Controller::class, '|`
///
/// Returns `None` if the cursor is not in such a context.
pub(crate) fn detect_array_callable_context(
    content: &str,
    position: Position,
) -> Option<ArrayCallableContext> {
    let cursor_offset = position_to_offset(content, position) as usize;
    let bytes = content.as_bytes();

    if cursor_offset == 0 || cursor_offset > bytes.len() {
        return None;
    }

    // ── Step 1: Find the opening quote before the cursor ────────────
    let quote_pos = crate::text_scan::open_quote_before(content, cursor_offset)?;
    let string_content_start = quote_pos + 1;

    // The partial text typed so far (the method name prefix).
    let prefix = content[string_content_start..cursor_offset].to_string();

    // Verify the prefix looks like a valid identifier prefix (or is empty).
    if !prefix
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }

    // ── Step 2: Before the quote, expect comma ──────────────────────
    let before_quote = content[..quote_pos].trim_end();
    if !before_quote.ends_with(',') {
        return None;
    }
    let before_comma = before_quote[..before_quote.len() - 1].trim_end();

    // ── Step 3: Identify the first element ──────────────────────────
    // `Something::class`, `new Something()` or `$variable`.
    let (subject, is_static, before_first_elem) =
        if let Some(stripped) = strip_class_const_suffix(before_comma) {
            // Found `::class` — extract the class name before it.
            let trimmed = stripped.trim_end();
            let class_name = extract_class_name_backwards(trimmed)?;
            let before_class = trimmed[..trimmed.len() - class_name.len()].trim_end();
            (class_name, true, before_class)
        } else if let Some((class_name, before_new)) = instantiated_class_backwards(before_comma) {
            (class_name, true, before_new)
        } else {
            // Try matching a variable like `$this` or `$obj`.
            let var_name = extract_variable_backwards(before_comma)?;
            let before_var = before_comma[..before_comma.len() - var_name.len()].trim_end();
            (var_name, false, before_var)
        };

    // ── Step 4: Before the first element, expect `[` ────────────────
    if !before_first_elem.ends_with('[') {
        return None;
    }

    Some(ArrayCallableContext {
        subject,
        is_static,
        prefix,
    })
}

/// Strip a trailing `::class` (case-insensitive) from the text,
/// returning the portion before `::class`, or `None` if not present.
fn strip_class_const_suffix(text: &str) -> Option<&str> {
    let lower = text.to_ascii_lowercase();
    if lower.ends_with("::class") {
        Some(&text[..text.len() - 7]) // len("::class") == 7
    } else {
        None
    }
}

/// The class a `new Class(…)` or `new Class` expression at the end of
/// `text` instantiates, and the text before its `new`.
fn instantiated_class_backwards(text: &str) -> Option<(String, &str)> {
    let mut before_class = text.trim_end();
    if before_class.ends_with(')') {
        // Step back over the argument list to its opening parenthesis.
        let mut depth = 0usize;
        let open = before_class.char_indices().rev().find_map(|(at, c)| {
            match c {
                ')' => depth += 1,
                '(' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                _ => {}
            }
            None
        })?;
        before_class = before_class[..open].trim_end();
    }
    let class_name = extract_class_name_backwards(before_class)?;
    let before_name = before_class[..before_class.len() - class_name.len()].trim_end();
    let keyword_at = before_name.len().checked_sub(3)?;
    if !before_name
        .get(keyword_at..)
        .is_some_and(|keyword| keyword.eq_ignore_ascii_case("new"))
    {
        return None;
    }
    let before_new = &before_name[..keyword_at];
    // `new` is a keyword of its own, not the end of a longer word.
    if before_new
        .bytes()
        .last()
        .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
    {
        return None;
    }
    Some((class_name, before_new.trim_end()))
}

/// Extract a class name (possibly namespaced) scanning backwards from
/// the end of `text`.
fn extract_class_name_backwards(text: &str) -> Option<String> {
    let trimmed = text.trim_end();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    let mut end = bytes.len();
    while end > 0
        && (bytes[end - 1].is_ascii_alphanumeric()
            || bytes[end - 1] == b'_'
            || bytes[end - 1] == b'\\')
    {
        end -= 1;
    }

    let name = &trimmed[end..];
    if name.is_empty() {
        return None;
    }
    Some(name.to_string())
}

/// Extract a variable name scanning backwards from the end of `text`.
fn extract_variable_backwards(text: &str) -> Option<String> {
    let trimmed = text.trim_end();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    let mut end = bytes.len();
    // Collect identifier chars.
    while end > 0 && (bytes[end - 1].is_ascii_alphanumeric() || bytes[end - 1] == b'_') {
        end -= 1;
    }
    // Must have `$` prefix.
    if end == 0 || bytes[end - 1] != b'$' {
        return None;
    }
    end -= 1; // include $

    let var = &trimmed[end..];
    if var.len() < 2 {
        return None;
    }
    Some(var.to_string())
}

// ─── Completion ─────────────────────────────────────────────────────────────

impl Backend {
    /// Try array callable method completion.
    ///
    /// When the cursor is inside the method-name string of
    /// `[Class::class, '|']` or `[$obj, '|']`, resolve the class and
    /// offer its methods as completion items.
    pub(crate) fn try_array_callable_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let ac_ctx = detect_array_callable_context(content, position)?;
        let cursor_offset = position_to_offset(content, position);
        let loaders = self.file_loaders(ctx);
        let load = loaders.resolved_class_loader();

        let class_info = if ac_ctx.is_static {
            // `Class::class` — resolve the class name to FQN and load.
            load(Fqn::new(&resolve_class_name_to_fqn(
                self,
                &ac_ctx.subject,
                ctx,
            )))?
        } else if ac_ctx.subject == "$this" {
            let rctx = loaders.resolution_ctx_at(content, cursor_offset);
            crate::type_engine::resolver::resolve_target_classes("$this", AccessKind::Arrow, &rctx)
                .into_iter()
                .find_map(|rt| rt.class_info)?
        } else {
            // Any other variable: the first class its type names.
            loaders
                .resolution_ctx_at(content, cursor_offset)
                .resolve_variable_at_cursor(&ac_ctx.subject)
                .iter()
                .find_map(|rt| load(Fqn::new(rt.type_string.base_name()?)))?
        };

        self.string_method_name_completions(
            uri,
            content,
            ctx,
            cursor_offset,
            &[class_info],
            &ac_ctx.prefix,
        )
    }

    /// The methods of `classes` offered for a method name being typed
    /// inside a string literal (an array callable's, a route action's, a
    /// mock expectation's),
    /// filtered by the `prefix` already typed.
    ///
    /// Reuses the standard member-completion builder so that items have
    /// the same rich formatting (label details, return type, deprecation
    /// tags, `data` for lazy documentation resolve) as regular `->` / `::`
    /// member completions.  The name goes into a string literal rather
    /// than code, so the snippet insert text (e.g.
    /// `sort(${1:\$request})$0`) is replaced by the plain method name.
    ///
    /// `AccessKind::Arrow` is the right access kind: PHP invokes a callable
    /// on an instance regardless of the subject syntax. Once
    /// instance-access completion surfaces static methods too, they will
    /// flow through here automatically. Until then this offers the instance
    /// methods, which covers the common case (controller actions,
    /// `$this`/`$obj` handlers).
    pub(crate) fn string_method_name_completions(
        &self,
        uri: &str,
        content: &str,
        ctx: &FileContext,
        cursor_offset: u32,
        classes: &[Arc<ClassInfo>],
        prefix: &str,
    ) -> Option<CompletionResponse> {
        let items =
            self.string_method_items(uri, content, ctx, cursor_offset, classes, AccessKind::Arrow);
        string_method_response(items, prefix)
    }

    /// The static methods of `class` offered for the method a
    /// `'Class::method'` callable string names, which PHP calls statically.
    pub(crate) fn string_static_method_name_completions(
        &self,
        uri: &str,
        content: &str,
        ctx: &FileContext,
        cursor_offset: u32,
        class: Arc<ClassInfo>,
        prefix: &str,
    ) -> Option<CompletionResponse> {
        let items = self.string_method_items(
            uri,
            content,
            ctx,
            cursor_offset,
            &[class],
            AccessKind::DoubleColon,
        );
        string_method_response(items, prefix)
    }

    /// The members of `classes` that code at the cursor reaches through
    /// `access`.
    fn string_method_items(
        &self,
        uri: &str,
        content: &str,
        ctx: &FileContext,
        cursor_offset: u32,
        classes: &[Arc<ClassInfo>],
        access: AccessKind,
    ) -> Vec<CompletionItem> {
        let loaders = self.file_loaders(ctx);
        let find_bound =
            || closure_scope_classes(&loaders.resolution_ctx_at(content, cursor_offset));
        super::builder::build_union_completion_items(
            classes,
            access,
            false,
            &CallingScope::new(loaders.enclosing_class(cursor_offset), &find_bound),
            loaders.resolved_class_loader(),
            &self.resolved_class_cache,
            uri,
        )
    }
}

/// The methods among `items` that start with `prefix`, offered as the bare
/// name a callable string spells.
fn string_method_response(
    mut items: Vec<CompletionItem>,
    prefix: &str,
) -> Option<CompletionResponse> {
    // Only methods: a callable names nothing else.
    items.retain(|item| item.kind == Some(CompletionItemKind::Method));
    if !prefix.is_empty() {
        let prefix_lower = prefix.to_lowercase();
        items.retain(|item| {
            item.filter_text
                .as_ref()
                .unwrap_or(&item.label)
                .to_lowercase()
                .starts_with(&prefix_lower)
        });
    }
    for item in &mut items {
        if let Some(ref filter) = item.filter_text {
            item.insert_text = Some(filter.clone());
        }
        item.insert_text_format = None;
    }

    (!items.is_empty()).then_some(CompletionResponse::CompletionItemList(items))
}

/// Resolve a class name written in the file (`Foo` in `[Foo::class, '…']`)
/// to its FQN by PHP's rule for names in code: the file's imports, else its
/// namespace.
pub(crate) fn resolve_class_name_to_fqn(
    backend: &Backend,
    name: &str,
    ctx: &FileContext,
) -> String {
    crate::names::resolve_code_class_name(
        name,
        ctx.namespace.as_deref(),
        Some(&ctx.use_map),
        &ctx.classes,
        &backend.class_loader(ctx),
    )
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use tower_lsp_server::gen_lsp_types::Position;

    #[test]
    fn detects_class_const_callable() {
        let content = "<?php\n[SortableController::class, 'sort'];\n";
        // Cursor inside 'sort' — after the 's'.
        let line = 1;
        let col = content.lines().nth(1).unwrap().find("sort']").unwrap() as u32 + 1;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        let ctx = ctx.expect("should detect array callable context");
        assert_eq!(ctx.subject, "SortableController");
        assert!(ctx.is_static);
        assert_eq!(ctx.prefix, "s");
    }

    #[test]
    fn detects_variable_callable() {
        let content = "<?php\n[$this, 'handle'];\n";
        let line = 1;
        let col = content.lines().nth(1).unwrap().find("handle']").unwrap() as u32;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        let ctx = ctx.expect("should detect array callable context");
        assert_eq!(ctx.subject, "$this");
        assert!(!ctx.is_static);
        assert_eq!(ctx.prefix, "");
    }

    #[test]
    fn detects_empty_string() {
        let content = "<?php\n[Foo::class, ''];\n";
        let line = 1;
        let col = content.lines().nth(1).unwrap().find("']").unwrap() as u32;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        let ctx = ctx.expect("should detect array callable context");
        assert_eq!(ctx.subject, "Foo");
        assert!(ctx.is_static);
        assert_eq!(ctx.prefix, "");
    }

    #[test]
    fn rejects_plain_string_array() {
        let content = "<?php\n['foo', 'bar'];\n";
        let line = 1;
        let col = content.lines().nth(1).unwrap().find("bar']").unwrap() as u32;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        assert!(ctx.is_none(), "plain string array should not match");
    }

    #[test]
    fn detects_namespaced_class() {
        let content = "<?php\n[App\\Http\\Controllers\\IndexController::class, 'index'];\n";
        let line = 1;
        let col = content.lines().nth(1).unwrap().find("index']").unwrap() as u32;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        let ctx = ctx.expect("should detect namespaced class");
        assert_eq!(ctx.subject, "App\\Http\\Controllers\\IndexController");
        assert!(ctx.is_static);
        assert_eq!(ctx.prefix, "");
    }

    #[test]
    fn detects_instantiation() {
        for content in [
            "<?php\n[new Sorter(), 'c'];\n",
            "<?php\n[new Sorter($a, f($b)), 'c'];\n",
            "<?php\n[new \\App\\Sorter, 'c'];\n",
        ] {
            let line = content.lines().nth(1).unwrap();
            let col = line.find("c']").unwrap() as u32 + 1;
            let ctx = detect_array_callable_context(content, Position::new(1, col));
            let ctx = ctx.expect("should detect instantiation");
            assert!(ctx.subject.ends_with("Sorter"), "{content}");
            assert!(ctx.is_static);
            assert_eq!(ctx.prefix, "c");
        }
    }

    #[test]
    fn rejects_a_call_that_is_not_an_instantiation() {
        let content = "<?php\n[renew(), 'c'];\n";
        let col = content.lines().nth(1).unwrap().find("c']").unwrap() as u32;
        assert!(detect_array_callable_context(content, Position::new(1, col)).is_none());
    }

    #[test]
    fn detects_with_whitespace() {
        let content = "<?php\n[  Foo::class ,  'bar'  ];\n";
        let line = 1;
        let col = content.lines().nth(1).unwrap().find("bar'").unwrap() as u32;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        let ctx = ctx.expect("should handle whitespace");
        assert_eq!(ctx.subject, "Foo");
        assert!(ctx.is_static);
        assert_eq!(ctx.prefix, "");
    }

    #[test]
    fn rejects_non_identifier_content() {
        let content = "<?php\n[$this, 'not a method'];\n";
        let line = 1;
        // Place cursor after the space so the prefix includes it: "not "
        let col = content.lines().nth(1).unwrap().find("not a").unwrap() as u32 + 4;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        assert!(ctx.is_none(), "non-identifier string should not match");
    }

    #[test]
    fn detects_unclosed_string() {
        // User is still typing — no closing quote yet.
        let content = "<?php\n[Foo::class, 'ge";
        let line = 1;
        let col = content.lines().nth(1).unwrap().len() as u32;
        let ctx = detect_array_callable_context(content, Position::new(line, col));
        let ctx = ctx.expect("should detect unclosed string");
        assert_eq!(ctx.subject, "Foo");
        assert!(ctx.is_static);
        assert_eq!(ctx.prefix, "ge");
    }
}
