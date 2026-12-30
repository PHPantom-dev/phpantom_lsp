//! The lexical structure of a Twig template that every reader of one
//! shares: where its tags are, which tag a `{% … %}` is, and how a string
//! inside one ends.

use std::ops::Range;

/// Which of Twig's three delimiters a tag is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TagKind {
    /// `{# … #}`
    Comment,
    /// `{{ … }}`
    Print,
    /// `{% … %}`
    Block,
}

impl TagKind {
    fn close(self) -> &'static [u8; 2] {
        match self {
            TagKind::Comment => b"#}",
            TagKind::Print => b"}}",
            TagKind::Block => b"%}",
        }
    }
}

/// One tag of a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tag {
    pub(crate) kind: TagKind,
    /// Where its opening delimiter starts.
    pub(crate) start: usize,
    /// Just past its closing delimiter, or the end of the template when
    /// nothing closes it.
    pub(crate) end: usize,
    pub(crate) closed: bool,
}

impl Tag {
    /// What stands between the delimiters, a `-` or `~` that trims the
    /// whitespace around the tag included.
    pub(crate) fn body(&self) -> Range<usize> {
        let end = if self.closed { self.end - 2 } else { self.end };
        self.start + 2..end
    }

    /// What is written in the tag, without the whitespace and the `-` or
    /// `~` between it and the delimiters.
    pub(crate) fn code(&self, content: &str) -> Range<usize> {
        let bytes = content.as_bytes();
        let body = self.body();
        let start = skip_trim_marker(bytes, body.start, body.end);
        let end = trim_end(bytes, start, body.end);
        skip_whitespace(bytes, start, end)..end
    }
}

/// A stretch of a tag's code that is not read by its characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stretch {
    /// A string, with its quotes.
    String,
    /// An inline comment, up to the end of its line.
    Comment,
    Whitespace,
}

/// The strings, the inline comments, and the whitespace between everything
/// else in `code`, the inside of a tag, in order.
pub(crate) fn stretches(
    bytes: &[u8],
    code: Range<usize>,
) -> impl Iterator<Item = (Stretch, Range<usize>)> + '_ {
    let mut cursor = code.start;
    std::iter::from_fn(move || {
        loop {
            let start = cursor;
            let byte = *bytes[..code.end].get(start)?;
            let (stretch, end) = match byte {
                b'\'' | b'"' => (
                    Stretch::String,
                    string_end(&bytes[..code.end], start + 1, byte).map_or(code.end, |end| end + 1),
                ),
                b'#' => (
                    Stretch::Comment,
                    memchr::memchr(b'\n', &bytes[start..code.end])
                        .map_or(code.end, |length| start + length),
                ),
                _ if byte.is_ascii_whitespace() => {
                    (Stretch::Whitespace, skip_whitespace(bytes, start, code.end))
                }
                _ => {
                    cursor += 1;
                    continue;
                }
            };
            cursor = end;
            return Some((stretch, start..end));
        }
    })
}

/// The tags of a template, in order.  What `{% verbatim %}` holds is text,
/// so nothing in it is a tag.
pub(crate) fn tags(content: &str) -> impl Iterator<Item = Tag> + '_ {
    let bytes = content.as_bytes();
    let mut cursor = 0usize;
    let mut raw_until: Option<&'static str> = None;
    std::iter::from_fn(move || {
        if let Some(close) = raw_until.take() {
            cursor = raw_text_end(content, cursor, close)?;
        }
        loop {
            let start = cursor + memchr::memchr(b'{', bytes.get(cursor..)?)?;
            let kind = match bytes.get(start + 1) {
                Some(b'#') => TagKind::Comment,
                Some(b'{') => TagKind::Print,
                Some(b'%') => TagKind::Block,
                _ => {
                    cursor = start + 1;
                    continue;
                }
            };
            let body = start + 2;
            let close = match kind {
                TagKind::Comment => {
                    memchr::memmem::find(&bytes[body..], kind.close()).map(|at| body + at)
                }
                TagKind::Print | TagKind::Block => expression_end(bytes, body, kind.close()),
            };
            let tag = Tag {
                kind,
                start,
                end: close.map_or(bytes.len(), |close| close + 2),
                closed: close.is_some(),
            };
            cursor = tag.end;
            if kind == TagKind::Block {
                raw_until = tag_at(content, body, tag.body().end)
                    .and_then(|(name, _)| opens_raw_text(name));
            }
            return Some(tag);
        }
    })
}

