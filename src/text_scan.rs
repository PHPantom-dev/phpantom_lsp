//! Shared low-level byte/char scanning primitives for skipping over PHP
//! string literals and comments while searching source text for other
//! syntax (matching delimiters, call boundaries, etc.).
//!
//! These are intentionally simple, non-heredoc-aware scanners. The
//! classmap scanner (`classmap_scanner.rs`) has its own single-pass,
//! `memchr`-driven state machine for the same job because it also has to
//! track heredoc/nowdoc bodies and is a hot path over entire files; it is
//! kept separate rather than routed through here.

use std::borrow::Cow;

/// The literal key of the `'key' =>` entry `before` ends with.
#[cfg(any(feature = "drupal", feature = "yii"))]
pub(crate) fn arrow_key(before: &str) -> Option<&str> {
    trailing_literal(before.trim_end().strip_suffix("=>")?)
}

/// The contents of the string literal `text` ends with.
#[cfg(any(feature = "drupal", feature = "yii"))]
pub(crate) fn trailing_literal(text: &str) -> Option<&str> {
    let text = text.trim_end();
    let quote = text
        .chars()
        .next_back()
        .filter(|c| matches!(c, '\'' | '"'))?;
    let inner = &text[..text.len() - 1];
    Some(&inner[inner.rfind(quote)? + 1..])
}

/// Escape a completion value for the quote surrounding a PHP string literal.
pub(crate) fn escape_literal_value(value: &str, quote: char) -> String {
    let mut text = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch == '\\' || ch == quote || (quote == '"' && ch == '$') {
            text.push('\\');
        }
        text.push(ch);
    }
    text
}

/// The first occurrence of `needle` in `bytes[from..limit]`, as an offset
/// into `bytes`.  `None` when the window is empty or out of range.
pub(crate) fn find(bytes: &[u8], from: usize, limit: usize, needle: &[u8]) -> Option<usize> {
    let window = bytes.get(from..limit)?;
    memchr::memmem::find(window, needle).map(|at| from + at)
}

/// The first `needle` byte at or after `from`, as an offset into `bytes`.
pub(crate) fn find_byte(bytes: &[u8], from: usize, needle: u8) -> Option<usize> {
    memchr::memchr(needle, bytes.get(from..)?).map(|at| from + at)
}

/// Skip past a string literal starting at `pos` (which must point to the
/// opening quote). Returns the position after the closing quote.
pub(crate) fn skip_string_forward(bytes: &[u8], pos: usize) -> usize {
    let quote = bytes[pos];
    let mut i = pos + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 1; // skip escaped char
        } else if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    i
}

/// Skip past a line comment (`//…`) starting at `pos`. Returns the
/// position of the newline (or end of input).
pub(crate) fn skip_line_comment(bytes: &[u8], pos: usize) -> usize {
    let mut i = pos;
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

/// Skip past a block comment (`/* … */`) starting at `pos`. Returns the
/// position after the closing `*/` (or end of input).
pub(crate) fn skip_block_comment(bytes: &[u8], pos: usize) -> usize {
    let mut i = pos + 2;
    while i + 1 < bytes.len() {
        if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            return i + 2;
        }
        i += 1;
    }
    bytes.len()
}

/// The offset just past the PHP comment opening at `pos`, or `None` when
/// no comment opens there.
///
/// `//` and `#` run to the end of the line, `/* … */` to its terminator,
/// and an unterminated block comment to the end of the input. `#[` opens
/// a PHP attribute rather than a comment.
pub(crate) fn skip_php_comment(bytes: &[u8], pos: usize) -> Option<usize> {
    match (bytes.get(pos)?, bytes.get(pos + 1)) {
        (b'#', Some(b'[')) => None,
        (b'#', _) | (b'/', Some(b'/')) => Some(skip_line_comment(bytes, pos)),
        (b'/', Some(b'*')) => Some(skip_block_comment(bytes, pos)),
        _ => None,
    }
}

/// Skip backward past a string literal ending at position `end` (which
/// points to the closing quote character `q`). Returns the position of
/// the opening quote, or 0 if not found.
pub(crate) fn skip_string_backward(chars: &[char], end: usize, q: char) -> usize {
    if end == 0 {
        return 0;
    }
    let mut j = end - 1;
    while j > 0 {
        if chars[j] == q {
            // Check it's not escaped — count preceding backslashes.
            let mut backslashes = 0u32;
            let mut k = j;
            while k > 0 && chars[k - 1] == '\\' {
                backslashes += 1;
                k -= 1;
            }
            if backslashes.is_multiple_of(2) {
                // Not escaped — this is the opening quote.
                return j;
            }
        }
        j -= 1;
    }
    0
}

/// Whether `b` can appear in a PHP identifier (`[A-Za-z0-9_]`).
///
/// Not `\` or Unicode-aware: identifiers this project scans backward
/// from a cursor are always the tail of a `$variable` or bare word, never
/// a qualified name.
pub(crate) fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Whether the word `keyword` ends at `pos` (exclusive) in `bytes`, with
/// no identifier byte on either side of it.
pub(crate) fn keyword_ends_at(bytes: &[u8], pos: usize, keyword: &[u8]) -> bool {
    let Some(start) = pos.checked_sub(keyword.len()) else {
        return false;
    };
    &bytes[start..pos] == keyword
        && (start == 0 || !is_ident_byte(bytes[start - 1]))
        && bytes.get(pos).is_none_or(|&b| !is_ident_byte(b))
}

