//! The lexical structure of a Twig template that every reader of one
//! shares: which files are templates, where their `{{ … }}` and `{% … %}`
//! blocks are, and how a string inside one ends.

/// Whether `uri` is a Twig template.
pub(crate) fn is_twig_uri(uri: &str) -> bool {
    uri.split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .to_ascii_lowercase()
        .ends_with(".twig")
}

/// Visit every `{{ … }}` and `{% … %}` block of a template, in order, with
/// its byte range.  Comments are skipped, and so is everything outside a
/// block, where a quote is only HTML.
pub(crate) fn for_each_twig_block(content: &str, mut visit: impl FnMut(usize, usize)) {
    let bytes = content.as_bytes();
    let mut cursor = 0usize;
    while let Some(relative) = memchr::memchr(b'{', &bytes[cursor..]) {
        let open = cursor + relative;
        let close = match bytes.get(open + 1) {
            Some(b'#') => "#}",
            Some(b'{') => "}}",
            Some(b'%') => "%}",
            _ => {
                cursor = open + 1;
                continue;
            }
        };
        let body = open + 2;
        let end = twig_block_end(content, body, close).unwrap_or(bytes.len());
        if close != "#}" {
            visit(body, end);
        }
        cursor = (end + 2).min(bytes.len());
    }
}

/// Where the block whose body starts at `body` closes with `close`, past
/// any string literal that holds the closing characters.
fn twig_block_end(content: &str, body: usize, close: &str) -> Option<usize> {
    let bytes = content.as_bytes();
    let mut cursor = body;
    while cursor < bytes.len() {
        match bytes[cursor] {
            quote @ (b'\'' | b'"') if close != "#}" => {
                cursor = string_end(bytes, cursor + 1, quote)? + 1;
            }
            _ if bytes[cursor..].starts_with(close.as_bytes()) => return Some(cursor),
            _ => cursor += 1,
        }
    }
    None
}

/// The offset of the quote closing a string whose contents start at
/// `start`.
pub(crate) fn string_end(bytes: &[u8], start: usize, quote: u8) -> Option<usize> {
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

/// The first offset from `cursor` up to `end` that is not ASCII whitespace.
pub(crate) fn skip_whitespace(bytes: &[u8], mut cursor: usize, end: usize) -> usize {
    while cursor < end && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    cursor
}
