//! What a Laravel string key call site looks like, read from the raw
//! buffer.
//!
//! Detection is textual rather than AST-based: it runs on a buffer that is
//! mid-edit, where the call being typed usually does not parse yet.  The
//! symbol map decides the same question for a *complete* file, and the two
//! are kept in step by hand.

use tower_lsp_server::gen_lsp_types::Position;

use std::cell::OnceCell;

use crate::completion::source::code_context::{CodeContext, Operator};
pub(crate) use crate::completion::string_keys::{
    ArgumentSlot, array_argument_at, attribute_class_start, scalar_argument_at,
};
use crate::laravel::symbol_map::extraction::{
    MethodReceiver, argument_takes_name_keys, argument_takes_name_list,
    facade_static_call_arg_kind, facade_static_call_array_key_kind,
    helper_function_accepts_name_list, helper_function_first_arg_kind, instance_method_arg_kind,
    is_can_method, is_middleware_method,
};
use crate::symbol_map::{MiddlewarePart, ReceiverClass, StringKeyKind};
use crate::text_position::position_to_offset;
use crate::text_scan::{CodeOffsets, is_escaped, scan_ident_backward, skip_php_trivia};

pub(super) struct LaravelStringKeyContext<'a> {
    pub(super) kind: StringKeyKind,
    pub(super) prefix: &'a str,
    /// Byte offset of the string content start (right after the opening quote).
    pub(super) content_start_offset: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StringArgumentShape {
    Scalar,
    ArrayValue,
    /// The key of an array entry, which starts the entry and is followed by
    /// its `=>`.
    ArrayKey,
}

pub(super) struct StringArgumentContext<'a, 'call> {
    operator: Option<&'call Operator>,
    pub(super) callable: &'a str,
    pub(super) slot: ArgumentSlot<'a>,
    pub(super) shape: StringArgumentShape,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PhpLexState {
    Code,
    SingleQuoted,
    DoubleQuoted,
    LineComment,
    BlockComment,
}

/// Whether the literal is followed by an associative-array arrow.
pub(super) fn string_literal_is_array_key(content: &str, cursor: usize, quote: u8) -> bool {
    let bytes = content.as_bytes();
    let mut index = cursor;
    while index < bytes.len() {
        if bytes[index] == quote && !is_escaped(bytes, index) {
            let after_literal = skip_php_trivia(bytes, index + 1);
            return content[after_literal..].starts_with("=>");
        }
        index += 1;
    }
    false
}

pub(super) fn string_argument_context<'a, 'call>(
    content: &'a str,
    code: &'call CodeContext<'a>,
    cursor: usize,
    quote: u8,
) -> Option<StringArgumentContext<'a, 'call>> {
    let mut brackets = code.open_brackets.iter().rev();
    let innermost = brackets.next()?;
    if let Some(parent) = brackets.next()
        && let Some((callable, slot)) = array_argument_at(content, innermost, parent)
    {
        let shape = if !string_literal_is_array_key(content, cursor, quote) {
            StringArgumentShape::ArrayValue
        } else if code.code_before.ends_with(['[', '(', ',']) {
            StringArgumentShape::ArrayKey
        } else {
            // Part of a computed key, `'prefix' . 'po' => …`.
            return None;
        };
        return Some(StringArgumentContext {
            operator: parent.callee_operator.as_ref(),
            callable,
            slot,
            shape,
        });
    }

    let (callable, slot) = scalar_argument_at(content, code)?;
    Some(StringArgumentContext {
        operator: innermost.callee_operator.as_ref(),
        callable,
        slot,
        shape: StringArgumentShape::Scalar,
    })
}

pub(super) fn imported_item_target(
    item: &str,
    group_prefix: Option<&str>,
    expected_namespace: &str,
    candidates: &[&'static str],
    referenced_name: &str,
) -> Option<Option<&'static str>> {
    let mut words = item.split_whitespace();
    let imported_name = words.next()?;
    let alias = match words.next() {
        Some(as_keyword) if as_keyword.eq_ignore_ascii_case("as") => Some(words.next()?),
        Some(_) => return None,
        None => None,
    };
    if words.next().is_some() {
        return None;
    }

    let imported_name = imported_name.trim_start_matches('\\');
    let local_name =
        alias.unwrap_or_else(|| imported_name.rsplit('\\').next().unwrap_or(imported_name));
    if !local_name.eq_ignore_ascii_case(referenced_name) {
        return None;
    }

    let target = if let Some(prefix) = group_prefix {
        prefix
            .trim_start_matches('\\')
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(expected_namespace)
            .then(|| {
                candidates
                    .iter()
                    .copied()
                    .find(|candidate| imported_name.eq_ignore_ascii_case(candidate))
            })
            .flatten()
    } else {
        let (namespace, short) = imported_name
            .rsplit_once('\\')
            .unwrap_or(("", imported_name));
        namespace
            .eq_ignore_ascii_case(expected_namespace)
            .then(|| {
                candidates
                    .iter()
                    .copied()
                    .find(|candidate| short.eq_ignore_ascii_case(candidate))
            })
            .flatten()
    };
    Some(target)
}

/// Resolve one spelling against a small, fixed set of framework classes.
///
/// `Some` identifies the matched short name. `None` covers both an unknown
/// spelling and an explicit import of an unrelated class under the same local
/// name, which is important for rejecting namespace-local facade homonyms.
#[derive(Clone, Copy)]
pub(crate) struct ResolvedClassReference<'a> {
    pub(super) written: &'a str,
    pub(super) semantic: &'a str,
    pub(super) semantic_is_authoritative: bool,
}