/// Walk `bytes` backward from `pos`, stopping at the first byte that is
/// not an identifier character, and return that stopping offset.
///
/// Used to find where the identifier under (or just before) the cursor
/// starts, e.g. completing `$obj->get|` or a bare partial keyword.
pub(crate) fn scan_ident_backward(bytes: &[u8], pos: usize) -> usize {
    let mut i = pos.min(bytes.len());
    while i > 0 && is_ident_byte(bytes[i - 1]) {
        i -= 1;
    }
    i
}

/// Whether `text` is one whole quoted string literal (`'…'` or `"…"`)
/// rather than an expression that merely starts and ends with a quote,
/// such as `'a' . 'b'` or `'a' === 'b'`.
pub(crate) fn is_whole_string_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 2
        && matches!(bytes[0], b'\'' | b'"')
        && skip_string_forward(bytes, 0) == bytes.len()
        && bytes[bytes.len() - 1] == bytes[0]
        && !is_escaped(bytes, bytes.len() - 1)
}

/// Remove surrounding single or double quotes from a PHP string literal.
///
/// `"'hello'"` → `Some("hello")`, `"\"world\""` → `Some("world")`,
/// `"bare"` → `None`, and so is an expression that only starts and ends
/// with a quote (`"'a' . 'b'"`).
pub(crate) fn unquote_php_string(raw: &str) -> Option<&str> {
    is_whole_string_literal(raw).then(|| &raw[1..raw.len() - 1])
}

/// Decode a PHP string literal's source spelling (including its
/// surrounding quotes) into the value PHP produces at runtime.
///
/// Single-quoted literals only recognize `\\` and `\'`; every other
/// backslash is copied through unchanged. Double-quoted literals apply
/// PHP's full escape table: control-character escapes (`\n`, `\t`, `\r`,
/// `\v`, `\e`, `\f`), `\\`, `\"`, `\$`, hex byte escapes (`\xHH`), octal
/// byte escapes (`\NNN`), and Unicode escapes (`\u{...}`).
///
/// Returns `None` when `raw` is not a quoted literal, or when a
/// `\u{...}` escape encodes a code point PHP itself would reject
/// (out of range, or a surrogate half).
pub(crate) fn decode_php_string_literal(raw: &str) -> Option<Cow<'_, str>> {
    let (double_quoted, content) =
        if let Some(r) = raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
            (false, r)
        } else {
            let r = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"'))?;
            (true, r)
        };

    decode_php_string_contents(content, double_quoted)
}

/// Decode the contents of a literal, including a prefix still being typed.
pub(crate) fn decode_php_string_contents(
    content: &str,
    double_quoted: bool,
) -> Option<Cow<'_, str>> {
    if !content.contains('\\') {
        return Some(Cow::Borrowed(content));
    }

    let bytes = content.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b != b'\\' {
            result.push(b);
            i += 1;
            continue;
        }
        let Some(&next) = bytes.get(i + 1) else {
            result.push(b'\\');
            i += 1;
            continue;
        };
        let mut consumed = 2;
        if !double_quoted {
            match next {
                b'\\' => result.push(b'\\'),
                b'\'' => result.push(b'\''),
                _ => {
                    result.push(b'\\');
                    result.push(next);
                }
            }
        } else {
            match next {
                b'\\' => result.push(b'\\'),
                b'"' => result.push(b'"'),
                b'$' => result.push(b'$'),
                b'n' => result.push(b'\n'),
                b't' => result.push(b'\t'),
                b'r' => result.push(b'\r'),
                b'v' => result.push(0x0B),
                b'e' => result.push(0x1B),
                b'f' => result.push(0x0C),
                b'x' => {
                    let mut value = 0u8;
                    let mut len = 0;
                    while len < 2 {
                        let Some(digit) = bytes
                            .get(i + 2 + len)
                            .and_then(|c| (*c as char).to_digit(16))
                        else {
                            break;
                        };
                        value = value * 16 + digit as u8;
                        len += 1;
                    }
                    if len > 0 {
                        result.push(value);
                        consumed = 2 + len;
                    } else {
                        result.push(b'\\');
                        result.push(b'x');
                    }
                }
                b'u' if bytes.get(i + 2) == Some(&b'{') => {
                    let mut code_point: u32 = 0;
                    let mut len = 0;
                    let mut overflowed = false;
                    while let Some(digit) = bytes
                        .get(i + 3 + len)
                        .and_then(|c| (*c as char).to_digit(16))
                    {
                        match code_point
                            .checked_mul(16)
                            .and_then(|v| v.checked_add(digit))
                        {
                            Some(v) => code_point = v,
                            None => {
                                overflowed = true;
                                break;
                            }
                        }
                        len += 1;
                    }
                    let closed = bytes.get(i + 3 + len) == Some(&b'}');
                    let ch = (len > 0 && !overflowed && closed)
                        .then(|| char::from_u32(code_point))
                        .flatten()?;
                    let mut buf = [0u8; 4];
                    result.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    consumed = 4 + len;
                }
                b'0'..=b'7' => {
                    let mut value: u16 = (next - b'0') as u16;
                    let mut len = 1;
                    while len < 3 {
                        let Some(&d) = bytes.get(i + 1 + len).filter(|c| (b'0'..=b'7').contains(c))
                        else {
                            break;
                        };
                        value = value * 8 + (d - b'0') as u16;
                        len += 1;
                    }
                    result.push(value as u8);
                    consumed = 1 + len;
                }
                _ => {
                    result.push(b'\\');
                    result.push(next);
                }
            }
        }
        i += consumed;
    }

    String::from_utf8(result).ok().map(Cow::Owned)
}

