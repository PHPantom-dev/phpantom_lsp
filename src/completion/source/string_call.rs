//! The string argument of a call the cursor is in: which call, which
//! argument, and the receiver in front of it.
//!
//! Every string-key completion that keys off the callee (Eloquent columns,
//! Doctrine fields, Yii routes, Drupal permissions, Symfony services, …)
//! starts from this context.

use crate::completion::source::code_context::{CodeContext, Operator};
use crate::text_scan::collapse_continuation_lines;
use crate::type_engine::subject_extraction::detect_access_operator;

/// Generic context for a cursor inside a string argument of a
/// function or method call.  Shared by Eloquent string completion
/// and `model-property<Model>` completion.
#[derive(Debug)]
pub(crate) struct StringCallContext {
    pub partial: String,
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub quote_char: char,
    pub method_name: String,
    pub subject: Option<String>,
    pub is_static: bool,
    pub arg_index: usize,
    pub string_content_start: usize,
    /// The `->` / `?->` / `::` immediately before the callee, if any — the
    /// same value `subject` and `is_static` were derived from, kept around
    /// so a caller can look through a hop (e.g. `$request->safe()->only(…)`)
    /// via [`Operator::hop`].
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub(crate) callee_operator: Option<Operator>,
}

/// Detect a string-inside-call context at the cursor position.
///
/// Returns `Some(StringCallContext)` when the cursor is inside a
/// string literal that is an argument to a function or method call.
/// Works for both `$obj->method('|')` and standalone `func('|')`.
///
/// `code` is the cursor's lexical position, which the caller resolves once
/// and shares with the other string-argument strategies: the forward scan
/// behind it is a pass over the file, so running it per strategy would cost
/// as many passes as there are strategies on every keystroke.
pub(crate) fn detect_string_call_context(
    content: &str,
    cursor_offset: usize,
    code: &CodeContext<'_>,
) -> Option<StringCallContext> {
    let (quote_pos, quote_char) = code.open_string?;
    let string_content_start = quote_pos + 1;
    let partial = content[string_content_start..cursor_offset].to_string();

    // The literal has to open an argument, or an element of an argument's
    // array, rather than continue an expression.  The last byte of code skips
    // any comment before it, so `only([/* note */ '|'])` still reads as an
    // element of the array.
    let last_char = code.last_code_byte()?;
    if last_char != b'(' && last_char != b',' && last_char != b'[' {
        return None;
    }

    // The call is the innermost paren the scan left open, so a bracket or a
    // comma inside a comment cannot move it or shift the argument index.
    let call = code.enclosing_paren()?;
    let before_paren = content.get(..call.code_before)?;
    let (method_name, _) = extract_identifier_backwards(before_paren)?;

    // The scan records the `->` / `?->` / `::` before the callee, if any,
    // rather than this recovering it from the text after the fact, so a
    // comment between the receiver and the operator cannot hide it.
    let (is_static, subject) = match &call.callee_operator {
        Some(op) => (op.is_static, extract_receiver_subject(content, op)),
        None => (false, None),
    };

    Some(StringCallContext {
        partial,
        quote_char,
        method_name: method_name.to_string(),
        subject,
        is_static,
        arg_index: call.commas,
        string_content_start,
        callee_operator: call.callee_operator,
    })
}

/// Extract an identifier (method name) scanning backwards from the end of `text`.
/// Returns (identifier, text_before_identifier).
pub(crate) fn extract_identifier_backwards(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim_end();
    let bytes = trimmed.as_bytes();
    let mut end = bytes.len();
    // Walk backwards while we have valid identifier chars.
    while end > 0 && (bytes[end - 1].is_ascii_alphanumeric() || bytes[end - 1] == b'_') {
        end -= 1;
    }
    if end == bytes.len() {
        return None; // no identifier found
    }
    let ident = &trimmed[end..];
    if ident.is_empty() {
        return None;
    }
    Some((ident, &trimmed[..end]))
}

/// The receiver expression in front of the callee's operator, e.g.
/// `$user->posts()` in `$user->posts()->where('|')`.
///
/// The text runs up to where the scan says the receiver ends, so a comment
/// between the receiver and the operator is already cut off, and the
/// operator is put back right after it.  That hands the member-completion
/// subject extractor the same shape it sees after a typed `->`, chains and
/// multi-line continuations included.
pub(crate) fn extract_receiver_subject(content: &str, op: &Operator) -> Option<String> {
    let mut lines: Vec<&str> = content.get(..op.code_before)?.lines().collect();
    let receiver_line = format!("{}{}", lines.pop()?, if op.is_static { "::" } else { "->" });
    lines.push(&receiver_line);
    let (line, col) =
        collapse_continuation_lines(&lines, lines.len() - 1, receiver_line.chars().count());
    let chars: Vec<char> = line.chars().collect();
    detect_access_operator(&chars, col).map(|(subject, _)| subject)
}

impl crate::Backend {
    /// The parameter the string under the cursor fills, with the call
    /// context it was found through.
    ///
    /// The prologue every *type*-driven string strategy shares, resolved
    /// once and handed to each: locating the enclosing call is a scan and
    /// resolving its callee is full type resolution, so a strategy that
    /// repeated them would pay for both again on every keystroke inside a
    /// string. Strategies that recognise a call by its *name* have no use
    /// for it and run before these.
    pub(crate) fn typed_string_argument(
        &self,
        content: &str,
        position: tower_lsp_server::gen_lsp_types::Position,
        ctx: &crate::types::FileContext,
        code: &CodeContext<'_>,
    ) -> Option<(StringCallContext, crate::types::ParameterInfo)> {
        let cursor_offset = crate::text_position::position_to_offset(content, position) as usize;
        let sc = detect_string_call_context(content, cursor_offset, code)?;

        let call_expr = match &sc.subject {
            Some(subj) if sc.is_static => format!("{}::{}", subj, sc.method_name),
            Some(subj) => format!("{}->{}", subj, sc.method_name),
            None => sc.method_name.clone(),
        };

        let resolved = self.resolve_callable_target(&call_expr, content, position, ctx)?;
        let param = resolved.parameters.get(sc.arg_index)?.clone();
        Some((sc, param))
    }
}
