//! Completion of the values a `match` arm can still cover.
//!
//! At the start of an arm's condition, `match ($genre) { Genre::Fiction
//! => …, | }` offers the cases of the subject's enum (or the literals of
//! its literal union) that no arm names yet.  The position is read from
//! the text, since the arm being typed rarely parses.

use tower_lsp_server::gen_lsp_types::CompletionItem;

use crate::Backend;
use crate::completion::expected_values::ValueSite;
use crate::text_position::position_to_byte_offset;
use crate::text_scan::{
    ScanStep, find_matching_backward, scan_top_level_backward, split_top_level_arrow,
    split_top_level_commas, top_level_commas,
};

/// A cursor at the start of a `match` arm's condition.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MatchArmSite<'a> {
    /// The subject expression between the `match` parentheses.
    pub subject: &'a str,
    /// The byte offset of the `match` keyword.
    pub match_offset: usize,
    /// The conditions the arms before the cursor already list.
    pub conditions: Vec<&'a str>,
    /// Whether the word being typed follows a `\`.
    pub after_backslash: bool,
}

/// The `match` arm condition the cursor at byte `cursor` starts, if any.
pub(crate) fn detect_match_arm(content: &str, cursor: usize) -> Option<MatchArmSite<'_>> {
    let bytes = content.as_bytes();
    let cursor = cursor.min(bytes.len());
    let mut word_start = crate::text_scan::scan_ident_backward(bytes, cursor);
    let after_backslash = word_start > 0 && bytes[word_start - 1] == b'\\';
    if after_backslash {
        word_start -= 1;
        // A qualified name (`App\Ge`) is not offered values.
        if word_start > 0 && crate::text_scan::is_ident_byte(bytes[word_start - 1]) {
            return None;
        }
    }
    let before = &content[..word_start];

    // The nearest unclosed `{`, with nothing but other arms between it
    // and the cursor.  An `=>` after the last comma means the cursor is in
    // an arm's result, and a `(`, `[` or `;` that it is not in a `match`
    // body at all.
    let mut after_comma = false;
    let brace = scan_top_level_backward(before.as_bytes(), |bytes, i| match bytes[i] {
        b'{' => ScanStep::Stop,
        b'(' | b'[' | b';' => ScanStep::Abort,
        b',' => {
            after_comma = true;
            ScanStep::Skip(1)
        }
        b'>' if i > 0 && bytes[i - 1] == b'=' && !after_comma => ScanStep::Abort,
        _ => ScanStep::Skip(1),
    })?;

    let body = &content[brace + 1..word_start];
    let current = top_level_commas(body)
        .last()
        .map_or(body, |c| &body[c + 1..]);
    if !current.trim().is_empty() {
        return None;
    }

    let head = content[..brace].trim_end();
    if !head.ends_with(')') {
        return None;
    }
    let close = head.len() - 1;
    let open = find_matching_backward(content, close, b'(', b')')?;
    let keyword = content[..open].trim_end();
    let match_offset = keyword.len().checked_sub(5)?;
    let is_match = keyword
        .get(match_offset..)
        .is_some_and(|word| word.eq_ignore_ascii_case("match"))
        && (match_offset == 0 || !crate::text_scan::is_ident_byte(bytes[match_offset - 1]));
    if !is_match {
        return None;
    }
    let subject = content[open + 1..close].trim();
    if subject.is_empty() {
        return None;
    }

    let conditions = split_top_level_commas(body)
        .into_iter()
        .map(|part| {
            split_top_level_arrow(part)
                .map_or(part, |(key, _)| key)
                .trim()
        })
        .filter(|condition| !condition.is_empty() && !condition.eq_ignore_ascii_case("default"))
        .collect();

    Some(MatchArmSite {
        subject,
        match_offset,
        conditions,
        after_backslash,
    })
}

impl Backend {
    /// Completion items for the values the `match` arm the cursor starts
    /// can still cover: the ones the subject's type allows that no arm
    /// before the cursor lists.
    pub(crate) fn match_arm_items(&self, site: &ValueSite<'_>) -> Vec<CompletionItem> {
        let cursor = position_to_byte_offset(site.content, site.position);
        let Some(arm) = detect_match_arm(site.content, cursor) else {
            return Vec::new();
        };
        // The subject's type where the `match` starts, before any arm
        // narrows it.
        let loaders = self.file_loaders(site.ctx);
        let rctx = loaders.resolution_ctx_at(site.content, arm.match_offset as u32);
        let Some(ty) = Self::resolve_arg_text_to_type(arm.subject, &rctx) else {
            return Vec::new();
        };
        let mut values = self.type_values(&ty, site.ctx);
        values.retain(|value| {
            !arm.conditions
                .iter()
                .any(|condition| value.is_written_as(condition))
        });
        self.type_value_items(&values, site, arm.after_backslash, "Unmatched value")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_marker(text: &str) -> Option<MatchArmSite<'static>> {
        let cursor = text.find('|').unwrap();
        let source: &'static str =
            Box::leak(format!("{}{}", &text[..cursor], &text[cursor + 1..]).into_boxed_str());
        detect_match_arm(source, cursor)
    }

    #[test]
    fn new_arm_after_existing_ones() {
        let site = at_marker(
            "<?php match ($g) {\n A::X => 1,\n A::Y, A::Z => [1, 2],\n default => 3,\n Gen|",
        );
        let site = site.unwrap();
        assert_eq!(site.subject, "$g");
        assert_eq!(site.match_offset, 6);
        assert_eq!(site.conditions, ["A::X", "A::Y", "A::Z"]);
        assert!(!site.after_backslash);
    }

    #[test]
    fn first_arm_and_second_condition() {
        assert!(at_marker("<?php $x = match ($this->kind()) { | };").is_some());
        let site = at_marker("<?php match ($g) { 'a', | => 1 };").unwrap();
        assert_eq!(site.conditions, ["'a'"]);
        assert!(at_marker("<?php match ($g) { \\|").unwrap().after_backslash);
    }

    #[test]
    fn not_an_arm_condition() {
        // In an arm's result.
        assert!(at_marker("<?php match ($g) { 'a' => |").is_none());
        assert!(at_marker("<?php match ($g) { 'a' => fo|").is_none());
        // In a block that is not a `match` body.
        assert!(at_marker("<?php function f($g) { |").is_none());
        assert!(at_marker("<?php if ($g) { |").is_none());
        assert!(at_marker("<?php rematch ($g) { |").is_none());
        // Inside a condition's own brackets, or after a qualified name.
        assert!(at_marker("<?php match ($g) { foo(|").is_none());
        assert!(at_marker("<?php match ($g) { App\\Ge|").is_none());
    }
}