/// Return the namespace in force at `offset`, or `None` for the global
/// namespace.
///
/// A `namespace` declaration must be the first statement of its block, so
/// the namespace in force at any point is the one declared by the last
/// `namespace` statement starting before it.  That holds for both forms:
/// `namespace App;` runs to the next declaration or the end of the file,
/// and `namespace App { … }` is followed by the next block's declaration.
///
/// This scans the source text rather than the AST because the callers
/// that need it (the stand-in class built when the cursor sits outside a
/// class body) only ever have the file content and a byte offset.  A
/// caller asking about many offsets in the same text should scan it once
/// into [`NamespaceDecls`] instead.
pub(crate) fn namespace_at_offset(content: &str, offset: usize) -> Option<&str> {
    namespace_name_after(content, namespace_decl_at(content, offset)? + KEYWORD.len())
}

/// Return the offset of the `namespace` keyword whose declaration is in
/// force at `offset`, found the way [`namespace_at_offset`] finds it, or
/// `None` before the first declaration.
///
/// Every `namespace` block of a file starts at a different one, so this
/// tells the blocks apart even where two of them declare the same name.
pub(crate) fn namespace_decl_at(content: &str, offset: usize) -> Option<usize> {
    let bytes = content.as_bytes();
    let mut end = offset.min(bytes.len());
    while let Some(pos) = memchr::memmem::rfind(&bytes[..end], KEYWORD) {
        end = pos;
        if is_namespace_statement(bytes, pos, KEYWORD.len()) {
            return Some(pos);
        }
    }
    None
}

const KEYWORD: &[u8] = b"namespace";

/// Every `namespace` declaration in a text, so the namespace in force at
/// an offset is a binary search rather than the backward scan
/// [`namespace_at_offset`] does.  Both recognise declarations the same
/// way and give the same answer.
#[derive(Debug, Default)]
pub(crate) struct NamespaceDecls {
    /// The offset of each declaration's keyword, in source order, with the
    /// byte range of the name it declares (`None` for `namespace { … }`).
    decls: Vec<(usize, Option<(usize, usize)>)>,
}

impl NamespaceDecls {
    pub(crate) fn scan(content: &str) -> Self {
        let bytes = content.as_bytes();
        let decls = memchr::memmem::find_iter(bytes, KEYWORD)
            .filter(|&pos| is_namespace_statement(bytes, pos, KEYWORD.len()))
            .map(|pos| {
                let name = namespace_name_after(content, pos + KEYWORD.len()).map(|name| {
                    let start = name.as_ptr() as usize - content.as_ptr() as usize;
                    (start, start + name.len())
                });
                (pos, name)
            })
            .collect();
        Self { decls }
    }

    /// The namespace in force at `offset` in `content`, which must be the
    /// text these declarations were scanned from.
    pub(crate) fn at<'a>(&self, content: &'a str, offset: usize) -> Option<&'a str> {
        let (_, name) = self.decls[self.index_at(offset.min(content.len()))?];
        name.map(|(start, end)| &content[start..end])
    }

    /// The offset of the `namespace` keyword whose declaration is in force
    /// at `offset`; see [`namespace_decl_at`].
    pub(crate) fn decl_at(&self, offset: usize) -> Option<usize> {
        Some(self.decls[self.index_at(offset)?].0)
    }

    /// The index of the declaration in force at `offset`, if any.
    fn index_at(&self, offset: usize) -> Option<usize> {
        // The backward scan only sees a keyword that ends at or before
        // `offset`.
        self.decls
            .partition_point(|&(pos, _)| pos + KEYWORD.len() <= offset)
            .checked_sub(1)
    }
}

/// Check that the `namespace` keyword at `pos` opens a declaration rather
/// than being part of an identifier, the `namespace\Foo` operator, or text
/// inside a comment or string literal.
fn is_namespace_statement(bytes: &[u8], pos: usize, len: usize) -> bool {
    // `namespace App;` and `namespace {` are the only two shapes; anything
    // else (`namespaced`, `namespace\Foo`) is not a declaration.
    match bytes.get(pos + len) {
        Some(b) if b.is_ascii_whitespace() || *b == b'{' => {}
        _ => return false,
    }

    // A declaration is a statement, so the text before it ends with a
    // statement boundary or the opening tag.  A comment marker (`//`, `#`,
    // `*`) or a quote before the keyword means the match is inside prose or
    // a literal, which this check rejects.
    //
    // Comments may sit between that boundary and the keyword (a `// Test:`
    // line above each block, a `/** … */` file header), so when the text
    // right before the keyword is not a boundary, peel off a trailing
    // comment and look again.
    let mut before = &bytes[..pos];
    loop {
        let Some(prev) = before.iter().rposition(|b| !b.is_ascii_whitespace()) else {
            return true;
        };
        if matches!(before[prev], b';' | b'{' | b'}' | b'>')
            || (prev >= 4 && before[prev - 4..=prev].eq_ignore_ascii_case(b"<?php"))
        {
            return true;
        }
        let code = &before[..=prev];
        if code.ends_with(b"*/") {
            match memchr::memmem::rfind(&code[..code.len() - 2], b"/*") {
                Some(open) => before = &code[..open],
                None => return false,
            }
            continue;
        }
        // A line comment runs to the end of the line, so its marker is on
        // the line the last non-blank byte is on.  Only a newline between
        // it and the keyword puts the keyword outside the comment.
        let line_start = code.iter().rposition(|&b| b == b'\n').map_or(0, |n| n + 1);
        if !bytes[code.len()..pos].contains(&b'\n') {
            return false;
        }
        let line = &code[line_start..];
        let marker = line
            .windows(2)
            .rposition(|w| w == b"//" || (w[0] == b'#' && w[1] != b'['))
            .or_else(|| (line.last() == Some(&b'#')).then(|| line.len() - 1));
        match marker {
            Some(m) => before = &code[..line_start + m],
            None => return false,
        }
    }
}

