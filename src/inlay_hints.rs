//! Inlay hints (`textDocument/inlayHint`).
//!
//! Displays inline annotations in the editor for:
//! - **Parameter name hints** at call sites (e.g. `/*needle:*/ $x`).
//! - **By-reference indicators** for arguments passed by reference (`&`).
//! - **Closure parameter type hints** for untyped closure/arrow function
//!   parameters when the type can be inferred from the callable context.
//! - **Closure return type hints** for closures/arrow functions without an
//!   explicit return type when the callable context specifies one.
//!
//! The first two are the `parameter-names` kind and the last two the
//! `closure-types` kind of the `[inlay-hints]` config section, which the
//! editor can also switch off (see [`crate::config::ClientInlayHintOptions`]).
//!
//! The handler walks precomputed [`CallSite`] entries from the
//! [`SymbolMap`] within the requested viewport range, resolves each
//! callable to obtain parameter metadata, and emits [`InlayHint`]
//! entries for arguments that would benefit from a label.

use tower_lsp_server::gen_lsp_types::*;
use tower_lsp_server::jsonrpc;

use crate::Backend;
use crate::symbol_map::{CallSite, SymbolMap};
use crate::template::source_map::TemplateSourceMap;
use crate::text_position::{LineIndex, position_to_offset};
use crate::types::FileContext;

impl Backend {
    /// Entry point for the `textDocument/inlayHint` request.
    ///
    /// Called by the native [`LanguageServer::inlay_hint`] trait method.
    pub async fn inlay_hint_request(
        &self,
        params: InlayHintParams,
    ) -> jsonrpc::Result<Option<Vec<InlayHint>>> {
        let uri = params.text_document.uri.to_string();
        let range = params.range;
        // Building the hints resolves every callable called in the viewport,
        // and the editor re-requests them on each scroll and each refresh a
        // keystroke triggers, so the work runs off the request task.
        let backend = self.clone_for_blocking();
        crate::server::run_blocking_cancel_safe("inlay_hint", move || {
            backend.with_current_symbol_map("textDocument/inlayHint", &uri, None, |content, _| {
                backend.handle_inlay_hints(&uri, content, range)
            })
        })
        .await
        .unwrap_or(Ok(None))
    }

    /// Handle a `textDocument/inlayHint` request.
    ///
    /// Returns inlay hints for call-site parameter names and by-reference
    /// indicators within the given range, or `None` when the file's symbol
    /// map was built from a different revision of `content`.
    pub fn handle_inlay_hints(
        &self,
        uri: &str,
        content: &str,
        range: Range,
    ) -> Option<Vec<InlayHint>> {
        let kinds = self.inlay_hint_kinds();
        if kinds.none() {
            return Some(Vec::new());
        }

        // No map at all means the parser gave up on this file, which no
        // re-request fixes, so that is "no hints" rather than a decline.
        let Some(symbol_map) = self.symbol_map_for(uri) else {
            return Some(Vec::new());
        };

        // `did_change` rebuilds the map on a background task, so it can lag
        // the buffer.  Its offsets index only the text it was built from:
        // against newer content the labels land inside the arguments they
        // name and the viewport selects the wrong call sites.
        if !symbol_map.matches_source(content) {
            return None;
        }

        let ctx = self.file_context(uri);

        // A template's request range arrives in the template's coordinates;
        // the symbol map's offsets are in the virtual PHP.  A Tempest view's
        // virtual PHP reorders the template's expressions, so its viewport
        // has no single virtual range: the whole view is hinted and the
        // hints outside the viewport are dropped once translated back.
        let template_map = self.template_source_map(uri);
        let template_map = template_map.as_deref();
        let reordered = template_map.is_some_and(|map| map.copied.is_some());
        let (range_start, range_end) = if reordered {
            (0, content.len() as u32)
        } else {
            let virtual_range = self.translate_template_range_to_php(uri, range);
            (
                position_to_offset(content, virtual_range.start),
                position_to_offset(content, virtual_range.end),
            )
        };

        // One line table for the whole request: every hint converts an
        // offset from this content, and `offset_to_position` is O(offset)
        // on each call.
        let index = LineIndex::new(content);

        let mut hints = Vec::new();

        if kinds.parameter_names {
            for call_site in &symbol_map.call_sites {
                // Skip call sites entirely outside the requested range.
                if call_site.args_end < range_start || call_site.args_start > range_end {
                    continue;
                }

                if call_site.arg_count == 0 {
                    continue;
                }

                // A template shows only the calls it wrote.
                if template_map.is_some_and(|map| is_lowering_call(map, &index, call_site)) {
                    continue;
                }

                self.emit_parameter_hints(
                    call_site,
                    &index,
                    (range_start, range_end),
                    &ctx,
                    &mut hints,
                );
            }
        }

        // ── Closure / arrow function hints ──────────────────────────
        if kinds.closure_types && !symbol_map.untyped_closure_sites.is_empty() {
            self.emit_closure_hints(
                &index,
                &symbol_map,
                template_map,
                (range_start, range_end),
                &ctx,
                &mut hints,
            );
        }

        // Translate hints back to the template if needed.  A hint anchored
        // in the injected prologue has no template text to attach to.
        if self.is_php_template(uri) {
            hints.retain_mut(
                |hint| match self.try_translate_php_to_template(uri, hint.position) {
                    Some(position)
                        if !reordered || (range.start..=range.end).contains(&position) =>
                    {
                        hint.position = position;
                        true
                    }
                    _ => false,
                },
            );
        }

        Some(hints)
    }

