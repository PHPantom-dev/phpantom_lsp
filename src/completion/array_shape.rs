//! Array shape key completion.
//!
//! This module detects when the cursor is inside an array access expression
//! with a string key (e.g. `$config['` or `getConfig()['`) and offers
//! completion items for the known keys of the array shape type.
//!
//! It also provides helpers for resolving the raw type of the accessed
//! variable or expression so that array shape entries can be extracted.
//!
//! # Supported annotation sources
//!
//! - `/** @var array{name: string, age: int} $var */` — inline `@var`
//! - `@param array{name: string, age: int} $param` — method/function parameter
//! - `@return array{name: string}` — return type of a function/method call
//!   assigned to the variable, or indexed directly
//! - Property type annotations (`@var` on class properties)
//! - `$_SERVER` superglobal — hardcoded key completions for all 40 well-known keys
//!
//! # Auto-close handling
//!
//! Completion items use `text_edit` with a range that covers any trailing
//! auto-inserted characters (closing quote + `]`) placed by the IDE.
//! This prevents duplicates like `$config['host']]` or `$config['host']']`.
//!
//! # Nested array shapes
//!
//! Chained array accesses like `$response['meta']['` are supported.
//! The detector collects prefix keys (`["meta"]`) and the resolver walks
//! through each level of the shape to offer keys from the inner type.

use std::borrow::Cow;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::Node;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::{ResolvedClassLoader, find_class_at_offset};
use crate::parser::{innermost_node_at, with_parsed_program};
use crate::php_type::PhpType;
use crate::text_position::{position_to_byte_offset, position_to_offset, utf16_col_to_char_index};
use crate::type_engine::resolver::{FileCtx, Loaders};
use crate::type_engine::variable::iterable_elements::resolve_expression_type;
use crate::type_engine::variable::resolution::VarQuery;
use crate::types::{ClassInfo, FileContext, ResolvedType};

/// Well-known keys for the `$_SERVER` superglobal.
///
/// Each entry is `(key, detail)` where `detail` is a short description
/// shown next to the completion item.
const SERVER_KEYS: &[(&str, &str)] = &[
    ("PHP_SELF", "string — Current script filename"),
    ("argv", "array — Arguments passed to the script"),
    ("argc", "int — Number of arguments passed to the script"),
    ("GATEWAY_INTERFACE", "string — CGI specification revision"),
    ("SERVER_ADDR", "string — Server IP address"),
    ("SERVER_NAME", "string — Server hostname"),
    ("SERVER_SOFTWARE", "string — Server identification string"),
    (
        "SERVER_PROTOCOL",
        "string — Name and revision of the protocol",
    ),
    ("REQUEST_METHOD", "string — Request method (GET, POST, …)"),
    ("REQUEST_TIME", "int — Timestamp of the request start"),
    ("REQUEST_TIME_FLOAT", "float — Timestamp with microseconds"),
    ("QUERY_STRING", "string — The query string"),
    ("DOCUMENT_ROOT", "string — Document root directory"),
    ("HTTP_ACCEPT", "string — Accept header contents"),
    ("HTTP_ACCEPT_CHARSET", "string — Accept-Charset header"),
    ("HTTP_ACCEPT_ENCODING", "string — Accept-Encoding header"),
    ("HTTP_ACCEPT_LANGUAGE", "string — Accept-Language header"),
    ("HTTP_CONNECTION", "string — Connection header"),
    ("HTTP_HOST", "string — Host header"),
    ("HTTP_REFERER", "string — Referring page URL"),
    ("HTTP_USER_AGENT", "string — User agent string"),
    ("HTTPS", "string — Set to 'on' if HTTPS is used"),
    ("REMOTE_ADDR", "string — Client IP address"),
    ("REMOTE_HOST", "string — Client hostname"),
    ("REMOTE_PORT", "string — Client port"),
    ("REMOTE_USER", "string — Authenticated user"),
    (
        "REDIRECT_REMOTE_USER",
        "string — Authenticated user (redirect)",
    ),
    ("SCRIPT_FILENAME", "string — Absolute path of the script"),
    ("SERVER_ADMIN", "string — SERVER_ADMIN directive value"),
    ("SERVER_PORT", "string — Server port"),
    ("SERVER_SIGNATURE", "string — Server signature string"),
    ("PATH_TRANSLATED", "string — Filesystem path of the script"),
    ("SCRIPT_NAME", "string — Current script path"),
    ("REQUEST_URI", "string — URI used to access the page"),
    ("PHP_AUTH_DIGEST", "string — Digest HTTP auth header"),
    ("PHP_AUTH_USER", "string — HTTP auth username"),
    ("PHP_AUTH_PW", "string — HTTP auth password"),
    ("AUTH_TYPE", "string — Authentication type"),
    ("PATH_INFO", "string — Client-provided path info"),
    ("ORIG_PATH_INFO", "string — Original PATH_INFO"),
];