/// Visit every `{{ … }}` and `{% … %}` block of a template, in order, with
/// the byte range of its body.  Comments are skipped, and so is everything
/// outside a block, where a quote is only HTML.
pub(crate) fn for_each_twig_block(content: &str, mut visit: impl FnMut(usize, usize)) {
    for tag in tags(content).filter(|tag| tag.kind != TagKind::Comment) {
        let body = tag.body();
        visit(body.start, body.end);
    }
}

/// Where the text of a `{% verbatim %}` that starts at `from` ends: at the
/// `{%` of the tag named `close`.
fn raw_text_end(content: &str, from: usize, close: &str) -> Option<usize> {
    let bytes = content.as_bytes();
    memchr::memmem::find_iter(bytes.get(from..)?, b"{%")
        .map(|at| from + at)
        .find(|open| tag_at(content, open + 2, bytes.len()).is_some_and(|(name, _)| name == close))
}

/// What the end of a tag or a string is looked for inside of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nest {
    /// The `{ … }` of a mapping.
    Mapping,
    /// The `#{ … }` in a double-quoted string.
    Interpolation,
}

/// Where the tag whose body starts at `body` closes with `close`: past the
/// strings, the inline comments, and the mappings that hold the closing
/// characters.
fn expression_end(bytes: &[u8], body: usize, close: &[u8; 2]) -> Option<usize> {
    read_until(bytes, body, Some(close))
}

/// The offset of the quote closing a string whose contents start at
/// `start`, past the `#{ … }` a double-quoted one holds.
pub(crate) fn string_end(bytes: &[u8], start: usize, quote: u8) -> Option<usize> {
    if quote == b'"' {
        return read_until(bytes, start, None);
    }
    let mut cursor = start;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'\\' => cursor += 2,
            byte if byte == quote => return Some(cursor),
            _ => cursor += 1,
        }
    }
    None
}

/// Read a tag's expression from `cursor` up to the `close` of the tag, or,
/// without one, a double-quoted string up to its closing quote.
fn read_until(bytes: &[u8], mut cursor: usize, close: Option<&[u8; 2]>) -> Option<usize> {
    let mut in_string = close.is_none();
    let mut open: Vec<Nest> = Vec::new();
    while cursor < bytes.len() {
        let byte = bytes[cursor];
        if in_string {
            match byte {
                b'\\' => cursor += 1,
                b'"' if close.is_none() && open.is_empty() => return Some(cursor),
                b'"' => in_string = false,
                b'#' if bytes.get(cursor + 1) == Some(&b'{') => {
                    open.push(Nest::Interpolation);
                    in_string = false;
                    cursor += 1;
                }
                _ => {}
            }
            cursor += 1;
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'\'' => cursor = string_end(bytes, cursor + 1, b'\'')?,
            b'{' => open.push(Nest::Mapping),
            // An inline comment runs to the end of its line, whatever is
            // in it.
            b'#' => {
                cursor += memchr::memchr(b'\n', &bytes[cursor..])?;
            }
            b'}' if open.last() == Some(&Nest::Interpolation) => {
                open.pop();
                in_string = true;
            }
            b'}' if !open.is_empty() && !closes_early(&bytes[cursor..], &open, close) => {
                open.pop();
            }
            _ if close.is_some_and(|close| bytes[cursor..].starts_with(close)) => {
                return Some(cursor);
            }
            _ => {}
        }
        cursor += 1;
    }
    None
}