    /// Emit parameter-name and by-reference hints for a single call site.
    ///
    /// `range` is the requested viewport as byte offsets, already
    /// translated to virtual PHP coordinates by the caller so it can be
    /// compared against the symbol map's argument offsets.
    fn emit_parameter_hints(
        &self,
        call_site: CallSite<'_>,
        index: &LineIndex,
        range: (u32, u32),
        ctx: &FileContext,
        hints: &mut Vec<InlayHint>,
    ) {
        let content = index.content();

        // The call site's start offset gives the resolver its cursor context.
        let resolved = match self.resolve_callable_target_at_offset(
            call_site.call_expression,
            content,
            call_site.args_start,
            ctx,
        ) {
            Some(r) => r,
            None => return,
        };

        let params = &resolved.parameters;
        if params.is_empty() {
            return;
        }

        let (range_start, range_end) = range;

        // Build a set of parameter names consumed by named arguments so
        // positional arguments can be mapped to the remaining parameters.
        let named_consumed: std::collections::HashSet<&str> =
            call_site.named_arg_names.iter().collect();

        // Parameters not consumed by named args, in declaration order.
        // Each positional argument is assigned to the next entry in this
        // list.  For variadic parameters the last entry is reused.
        let remaining_params: Vec<usize> = params
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                let name = p.name.strip_prefix('$').unwrap_or(&p.name);
                !named_consumed.contains(name)
            })
            .map(|(i, _)| i)
            .collect();

        let mut positional_counter: usize = 0;

        for (arg_idx, &arg_offset) in call_site.arg_offsets.iter().enumerate() {
            // Skip named arguments — the parameter name is already visible.
            if call_site.named_arg_indices.contains(&(arg_idx as u32)) {
                continue;
            }

            // Skip spread arguments — a single `...$args` may expand into
            // multiple parameters, so any single parameter name would be
            // misleading.  Still advance the positional counter because
            // the spread occupies at least one parameter slot.
            if call_site.spread_arg_indices.contains(&(arg_idx as u32)) {
                positional_counter += 1;
                continue;
            }

            // Determine which parameter this positional argument corresponds
            // to. Named arguments consume specific parameters out of order,
            // so positional arguments fill the remaining slots sequentially.
            let param_idx = if positional_counter < remaining_params.len() {
                remaining_params[positional_counter]
            } else if params.last().is_some_and(|p| p.is_variadic) {
                params.len() - 1
            } else {
                // More positional arguments than remaining parameters and
                // the last param is not variadic. Skip (likely a bug in
                // user code; we don't hint).
                positional_counter += 1;
                continue;
            };

            positional_counter += 1;

            // Skip rendering arguments outside the viewport range, but only
            // after the positional counter above has been advanced — the
            // counter must track every argument regardless of visibility so
            // that arguments rendered later still map to the right parameter.
            if arg_offset < range_start || arg_offset > range_end {
                continue;
            }

            let param = &params[param_idx];

            let mut label_parts: Vec<String> = Vec::new();

            if param.is_reference {
                label_parts.push("&".to_string());
            }

            let param_display_name = param.name.strip_prefix('$').unwrap_or(&param.name);

            // Skip the hint when the argument is a simple variable whose
            // name matches the parameter name (the hint would be redundant).
            // For example: `foo($needle)` when the param is `$needle`.
            if !param.is_reference && should_suppress_hint(param_display_name, content, arg_offset)
            {
                continue;
            }

            // For single-argument calls where the function name already
            // makes the parameter obvious, skip the hint.
            if !param.is_reference
                && call_site.arg_count == 1
                && is_obvious_single_param(call_site.call_expression)
            {
                continue;
            }

            label_parts.push(format!("{}:", param_display_name));

            let label_text = label_parts.join("");
            if label_text.is_empty() {
                continue;
            }

            let hint_position = index.position(arg_offset as usize);

            hints.push(InlayHint {
                position: hint_position,
                label: Label::String(label_text),
                kind: Some(InlayHintKind::Parameter),
                text_edits: None,
                tooltip: param
                    .type_hint
                    .as_ref()
                    .map(|t| Tooltip::String(format!("{} {}", t, param.name))),
                padding_left: None,
                padding_right: Some(true),
                data: None,
            });
        }
    }

    /// Emit parameter-type and return-type inlay hints for closures and
    /// arrow functions whose types can be inferred from the callable context.
    ///
    /// `template_map` is set when `index` holds a template's virtual PHP.
    fn emit_closure_hints(
        &self,
        index: &LineIndex,
        symbol_map: &SymbolMap,
        template_map: Option<&TemplateSourceMap>,
        range: (u32, u32),
        ctx: &FileContext,
        hints: &mut Vec<InlayHint>,
    ) {
        let content = index.content();
        let (range_start, range_end) = range;
        for site in &symbol_map.untyped_closure_sites {
            // Quick range check: use close_paren_offset if available,
            // otherwise the first untyped param offset.
            let representative_offset = site
                .close_paren_offset
                .or_else(|| site.untyped_params.first().map(|&(_, off)| off));
            if let Some(off) = representative_offset {
                if off < range_start || off > range_end {
                    continue;
                }
            } else {
                continue;
            }

            // Find the call the closure is an argument of.  We match by
            // call expression string and verify that any of the
            // closure site's offsets fall within the call site's
            // argument range.  We check ALL untyped-param offsets
            // and the close-paren offset since the representative
            // offset alone may not be inside the parent call's range
            // for all AST shapes.  Every call around the closure holds
            // those offsets, and the one it is passed to is the innermost,
            // so the sites are searched from the last one back.
            let parent_call = {
                let closure_offsets: Vec<u32> = site
                    .untyped_params
                    .iter()
                    .map(|&(_, off)| off)
                    .chain(site.close_paren_offset)
                    .collect();
                symbol_map.call_sites.iter().rev().find(|cs| {
                    cs.call_expression == site.parent_call_expression
                        && closure_offsets
                            .iter()
                            .any(|&off| off >= cs.args_start && off <= cs.args_end)
                })
            };

            // The types come from the parent call's signature, so a call
            // the template did not write has none to show.
            if let (Some(map), Some(call)) = (template_map, parent_call)
                && is_lowering_call(map, index, call)
            {
                continue;
            }

            // The full argument text, for template substitution.
            let call_args_text: Option<&str> = parent_call
                .and_then(|cs| content.get(cs.args_start as usize..cs.args_end as usize));

            // Resolve the callable to get the parameter's type signature.
            // Pass the call-site argument text so that function/method-level
            // @template parameters are inferred from the sibling arguments
            // and substituted into parameter type hints (e.g. turning
            // `callable(T): T` into `callable(int): int`).
            let resolved = match self.resolve_callable_target_with_args_at_offset(
                &site.parent_call_expression,
                content,
                representative_offset.unwrap_or(0),
                ctx,
                call_args_text,
            ) {
                Some(r) => r,
                None => continue,
            };

            let param_info = match resolved.parameters.get(site.arg_index_in_parent) {
                Some(p) => p,
                None => continue,
            };
            let callable_type = match param_info.type_hint.as_ref() {
                Some(t) => t,
                None => continue,
            };

            // ── Parameter type hints ────────────────────────────────
            if let Some(callable_params) = callable_type.callable_param_types() {
                for &(param_idx, param_offset) in &site.untyped_params {
                    if let Some(cp) = callable_params.get(param_idx) {
                        let shortened = cp.type_hint.shorten();
                        let type_str = shortened.to_string();
                        if type_str.is_empty() || shortened.is_mixed() {
                            continue;
                        }

                        let hint_position = index.position(param_offset as usize);

                        hints.push(InlayHint {
                            position: hint_position,
                            label: Label::String(format!("{} ", type_str)),
                            kind: Some(InlayHintKind::Type),
                            text_edits: None,
                            tooltip: None,
                            padding_left: None,
                            padding_right: Some(false),
                            data: None,
                        });
                    }
                }
            }

            // ── Return type hint ────────────────────────────────────
            if let Some(close_paren) = site.close_paren_offset
                && let Some(ret_type) = callable_type.callable_return_type()
            {
                let shortened = ret_type.shorten();
                let type_str = shortened.to_string();
                if !type_str.is_empty() && !shortened.is_mixed() {
                    let hint_position = index.position(close_paren as usize);

                    hints.push(InlayHint {
                        position: hint_position,
                        label: Label::String(format!(": {}", type_str)),
                        kind: Some(InlayHintKind::Type),
                        text_edits: None,
                        tooltip: None,
                        padding_left: None,
                        padding_right: None,
                        data: None,
                    });
                }
            }
        }
    }
}