/// What the array access under the cursor reads its key from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ArrayKeySubject {
    /// A variable, including the `$` prefix (e.g. `"$config"`).
    Variable(String),
    /// Any other expression, such as a call or a property. It is found in
    /// the AST as the expression that ends at the `[`, so nothing about it
    /// is recorded here.
    Expression,
}

/// The result of detecting an array key completion context.
///
/// Returned by [`detect_array_key_context`] when the cursor is positioned
/// inside an array access with a string key (or right after `[`).
#[derive(Debug, Clone)]
pub(crate) struct ArrayKeyContext {
    /// What is being indexed.
    pub subject: ArrayKeySubject,
    /// The partial key the user has typed so far (may be empty).
    /// Does **not** include the opening quote character.
    pub partial_key: String,
    /// The quote character used (`'` or `"`), or `None` if the user
    /// typed `[` without a quote yet.
    pub quote_char: Option<char>,
    /// The column (0-based) where the key text begins on the cursor line.
    /// This is right after the opening quote (if any) or right after `[`.
    pub key_start_col: u32,
    /// Keys from preceding chained array accesses, innermost first.
    ///
    /// For `$response['meta']['page'][`, this would be `["meta", "page"]`
    /// so the resolver can walk through nested array shapes.
    ///
    /// Always empty for [`ArrayKeySubject::Expression`], whose expression
    /// includes the preceding accesses.
    pub prefix_keys: Vec<String>,
}

impl ArrayKeyContext {
    /// The byte offset of the `[` that opens the access, given the
    /// position of the cursor inside it.
    fn bracket_offset(&self, content: &str, position: Position) -> usize {
        let key_start = position_to_byte_offset(
            content,
            Position {
                line: position.line,
                character: self.key_start_col,
            },
        );
        key_start - self.quote_char.map_or(0, char::len_utf8) - 1
    }
}