/// Read the namespace name that follows the `namespace` keyword ending at
/// `after_keyword`.  Returns `None` for `namespace { … }`, which declares
/// the global namespace.
fn namespace_name_after(content: &str, after_keyword: usize) -> Option<&str> {
    let bytes = content.as_bytes();
    let start = after_keyword
        + bytes[after_keyword..]
            .iter()
            .position(|b| !b.is_ascii_whitespace())?;
    let len = bytes[start..]
        .iter()
        .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_' || *b == b'\\' || *b >= 0x80))
        .unwrap_or(bytes.len() - start);
    (len > 0).then(|| &content[start..start + len])
}

/// Find the first `;` in `s` that is not inside a quote, a comment, or a
/// bracket (see [`scan_top_level`]): the end of the statement `s` starts
/// in.
///
/// Returns the byte offset of the semicolon, or `None` if no
/// top-level semicolon exists.
pub(crate) fn find_semicolon_balanced(s: &str) -> Option<usize> {
    scan_top_level(s.as_bytes(), |bytes, i| {
        if bytes[i] == b';' {
            ScanStep::Stop
        } else {
            ScanStep::Skip(1)
        }
    })
}

/// Find the position of the closing delimiter that matches the opening
/// delimiter at `open_pos`, scanning forward.
///
/// `open` and `close` are the opening and closing byte values (e.g.
/// `b'{'` / `b'}'` or `b'('` / `b')'`).  The scan is aware of string
/// literals (`'…'` and `"…"` with backslash escaping) and PHP comments
/// (see [`skip_php_comment`]), so delimiters inside strings or comments
/// are not counted.
pub(crate) fn find_matching_forward(
    text: &str,
    open_pos: usize,
    open: u8,
    close: u8,
) -> Option<usize> {
    find_matching_forward_bytes(text.as_bytes(), open_pos, open, close)
}

/// [`find_matching_forward`] over a byte slice, for scanners that already
/// work on bytes.
pub(crate) fn find_matching_forward_bytes(
    bytes: &[u8],
    open_pos: usize,
    open: u8,
    close: u8,
) -> Option<usize> {
    if open_pos >= bytes.len() || bytes[open_pos] != open {
        return None;
    }
    find_unmatched_close_bytes(bytes, open_pos + 1, open, close)
}

/// Find the first `close` that is not matched by an `open` at or after
/// `from`: the delimiter that ends the scope `from` sits in.
///
/// `None` when the scope runs to the end of `bytes`. Like
/// [`find_matching_forward`], string literals and PHP comments are
/// skipped, so a delimiter inside one does not end the scope.
pub(crate) fn find_unmatched_close_bytes(
    bytes: &[u8],
    from: usize,
    open: u8,
    close: u8,
) -> Option<usize> {
    let mut depth = 0u32;
    let mut pos = from;
    while pos < bytes.len() {
        if let Some(past) = skip_php_comment(bytes, pos) {
            pos = past;
            continue;
        }
        match bytes[pos] {
            b'\'' | b'"' => {
                pos = skip_string_forward(bytes, pos);
                continue;
            }
            b if b == open => depth += 1,
            b if b == close => {
                if depth == 0 {
                    return Some(pos);
                }
                depth -= 1;
            }
            _ => {}
        }
        pos += 1;
    }
    None
}

/// The byte offsets of `bytes` that are code: not inside a quote
/// (`'…'` or `"…"`, with backslash escapes) or a PHP comment (see
/// [`skip_php_comment`]).
///
/// A scanner that consumes a whole token at the offset it was handed can
/// jump past it with [`skip_to`](Self::skip_to).
pub(crate) struct CodeOffsets<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> CodeOffsets<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        CodeOffsets { bytes, pos: 0 }
    }

    /// Resume the scan at `pos`, which must not be inside a quote or a
    /// comment.
    pub(crate) fn skip_to(&mut self, pos: usize) {
        self.pos = self.pos.max(pos);
    }
}

impl Iterator for CodeOffsets<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        while self.pos < self.bytes.len() {
            let pos = self.pos;
            if let Some(past) = skip_php_comment(self.bytes, pos) {
                self.pos = past;
            } else if matches!(self.bytes[pos], b'\'' | b'"') {
                self.pos = skip_string_forward(self.bytes, pos);
            } else {
                self.pos = pos + 1;
                return Some(pos);
            }
        }
        None
    }
}

/// Whether the word `keyword` starts at `pos` in `bytes`, with no
/// identifier byte on either side of it.
pub(crate) fn keyword_starts_at(bytes: &[u8], pos: usize, keyword: &[u8]) -> bool {
    bytes[pos..].starts_with(keyword) && keyword_ends_at(bytes, pos + keyword.len(), keyword)
}