/// Whether the call at `call_site` is one the lowering of a template made,
/// rather than one the template wrote.  The arguments of such a call are
/// the template's own text, so a hint on one would translate back onto the
/// template, where the call taking it is nowhere to be seen.
fn is_lowering_call(map: &TemplateSourceMap, index: &LineIndex, call_site: CallSite<'_>) -> bool {
    map.is_generated_call(index.content(), call_site.args_start as usize, |offset| {
        index.position(offset)
    })
}

/// Check whether the argument at `arg_offset` is a simple variable whose
/// name (without `$`) matches the parameter name, making a hint redundant.
///
/// Also suppresses hints when the argument is a property access or method
/// call whose trailing identifier matches the parameter name:
/// `foo($this->needle)` for param `$needle`.
fn should_suppress_hint(param_name: &str, content: &str, arg_offset: u32) -> bool {
    let rest = &content[arg_offset as usize..];

    // Case 1: Simple variable `$paramName`.
    if let Some(var_rest) = rest.strip_prefix('$') {
        let var_name: String = var_rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if eq_ignore_case_snake(&var_name, param_name) {
            return true;
        }
    }

    // Case 2: The argument text ends with `->paramName` or `?->paramName`.
    // Find the end of this argument (next comma or closing paren at depth 0).
    let arg_text = extract_argument_text(rest);
    if let Some(trailing) = extract_trailing_identifier(arg_text)
        && eq_ignore_case_snake(trailing, param_name)
    {
        return true;
    }

    // Case 3: Boolean/null literals matching the parameter name pattern.
    // `foo(true)` for param `$enabled`, `foo(null)` for param `$default`.
    let trimmed = arg_text.trim();
    if matches!(
        trimmed,
        "true" | "false" | "null" | "TRUE" | "FALSE" | "NULL"
    ) {
        return false;
    }

    // Case 4: String literal whose content matches param name.
    // `foo('needle')` for param `$needle`.
    if (trimmed.starts_with('\'') || trimmed.starts_with('"')) && trimmed.len() >= 2 {
        let quote = trimmed.as_bytes()[0];
        if trimmed.as_bytes().last() == Some(&quote) {
            let inner = &trimmed[1..trimmed.len() - 1];
            if eq_ignore_case_snake(inner, param_name) {
                return true;
            }
        }
    }

    false
}