/// Detect whether the cursor is in an array key completion context.
///
/// Recognises patterns like:
///   - `$var['`                    — empty partial, single-quote
///   - `$var['na`                  — partial "na", single-quote
///   - `$var["`                    — empty partial, double-quote
///   - `$var["na`                  — partial "na", double-quote
///   - `$var[`                     — no quote yet
///   - `$var['key1']['key2'][`     — chained access (nested shapes)
///   - `$var['key1']['key2']['`    — chained access with quote
///   - `foo()['`, `$this->bar()['` — access on a call
///   - `$this->prop['`, `A::$b['`  — access on a property or constant
///   - `$rows[0]['`                — access on any other array element
///
/// Returns `None` if the cursor is not in such a context.
pub(crate) fn detect_array_key_context(
    content: &str,
    position: Position,
) -> Option<ArrayKeyContext> {
    let lines: Vec<&str> = content.lines().collect();
    let line_idx = position.line as usize;
    if line_idx >= lines.len() {
        return None;
    }

    let line = lines[line_idx];
    let chars: Vec<char> = line.chars().collect();
    let col = utf16_col_to_char_index(line, position.character);

    if col == 0 {
        return None;
    }

    // Walk backward from the cursor to find the pattern.
    let mut i = col;

    // 1. Collect partial key text (identifier characters the user has typed).
    let partial_end = i;
    while i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') {
        i -= 1;
    }
    let partial_start = i;

    // 2. Check for a quote character.
    let quote_char = if i > 0 && (chars[i - 1] == '\'' || chars[i - 1] == '"') {
        let q = chars[i - 1];
        i -= 1;
        Some(q)
    } else {
        None
    };

    // 3. Must have `[` immediately before the quote (or the partial if no quote).
    if i == 0 || chars[i - 1] != '[' {
        return None;
    }
    i -= 1; // skip `[`
    let access_pos = i;

    let key_start_col: u32 = chars[..partial_start]
        .iter()
        .map(|c| c.len_utf16() as u32)
        .sum();

    // 4. Try to collect chained `['key']` access segments before the
    //    current `[`.  Walk backward through zero or more `]['key']`
    //    or `]["key"]` patterns, collecting the keys.
    let mut prefix_keys: Vec<String> = Vec::new();
    loop {
        // We're now right before the `[` we just consumed.
        // Check if there is a preceding `]` — that would indicate a
        // chained access like `$var['k1']['k2'][`.
        if i == 0 || chars[i - 1] != ']' {
            break;
        }
        // Try to parse the preceding `['key']` segment.
        let saved_i = i;
        i -= 1; // skip `]`

        // Expect a closing quote.
        if i == 0 || (chars[i - 1] != '\'' && chars[i - 1] != '"') {
            i = saved_i;
            break;
        }
        let prev_quote = chars[i - 1];
        i -= 1; // skip closing quote

        // Collect the key text (walk backward to the matching opening quote).
        let key_end = i;
        while i > 0 && chars[i - 1] != prev_quote {
            i -= 1;
        }
        if i == 0 {
            i = saved_i;
            break;
        }
        let key_text: String = chars[i..key_end].iter().collect();
        i -= 1; // skip opening quote

        // Expect `[` before the opening quote.
        if i == 0 || chars[i - 1] != '[' {
            i = saved_i;
            break;
        }
        i -= 1; // skip `[`

        prefix_keys.push(key_text);
    }

    // Reverse so prefix_keys[0] is the outermost key.
    prefix_keys.reverse();

    let partial_key: String = chars[partial_start..partial_end].iter().collect();

    // 5. Extract the variable name before the first `[`, or fall back to
    //    the whole expression before the access being typed.
    let (subject, prefix_keys) = match variable_before(&chars, i) {
        Some(name) => (ArrayKeySubject::Variable(name), prefix_keys),
        None if may_end_indexable_expression(&chars, access_pos) => {
            (ArrayKeySubject::Expression, Vec::new())
        }
        None => return None,
    };

    Some(ArrayKeyContext {
        subject,
        partial_key,
        quote_char,
        key_start_col,
        prefix_keys,
    })
}

/// The start of the identifier that ends at `end`.
fn identifier_start(chars: &[char], end: usize) -> usize {
    let mut i = end;
    while i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') {
        i -= 1;
    }
    i
}

/// The variable (with its `$`) whose name ends at `end`, unless it is the
/// name of a static property (`Foo::$bar`).
fn variable_before(chars: &[char], end: usize) -> Option<String> {
    let name_start = identifier_start(chars, end);
    if name_start == end || name_start == 0 || chars[name_start - 1] != '$' {
        return None;
    }
    let sigil = name_start - 1;
    if chars[..sigil].ends_with(&[':', ':']) {
        return None;
    }
    Some(chars[sigil..end].iter().collect())
}

