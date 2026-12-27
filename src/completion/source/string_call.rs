//! The string argument of a call the cursor is in: which call, which
//! argument, and the receiver in front of it.
//!
//! Every string-key completion that keys off the callee (Eloquent columns,
//! Doctrine fields, Yii routes, Drupal permissions, Symfony services, …)
//! starts from this context.

use crate::completion::framework_string_keys::{is_instantiation, trailing_name};
use crate::completion::source::code_context::{CodeContext, OpenBracket, Operator};
use crate::text_scan::collapse_continuation_lines;
use crate::type_engine::subject_extraction::detect_access_operator;

/// Generic context for a cursor inside a string argument of a
/// function or method call.  Shared by Eloquent string completion
/// and `model-property<Model>` completion.
#[derive(Debug)]
pub(crate) struct StringCallContext {
    pub partial: String,
    pub quote_char: char,
    pub method_name: String,
    pub subject: Option<String>,
    pub is_static: bool,
    /// Whether the call is a `new Foo('|')`.
    pub is_instantiation: bool,
    /// The position of the parameter the argument fills.  Until the callee
    /// is resolved (see [`crate::Backend::string_call_at`]) it is where the
    /// argument is written, which says nothing about a named one.
    pub arg_index: usize,
    /// The name the argument is passed by, as in `foo(name: '|')`.
    pub arg_name: Option<String>,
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
///
/// Only a strategy that knows its parameters by name as well as by position
/// calls this itself.  The rest go through
/// [`Backend::string_call_at`](crate::Backend::string_call_at).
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
    if !code.starts_argument() && code.last_code_byte() != Some(b'[') {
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
        is_instantiation: call.callee_operator.is_none()
            && is_instantiation(before_paren.strip_suffix(trailing_name(before_paren))?),
        arg_index: call.commas,
        arg_name: call
            .argument_name
            .map(|name| content[name.start..name.end].to_string()),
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

/// The call `paren` opens, spelled the way
/// `Backend::resolve_callable_target` reads one: `$user->posts`,
/// `Sorter::by`, `new Sorter`, `usort`.
fn call_expression(content: &str, paren: &OpenBracket) -> Option<String> {
    let before_paren = content.get(..paren.code_before)?;
    if let Some(op) = &paren.callee_operator {
        let (method, _) = extract_identifier_backwards(before_paren)?;
        let subject = extract_receiver_subject(content, op)?;
        let arrow = if op.is_static { "::" } else { "->" };
        return Some(format!("{subject}{arrow}{method}"));
    }
    let written = trailing_name(before_paren);
    if written.is_empty() {
        return None;
    }
    let before = &before_paren[..before_paren.len() - written.len()];
    Some(if is_instantiation(before) {
        format!("new {written}")
    } else if before.ends_with('$') {
        format!("${written}")
    } else {
        written.to_string()
    })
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
    /// The string argument the cursor is in, its `arg_index` being the
    /// position of the parameter it fills however it is passed.
    pub(crate) fn string_call_at(
        &self,
        content: &str,
        cursor: usize,
        code: &CodeContext<'_>,
        ctx: &crate::types::FileContext,
    ) -> Option<StringCallContext> {
        let mut call = detect_string_call_context(content, cursor, code)?;
        call.arg_index = self.argument_index(content, cursor, code.enclosing_paren()?, ctx)?;
        Some(call)
    }

    /// The position of the parameter filled by the argument at the cursor of
    /// the call `paren` opens.
    ///
    /// A named argument may be written anywhere, so the callee's signature
    /// says which parameter it is.  Resolving the callee is the costly part
    /// and several strategies ask, so the bracket keeps the answer.  `None`
    /// when the callee is unknown or has no parameter of that name.
    pub(crate) fn argument_index(
        &self,
        content: &str,
        cursor: usize,
        paren: &OpenBracket,
        ctx: &crate::types::FileContext,
    ) -> Option<usize> {
        let Some(name) = paren.argument_name else {
            return Some(paren.commas);
        };
        *paren.named_index.get_or_init(|| {
            let call = call_expression(content, paren)?;
            let target =
                self.resolve_callable_target_at_offset(&call, content, cursor as u32, ctx)?;
            let name = &content[name.start..name.end];
            target.parameters.iter().position(|p| p.bare_name() == name)
        })
    }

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
        let mut sc = detect_string_call_context(content, cursor_offset, code)?;
        let call = call_expression(content, code.enclosing_paren()?)?;
        let resolved =
            self.resolve_callable_target_at_offset(&call, content, cursor_offset as u32, ctx)?;
        if let Some(name) = &sc.arg_name {
            sc.arg_index = resolved
                .parameters
                .iter()
                .position(|p| p.bare_name() == name)?;
        }
        let param = resolved.parameters.get(sc.arg_index)?.clone();
        Some((sc, param))
    }
}