pub(crate) fn resolve_known_class_reference(
    content: &str,
    reference: ResolvedClassReference<'_>,
    expected_namespace: &str,
    candidates: &[&'static str],
    allow_root_alias: bool,
    alias_shadowed: Option<&dyn Fn(&str) -> bool>,
) -> Option<&'static str> {
    let is_root_qualified = reference.written.starts_with('\\');
    let class_name = reference.semantic.trim_start_matches('\\');
    if class_name.contains('\\') {
        let (namespace, short) = class_name.rsplit_once('\\')?;
        return namespace
            .eq_ignore_ascii_case(expected_namespace)
            .then(|| {
                candidates
                    .iter()
                    .copied()
                    .find(|candidate| short.eq_ignore_ascii_case(candidate))
            })
            .flatten();
    }

    if reference.semantic_is_authoritative {
        if !allow_root_alias {
            return None;
        }
        let candidate = candidates
            .iter()
            .copied()
            .find(|candidate| class_name.eq_ignore_ascii_case(candidate))?;
        return (!alias_shadowed.is_some_and(|shadowed| shadowed(candidate))).then_some(candidate);
    }

    if !is_root_qualified {
        for statement in content.split(';') {
            let mut line_offset = 0usize;
            let mut clause = None;
            for line in statement.split_inclusive('\n') {
                let trimmed = line.trim_start();
                if trimmed
                    .get(..4)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("use "))
                {
                    let leading = line.len() - trimmed.len();
                    clause = Some(statement[line_offset + leading + 4..].trim());
                    break;
                }
                line_offset += line.len();
            }
            let Some(clause) = clause else {
                continue;
            };

            if let Some(open) = clause.find('{') {
                let Some(close) = clause.rfind('}') else {
                    continue;
                };
                let prefix = clause[..open].trim();
                let Some(members) = clause.get(open + 1..close) else {
                    continue;
                };
                if let Some(target) = members.split(',').find_map(|item| {
                    imported_item_target(
                        item,
                        Some(prefix),
                        expected_namespace,
                        candidates,
                        class_name,
                    )
                }) {
                    return target;
                }
            } else if let Some(target) = clause.split(',').find_map(|item| {
                imported_item_target(item, None, expected_namespace, candidates, class_name)
            }) {
                return target;
            }
        }
    }

    if !allow_root_alias
        || (!is_root_qualified && crate::text_scan::source_declares_namespace(content))
    {
        return None;
    }
    let candidate = candidates
        .iter()
        .copied()
        .find(|candidate| class_name.eq_ignore_ascii_case(candidate))?;
    (!alias_shadowed.is_some_and(|shadowed| shadowed(candidate))).then_some(candidate)
}

pub(super) fn config_resource_static_trigger(
    content: &str,
    reference: ResolvedClassReference<'_>,
    method: &str,
    alias_shadowed: Option<&dyn Fn(&str) -> bool>,
) -> Option<crate::laravel::symbol_map::resources::ResourceTriggerMatch> {
    if !crate::laravel::symbol_map::resources::static_method_may_trigger(method) {
        return None;
    }

    let facade = resolve_known_class_reference(
        content,
        reference,
        "Illuminate\\Support\\Facades",
        crate::laravel::symbol_map::resources::RESOURCE_FACADES,
        true,
        alias_shadowed,
    )?;
    crate::laravel::symbol_map::resources::static_method_trigger(facade, method)
}

pub(super) fn config_resource_attribute_trigger(
    content: &str,
    reference: ResolvedClassReference<'_>,
    alias_shadowed: Option<&dyn Fn(&str) -> bool>,
) -> Option<crate::laravel::symbol_map::resources::ResourceTriggerMatch> {
    let attribute = resolve_known_class_reference(
        content,
        reference,
        "Illuminate\\Container\\Attributes",
        crate::laravel::symbol_map::resources::RESOURCE_ATTRIBUTES,
        false,
        alias_shadowed,
    )?;
    crate::laravel::symbol_map::resources::attribute_trigger(attribute)
}

fn is_laravel_facade_reference(
    content: &str,
    reference: ResolvedClassReference<'_>,
    facade: &'static str,
    alias_shadowed: Option<&dyn Fn(&str) -> bool>,
) -> bool {
    resolve_known_class_reference(
        content,
        reference,
        "Illuminate\\Support\\Facades",
        &[facade],
        true,
        alias_shadowed,
    )
    .is_some()
}