/// Whether the text before `end` can be the end of an expression other
/// than a plain variable that a `[` would index: a call or parenthesised
/// expression, an array access, or a member.
///
/// Keeps the parse an expression subject needs from running at every `[`
/// that opens an array literal (`return [`, `= [`) or an attribute.
fn may_end_indexable_expression(chars: &[char], end: usize) -> bool {
    if matches!(chars[..end].last(), Some(')' | ']')) {
        return true;
    }
    let name_start = identifier_start(chars, end);
    if name_start == end {
        return false;
    }
    let before = &chars[..name_start];
    before.ends_with(&['-', '>'])
        || before.ends_with(&[':', ':'])
        || before.ends_with(&[':', ':', '$'])
}

impl Backend {
    /// Build completion items for array shape keys.
    ///
    /// Given an `ArrayKeyContext`, resolves the type of what is indexed
    /// and, if it is an array shape, returns completion items for each key.
    ///
    /// Uses `text_edit` with a range that covers any auto-inserted trailing
    /// characters (closing quote + `]`) so that accepting a completion does
    /// not produce duplicate brackets.
    pub(crate) fn build_array_key_completions(
        &self,
        ctx: &ArrayKeyContext,
        content: &str,
        position: Position,
        file_ctx: &FileContext,
    ) -> Vec<CompletionItem> {
        let resolved = match &ctx.subject {
            // ── $_SERVER superglobal — hardcoded keys ────────────────
            ArrayKeySubject::Variable(name) if name == "$_SERVER" && ctx.prefix_keys.is_empty() => {
                return self.build_server_key_completions(ctx, content, position);
            }
            ArrayKeySubject::Variable(name) => {
                self.resolve_variable_subject(name, content, position, file_ctx)
            }
            ArrayKeySubject::Expression => {
                self.resolve_expression_subject(ctx, content, position, file_ctx)
            }
        };
        let Some((raw_type, effective_classes)) = resolved else {
            return vec![];
        };
        let effective_classes = effective_classes.as_ref();

        // `effective_classes` may be the patched classes when the original
        // parse failed due to syntax errors.  The shape's names are
        // resolved, so is the alias source a lookup reaches.
        let class_loader = self.resolved_class_loader_with(effective_classes);

        // If there are prefix keys (chained access), resolve through each
        // level of the shape to get the inner type. Each hop may itself be
        // a named alias (e.g. `Bar` -> `['baz']` -> alias `Baz` -> `['qux']`
        // -> alias `Qux`), so expand aliases at every level, not just the
        // final one.
        let effective_type = self.resolve_through_prefix_keys(
            &raw_type,
            &ctx.prefix_keys,
            effective_classes,
            &class_loader,
        );
        let effective_type = match effective_type {
            Some(t) => t,
            None => return vec![],
        };

        // Expand type aliases before parsing as an array shape.
        // The raw type might be an alias name like `UserData` that
        // resolves to `array{name: string, email: string}`.
        let parsed = crate::type_engine::type_ops::aliases::resolve_type_alias_typed(
            &effective_type,
            "",
            effective_classes,
            &class_loader,
        )
        .unwrap_or(effective_type);
        let entries = match parsed.known_shape_entries() {
            Some(e) => e,
            None => return vec![],
        };

        // Compute the text edit range that covers the partial key and any
        // trailing auto-inserted characters after the cursor.
        let (range, _) = self.compute_edit_range(ctx, content, position);

        // Build completion items, filtering by partial key.
        let quote = ctx.quote_char.unwrap_or('\'');
        let mut items = Vec::new();

        for (sort_idx, entry) in entries.iter().enumerate() {
            let key_name = match entry.key.as_deref() {
                Some(k) => k,
                None => continue, // skip positional entries without explicit keys
            };

            if !ctx.partial_key.is_empty()
                && !key_name
                    .to_lowercase()
                    .starts_with(&ctx.partial_key.to_lowercase())
            {
                continue;
            }

            let optional_marker = if entry.optional { "?" } else { "" };
            let detail = format!("{}{}: {}", key_name, optional_marker, entry.value_type);

            // The new_text always produces the complete `key']` or `'key']`
            // fragment. The text_edit range is set to cover any existing
            // partial key text *and* any trailing auto-closed chars, so
            // accepting the completion replaces everything cleanly.
            let new_text = if ctx.quote_char.is_some() {
                format!("{}{}]", key_name, quote)
            } else {
                format!("{}{}{}]", quote, key_name, quote)
            };

            items.push(CompletionItem {
                label: key_name.to_string(),
                kind: Some(CompletionItemKind::Field),
                detail: Some(detail),
                filter_text: Some(key_name.to_string()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text,
                })),
                sort_text: Some(format!("{:04}", sort_idx)),
                ..CompletionItem::default()
            });
        }

        items
    }

    /// Resolve the raw type of the variable being indexed, with the classes
    /// its type aliases are to be looked up in.
    fn resolve_variable_subject<'a>(
        &self,
        var_name: &str,
        content: &str,
        position: Position,
        file_ctx: &'a FileContext,
    ) -> Option<(PhpType, Cow<'a, [Arc<ClassInfo>]>)> {
        let cursor_offset = position_to_offset(content, position);

        // Try to find the raw type annotation for this variable.
        // We also track which set of classes was used for resolution so
        // that type alias expansion can consult the same set (important
        // when the original parse fails and patched classes are used).
        let raw_type =
            self.resolve_variable_raw_type(var_name, content, cursor_offset as usize, file_ctx);

        // If initial resolution failed, the content likely has a syntax
        // error (e.g. unclosed `$var['`) that prevented the parser from
        // recovering the class structure.  Patch the cursor line to close
        // the array access, re-parse, and retry.
        match raw_type {
            Some(t) if find_class_at_offset(&file_ctx.classes, cursor_offset).is_some() => {
                Some((t, Cow::Borrowed(file_ctx.classes.as_slice())))
            }
            Some(t) => {
                // The type resolved even though the AST failed to recover
                // the class enclosing the cursor (typically
                // because of the unclosed `$var['` bracket at the cursor —
                // classes parsed *before* the error can still show up in
                // `file_ctx.classes`, so an emptiness check alone is not
                // enough). Type alias expansion below looks the alias name up
                // on a real `ClassInfo.type_aliases`, so it needs the
                // patched-and-reparsed classes even when `t` itself is
                // already resolved.
                let patched = patch_array_access_at_cursor(content, position);
                if patched == content {
                    Some((t, Cow::Borrowed(file_ctx.classes.as_slice())))
                } else {
                    Some((t, Cow::Owned(self.parse_patched_classes(&patched))))
                }
            }
            None => {
                let patched = patch_array_access_at_cursor(content, position);
                if patched == content {
                    return None;
                }
                let patched_classes = self.parse_patched_classes(&patched);
                let patched_offset = position_to_offset(&patched, position);
                let patched_ctx = self.with_reparsed_classes(file_ctx, patched_classes.clone());
                let raw_type = self.resolve_variable_raw_type(
                    var_name,
                    &patched,
                    patched_offset as usize,
                    &patched_ctx,
                )?;
                Some((raw_type, Cow::Owned(patched_classes)))
            }
        }
    }

    /// Resolve the type of the expression that the array access under the
    /// cursor indexes, with the classes its type aliases are to be looked
    /// up in.
    ///
    /// The access is cut out of the source first: an unclosed `foo()['`
    /// swallows the code after it, while what remains without it is the
    /// expression itself in an otherwise intact file.
    fn resolve_expression_subject<'a>(
        &self,
        ctx: &ArrayKeyContext,
        content: &str,
        position: Position,
        file_ctx: &FileContext,
    ) -> Option<(PhpType, Cow<'a, [Arc<ClassInfo>]>)> {
        let subject_end = ctx.bracket_offset(content, position);
        let cursor = position_to_byte_offset(content, position);
        let patched = format!(
            "{}{}",
            content.get(..subject_end)?,
            after_array_access(content.get(cursor..)?, ctx.quote_char)
        );
        let subject_end = subject_end as u32;

        let classes = self.parse_patched_classes(&patched);
        let patched_ctx = self.with_reparsed_classes(file_ctx, classes.clone());
        let loaders = self.file_loaders(&patched_ctx);

        let raw_type = with_parsed_program(&patched, "array_key_subject", |program, source| {
            // Indexing binds tighter than any operator, so of the
            // expressions ending here (`$a . foo()`) it reads the innermost.
            let expr = innermost_node_at(Node::Program(program), subject_end - 1, |node| {
                let Node::Expression(expr) = node else {
                    return None;
                };
                (expr.span().end.offset == subject_end).then_some(expr)
            })?;
            resolve_expression_type(expr, &loaders.var_ctx_at(source, expr.span().start.offset))
        })?;
        Some((raw_type, Cow::Owned(classes)))
    }

    /// The classes a patched copy of the current file declares.
    fn parse_patched_classes(&self, patched: &str) -> Vec<Arc<ClassInfo>> {
        self.parse_php_resolved(patched)
            .into_iter()
            .map(Arc::new)
            .collect()
    }

    /// Build completion items for `$_SERVER` superglobal keys.
    fn build_server_key_completions(
        &self,
        ctx: &ArrayKeyContext,
        content: &str,
        position: Position,
    ) -> Vec<CompletionItem> {
        let (range, _) = self.compute_edit_range(ctx, content, position);
        let quote = ctx.quote_char.unwrap_or('\'');
        let mut items = Vec::new();

        for (sort_idx, &(key, detail)) in SERVER_KEYS.iter().enumerate() {
            if !ctx.partial_key.is_empty()
                && !key
                    .to_lowercase()
                    .starts_with(&ctx.partial_key.to_lowercase())
            {
                continue;
            }

            let new_text = if ctx.quote_char.is_some() {
                format!("{}{}]", key, quote)
            } else {
                format!("{}{}{}]", quote, key, quote)
            };

            items.push(CompletionItem {
                label: key.to_string(),
                kind: Some(CompletionItemKind::Field),
                detail: Some(detail.to_string()),
                filter_text: Some(key.to_string()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text,
                })),
                sort_text: Some(format!("{:04}", sort_idx)),
                ..CompletionItem::default()
            });
        }

        items
    }

    /// Compute the `TextEdit` range for an array key completion.
    ///
    /// The range starts at `key_start_col` (right after the opening quote
    /// or `[`) and extends past any trailing auto-inserted characters
    /// (closing quote + `]`) that the IDE may have inserted.
    ///
    /// Returns `(range, trailing_count)` where `trailing_count` is the
    /// number of characters consumed after the cursor.
    fn compute_edit_range(
        &self,
        ctx: &ArrayKeyContext,
        content: &str,
        position: Position,
    ) -> (Range, usize) {
        let lines: Vec<&str> = content.lines().collect();
        let line_idx = position.line as usize;
        let trailing_count = if line_idx < lines.len() {
            let line = lines[line_idx];
            let chars: Vec<char> = line.chars().collect();
            let cursor_col = utf16_col_to_char_index(line, position.character);
            count_trailing_close_chars(&chars, cursor_col, ctx.quote_char)
        } else {
            0
        };

        let range = Range {
            start: Position {
                line: position.line,
                character: ctx.key_start_col,
            },
            end: Position {
                line: position.line,
                character: position.character + trailing_count as u32,
            },
        };

        (range, trailing_count)
    }

    /// Walk through `prefix_keys` to resolve the inner type of a nested
    /// array shape.
    ///
    /// Given a raw type like `array{meta: array{page: int, total: int}}` and
    /// prefix keys `["meta"]`, returns `Some(PhpType)` for `array{page: int, total: int}`.
    ///
    /// Each hop may itself be a named type alias rather than an inline
    /// shape (e.g. chained `@psalm-type`/`@phpstan-type` aliases that
    /// reference each other by name), so every level is expanded before
    /// its key is looked up, not just the final result.
    fn resolve_through_prefix_keys(
        &self,
        raw_type: &PhpType,
        prefix_keys: &[String],
        all_classes: &[Arc<ClassInfo>],
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<PhpType> {
        let mut current = raw_type.clone();
        if prefix_keys.is_empty() {
            return Some(current);
        }

        for key in prefix_keys {
            let expanded = crate::type_engine::type_ops::aliases::resolve_type_alias_typed(
                &current,
                "",
                all_classes,
                class_loader,
            )
            .unwrap_or_else(|| current.clone());
            current = expanded.shape_value_type(key)?.clone();
        }
        Some(current)
    }

    /// Resolve the raw (uncleaned) type annotation for a variable.
    ///
    /// Reads `@var` and `@param` annotations, and also follows simple
    /// assignments from function/method calls to extract their `@return`
    /// type.
    ///
    /// Returns the raw type (e.g. `array{name: string, user: User}`)
    /// or `None` if no type annotation is found.
    pub(crate) fn resolve_variable_raw_type(
        &self,
        var_name: &str,
        content: &str,
        cursor_offset: usize,
        file_ctx: &FileContext,
    ) -> Option<PhpType> {
        let current_class = find_class_at_offset(&file_ctx.classes, cursor_offset as u32);
        let class_loader = self.class_loader(file_ctx);
        let resolved_class_loader = self.resolved_class_loader(file_ctx);

        // The unified variable resolver handles `@var`/`@param`
        // annotations, array literals with incremental key assignments,
        // push-style assignments, and function return types.
        let function_loader = self.function_loader(file_ctx);
        let config_resolver = |key: &str| self.resolve_config_type(key);
        let trans_resolver = |key: &str| self.resolve_trans_type(key);
        let resolved = crate::type_engine::variable::resolution::resolve_variable_types(VarQuery {
            loaders: Loaders {
                function_loader: Some(&function_loader),
                config_resolver: Some(&config_resolver),
                trans_resolver: Some(&trans_resolver),
                ..Loaders::default()
            },
            ..VarQuery::new(
                var_name,
                FileCtx::new(
                    content,
                    &file_ctx.classes,
                    &resolved_class_loader,
                    &class_loader,
                )
                .with_imports(Some(&file_ctx.use_map))
                .with_backend(Some(self))
                .with_uri(file_ctx.uri.as_deref()),
                current_class,
                cursor_offset as u32,
            )
        });
        if resolved.is_empty() {
            None
        } else {
            Some(ResolvedType::types_joined(&resolved))
        }
    }
}