/// Extract the argument text up to the next top-level comma or closing
/// paren, respecting nesting of `()`, `[]`, and `{}`.
fn extract_argument_text(s: &str) -> &str {
    let mut depth_paren = 0i32;
    let mut depth_bracket = 0i32;
    let mut depth_brace = 0i32;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut prev_was_escape = false;

    for (i, ch) in s.char_indices() {
        if prev_was_escape {
            prev_was_escape = false;
            continue;
        }
        if ch == '\\' && (in_single_quote || in_double_quote) {
            prev_was_escape = true;
            continue;
        }
        if in_single_quote {
            if ch == '\'' {
                in_single_quote = false;
            }
            continue;
        }
        if in_double_quote {
            if ch == '"' {
                in_double_quote = false;
            }
            continue;
        }
        match ch {
            '\'' => in_single_quote = true,
            '"' => in_double_quote = true,
            '(' => depth_paren += 1,
            ')' => {
                if depth_paren == 0 {
                    return &s[..i];
                }
                depth_paren -= 1;
            }
            '[' => depth_bracket += 1,
            ']' => depth_bracket = (depth_bracket - 1).max(0),
            '{' => depth_brace += 1,
            '}' => depth_brace = (depth_brace - 1).max(0),
            ',' if depth_paren == 0 && depth_bracket == 0 && depth_brace == 0 => {
                return &s[..i];
            }
            _ => {}
        }
    }
    s
}