/// What a top-level scan makes of the byte it is looking at.
pub(crate) enum ScanStep {
    /// Step over this many bytes without interpreting them further.
    Skip(usize),
    /// Stop and report this offset.
    Stop,
    /// Stop and report nothing: what was found rules the whole scan out.
    Abort,
}

/// Walk the top level of `bytes`, calling `at_depth_zero` on every byte
/// that is not inside a quote, a comment, or a bracket.
///
/// Quoting (`'…'` and `"…"`, with backslash escapes), PHP comments (see
/// [`skip_php_comment`]) and nesting (`(`, `[`, `{`) are handled here, so
/// a scanner only has to say what it makes of the operators it is looking
/// for. A closer with nothing open is stepped over rather than offered to
/// the visitor, so a scan over the inside of a bracket pair never sees the
/// pair itself.
///
/// Returns the offset the visitor stopped at, or `None` when it aborted or
/// the scan ran to the end.
pub(crate) fn scan_top_level(
    bytes: &[u8],
    at_depth_zero: impl Fn(&[u8], usize) -> ScanStep,
) -> Option<usize> {
    let mut depth: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        if let Some(past) = skip_php_comment(bytes, i) {
            i = past;
            continue;
        }
        match bytes[i] {
            b'\'' | b'"' => {
                i = skip_string_forward(bytes, i);
                continue;
            }
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
                continue;
            }
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
                continue;
            }
            _ => {}
        }
        if depth > 0 {
            i += 1;
            continue;
        }
        match at_depth_zero(bytes, i) {
            ScanStep::Skip(n) => i += n.max(1),
            ScanStep::Stop => return Some(i),
            ScanStep::Abort => return None,
        }
    }
    None
}

/// [`scan_top_level`] backward: walk `bytes` from its end toward its start,
/// calling `at_depth_zero` on every byte that is not inside a quote or a
/// bracket pair whose closer the walk has already passed.
///
/// The opening brackets around the end of `bytes`, which nothing after them
/// closes, are offered to the visitor too: they are what a scan for the
/// call or array the end sits in is looking for. Quoting (`'…'` and `"…"`,
/// with backslash escapes) is handled here, but comments are not, since
/// reading backward a comment cannot be told from code; the text being
/// scanned is the code before a cursor, which a caller has already placed
/// outside any string.
///
/// `Skip(n)` moves on to the byte `n` before the visited one. Returns the
/// offset the visitor stopped at, or `None` when it aborted or the scan ran
/// out of text.
pub(crate) fn scan_top_level_backward(
    bytes: &[u8],
    mut at_depth_zero: impl FnMut(&[u8], usize) -> ScanStep,
) -> Option<usize> {
    let mut depth: u32 = 0;
    let mut i = bytes.len();
    while i > 0 {
        i -= 1;
        match bytes[i] {
            quote @ (b'\'' | b'"') => {
                // Walk back to the quote that opens this literal.
                while i > 0 {
                    i -= 1;
                    if bytes[i] == quote && !is_escaped(bytes, i) {
                        break;
                    }
                }
                continue;
            }
            b')' | b']' | b'}' => {
                depth += 1;
                continue;
            }
            b'(' | b'[' | b'{' if depth > 0 => {
                depth -= 1;
                continue;
            }
            _ if depth > 0 => continue,
            _ => {}
        }
        match at_depth_zero(bytes, i) {
            ScanStep::Skip(n) => i = i.saturating_sub(n.max(1) - 1),
            ScanStep::Stop => return Some(i),
            ScanStep::Abort => return None,
        }
    }
    None
}

/// The byte offsets of the commas at the top level of `text`: the ones not
/// inside a quote, a comment, or a bracket (see [`scan_top_level`]).
pub(crate) fn top_level_commas(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    let mut start = 0;
    std::iter::from_fn(move || {
        // Each pass restarts at depth zero just past a top-level comma,
        // which is outside every string, comment and bracket by
        // construction.
        let comma = start
            + scan_top_level(bytes.get(start..)?, |bytes, i| {
                if bytes[i] == b',' {
                    ScanStep::Stop
                } else {
                    ScanStep::Skip(1)
                }
            })?;
        start = comma + 1;
        Some(comma)
    })
}

/// Split `text` at its [top-level commas](top_level_commas), the way an
/// argument list or an array literal separates its entries.
///
/// A trailing comma, which PHP allows after the last argument or element,
/// leaves no empty entry behind, and blank text has no entries at all.
pub(crate) fn split_top_level_commas(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for comma in top_level_commas(text) {
        parts.push(&text[start..comma]);
        start = comma + 1;
    }
    let last = &text[start..];
    if !last.trim().is_empty() {
        parts.push(last);
    }
    parts
}

/// Split an array literal element on its key separator: the first `=>`
/// that is not inside a nested bracket, a quoted string, or a comment.
///
/// An element that is itself an arrow function (`fn ($x) => $x`, also
/// `static fn`) has no key, so its own `=>` is not taken as one.
pub(crate) fn split_top_level_arrow(item: &str) -> Option<(&str, &str)> {
    let index = scan_top_level(item.as_bytes(), |bytes, i| {
        if bytes[i..].starts_with(b"=>") {
            ScanStep::Stop
        } else {
            ScanStep::Skip(1)
        }
    })?;
    let key = item[..index].trim_start();
    let key = key
        .strip_prefix("static")
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_whitespace()))
        .map_or(key, str::trim_start);
    let is_arrow_fn = key
        .strip_prefix("fn")
        .is_some_and(|rest| rest.trim_start().starts_with('('));
    if is_arrow_fn {
        return None;
    }
    Some((&item[..index], &item[index + 2..]))
}