/// Whether the `}}` that `rest` starts with ends the tag although a mapping
/// is still open in it, as in a `{{ {a: 1 }}` that is being typed.  Two
/// mappings that end together (`{{ {a: {b: 1}} }}`) take both braces, and
/// so does one that ends where its tag does (`{{ {a: 1}}}`).
fn closes_early(rest: &[u8], open: &[Nest], close: Option<&[u8; 2]>) -> bool {
    close == Some(b"}}") && rest.starts_with(b"}}") && open.len() == 1 && rest.get(2) != Some(&b'}')
}

/// The tag a `{% … %}` block whose body spans `body..end` opens with, and
/// where its name ends.
pub(crate) fn tag_at(content: &str, body: usize, end: usize) -> Option<(&str, usize)> {
    let bytes = content.as_bytes();
    let start = skip_whitespace(bytes, skip_trim_marker(bytes, body, end), end);
    let name_end = word_at(bytes, start, end)?;
    Some((&content[start..name_end], name_end))
}

/// `body`, or the byte after it when it is the `-` or `~` that trims the
/// whitespace before the tag.
fn skip_trim_marker(bytes: &[u8], body: usize, end: usize) -> usize {
    match bytes[..end].get(body) {
        Some(b'-' | b'~') => body + 1,
        _ => body,
    }
}

/// Where the body of a block that spans `body..end` ends, before a `-` or
/// `~` that trims the whitespace after it.
pub(crate) fn trim_end(bytes: &[u8], body: usize, end: usize) -> usize {
    let mut cursor = end;
    if cursor > body && matches!(bytes[cursor - 1], b'-' | b'~') {
        cursor -= 1;
    }
    while cursor > body && bytes[cursor - 1].is_ascii_whitespace() {
        cursor -= 1;
    }
    cursor
}

/// The tags whose body is written out as it stands rather than read, with
/// the tag that ends it.
fn opens_raw_text(tag: &str) -> Option<&'static str> {
    match tag {
        "verbatim" => Some("endverbatim"),
        "raw" => Some("endraw"),
        _ => None,
    }
}

/// The first offset from `cursor` up to `end` that is not ASCII whitespace.
pub(crate) fn skip_whitespace(bytes: &[u8], mut cursor: usize, end: usize) -> usize {
    while cursor < end && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    cursor
}

pub(crate) fn is_identifier_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

