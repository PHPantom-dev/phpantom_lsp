//! The spacing inside a template's tags, the way Twig's coding standards
//! ask for it: `{{x}}` becomes `{{ x }}`, and `a | b` becomes `a|b`.
//!
//! Mago's Twig formatter knows how to write a tag, but it also breaks one
//! that is too wide and joins one that fits. [`respace`] takes the spaces
//! it puts between the parts of a tag and leaves the lines to the author.
//! A project that sets Mago's Twig formatter up in its `mago.toml` gets all
//! of what it does instead, from [`format_tags`].

use std::borrow::Cow;
use std::ops::Range;

use mago_allocator::LocalArena;
use mago_twig_formatter::Formatter;
use mago_twig_formatter::settings::FormatSettings;

use crate::twig::syntax::{Stretch, Tag, TagKind, stretches};

use super::tags::TemplateTags;

/// Write the tags of `content` with `settings`, breaking and joining their
/// lines. `None` when Mago cannot read the template.
pub(super) fn format_tags(content: &str, settings: FormatSettings) -> Option<String> {
    let arena = LocalArena::new();
    let formatted = Formatter::new(&arena, settings)
        .format_code(
            Cow::Borrowed(b"template"),
            Cow::Owned(content.as_bytes().to_vec()),
        )
        .ok()?;
    String::from_utf8(formatted.to_vec()).ok()
}

/// Put the spacing inside the tags of `content` right, and leave where
/// their lines break alone. `None` when Mago cannot read the template.
pub(super) fn respace(content: &str, tags: &TemplateTags) -> Option<String> {
    // Without a line to break or a width to break it at, all that is left
    // of the layout Mago chooses is the spacing.
    let settings = FormatSettings {
        print_width: usize::MAX >> 2,
        ..FormatSettings::default()
    };
    let formatted = format_tags(&with_tags_joined(content, tags), settings)?;
    with_lines_of(content, &formatted, tags.ignored())
}

/// `content` with each of its tags on one line, and a space inside the
/// delimiters. Mago puts that space there as well, but not in the tags it
/// does not know.
fn with_tags_joined<'a>(content: &'a str, tags: &TemplateTags) -> Cow<'a, str> {
    let mut joined = String::new();
    let mut copied = 0;
    for tag in tags.all().filter(|tag| tag.kind != TagKind::Comment) {
        join_tag(content, tag, &mut joined, &mut copied);
    }
    if copied == 0 {
        return Cow::Borrowed(content);
    }
    joined.push_str(&content[copied..]);
    Cow::Owned(joined)
}

/// Write `content` from `copied` up to the end of `tag` to `joined`, with
/// the tag on one line, unless it is written that way already.
fn join_tag(content: &str, tag: &Tag, joined: &mut String, copied: &mut usize) {
    let bytes = content.as_bytes();
    let code = tag.code(content);
    if code.is_empty() {
        return;
    }
    // The delimiters, with the `-` or `~` that belongs to them.
    let open = content[..code.start].trim_ascii_end().len();
    let close = content.len() - content[code.end..].trim_ascii_start().len();
    let is_joined = &bytes[open..code.start] == b" " && &bytes[code.end..close] == b" ";
    if is_joined && !bytes[code.clone()].contains(&b'\n') {
        return;
    }
    // A comment takes the rest of its line, so the next one has to stay
    // where it is.
    if stretches(bytes, code.clone()).any(|(stretch, _)| stretch == Stretch::Comment) {
        return;
    }

    let mut replace_with_space = |range: Range<usize>| {
        joined.push_str(&content[*copied..range.start]);
        joined.push(' ');
        *copied = range.end;
    };
    replace_with_space(open..code.start);
    for (stretch, range) in stretches(bytes, code.clone()) {
        if stretch == Stretch::Whitespace && bytes[range.clone()].contains(&b'\n') {
            replace_with_space(range);
        }
    }
    replace_with_space(code.end..close);
}

/// `formatted` with the whitespace of `original` wherever a line of that
/// breaks, and in the stretches of it that are `ignored`. `None` when the
/// two differ in anything but whitespace.
fn with_lines_of(
    original: &str,
    formatted: &str,
    ignored: impl Iterator<Item = Range<usize>>,
) -> Option<String> {
    let (source, target) = (original.as_bytes(), formatted.as_bytes());
    let mut ignored = ignored.peekable();
    let mut merged = String::with_capacity(original.len().max(formatted.len()));
    let mut copied = 0;
    let (mut at, mut to) = (0, 0);
    loop {
        let kept = at..end_of_whitespace(source, at);
        let written = to..end_of_whitespace(target, to);
        if source[kept.clone()] != target[written.clone()] {
            while ignored.next_if(|range| range.end <= at).is_some() {}
            if source[kept.clone()].contains(&b'\n')
                || ignored.peek().is_some_and(|range| range.start <= at)
            {
                merged.push_str(&formatted[copied..written.start]);
                merged.push_str(&original[kept.clone()]);
                copied = written.end;
            }
        }
        (at, to) = (kept.end, written.end);
        match (source.get(at), target.get(to)) {
            (None, None) => break,
            (Some(a), Some(b)) if a == b => (at, to) = (at + 1, to + 1),
            _ => return None,
        }
    }
    merged.push_str(&formatted[copied..]);
    Some(merged)
}

/// The end of the whitespace that starts at `from`.
fn end_of_whitespace(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .map_or(bytes.len(), |length| from + length)
}