/// Whether the byte at `index` is preceded by an odd number of
/// backslashes, and so escaped.
pub(crate) fn is_escaped(bytes: &[u8], index: usize) -> bool {
    let mut backslashes = 0;
    let mut j = index;
    while j > 0 && bytes[j - 1] == b'\\' {
        backslashes += 1;
        j -= 1;
    }
    backslashes % 2 == 1
}

/// The offset of the unescaped quote that opens the string literal
/// `cursor` sits in, looking no further back than the start of the line:
/// a string argument being typed does not span lines.
pub(crate) fn open_quote_before(content: &str, cursor: usize) -> Option<usize> {
    let bytes = content.as_bytes();
    let mut i = cursor.min(bytes.len());
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b'\'' | b'"' if !is_escaped(bytes, i) => return Some(i),
            b'\n' => return None,
            _ => {}
        }
    }
    None
}

/// Find the position of the opening delimiter that matches the closing
/// delimiter at `close_pos`, scanning backward.
///
/// `open` and `close` are the opening and closing byte values (e.g.
/// `b'{'` / `b'}'` or `b'('` / `b')'`).  The scan skips over string
/// literals (`'…'` and `"…"`) by counting preceding backslashes to
/// distinguish escaped from unescaped quotes.
pub(crate) fn find_matching_backward(
    text: &str,
    close_pos: usize,
    open: u8,
    close: u8,
) -> Option<usize> {
    let bytes = text.as_bytes();
    if close_pos >= bytes.len() || bytes[close_pos] != close {
        return None;
    }

    let mut depth = 1i32;
    let mut pos = close_pos;

    while pos > 0 {
        pos -= 1;
        match bytes[pos] {
            b if b == close => depth += 1,
            b if b == open => {
                depth -= 1;
                if depth == 0 {
                    return Some(pos);
                }
            }
            // Skip string literals by walking backward to the opening quote.
            b'\'' | b'"' => {
                let quote = bytes[pos];
                if pos > 0 {
                    pos -= 1;
                    while pos > 0 {
                        if bytes[pos] == quote && !is_escaped(bytes, pos) {
                            break; // unescaped quote — string start
                        }
                        pos -= 1;
                    }
                }
            }
            _ => {}
        }
    }

    None
}

/// Collapse multi-line method chains around the cursor into a single line.
///
/// When the cursor line (after trimming leading whitespace) begins with
/// `->` or `?->`, or closes a multi-line argument immediately before one
/// of those operators, this function walks backwards through preceding
/// lines that are also continuations, plus the base expression line, and
/// joins them into one flattened string.  The returned column is the
/// cursor's position within that flattened string.
///
/// If the cursor line is not a continuation, the original line and column
/// are returned unchanged.
///
/// # Returns
///
/// `(collapsed_line, adjusted_column)` — the flattened text and the
/// cursor's character offset within it.
pub(crate) fn collapse_continuation_lines(
    lines: &[&str],
    cursor_line: usize,
    cursor_col: usize,
) -> (String, usize) {
    let line = lines[cursor_line];
    let trimmed = line.trim_start();
    let same_line_continuation_prefix = same_line_continuation_prefix(trimmed);

    // Only collapse when the cursor line is a continuation. Besides the
    // direct form (`->foo`), this includes lines like `})->foo` where the
    // cursor is continuing a call whose closure argument ended on this line.
    if !trimmed.starts_with("->")
        && !trimmed.starts_with("?->")
        && same_line_continuation_prefix.is_none()
    {
        return (line.to_string(), cursor_col);
    }

    let cursor_leading_ws = line.len() - trimmed.len();

    // Walk backwards to find the first non-continuation line (the base).
    //
    // A continuation line is one that starts with `->` or `?->`.  However,
    // multi-line closure/function arguments can break the chain:
    //
    //   Brand::whereNested(function (Builder $q): void {
    //   })
    //   ->   // ← cursor
    //
    // Here line `})` is NOT a continuation but is part of the call
    // expression on the base line.  We detect this by tracking
    // brace/paren balance: when the accumulated lines (from the current
    // candidate upwards to the cursor) have unmatched closing delimiters,
    // we keep walking backwards until the delimiters balance out.
    let mut start = cursor_line;
    while start > 0 {
        let prev_trimmed = lines[start - 1].trim_start();

        // Skip blank (whitespace-only) lines — they don't terminate a
        // chain.  Without this, a blank line between chain segments
        // causes the backward walk to stop prematurely.
        if prev_trimmed.is_empty() {
            start -= 1;
            continue;
        }

        if prev_trimmed.starts_with("->") || prev_trimmed.starts_with("?->") {
            start -= 1;
        } else {
            // Check whether the accumulated text from this candidate
            // line through the line just before the cursor has
            // unbalanced closing delimiters.  If so, this line is in
            // the middle of a multi-line argument list and we must
            // keep walking backwards.
            start -= 1;

            // Count paren/brace balance from `start` up to (but not
            // including) the cursor line. For same-line continuations
            // like `})->foo`, include the closers before the operator.
            let mut paren_depth: i32 = 0;
            let mut brace_depth: i32 = 0;
            for line in lines.iter().take(cursor_line).skip(start) {
                for ch in line.chars() {
                    match ch {
                        '(' => paren_depth += 1,
                        ')' => paren_depth -= 1,
                        '{' => brace_depth += 1,
                        '}' => brace_depth -= 1,
                        _ => {}
                    }
                }
            }
            if let Some(prefix) = same_line_continuation_prefix {
                for ch in prefix.chars() {
                    match ch {
                        '(' => paren_depth += 1,
                        ')' => paren_depth -= 1,
                        '{' => brace_depth += 1,
                        '}' => brace_depth -= 1,
                        _ => {}
                    }
                }
            }

            // If balanced (or net-open), this is a proper base line.
            if paren_depth >= 0 && brace_depth >= 0 {
                break;
            }

            // Unbalanced — keep walking backwards until we close the
            // gap.  Each step re-checks the running balance.
            while start > 0 && (paren_depth < 0 || brace_depth < 0) {
                start -= 1;
                for ch in lines[start].chars() {
                    match ch {
                        '(' => paren_depth += 1,
                        ')' => paren_depth -= 1,
                        '{' => brace_depth += 1,
                        '}' => brace_depth -= 1,
                        _ => {}
                    }
                }
            }

            // After re-balancing we may have landed on a continuation
            // line (e.g. `->where(...\n...\n)->`) — keep walking if so.
            if start > 0 {
                let landed = lines[start].trim_start();
                if landed.starts_with("->") || landed.starts_with("?->") {
                    continue;
                }
            }
            break;
        }
    }

    // Build the collapsed string from the base line through the cursor line,
    // skipping blank lines so they don't leave gaps in the collapsed result.
    let mut prefix = String::new();
    for (i, line) in lines.iter().enumerate().take(cursor_line).skip(start) {
        let piece = if i == start {
            line.trim_end()
        } else {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            t
        };
        prefix.push_str(piece);
    }

    // The cursor position in the collapsed string is the length of the
    // prefix (everything before the cursor line) plus the cursor's offset
    // within the trimmed cursor line.
    let new_col = prefix.chars().count() + (cursor_col.saturating_sub(cursor_leading_ws));

    prefix.push_str(trimmed);

    (prefix, new_col)
}