/// Whether the receiver of a static `string` call names the Lang facade.
pub(in crate::laravel::completion) fn is_lang_string_receiver(
    content: &str,
    operator: &Operator,
    resolved_names: Option<&crate::names::OwnedResolvedNames>,
    alias_shadowed: Option<&dyn Fn(&str) -> bool>,
) -> bool {
    let before_colons = &content[..operator.code_before];
    // PHP accepts every non-ASCII byte in a name, including the first one.
    let before_class = before_colons.trim_end_matches(|c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '\\') || !c.is_ascii()
    });
    let written = &before_colons[before_class.len()..];
    if written.is_empty() || before_class.ends_with('$') {
        return false;
    }
    let reference = semantic_class_reference(written, before_class.len(), resolved_names);
    // A property has no resolved class name. Keep the fallback for an
    // unfinished call from reading the property as an imported alias.
    if !reference.semantic_is_authoritative && follows_member_access(content, before_class) {
        return false;
    }
    is_laravel_facade_reference(content, reference, "Lang", alias_shadowed)
}

fn follows_member_access(content: &str, prefix: &str) -> bool {
    let mut code = prefix.trim_end();
    if code.ends_with("*/") || prefix[code.len()..].contains(['\r', '\n']) {
        crate::parser::with_comments(content, |comments| {
            let above = comments.partition_point(|comment| comment.end as usize <= prefix.len());
            for comment in comments[..above].iter().rev() {
                if (comment.end as usize) < code.len() {
                    break;
                }
                code = content[..comment.start as usize].trim_end();
            }
        });
    }
    code.ends_with("->") || code.ends_with("::")
}

#[inline]
pub(crate) fn semantic_class_reference<'a>(
    written: &'a str,
    offset: usize,
    resolved_names: Option<&'a crate::names::OwnedResolvedNames>,
) -> ResolvedClassReference<'a> {
    match resolved_names.and_then(|names| names.get(offset as u32)) {
        Some(name) => ResolvedClassReference {
            written,
            semantic: name,
            semantic_is_authoritative: true,
        },
        None => ResolvedClassReference {
            written,
            semantic: written,
            semantic_is_authoritative: false,
        },
    }
}

/// Find the top-level statement boundary before a fluent receiver chain.
/// Newlines are ordinary PHP whitespace, while semicolons and braces inside
/// balanced calls/closures belong to the receiver expression itself.
pub(super) fn receiver_chain_start(prefix: &str) -> usize {
    let bytes = prefix.as_bytes();
    let mut boundary = 0usize;
    let mut round = 0usize;
    let mut square = 0usize;
    let mut offsets = CodeOffsets::new(bytes);

    while let Some(index) = offsets.next() {
        let rest = &bytes[index..];
        let open_or_close_tag = if rest
            .get(..5)
            .is_some_and(|tag| tag.eq_ignore_ascii_case(b"<?php"))
        {
            5
        } else if rest.starts_with(b"<?=") {
            3
        } else if rest.starts_with(b"?>") {
            2
        } else {
            0
        };
        if open_or_close_tag > 0 {
            boundary = index + open_or_close_tag;
            offsets.skip_to(boundary);
            continue;
        }
        match bytes[index] {
            b'(' => round += 1,
            b')' if round > 0 => round -= 1,
            b'[' => square += 1,
            b']' if square > 0 => square -= 1,
            b';' | b'{' | b'}' if round == 0 && square == 0 => boundary = index + 1,
            _ => {}
        }
    }

    boundary
}

/// What a middleware string is typing: the alias or group name before any
/// `:`, or a guard of `auth:`.
pub(super) fn middleware_completion_context(prefix: &str) -> Option<(StringKeyKind, &str, usize)> {
    let Some(colon) = prefix.find(':') else {
        // A class name is completed by class completion.
        return (!prefix.contains('\\')).then_some((StringKeyKind::Middleware, prefix, 0));
    };
    let alias = &prefix[..=colon];
    if alias == "throttle:" {
        let name = &prefix[colon + 1..];
        return crate::laravel::virtual_members::rate_limiters::is_named_throttle_parameter(name)
            .then_some((StringKeyKind::RateLimiter, name, colon + 1));
    }
    if alias != "auth:" {
        return None;
    }
    let resource = crate::laravel::symbol_map::resources::middleware_resource(alias)?;

    let payload = &prefix[colon + 1..];
    let raw_current = payload
        .rsplit_once(',')
        .map_or(payload, |(_, current)| current);
    let current = raw_current.trim_start();
    let start = prefix.len().saturating_sub(raw_current.len());
    Some((StringKeyKind::ConfigResource(resource), current, start))
}

pub(super) fn chain_starts_at_laravel_facade(
    content: &str,
    chain: &str,
    chain_offset: usize,
    resolved_names: Option<&crate::names::OwnedResolvedNames>,
    facade: &'static str,
    alias_shadowed: Option<&dyn Fn(&str) -> bool>,
) -> bool {
    let bytes = chain.as_bytes();
    let mut class_start = 0usize;
    while class_start < bytes.len() && bytes[class_start].is_ascii_whitespace() {
        class_start += 1;
    }
    let mut class_end = class_start;
    while class_end < bytes.len()
        && (bytes[class_end].is_ascii_alphanumeric() || matches!(bytes[class_end], b'_' | b'\\'))
    {
        class_end += 1;
    }
    if class_start == class_end {
        return false;
    }
    let mut colons = class_end;
    while colons < bytes.len() && bytes[colons].is_ascii_whitespace() {
        colons += 1;
    }
    if bytes.get(colons..colons + 2) != Some(b"::") {
        return false;
    }

    let written = &chain[class_start..class_end];
    let reference = semantic_class_reference(written, chain_offset + class_start, resolved_names);
    is_laravel_facade_reference(content, reference, facade, alias_shadowed)
        && is_method_chain_suffix(&chain[colons + 2..])
}