/// Extract the trailing identifier from a member-access expression.
/// For `$this->foo->bar`, returns `"bar"`.
/// For `SomeClass::method`, returns `"method"`.
fn extract_trailing_identifier(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    // Look for `->identifier` or `::identifier` at the end.
    let pos = trimmed.rfind("->").or_else(|| trimmed.rfind("::"))?;
    let after = &trimmed[pos + 2..];
    // The trailing part should be a simple identifier.
    if after.chars().all(|c| c.is_alphanumeric() || c == '_') && !after.is_empty() {
        Some(after)
    } else {
        None
    }
}

/// Compare two identifiers ignoring case and treating snake_case
/// as equivalent to camelCase.
///
/// For example, `eq_ignore_case_snake("myParam", "my_param")` returns true.
fn eq_ignore_case_snake(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    // Normalize both to lowercase without underscores and compare.
    let norm_a: String = a
        .chars()
        .filter(|c| *c != '_')
        .flat_map(|c| c.to_lowercase())
        .collect();
    let norm_b: String = b
        .chars()
        .filter(|c| *c != '_')
        .flat_map(|c| c.to_lowercase())
        .collect();
    norm_a == norm_b
}

/// Check whether a single-parameter call has an obvious relationship
/// between the function/method name and the parameter, making the hint
/// redundant noise.
///
/// For example, `strlen($text)` — the function name already implies
/// the parameter is a string.
fn is_obvious_single_param(call_expression: &str) -> bool {
    // Extract the function/method name from the call expression.
    let func_name = if let Some(pos) = call_expression.rfind("->") {
        &call_expression[pos + 2..]
    } else if let Some(pos) = call_expression.rfind("::") {
        &call_expression[pos + 2..]
    } else if call_expression.starts_with("new ") {
        // Constructor calls: `new Foo($bar)` — always show.
        return false;
    } else {
        call_expression
    };

    // Common single-param functions where the hint is noise.
    matches!(
        func_name.to_ascii_lowercase().as_str(),
        "count"
            | "strlen"
            | "isset"
            | "empty"
            | "unset"
            | "print"
            | "echo"
            | "var_dump"
            | "print_r"
            | "var_export"
            | "intval"
            | "floatval"
            | "strval"
            | "boolval"
            | "trim"
            | "ltrim"
            | "rtrim"
            | "strtolower"
            | "strtoupper"
            | "ucfirst"
            | "lcfirst"
            | "abs"
            | "ceil"
            | "floor"
            | "round"
            | "is_null"
            | "is_array"
            | "is_string"
            | "is_int"
            | "is_integer"
            | "is_float"
            | "is_double"
            | "is_bool"
            | "is_numeric"
            | "is_object"
            | "is_callable"
            | "json_encode"
            | "json_decode"
            | "serialize"
            | "unserialize"
            | "base64_encode"
            | "base64_decode"
            | "urlencode"
            | "urldecode"
            | "rawurlencode"
            | "rawurldecode"
            | "htmlspecialchars"
            | "htmlentities"
            | "md5"
            | "sha1"
            | "crc32"
            | "chr"
            | "ord"
            | "array_values"
            | "array_keys"
            | "array_unique"
            | "array_flip"
            | "array_reverse"
            | "array_pop"
            | "array_shift"
            | "sort"
            | "rsort"
            | "asort"
            | "arsort"
            | "ksort"
            | "krsort"
            | "shuffle"
            | "reset"
            | "end"
            | "current"
            | "next"
            | "prev"
            | "type"
            | "gettype"
            | "class_exists"
            | "interface_exists"
            | "trait_exists"
            | "function_exists"
            | "defined"
            | "compact"
            | "sizeof"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_should_suppress_simple_variable_match() {
        let content = "$needle, $haystack";
        assert!(should_suppress_hint("needle", content, 0));
    }

    #[test]
    fn test_should_not_suppress_different_variable() {
        let content = "$foo, $bar";
        assert!(!should_suppress_hint("needle", content, 0));
    }

    #[test]
    fn test_should_suppress_property_access_match() {
        let content = "$this->needle, $other";
        assert!(should_suppress_hint("needle", content, 0));
    }

    #[test]
    fn test_should_suppress_string_literal_match() {
        let content = "'needle', $other";
        assert!(should_suppress_hint("needle", content, 0));
    }

    #[test]
    fn test_should_not_suppress_boolean_literal() {
        let content = "true, $other";
        assert!(!should_suppress_hint("enabled", content, 0));
    }

    #[test]
    fn test_extract_argument_text_basic() {
        assert_eq!(extract_argument_text("$x, $y)"), "$x");
        assert_eq!(extract_argument_text("$x)"), "$x");
        assert_eq!(extract_argument_text("foo($a, $b), $c)"), "foo($a, $b)");
    }

    #[test]
    fn test_extract_trailing_identifier() {
        assert_eq!(extract_trailing_identifier("$this->foo"), Some("foo"));
        assert_eq!(extract_trailing_identifier("$obj->bar->baz"), Some("baz"));
        assert_eq!(
            extract_trailing_identifier("SomeClass::method"),
            Some("method")
        );
        assert_eq!(extract_trailing_identifier("$simple"), None);
    }

    #[test]
    fn test_eq_ignore_case_snake() {
        assert!(eq_ignore_case_snake("myParam", "myParam"));
        assert!(eq_ignore_case_snake("myParam", "myparam"));
        assert!(eq_ignore_case_snake("my_param", "myParam"));
        assert!(eq_ignore_case_snake("myParam", "my_param"));
        assert!(!eq_ignore_case_snake("foo", "bar"));
    }

    /// A stale symbol map must not answer like "no hints here", which would
    /// blank the labels the client is showing.
    #[tokio::test]
    async fn a_decline_answers_content_modified_rather_than_an_empty_result() {
        let backend = Backend::new_test();
        let uri = "file:///test/declined_inlay.php";
        let text =
            "<?php\nfunction makeThing(string $needle, int $count): void {}\nmakeThing('aa', 1);\n";

        backend
            .open_files
            .write()
            .insert(uri.to_string(), std::sync::Arc::new(text.to_string()));
        backend.update_ast(uri, text);
        backend.mark_workspace_indexed();

        let params = InlayHintParams {
            text_document: TextDocumentIdentifier {
                uri: Uri::parse(uri).unwrap(),
            },
            range: Range {
                start: Position {
                    line: 0,
                    character: 0,
                },
                end: Position {
                    line: 100,
                    character: 0,
                },
            },
            work_done_progress_params: Default::default(),
        };

        let answered = backend.inlay_hint_request(params.clone()).await;
        assert!(
            matches!(answered, Ok(Some(ref hints)) if !hints.is_empty()),
            "a request the map describes must still answer with hints: {answered:?}"
        );

        // The buffer one keystroke burst ahead of the map describing it,
        // which is the state a background parse leaves behind.
        let edited = std::sync::Arc::new(text.replace("'aa'", "'aaYYYYYYYYYY'"));
        backend
            .open_files
            .write()
            .insert(uri.to_string(), std::sync::Arc::clone(&edited));
        backend.edit_awaiting_parse(uri, &edited);

        match backend.inlay_hint_request(params).await {
            Err(error) => assert_eq!(
                error.code.code(),
                -32801,
                "a decline must be ContentModified, not any other error: {error:?}"
            ),
            Ok(hints) => panic!("declined request answered {hints:?} instead of ContentModified"),
        }
    }

    /// A template's symbol map is built from its virtual PHP, which always
    /// agrees with itself, so the template's own lowering is what must
    /// describe the buffer.
    #[cfg(feature = "laravel")]
    #[tokio::test]
    async fn a_template_edited_since_its_lowering_answers_content_modified() {
        let backend = Backend::new_test();
        let functions_uri = "file:///test/declined_template_functions.php";
        let functions =
            "<?php\nfunction makeThing(string $needle, int $count): string { return ''; }\n";
        backend.update_ast(functions_uri, functions);
        let uri = "file:///test/declined_template.blade.php";
        let text = "<p>{{ makeThing('aa', 1) }}</p>\n";

        backend
            .open_files
            .write()
            .insert(uri.to_string(), std::sync::Arc::new(text.to_string()));
        backend.update_ast(uri, text);
        backend.mark_workspace_indexed();

        let params = InlayHintParams {
            text_document: TextDocumentIdentifier {
                uri: Uri::parse(uri).unwrap(),
            },
            range: Range {
                start: Position::new(0, 0),
                end: Position::new(10, 0),
            },
            work_done_progress_params: Default::default(),
        };

        let answered = backend.inlay_hint_request(params.clone()).await;
        assert!(
            matches!(answered, Ok(Some(ref hints)) if !hints.is_empty()),
            "a template its lowering describes must still answer with hints: {answered:?}"
        );

        let edited = std::sync::Arc::new(text.replace("'aa'", "'aaYYYY'"));
        backend
            .open_files
            .write()
            .insert(uri.to_string(), std::sync::Arc::clone(&edited));
        backend.edit_awaiting_parse(uri, &edited);

        match backend.inlay_hint_request(params).await {
            Err(error) => assert_eq!(
                error.code.code(),
                -32801,
                "a decline must be ContentModified, not any other error: {error:?}"
            ),
            Ok(hints) => panic!("declined request answered {hints:?} instead of ContentModified"),
        }
    }

    #[test]
    fn test_is_obvious_single_param() {
        assert!(is_obvious_single_param("strlen"));
        assert!(is_obvious_single_param("count"));
        assert!(is_obvious_single_param("json_encode"));
        assert!(!is_obvious_single_param("customFunc"));
        assert!(!is_obvious_single_param("new Foo"));
    }
}