fn same_line_continuation_prefix(trimmed: &str) -> Option<&str> {
    let mut end = 0;
    let mut saw_closer = false;
    for (idx, ch) in trimmed.char_indices() {
        match ch {
            // Only `)`/`}` are recognized here because the backward balance
            // scan below (and in `collapse_continuation_lines`) only tracks
            // paren/brace depth, not bracket depth. Treating `]` as a
            // trigger would let this collapse a multi-line array subscript
            // (`$config[\n    'key',\n]->foo`) while never accounting for
            // the `[`, so the walk stops one line too early and silently
            // drops the base expression instead of producing no match.
            ')' | '}' => {
                saw_closer = true;
                end = idx + ch.len_utf8();
            }
            ' ' | '\t' if saw_closer => {
                end = idx + ch.len_utf8();
            }
            '-' | '?' if saw_closer => {
                let rest = &trimmed[idx..];
                if rest.starts_with("->") || rest.starts_with("?->") {
                    return Some(&trimmed[..end]);
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}

/// Where a statement written after the file's header goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeaderEnd {
    /// At the start of this line: nothing but a line comment follows the
    /// header on its own line.
    Line(u32),
    /// Straight after the header, at this byte offset: code follows it on
    /// its line, so the line below is already past that code.
    Inline(usize),
}

/// Where a statement may be inserted after the file's header: the opening
/// tag and any `declare(...);` statements that follow it.
///
/// PHP requires `declare(strict_types=1)` to be the file's very first
/// statement, so a `namespace` or a `use` written between `<?php` and a
/// `declare` is a fatal error rather than a formatting quibble. Blanks and
/// comments between the tag and a `declare` are stepped over; anything
/// else ends the header, and a comment that ends it stays below the
/// insertion, since it may be the docblock of what follows.
pub(crate) fn header_end(content: &str) -> HeaderEnd {
    let bytes = content.as_bytes();
    let tag = skip_php_trivia(bytes, 0);
    if !bytes
        .get(tag..tag + 5)
        .is_some_and(|text| text.eq_ignore_ascii_case(b"<?php"))
    {
        return HeaderEnd::Line(0);
    }
    let mut end = tag + 5;
    while let Some(after) = declare_statement_end(bytes, end) {
        end = after;
    }
    if code_follows_on_line(content, end) {
        HeaderEnd::Inline(end)
    } else {
        HeaderEnd::Line(bytes[..end].iter().filter(|&&b| b == b'\n').count() as u32 + 1)
    }
}

/// The offset just past the `;` of a `declare(...);` statement that is the
/// next thing after `from`, past blanks and comments.
///
/// The block forms, `declare(...) { }` and `declare(...): enddeclare;`,
/// hold statements of their own, so they are not header.
fn declare_statement_end(bytes: &[u8], from: usize) -> Option<usize> {
    let keyword = skip_php_trivia(bytes, from);
    let after_keyword = keyword + "declare".len();
    if !bytes
        .get(keyword..after_keyword)
        .is_some_and(|text| text.eq_ignore_ascii_case(b"declare"))
        || bytes
            .get(after_keyword)
            .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80)
    {
        return None;
    }
    let open = skip_php_trivia(bytes, after_keyword);
    if bytes.get(open) != Some(&b'(') {
        return None;
    }
    let close = open + bytes[open..].iter().position(|&b| b == b')')?;
    let semicolon = skip_php_trivia(bytes, close + 1);
    (bytes.get(semicolon) == Some(&b';')).then_some(semicolon + 1)
}

/// Whether the file's header declares `strict_types=1`, which makes PHP
/// refuse to convert a scalar handed to a typed parameter or property.
pub(crate) fn declares_strict_types(content: &str) -> bool {
    let bytes = content.as_bytes();
    let tag = skip_php_trivia(bytes, 0);
    if !bytes
        .get(tag..tag + 5)
        .is_some_and(|text| text.eq_ignore_ascii_case(b"<?php"))
    {
        return false;
    }
    let mut start = tag + 5;
    while let Some(end) = declare_statement_end(bytes, start) {
        let directives: String = content[start..end]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        if directives.contains("strict_types=1") {
            return true;
        }
        start = end;
    }
    false
}

/// The offset of the first byte at or after `at` that is neither
/// whitespace nor part of a comment.
pub(crate) fn skip_php_trivia(bytes: &[u8], mut at: usize) -> usize {
    loop {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        match skip_php_comment(bytes, at) {
            Some(next) => at = next,
            None => return at,
        }
    }
}

/// `text` without the whitespace and comments before and after its code,
/// which is what is left of an entry split out of a list or an array
/// literal.  A comment between two pieces of code stays.
pub(crate) fn trim_php_trivia(text: &str) -> &str {
    let bytes = text.as_bytes();
    let start = skip_php_trivia(bytes, 0);
    let mut end = start;
    let mut at = start;
    while at < bytes.len() {
        at = match bytes[at] {
            b'\'' | b'"' => skip_string_forward(bytes, at).min(bytes.len()),
            _ => at + 1,
        };
        end = at;
        at = skip_php_trivia(bytes, at);
    }
    &text[start..end]
}

/// Whether code follows `offset` on its line: anything but blanks and a
/// `//` or `#` comment, which run to the end of the line.  A block comment
/// counts, since it may run on past the line.
pub(crate) fn code_follows_on_line(content: &str, offset: usize) -> bool {
    let rest = content[offset..].trim_start_matches([' ', '\t', '\r']);
    let line_comment = rest.starts_with("//") || (rest.starts_with('#') && !rest.starts_with("#["));
    !(rest.is_empty() || rest.starts_with('\n') || line_comment)
}

/// Whether the file declares a namespace.  An unqualified name in a file
/// without one resolves in the global namespace, where Laravel's class
/// aliases live.
#[cfg(feature = "laravel")]
pub(crate) fn source_declares_namespace(content: &str) -> bool {
    content.lines().any(|line| {
        let mut line = line.trim_start();
        if let Some(rest) = line.strip_prefix("<?php") {
            line = rest.trim_start();
        }
        line.get(..9)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("namespace"))
            && line.as_bytes().get(9).is_some_and(u8::is_ascii_whitespace)
    })
}

#[cfg(any(feature = "laravel", feature = "yii"))]
/// Whether `name` is a plain SQL identifier.
pub(crate) fn sql_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(any(feature = "laravel", feature = "yii"))]
/// A column as a query writes it: `status`, or `p.status` qualified by an
/// alias or a table.  The qualifier, and the offset the column's own name
/// starts at in `text`.
pub(crate) fn sql_column(text: &str) -> Option<(Option<&str>, usize, &str)> {
    match text.split_once('.') {
        Some((qualifier, name)) => (sql_identifier(qualifier) && sql_identifier(name)).then_some((
            Some(qualifier),
            qualifier.len() + 1,
            name,
        )),
        None => sql_identifier(text).then_some((None, 0, text)),
    }
}