/// Whether everything after a top-level `Facade::` token remains on the same
/// receiver spine. Nested arguments may contain arbitrary PHP; at top level
/// only identifiers, calls, and static/instance chain operators are valid.
pub(super) fn is_method_chain_suffix(suffix: &str) -> bool {
    let bytes = suffix.as_bytes();
    let mut round = 0usize;
    let mut square = 0usize;
    let mut curly = 0usize;
    let mut state = PhpLexState::Code;
    let mut instance_links = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        match state {
            PhpLexState::SingleQuoted => {
                if byte == b'\'' && !is_escaped(bytes, index) {
                    state = PhpLexState::Code;
                }
                index += 1;
                continue;
            }
            PhpLexState::DoubleQuoted => {
                if byte == b'"' && !is_escaped(bytes, index) {
                    state = PhpLexState::Code;
                }
                index += 1;
                continue;
            }
            PhpLexState::LineComment => {
                if byte == b'\n' || byte == b'\r' {
                    state = PhpLexState::Code;
                }
                index += 1;
                continue;
            }
            PhpLexState::BlockComment => {
                if byte == b'*' && bytes.get(index + 1) == Some(&b'/') {
                    state = PhpLexState::Code;
                    index += 2;
                } else {
                    index += 1;
                }
                continue;
            }
            PhpLexState::Code => {}
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'/') {
            state = PhpLexState::LineComment;
            index += 2;
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            state = PhpLexState::BlockComment;
            index += 2;
            continue;
        }
        if byte == b'#' && bytes.get(index + 1) != Some(&b'[') {
            state = PhpLexState::LineComment;
            index += 1;
            continue;
        }
        if round > 0 || square > 0 || curly > 0 {
            match byte {
                b'\'' => state = PhpLexState::SingleQuoted,
                b'"' => state = PhpLexState::DoubleQuoted,
                b'(' => round += 1,
                b')' if round > 0 => round -= 1,
                b'[' => square += 1,
                b']' if square > 0 => square -= 1,
                b'{' => curly += 1,
                b'}' if curly > 0 => curly -= 1,
                _ => {}
            }
            index += 1;
            continue;
        }

        match byte {
            b if b.is_ascii_alphanumeric() || matches!(b, b'_' | b' ' | b'\t' | b'\r' | b'\n') => {
                index += 1;
            }
            b'(' => {
                round = 1;
                index += 1;
            }
            b'[' => {
                square = 1;
                index += 1;
            }
            b'{' => {
                curly = 1;
                index += 1;
            }
            b':' if bytes.get(index + 1) == Some(&b':') => index += 2,
            b'-' if bytes.get(index + 1) == Some(&b'>') => {
                instance_links += 1;
                if instance_links > crate::laravel::symbol_map::resources::FACADE_CHAIN_DEPTH {
                    return false;
                }
                index += 2;
            }
            b'?' if bytes.get(index + 1) == Some(&b'-') && bytes.get(index + 2) == Some(&b'>') => {
                instance_links += 1;
                if instance_links > crate::laravel::symbol_map::resources::FACADE_CHAIN_DEPTH {
                    return false;
                }
                index += 3;
            }
            _ => return false,
        }
    }
    matches!(state, PhpLexState::Code | PhpLexState::LineComment)
        && round == 0
        && square == 0
        && curly == 0
}

/// Detect if the cursor is inside a supported string argument of a Laravel
/// helper or facade call. Returns the key kind and the prefix typed so far.
#[cfg(test)]
pub(super) fn detect_laravel_string_key_context(
    content: &str,
    position: Position,
) -> Option<LaravelStringKeyContext<'_>> {
    let cursor_offset = position_to_offset(content, position) as usize;
    let code = crate::completion::source::code_context::code_context_at(content, cursor_offset)?;
    detect_laravel_string_key_context_inner(content, position, &code, None, None, None, &|_, _| {
        false
    })
}

