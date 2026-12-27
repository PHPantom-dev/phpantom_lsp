//! The string argument of a call the cursor is in: which call, which
//! argument, and the receiver in front of it.
//!
//! Every string-key completion that keys off the callee (Eloquent columns,
//! Doctrine fields, Yii routes, Drupal permissions, Symfony services, …)
//! starts from this context.

#[cfg(any(test, feature = "drupal", feature = "laravel", feature = "yii"))]
use crate::call_args::split_named_text_arg;
use crate::completion::framework_string_keys::{is_instantiation, trailing_name};
#[cfg(any(test, feature = "drupal", feature = "laravel", feature = "yii"))]
use crate::completion::source::code_context::closing_call_paren;
use crate::completion::source::code_context::{CodeContext, OpenBracket, Operator};
use crate::text_scan::collapse_continuation_lines;
#[cfg(any(test, feature = "drupal", feature = "laravel", feature = "yii"))]
use crate::text_scan::{skip_php_trivia, skip_string_forward, split_top_level_commas};
use crate::type_engine::subject_extraction::detect_access_operator;
use crate::types::ParameterInfo;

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
    /// says which parameter it is.  `None` when the callee is unknown or has
    /// no parameter of that name.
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
        let name = &content[name.start..name.end];
        self.call_parameters(content, cursor, paren, ctx)?
            .iter()
            .position(|p| p.bare_name() == name)
    }

    /// The parameters of the callee of the call `paren` opens.
    ///
    /// Resolving the callee is the costly part of reading a named argument
    /// and several strategies ask, so the bracket keeps the answer.
    fn call_parameters<'p>(
        &self,
        content: &str,
        cursor: usize,
        paren: &'p OpenBracket,
        ctx: &crate::types::FileContext,
    ) -> Option<&'p [ParameterInfo]> {
        paren
            .parameters
            .get_or_init(|| {
                let call = call_expression(content, paren)?;
                self.resolve_callable_target_at_offset(&call, content, cursor as u32, ctx)
                    .map(|target| target.parameters)
            })
            .as_ref()
            .map(|parameters| &parameters[..])
    }

    /// The value the call `paren` opens passes its parameter `index`, by
    /// position or by name, and the offset it starts at.
    ///
    /// The arguments after the cursor are read too, since a named one may be
    /// written there.  The callee is resolved only when no positional
    /// argument fills the parameter and a named one might.
    #[cfg(any(test, feature = "drupal", feature = "laravel", feature = "yii"))]
    pub(crate) fn argument_value<'a>(
        &self,
        content: &'a str,
        cursor: usize,
        paren: &OpenBracket,
        index: usize,
        ctx: &crate::types::FileContext,
    ) -> Option<(usize, &'a str)> {
        let mut start = paren.offset + 1;
        let end = closing_call_paren(content, paren.offset).unwrap_or(cursor);
        let mut unpacked = false;
        for (position, argument) in split_top_level_commas(content.get(start..end)?)
            .into_iter()
            .enumerate()
        {
            let argument_end = start + argument.len();
            let code = &argument[skip_php_trivia(argument.as_bytes(), 0)..];
            let (name, value) = split_named_text_arg(code);
            let fills = match name {
                Some(name) => {
                    self.call_parameters(content, cursor, paren, ctx)?
                        .get(index)?
                        .bare_name()
                        == name
                }
                None => {
                    // How many parameters an unpacked array fills is unknown.
                    unpacked |= code.starts_with("...");
                    position == index && !unpacked
                }
            };
            if fills {
                let value = &value[skip_php_trivia(value.as_bytes(), 0)..];
                let trailing = code.len() - code.trim_end().len();
                return Some((argument_end - trailing - value.len(), value));
            }
            start = argument_end + 1;
        }
        None
    }

    /// The contents of the string literal the call `paren` opens passes its
    /// parameter `index`, when that is all it passes.
    ///
    /// The escapes are kept, matching how the names it is looked up against
    /// are recorded.
    #[cfg(any(test, feature = "drupal", feature = "laravel", feature = "yii"))]
    pub(crate) fn argument_literal<'a>(
        &self,
        content: &'a str,
        cursor: usize,
        paren: &OpenBracket,
        index: usize,
        ctx: &crate::types::FileContext,
    ) -> Option<&'a str> {
        let (_, value) = self.argument_value(content, cursor, paren, index, ctx)?;
        let bytes = value.as_bytes();
        let quote = *bytes.first().filter(|byte| matches!(byte, b'\'' | b'"'))?;
        let end = skip_string_forward(bytes, 0);
        if skip_php_trivia(bytes, end) != bytes.len() {
            return None;
        }
        value.get(1..end)?.strip_suffix(quote as char)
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

#[cfg(test)]
mod tests {
    use crate::completion::source::code_context::code_context_at;

    /// The literal passed as parameter `index` of the call around the `|`.
    fn literal_at(call: &str, index: usize) -> Option<String> {
        let source =
            format!("<?php\nfunction link($text, $route, $parameters = []) {{}}\n{call}\n");
        let cursor = source.find('|').unwrap();
        let content = source.replacen('|', "", 1);
        let backend = crate::Backend::new_test();
        let uri = "file:///test.php";
        backend.update_ast(uri, &content);
        let code = code_context_at(&content, cursor).unwrap();
        let ctx = backend.file_context(uri);
        backend
            .argument_literal(&content, cursor, code.enclosing_paren()?, index, &ctx)
            .map(str::to_string)
    }

    #[test]
    fn a_literal_is_read_by_position_or_by_name() {
        for call in [
            "link(t('a, b'), 'home', ['|']);",
            "link(t('Hi'), 'home', ['|'",
            "link($text, /* the, route */ 'home' /* here */, ['|']);",
            "link($text, route: 'home', parameters: ['|']);",
            "link(route: 'home', text: 'Hi', parameters: ['|']);",
            "link(parameters: ['|'], route: 'home', text: 'Hi');",
            "link($text, parameters: ['|'], route: /* it */ 'home',\n);",
            "link(...$text, parameters: ['|'], route: 'home');",
        ] {
            assert_eq!(literal_at(call, 1).as_deref(), Some("home"), "{call}");
        }
    }

    #[test]
    fn a_literal_keeps_its_escapes() {
        assert_eq!(
            literal_at("link('it\\'s', 'home', ['|']);", 0).as_deref(),
            Some("it\\'s")
        );
    }

    #[test]
    fn anything_but_a_whole_literal_is_not_read() {
        for call in [
            "link($text, 'home' . $suffix, ['|']);",
            "link($text, $route, ['|']);",
            "link(...$text, 'home', ['|']);",
            "link(text: 'home', parameters: ['|']);",
            "link(unknown: 'home', parameters: ['|']);",
            "missing(route: 'home', parameters: ['|']);",
        ] {
            assert_eq!(literal_at(call, 1), None, "{call}");
        }
    }
}