pub(crate) fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Where the identifier that starts at `start` ends.
pub(crate) fn word_at(bytes: &[u8], start: usize, end: usize) -> Option<usize> {
    if start >= end || !is_identifier_start(bytes[start]) {
        return None;
    }
    Some(
        start
            + bytes[start..end]
                .iter()
                .take_while(|byte| is_identifier_byte(**byte))
                .count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each tag's source text, with an unclosed one marked.
    fn read(content: &str) -> Vec<String> {
        tags(content)
            .map(|tag| {
                let text = &content[tag.start..tag.end];
                if tag.closed {
                    text.to_string()
                } else {
                    format!("{text} (unclosed)")
                }
            })
            .collect()
    }

    #[test]
    fn a_tag_ends_past_what_only_looks_like_its_end() {
        assert_eq!(
            read("a {{ '}}' }} b {% if '%}' %} c {# '}} #} d"),
            ["{{ '}}' }}", "{% if '%}' %}", "{# '}} #}"]
        );
        // Mappings that end together, and one that ends with its tag.
        assert_eq!(
            read("{{ f({a: {b: 1}}) }} {{ {a: 1}}} {{ {a: {b: 1}}}}!"),
            ["{{ f({a: {b: 1}}) }}", "{{ {a: 1}}}", "{{ {a: {b: 1}}}}"]
        );
        // A string holds an expression, which holds a string.
        assert_eq!(
            read(r#"{{ "a #{b["}}"]} \" }} c" }} d"#),
            [r#"{{ "a #{b["}}"]} \" }} c" }}"#]
        );
        // An inline comment takes the rest of its line, quotes and all.
        assert_eq!(
            read("{{ a # don't }}\n }} {{ b }}"),
            ["{{ a # don't }}\n }}", "{{ b }}"]
        );
    }

    #[test]
    fn a_tag_that_is_being_typed_takes_no_more_than_it_has_to() {
        assert_eq!(read("{{ {a: 1 }} b {{ c }}"), ["{{ {a: 1 }}", "{{ c }}"]);
        assert_eq!(read("{{ f( }} b {{ c }}"), ["{{ f( }}", "{{ c }}"]);
        assert_eq!(read("{{ a }} {{ 'b }}"), ["{{ a }}", "{{ 'b }} (unclosed)"]);
        assert_eq!(read("{% if"), ["{% if (unclosed)"]);
        assert_eq!(read("{{"), ["{{ (unclosed)"]);
    }

    #[test]
    fn verbatim_text_has_no_tags() {
        assert_eq!(
            read("{%- verbatim -%}{{ a }}{% endif %}{%~ endverbatim %}{{ b }}"),
            ["{%- verbatim -%}", "{%~ endverbatim %}", "{{ b }}"]
        );
        // Nothing ends it, so nothing after it is read.
        assert_eq!(read("{% verbatim %}{{ a }}"), ["{% verbatim %}"]);
    }

    #[test]
    fn what_is_written_in_a_tag_starts_past_its_delimiter() {
        let code = |content: &'static str| {
            let tag = tags(content).next().unwrap();
            &content[tag.code(content)]
        };
        assert_eq!(code("{{ a }}"), "a");
        assert_eq!(code("{%-if a-%}"), "if a");
        assert_eq!(code("{{~\n a\n~}}"), "a");
        assert_eq!(code("{{ -a }}"), "-a");
        assert_eq!(code("{{}}"), "");
        assert_eq!(code("{{-}}"), "");
        // Only next to the delimiter does it trim anything.
        assert_eq!(code("{{ - }}"), "-");
        assert_eq!(code("{# a #}"), "a");
        assert_eq!(code("{{ a"), "a");
    }

    #[test]
    fn strings_comments_and_whitespace_are_told_from_the_rest() {
        let code = "a  ~ 'b # c' # d 'e\n + \"#{ f }\" g";
        let read: Vec<(Stretch, &str)> = stretches(code.as_bytes(), 0..code.len())
            .map(|(stretch, range)| (stretch, &code[range]))
            .collect();
        assert_eq!(
            read,
            [
                (Stretch::Whitespace, "  "),
                (Stretch::Whitespace, " "),
                (Stretch::String, "'b # c'"),
                (Stretch::Whitespace, " "),
                (Stretch::Comment, "# d 'e"),
                (Stretch::Whitespace, "\n "),
                (Stretch::Whitespace, " "),
                (Stretch::String, "\"#{ f }\""),
                (Stretch::Whitespace, " "),
            ]
        );
        // Only the code is read, and an unfinished string is all of it.
        assert_eq!(
            stretches(b"a 'b c'", 1..5).collect::<Vec<_>>(),
            [(Stretch::Whitespace, 1..2), (Stretch::String, 2..5)]
        );
    }

    #[test]
    fn a_string_ends_past_the_expressions_in_it() {
        let end = |text: &str| string_end(text.as_bytes(), 1, text.as_bytes()[0]);
        assert_eq!(end(r#""a" b"#), Some(2));
        assert_eq!(end(r#""a\" b""#), Some(6));
        assert_eq!(end(r##""#{f("x")} b""##), Some(12));
        assert_eq!(end(r##""a #{"##), None);
        assert_eq!(end("'a #{' b"), Some(5));
        assert_eq!(end("'a"), None);
    }
}