/// `code` is the lexical position of `position`
/// ([`code_context_at`](crate::completion::source::code_context::code_context_at)).
pub(super) fn detect_laravel_string_key_context_inner<'a>(
    content: &'a str,
    position: Position,
    code: &CodeContext<'a>,
    resolved_names: Option<&'a crate::names::OwnedResolvedNames>,
    indexed_function_exists: Option<&dyn Fn(&str) -> bool>,
    alias_shadowed: Option<&dyn Fn(&str) -> bool>,
    receiver_is: &dyn Fn(&Operator, ReceiverClass) -> bool,
) -> Option<LaravelStringKeyContext<'a>> {
    let cursor_offset = position_to_offset(content, position) as usize;
    let (quote_pos, quote) = code.open_string?;
    let literal_start = quote_pos + 1;
    let literal = content.get(literal_start..cursor_offset)?;

    // ── Locate the call argument that owns this string ─────────────
    let before_quote = code.code_before;
    let argument = string_argument_context(content, code, cursor_offset, quote as u8)?;
    let before_paren = argument.callable;

    // ── Extract the function/method name ────────────────────────────
    let bp_bytes = before_paren.as_bytes();
    let mut name_start = bp_bytes.len();
    while name_start > 0
        && (bp_bytes[name_start - 1].is_ascii_alphanumeric() || bp_bytes[name_start - 1] == b'_')
    {
        name_start -= 1;
    }
    if name_start == bp_bytes.len() {
        return None;
    }

    let call = StringCall {
        content,
        before_quote,
        before_paren,
        name_start,
        name: &before_paren[name_start..],
        literal,
        argument,
        resolved_names,
        indexed_function_exists,
        alias_shadowed,
        receiver_is,
    };
    let before_name = before_paren[..name_start].trim_end();
    let key = if call.name.eq_ignore_ascii_case("string")
        && let Some(operator) = call.argument.operator
        && operator.is_static
        && is_lang_string_receiver(content, operator, resolved_names, alias_shadowed)
    {
        (call.argument.slot.is_first_or_named("key")
            && call.argument.shape == StringArgumentShape::Scalar)
            .then_some(StringKey::Whole(StringKeyKind::Trans))?
    } else if let Some(before_colons) = before_name.strip_suffix("::") {
        static_call_key(&call, before_colons.trim_end())?
    } else if let Some(receiver) = before_name
        .strip_suffix("?->")
        .or_else(|| before_name.strip_suffix("->"))
    {
        instance_call_key(&call, receiver.trim_end(), before_name)?
    } else if let Some(attr_start) = attribute_class_start(before_paren, name_start) {
        attribute_key(&call, attr_start)?
    } else if let Some(key) = instantiation_key(&call) {
        key
    } else {
        StringKey::Whole(function_call_key(&call)?)
    };

    let (kind, prefix, content_start_offset) = match key {
        StringKey::Whole(kind) => (kind, literal, literal_start),
        StringKey::Middleware {
            kind,
            prefix,
            start,
        } => (kind, prefix, literal_start + start),
    };
    Some(LaravelStringKeyContext {
        kind,
        prefix,
        content_start_offset,
    })
}

/// The call a string argument is passed to, as the text before the string
/// spells it.
struct StringCall<'a, 'f> {
    content: &'a str,
    /// The code before the string's opening quote, with trailing
    /// whitespace and comments cut off.
    before_quote: &'a str,
    /// The text before the call's `(`.
    before_paren: &'a str,
    /// Where the function or method name starts in `before_paren`.
    name_start: usize,
    /// The function or method name.
    name: &'a str,
    /// The literal typed so far, up to the cursor.
    literal: &'a str,
    argument: StringArgumentContext<'a, 'f>,
    resolved_names: Option<&'a crate::names::OwnedResolvedNames>,
    indexed_function_exists: Option<&'f dyn Fn(&str) -> bool>,
    alias_shadowed: Option<&'f dyn Fn(&str) -> bool>,
    /// Confirms the type of the receiver before this call's access operator.
    receiver_is: &'f dyn Fn(&Operator, ReceiverClass) -> bool,
}

impl StringCall<'_, '_> {
    fn has_receiver(&self, class: ReceiverClass) -> bool {
        self.argument
            .operator
            .is_some_and(|op| (self.receiver_is)(op, class))
    }

    /// Whether the string can name a `kind` in the shape it was written in:
    /// as a scalar, as a bare entry of a list the call takes (a value under
    /// `'key' =>` is not one), or as a key of an array whose keys are the
    /// names.
    fn shape_fits(&self, kind: &StringKeyKind) -> bool {
        self.shape_fits_with(
            argument_takes_name_list(kind, self.name),
            argument_takes_name_keys(kind, self.name),
        )
    }

    /// [`Self::shape_fits`] for a call that takes a list of names when
    /// `takes_list`, and names them in its array's keys when `takes_keys`.
    fn shape_fits_with(&self, takes_list: bool, takes_keys: bool) -> bool {
        match self.argument.shape {
            StringArgumentShape::Scalar => true,
            // A bare entry is also a key whose `=>` is not typed yet.
            StringArgumentShape::ArrayValue => {
                (takes_list || takes_keys) && !self.before_quote.ends_with("=>")
            }
            StringArgumentShape::ArrayKey => takes_keys,
        }
    }
}

/// What a string argument names, and which part of the literal is the key
/// being typed.
enum StringKey<'a> {
    /// The whole literal typed so far is the key.
    Whole(StringKeyKind),
    /// The key is the part of a middleware string after its `alias:`.
    Middleware {
        kind: StringKeyKind,
        prefix: &'a str,
        start: usize,
    },
}

/// The middleware key a `->middleware('auth:…')` string is typing, or the
/// alias itself.
fn middleware_key(literal: &str) -> Option<StringKey<'_>> {
    let (kind, prefix, start) = middleware_completion_context(literal)?;
    Some(StringKey::Middleware {
        kind,
        prefix,
        start,
    })
}