/// What follows the array access under the cursor, given the text after the
/// cursor: the rest of the key, its closing quote and the `]` are skipped,
/// as far as they have been written.
fn after_array_access(rest: &str, quote_char: Option<char>) -> &str {
    let rest = rest.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_');
    let rest = quote_char
        .and_then(|quote| rest.strip_prefix(quote))
        .unwrap_or(rest);
    rest.strip_prefix(']').unwrap_or(rest)
}

/// Patch the content at the cursor line to close an unclosed array key
/// access so that the PHP parser can recover the surrounding class/function
/// structure.
///
/// Replaces patterns like `$var['` or `$var[` at the cursor line with
/// `$var[''];` (or `$var[];`) so the rest of the file parses correctly.
fn patch_array_access_at_cursor(content: &str, position: Position) -> String {
    let line_idx = position.line as usize;
    let mut result = String::with_capacity(content.len() + 4);

    for (i, line) in content.lines().enumerate() {
        if i == line_idx {
            let trimmed = line.trim_end();
            // Detect the unclosed pattern and close it.
            // Order matters: check longer/more-specific patterns first so
            // that e.g. `['']` is not partially matched by `['`.
            if trimmed.ends_with("['']") || trimmed.ends_with("[\"\"]") {
                // Fully auto-closed quotes + bracket — just add semicolon.
                result.push_str(trimmed);
                result.push(';');
            } else if trimmed.ends_with("[']") || trimmed.ends_with("[\"]") {
                // Quote + auto-closed bracket without closing quote:
                //   `$data[']` → `$data[''];`
                //   `$data["]` → `$data[""];`
                let q = if trimmed.ends_with("[']") { '\'' } else { '"' };
                // Insert the closing quote before the `]`.
                let before_bracket = &trimmed[..trimmed.len() - 1];
                result.push_str(before_bracket);
                result.push(q);
                result.push_str("];");
            } else if trimmed.ends_with("['") || trimmed.ends_with("[\"") {
                result.push_str(trimmed);
                // Close the quote + bracket + semicolon
                let q = if trimmed.ends_with("['") { '\'' } else { '"' };
                result.push(q);
                result.push_str("];");
            } else if trimmed.ends_with("[]") {
                result.push_str(trimmed);
                result.push(';');
            } else if trimmed.ends_with('[') {
                result.push_str(trimmed);
                result.push_str("];");
            } else {
                // Nothing to patch
                result.push_str(line);
            }
        } else {
            result.push_str(line);
        }
        result.push('\n');
    }

    // Remove trailing newline if the original didn't end with one.
    if !content.ends_with('\n') && result.ends_with('\n') {
        result.pop();
    }

    result
}