/// Whether `message` is spelled like a key (`demo.title`) rather than like
/// text that is its own translation (`Save`, `Saved.`): two or more words
/// joined by dots, with no spaces.
pub(crate) fn is_dotted_key(message: &str) -> bool {
    message.contains('.')
        && message.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

#[cfg(test)]
#[path = "text_scan_tests.rs"]
mod tests;

#[cfg(test)]
mod scan_top_level_tests {
    use super::{ScanStep, find_matching_forward, scan_top_level};

    fn first_top_level_comma(text: &str) -> Option<usize> {
        scan_top_level(text.as_bytes(), |bytes, i| {
            if bytes[i] == b',' {
                ScanStep::Stop
            } else {
                ScanStep::Skip(1)
            }
        })
    }

    #[test]
    fn a_comma_inside_a_comment_string_or_bracket_is_not_top_level() {
        let text = "foo(1, 2) // a, b\n# c, d\n/* e, f */ 'g, h' [i, j] {k, l}, m";
        assert_eq!(first_top_level_comma(text), text.rfind(','));
    }

    #[test]
    fn an_attribute_is_not_a_comment() {
        assert_eq!(first_top_level_comma("#[Pure] fn () => 1, 2"), Some(18));
    }

    #[test]
    fn an_unterminated_comment_or_string_ends_the_scan() {
        assert_eq!(first_top_level_comma("/* a, b"), None);
        assert_eq!(first_top_level_comma("'a, b"), None);
    }

    #[test]
    fn a_hash_comment_does_not_close_a_bracket() {
        let text = "(1, # )\n 2)";
        assert_eq!(
            find_matching_forward(text, 0, b'(', b')'),
            Some(text.len() - 1)
        );
    }
}