/// A string inside a PHP attribute's arguments: `#[Config('app.name')]`,
/// grouped attributes, and fully-qualified container attributes.
fn attribute_key<'a>(call: &StringCall<'a, '_>, attr_start: usize) -> Option<StringKey<'a>> {
    let written_class = &call.before_paren[attr_start..];
    let reference = semantic_class_reference(written_class, attr_start, call.resolved_names);
    let slot = call.argument.slot;
    if call.argument.shape != StringArgumentShape::ArrayKey
        && slot.is_first_or_named("middleware")
        && resolve_known_class_reference(
            call.content,
            reference,
            "Illuminate\\Routing\\Attributes\\Controllers",
            &["Middleware", "WithoutMiddleware"],
            false,
            call.alias_shadowed,
        )
        .is_some()
    {
        return middleware_key(call.literal);
    }
    if call.argument.shape != StringArgumentShape::Scalar {
        return None;
    }
    let kind = if resolve_known_class_reference(
        call.content,
        reference,
        "Illuminate\\Container\\Attributes",
        &["Config"],
        false,
        call.alias_shadowed,
    )
    .is_some()
    {
        slot.is_first_or_named("key")
            .then_some(StringKeyKind::Config)
    } else if let Some(trigger) =
        config_resource_attribute_trigger(call.content, reference, call.alias_shadowed)
    {
        slot.is_first_or_named(trigger.argument)
            .then_some(StringKeyKind::ConfigResource(trigger.kind))
    } else if resolve_known_class_reference(
        call.content,
        reference,
        "Illuminate\\Foundation\\Http\\Attributes",
        &["RedirectToRoute"],
        false,
        call.alias_shadowed,
    )
    .is_some()
    {
        (slot == ArgumentSlot::Positional(0)).then_some(StringKeyKind::Route)
    } else {
        None
    };
    kind.map(StringKey::Whole)
}

/// A string passed to a static call: `Config::get('…')`,
/// `Storage::disk('…')`, `Route::view('/about', '…')`.
fn static_call_key<'a>(call: &StringCall<'a, '_>, before_colons: &'a str) -> Option<StringKey<'a>> {
    let bc_bytes = before_colons.as_bytes();
    let mut cls_start = bc_bytes.len();
    while cls_start > 0
        && (bc_bytes[cls_start - 1].is_ascii_alphanumeric()
            || bc_bytes[cls_start - 1] == b'_'
            || bc_bytes[cls_start - 1] == b'\\')
    {
        cls_start -= 1;
    }
    let written_class = &before_colons[cls_start..];
    let reference = semantic_class_reference(written_class, cls_start, call.resolved_names);
    let slot = call.argument.slot;

    if let Some(trigger) =
        config_resource_static_trigger(call.content, reference, call.name, call.alias_shadowed)
    {
        let shape_fits = match call.argument.shape {
            StringArgumentShape::Scalar => trigger.shape.accepts_scalar(),
            StringArgumentShape::ArrayValue => trigger.shape.accepts_array(),
            StringArgumentShape::ArrayKey => false,
        };
        return (slot.is_first_or_named(trigger.argument) && shape_fits).then_some(
            StringKey::Whole(StringKeyKind::ConfigResource(trigger.kind)),
        );
    }
    if is_middleware_method(call.name)
        && slot.is_first_or_named("middleware")
        && call.argument.shape != StringArgumentShape::ArrayKey
        && is_laravel_facade_reference(call.content, reference, "Route", call.alias_shadowed)
    {
        return middleware_key(call.literal);
    }

    // Classified by the class as written, the way the symbol map classifies
    // the finished call. Resource triggers resolve semantic aliases exactly;
    // an unrelated `Vendor\Config as Foo` must not make `Foo::get()` read as
    // Laravel Config.
    let ArgumentSlot::Positional(index) = slot else {
        return None;
    };
    let clean_class = written_class.trim_start_matches('\\');
    if call.argument.shape != StringArgumentShape::Scalar
        && let Some(kind) = facade_static_call_array_key_kind(clean_class, call.name, index)
    {
        return call.shape_fits(&kind).then_some(StringKey::Whole(kind));
    }
    let kind = facade_static_call_arg_kind(clean_class, call.name, index)?;
    call.shape_fits(&kind).then_some(StringKey::Whole(kind))
}

/// A string passed to an instance method call: `redirect()->route('…')`,
/// `$user->can('…')`, `view()->renderWhen($ok, '…')`.
///
/// `receiver` is the text before the call's `->`, and `before_name` the
/// same text with the `->` itself.
fn instance_call_key<'a>(
    call: &StringCall<'a, '_>,
    receiver: &'a str,
    before_name: &'a str,
) -> Option<StringKey<'a>> {
    let receiver = TextReceiver {
        call,
        receiver,
        before_name,
        chain_start: OnceCell::new(),
    };
    let slot = call.argument.slot;
    if is_middleware_method(call.name)
        && slot.is_first_or_named("middleware")
        && call.argument.shape != StringArgumentShape::ArrayKey
        && (receiver.roots_at_route()
            || (receiver.is_this()
                && call.name.eq_ignore_ascii_case("middleware")
                && call.has_receiver(ReceiverClass::LaravelControllerMiddleware(
                    MiddlewarePart::Alias,
                ))))
    {
        return middleware_key(call.literal);
    }
    let index = match slot {
        ArgumentSlot::Positional(index) => index,
        ArgumentSlot::Named("path")
            if crate::laravel::symbol_map::extraction::is_url_asset_method(call.name) =>
        {
            0
        }
        ArgumentSlot::Named("command")
            if crate::laravel::symbol_map::extraction::is_schedule_command_method(call.name) =>
        {
            0
        }
        ArgumentSlot::Named("abilities")
            if is_can_method(call.name) && !receiver.roots_at_route() =>
        {
            0
        }
        ArgumentSlot::Named(_) => return None,
    };
    let kind = instance_method_arg_kind(call.name, index, &receiver)?;
    call.shape_fits(&kind).then_some(StringKey::Whole(kind))
}