/// Count the number of trailing auto-inserted characters after the cursor.
///
/// When the IDE auto-closes brackets, the line may contain:
///   - `']` or `"]` after the cursor (2 chars) — when a quote was typed
///   - `]` after the cursor (1 char) — when only `[` was typed
///
/// This function looks at the characters starting at `cursor_col` and
/// returns how many should be consumed by the text edit range.
fn count_trailing_close_chars(
    chars: &[char],
    cursor_col: usize,
    quote_char: Option<char>,
) -> usize {
    if cursor_col >= chars.len() {
        return 0;
    }

    let remaining = &chars[cursor_col..];

    match quote_char {
        Some(q) => {
            // Expect closing quote + `]`
            if remaining.len() >= 2 && remaining[0] == q && remaining[1] == ']' {
                2
            } else if !remaining.is_empty() && remaining[0] == ']' {
                // Just a `]` even though we had a quote — still consume it
                1
            } else {
                0
            }
        }
        None => {
            // Expect just `]`
            if !remaining.is_empty() && remaining[0] == ']' {
                1
            } else {
                0
            }
        }
    }
}

/// Extract spread expressions from an array literal.
///
/// Given an array literal like `[...$users, 'key' => 'val', ...$admins]`,
/// this returns `Some(vec!["$users", "$admins"])`.
///
/// Only elements that start with `...` are collected.  Keyed entries and
/// non-spread positional entries are ignored.
///
/// Returns `None` if `rhs` is not an array literal, or `Some(vec![])` if
/// it is an array literal but contains no spread elements.
pub fn extract_spread_expressions(rhs: &str) -> Option<Vec<String>> {
    let inner = if rhs.starts_with('[') && rhs.ends_with(']') {
        &rhs[1..rhs.len() - 1]
    } else {
        let lower = rhs.to_ascii_lowercase();
        if lower.starts_with("array(") && rhs.ends_with(')') {
            &rhs[6..rhs.len() - 1]
        } else {
            return None;
        }
    };

    let inner = inner.trim();
    if inner.is_empty() {
        return Some(vec![]);
    }

    let parts = crate::text_scan::split_top_level_commas(inner);
    let mut spreads = Vec::new();

    for part in &parts {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(expr) = part.strip_prefix("...") {
            let expr = expr.trim();
            if !expr.is_empty() {
                spreads.push(expr.to_string());
            }
        }
    }

    Some(spreads)
}

#[cfg(test)]
#[path = "array_shape_tests.rs"]
mod tests;
