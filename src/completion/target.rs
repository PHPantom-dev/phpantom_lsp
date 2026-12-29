//! Completion target extraction.
//!
//! This module contains the logic for detecting the access operator (`->` or
//! `::`) before the cursor and extracting the textual subject to its left
//! (e.g. `$this`, `self`, `$var`, `$this->prop`, `ClassName`).
//!
//! The low-level subject extraction helpers (walking backwards through
//! characters to find variables, call expressions, `::` subjects, etc.)
//! live in the shared [`crate::type_engine::subject_extraction`] module so they can be
//! reused by the definition resolver and future features (hover,
//! references).

use tower_lsp_server::gen_lsp_types::*;

use crate::text_position::{position_to_offset, utf16_col_to_char_index};
use crate::text_scan::{collapse_continuation_lines, find_matching_forward};
use crate::type_engine::subject_expr::anonymous_class_text;
use crate::type_engine::subject_extraction::detect_access_operator;
use crate::types::*;

/// Detect the access operator before the cursor position and extract
/// both the `AccessKind` and the textual subject to its left.
///
/// Returns `None` when no `->` or `::` is found (i.e. `AccessKind::Other`).
pub fn extract_completion_target(content: &str, position: Position) -> Option<CompletionTarget> {
    let lines: Vec<&str> = content.lines().collect();
    if position.line as usize >= lines.len() {
        return None;
    }

    // Collapse multi-line method chains so that continuation lines
    // (starting with `->` or `?->`) are joined with preceding lines.
    let line_idx = position.line as usize;
    let cursor_col = utf16_col_to_char_index(lines[line_idx], position.character);
    let (line, col) = collapse_continuation_lines(&lines, line_idx, cursor_col);
    let cursor = position_to_offset(content, position) as usize;
    let (line, col) = name_anonymous_classes(content.get(..cursor)?, line, col);
    let chars: Vec<char> = line.chars().collect();

    let (subject, access_kind) = detect_access_operator(&chars, col)?;

    Some(CompletionTarget {
        access_kind,
        subject,
    })
}

/// Replace each anonymous class written in `line` before the cursor at
/// `col` with the text that names it (see [`anonymous_class_text`]), since
/// the parser knows it by where its body opens in the file.
///
/// `before_cursor` is the file up to the cursor.  `line` ends the same way,
/// give or take its line breaks, so the classes are paired from the end.
fn name_anonymous_classes(before_cursor: &str, line: String, col: usize) -> (String, usize) {
    const NEW_CLASS: &str = "new class";

    let end = line
        .char_indices()
        .nth(col)
        .map_or(line.len(), |(end, _)| end);
    let head = &line[..end];
    if !head.contains(NEW_CLASS) {
        return (line, col);
    }
    // Where the body of the class written at `at` opens and closes.
    let body = |text: &str, at: usize| {
        let mut from = at + NEW_CLASS.len();
        let rest = &text[from..];
        if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            return None;
        }
        from += rest.len() - rest.trim_start().len();
        if text[from..].starts_with('(') {
            from = find_matching_forward(text, from, b'(', b')')?;
        }
        let open = from + text[from..].find('{')?;
        Some((open, find_matching_forward(text, open, b'{', b'}')?))
    };

    let in_file: Vec<usize> = before_cursor
        .match_indices(NEW_CLASS)
        .map(|(at, _)| at)
        .collect();
    let in_head: Vec<usize> = head.match_indices(NEW_CLASS).map(|(at, _)| at).collect();
    let mut named = String::with_capacity(line.len());
    let mut copied = 0;
    for (&at, &file_at) in in_head.iter().zip(
        in_file
            .iter()
            .skip(in_file.len().saturating_sub(in_head.len())),
    ) {
        // One nested in the body of another goes with it.
        if at < copied {
            continue;
        }
        if let Some((_, close)) = body(head, at)
            && let Some((open, _)) = body(before_cursor, file_at)
        {
            named.push_str(&head[copied..at]);
            named.push_str(&anonymous_class_text(open as u32));
            copied = close + 1;
        }
    }
    named.push_str(&head[copied..]);
    let col = named.chars().count();
    named.push_str(&line[end..]);
    (named, col)
}