/// A string passed to a constructor: the `new Middleware('auth')` a
/// controller's static `middleware()` returns.
fn instantiation_key<'a>(call: &StringCall<'a, '_>) -> Option<StringKey<'a>> {
    if call.argument.shape == StringArgumentShape::ArrayKey {
        return None;
    }
    let bp_bytes = call.before_paren.as_bytes();
    let mut class_start = call.name_start;
    while class_start > 0
        && (bp_bytes[class_start - 1].is_ascii_alphanumeric()
            || matches!(bp_bytes[class_start - 1], b'_' | b'\\'))
    {
        class_start -= 1;
    }
    let before_class = call.before_paren[..class_start].trim_end();
    let keyword_start = before_class.len().checked_sub(3)?;
    if !before_class
        .get(keyword_start..)?
        .eq_ignore_ascii_case("new")
        || before_class
            .get(..keyword_start)?
            .bytes()
            .next_back()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return None;
    }
    let written_class = &call.before_paren[class_start..];
    let reference = semantic_class_reference(written_class, class_start, call.resolved_names);
    if call.argument.shape == StringArgumentShape::Scalar
        && call.argument.slot.is_first_or_named("limiterName")
        && resolve_known_class_reference(
            call.content,
            reference,
            "Illuminate\\Queue\\Middleware",
            &["RateLimited", "RateLimitedWithRedis"],
            false,
            call.alias_shadowed,
        )
        .is_some()
    {
        return Some(StringKey::Whole(StringKeyKind::RateLimiter));
    }
    if !call.argument.slot.is_first_or_named("middleware") {
        return None;
    }
    resolve_known_class_reference(
        call.content,
        reference,
        "Illuminate\\Routing\\Controllers",
        &["Middleware"],
        false,
        call.alias_shadowed,
    )?;
    middleware_key(call.literal)
}

/// A string passed to a function: `route('…')`, `config('…')`, and the
/// markers Blade directives lower to.
fn function_call_key(call: &StringCall<'_, '_>) -> Option<StringKeyKind> {
    let slot = call.argument.slot;
    let bp_bytes = call.before_paren.as_bytes();
    let mut callable_start = call.name_start;
    while callable_start > 0
        && (bp_bytes[callable_start - 1].is_ascii_alphanumeric()
            || matches!(bp_bytes[callable_start - 1], b'_' | b'\\'))
    {
        callable_start -= 1;
    }
    let written_function = &call.before_paren[callable_start..];
    let kind = if let Some(trigger) = crate::laravel::symbol_map::resources::auth_helper_trigger(
        call.content,
        written_function,
        callable_start as u32,
        call.resolved_names,
        call.indexed_function_exists,
    ) {
        slot.is_first_or_named(trigger.argument)
            .then_some(StringKeyKind::ConfigResource(trigger.kind))?
    } else if slot == ArgumentSlot::Positional(0) {
        helper_function_first_arg_kind(call.name)?
    } else if slot == ArgumentSlot::Positional(1)
        && call
            .name
            .eq_ignore_ascii_case(crate::blade::markers::VIEW_WHEN)
    {
        StringKeyKind::View
    } else {
        return None;
    };
    call.shape_fits_with(
        helper_function_accepts_name_list(call.name),
        argument_takes_name_keys(&kind, call.name),
    )
    .then_some(kind)
}

/// The receiver of an instance method call, read from the text before its
/// `->`.  Each fact is worked out only when a method name asks for it.
struct TextReceiver<'a, 'c, 'f> {
    call: &'c StringCall<'a, 'f>,
    /// Everything before the `->`, back to the start of the file.
    receiver: &'a str,
    /// `receiver` with the call's own `->`, which counts as a link of the
    /// chain a facade root is looked for down.
    before_name: &'a str,
    /// Where the statement the receiver chain is part of starts, found the
    /// first time a facade root is asked about: only the text back to it is
    /// searched, since an unrelated `Gate::` far above would false-positive.
    chain_start: OnceCell<usize>,
}

impl TextReceiver<'_, '_, '_> {
    /// Whether the receiver chain starts at a static call on the Laravel
    /// facade `facade`.
    fn chain_roots_at(&self, facade: &'static str) -> bool {
        let start = *self
            .chain_start
            .get_or_init(|| receiver_chain_start(self.before_name));
        chain_starts_at_laravel_facade(
            self.call.content,
            &self.before_name[start..],
            start,
            self.call.resolved_names,
            facade,
            self.call.alias_shadowed,
        )
    }
}

impl MethodReceiver for TextReceiver<'_, '_, '_> {
    fn is_this(&self) -> bool {
        self.receiver.ends_with("$this")
    }

    // The class the call is typed into may not parse yet, so `$this` reads
    // as a console command and a mailable alike: a stray suggestion in a
    // class that turns out to take neither costs less than a missing one.
    fn is_console_command(&self) -> bool {
        self.is_this()
    }

    fn is_mailable(&self) -> bool {
        self.is_this()
    }

    /// Consult the type engine only when the spelling leaves the actor unknown.
    fn is_user_like(&self) -> bool {
        let tail = self
            .receiver
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        tail.get(tail.len().saturating_sub(4)..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case("user"))
            || self
                .receiver
                .get(self.receiver.len().saturating_sub(6)..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case("user()"))
            || (self.call.argument.slot.is_first_or_named("abilities")
                && self.call.shape_fits(&StringKeyKind::GateAbility)
                && self.call.has_receiver(ReceiverClass::LaravelAuthorizable))
    }

    fn roots_at_gate(&self) -> bool {
        self.chain_roots_at("Gate")
    }

    fn roots_at_route(&self) -> bool {
        self.chain_roots_at("Route")
    }

    fn is_route_name_helper(&self) -> bool {
        ["redirect", "url", "response"]
            .iter()
            .any(|helper| ends_with_bare_helper_call(self.receiver, helper))
    }

    fn is_view_factory(&self) -> bool {
        ends_with_bare_helper_call(self.receiver, "view")
    }

    fn is_config_repository(&self) -> bool {
        ends_with_bare_helper_call(self.receiver, "config")
            || ends_with_container_entry(self.receiver, "config")
    }

    fn is_url_generator(&self) -> bool {
        ends_with_bare_helper_call(self.receiver, "url")
            || self.call.has_receiver(ReceiverClass::LaravelUrlGenerator)
    }

    fn is_schedule(&self) -> bool {
        self.call.has_receiver(ReceiverClass::LaravelSchedule)
    }

    fn is_container(&self) -> bool {
        ends_with_container(self.receiver)
    }
}

/// Whether `text` ends with the service container: `app()`, `$app`, or
/// `$this->app`.
fn ends_with_container(text: &str) -> bool {
    ends_with_bare_helper_call(text, "app")
        || text.ends_with("$this->app")
        || text.ends_with("$app")
}

/// Whether `text` ends with the entry `key` taken out of the container:
/// `$this->app['config']`, `$app->make('config')`, `app('config')`, or
/// `resolve('config')`.
fn ends_with_container_entry(text: &str, key: &str) -> bool {
    let before_key = |text: &str, close: char| {
        let quoted = text.strip_suffix(close)?.trim_end();
        let quote = quoted
            .chars()
            .next_back()
            .filter(|c| matches!(c, '\'' | '"'))?;
        let before = quoted
            .strip_suffix(quote)?
            .strip_suffix(key)?
            .strip_suffix(quote)?;
        Some(before.trim_end().len())
    };
    if let Some(end) = before_key(text, ']') {
        return text[..end]
            .strip_suffix('[')
            .is_some_and(|container| ends_with_container(container.trim_end()));
    }
    let Some(before_open) = before_key(text, ')').and_then(|end| text[..end].strip_suffix('('))
    else {
        return false;
    };
    let before_open = before_open.trim_end();
    if ends_with_function_name(before_open, "app")
        || ends_with_function_name(before_open, "resolve")
    {
        return true;
    }
    let name_start = scan_ident_backward(before_open.as_bytes(), before_open.len());
    let (before_name, name) = before_open.split_at(name_start);
    (name.eq_ignore_ascii_case("make") || name.eq_ignore_ascii_case("makeWith"))
        && before_name
            .trim_end()
            .strip_suffix("->")
            .is_some_and(|container| ends_with_container(container.trim_end()))
}

/// Whether `text` ends with a call to the function `name` that passes no
/// arguments, `name()` or `\name()`, rather than a method of that name.
fn ends_with_bare_helper_call(text: &str, name: &str) -> bool {
    let Some(before_close) = text.strip_suffix(')') else {
        return false;
    };
    let Some(before_open) = before_close.trim_end().strip_suffix('(') else {
        return false;
    };
    ends_with_function_name(before_open.trim_end(), name)
}

/// Whether `text` ends with the name of the function `name` being called,
/// `name` or `\name`, rather than a method of that name.
fn ends_with_function_name(text: &str, name: &str) -> bool {
    let name_start = scan_ident_backward(text.as_bytes(), text.len());
    if !text[name_start..].eq_ignore_ascii_case(name) {
        return false;
    }
    let before_name = text[..name_start]
        .strip_suffix('\\')
        .unwrap_or(&text[..name_start])
        .trim_end();
    !(before_name.ends_with("->")
        || before_name.ends_with("::")
        || before_name.ends_with('$')
        || before_name.ends_with("new")
        || before_name.ends_with("function"))
}
