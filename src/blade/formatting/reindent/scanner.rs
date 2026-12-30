//! What Blade adds to the HTML the reindenter reads: directives, echoes,
//! and comments, each turned into the events the walker replays.

use std::collections::HashSet;
use std::ops::Range;

use crate::blade::balance::{BLOCKS, opens_block};
use crate::blade::directives::{DirectiveHead, boundary_before, directive_head, word_end};
use crate::blade::signature::{echo_delimiters, is_echo_start};
use crate::template::reindent::{
    Dialect, Frame, Kind, RegionKind, Scanner, Style, static_tag_name,
};
use crate::text_scan::{find, skip_php_comment};

use super::{DISABLE_MARKER, ENABLE_MARKER};

/// The Blade half of the scanner.
pub(super) struct Blade<'a> {
    /// The names every `@end…` in the template closes, so a block the
    /// template defines for itself (`@feature` … `@endfeature`, or a
    /// `Blade::if` family) pairs up without being known in advance.
    end_names: HashSet<&'a str>,
}

impl<'a> Blade<'a> {
    pub(super) fn new(src: &'a str) -> Self {
        let bytes = src.as_bytes();
        let mut end_names = HashSet::new();
        let mut i = 0;
        while let Some(at) = bytes[i..].iter().position(|b| *b == b'@') {
            let at = i + at;
            i = at + 1;
            if !boundary_before(bytes, at) {
                continue;
            }
            let end = word_end(bytes, at + 1);
            let name = &src[at + 1..end];
            if let Some(closed) = name.strip_prefix("end")
                && !closed.is_empty()
            {
                end_names.insert(closed);
            }
        }
        Self { end_names }
    }
}

impl<'a> Dialect<'a> for Blade<'a> {
    const STYLE: Style = Style {
        comments: &[("{{--", "--}}"), ("<!--", "-->")],
        comment_region: RegionKind::IndentPreserve,
        unindented_elements: &["html"],
        one_level_per_line: false,
    };

    fn scan_construct(scanner: &mut Scanner<'a, Self>, at: usize) -> Option<usize> {
        match scanner.bytes[at] {
            b'{' if scanner.bytes[at..].starts_with(b"{{--") => Some(scanner.scan_comment(at)),
            b'{' if is_echo_start(scanner.bytes, at) => {
                Some(scanner.scan_echo(at, scanner.bytes.len()))
            }
            b'@' => Some(scanner.scan_directive(at)),
            _ => None,
        }
    }

    fn scan_text(scanner: &mut Scanner<'a, Self>, at: usize) -> usize {
        match scanner.bytes[at] {
            b'\'' | b'"' if scanner.has_open_bracket() => scanner
                .skip_string(at, scanner.bytes.len())
                .unwrap_or(at + 1),
            b'(' | b'[' | b'{' => scanner.open_bracket(at),
            b')' | b']' | b'}' => scanner.close_bracket(at),
            _ => at + 1,
        }
    }

    fn scan_value(scanner: &mut Scanner<'a, Self>, start: usize, end: usize) {
        scanner.scan_code(start, end);
    }

    fn computed_tag_name(scanner: &Scanner<'a, Self>, at: usize) -> Option<(String, usize)> {
        echoed_tag_name(scanner.src, at)
    }
}

impl<'a> Scanner<'a, Blade<'a>> {
    /// Scan `start..end` as code: strings, comments, echoes, and brackets,
    /// with nothing else special.
    fn scan_code(&mut self, start: usize, end: usize) {
        let mut i = start;
        while i < end {
            i = match self.bytes[i] {
                b'{' if self.bytes[i..end].starts_with(b"{{--") => {
                    find(self.bytes, i + 4, end, b"--}}").map_or(end, |at| at + 4)
                }
                b'{' if is_echo_start(self.bytes, i) => self.scan_echo(i, end),
                b'\'' | b'"' => self.skip_string(i, end).unwrap_or(i + 1),
                // A bracket written in a comment closes nothing.
                b'/' | b'#' => skip_php_comment(self.bytes, i).map_or(i + 1, |past| past.min(end)),
                b'(' | b'[' | b'{' => self.open_bracket(i),
                b')' | b']' | b'}' => self.close_bracket(i),
                _ => i + 1,
            };
        }
    }

    // ── Echoes and comments ─────────────────────────────────────────

    /// Scan an echo's expression as code, skipping the delimiters so their
    /// braces count for nothing. An unterminated echo is two literal
    /// braces.
    fn scan_echo(&mut self, at: usize, limit: usize) -> usize {
        let (open, close) = echo_delimiters(self.bytes, at);
        let Some(end) = find(self.bytes, at + open.len(), limit, close.as_bytes()) else {
            return at + open.len();
        };
        self.scan_code(at + open.len(), end);
        end + close.len()
    }

    fn scan_comment(&mut self, at: usize) -> usize {
        let Some(close) = find(self.bytes, at + 4, self.bytes.len(), b"--}}") else {
            self.region(at, RegionKind::IndentPreserve, None);
            return self.bytes.len();
        };
        let end = close + 4;
        let inner = self.src[at + 4..close].trim();
        if inner == DISABLE_MARKER {
            let terminator =
                find_marker_comment(self.src, self.bytes, end, self.bytes.len(), ENABLE_MARKER);
            let resume = terminator.as_ref().map_or(self.bytes.len(), |t| t.end);
            self.region(at, RegionKind::Preserve, terminator);
            return resume;
        }
        self.region(at, RegionKind::IndentPreserve, Some(close..end));
        end
    }

    // ── Directives ──────────────────────────────────────────────────

    fn scan_directive(&mut self, at: usize) -> usize {
        let (name, name_end, args) =
            match directive_head(self.src, self.bytes, at, self.bytes.len()) {
                DirectiveHead::None(end)
                | DirectiveHead::Escaped(end)
                | DirectiveHead::LiteralEcho(end) => {
                    return end;
                }
                DirectiveHead::Named {
                    name,
                    name_end,
                    args,
                    ..
                } => (name, name_end, args),
            };
        let end = args.as_ref().map_or(name_end, |args| args.end);

        match name {
            "php" if args.is_none() => {
                return self.scan_inert_block(at, name_end, "endphp", RegionKind::IndentPreserve);
            }
            "verbatim" => {
                return self.scan_inert_block(at, name_end, "endverbatim", RegionKind::Preserve);
            }
            "php" => return end,
            "endphp" | "endverbatim" => return end,
            _ => {}
        }

        let block = BLOCKS.iter().find(|block| block.opener == name);
        let closes = BLOCKS.iter().any(|block| {
            block.closers.contains(&name) && block.opener != "php" && block.opener != "verbatim"
        });
        let opens_generic = |scanner: &Self| {
            let end_names = &scanner.dialect.end_names;
            end_names.contains(name)
                || name
                    .strip_prefix("unless")
                    .is_some_and(|rest| end_names.contains(rest))
        };

        enum Role {
            Open,
            Close,
            Else,
            Case,
            Break,
            Plain,
        }
        let role = match block {
            Some(block) if opens_block(block, self.src, args.as_ref()) => Role::Open,
            // `@empty` without arguments is `@forelse`'s separator.
            Some(_) if name == "empty" && args.is_none() => Role::Else,
            Some(_) => Role::Plain,
            None if closes => Role::Close,
            None if name.starts_with("else") => Role::Else,
            None if name == "case" || name == "default" => Role::Case,
            None if name == "break" => Role::Break,
            None if name.len() > 3 && name.starts_with("end") => Role::Close,
            None if opens_generic(self) => Role::Open,
            None => Role::Plain,
        };

        match role {
            Role::Close => self.push(at, Kind::CloseBlock),
            Role::Else => self.push(
                at,
                Kind::Else {
                    exhaustive: name == "else",
                },
            ),
            Role::Case => self.push(at, Kind::Case),
            Role::Break => self.push(at, Kind::Break),
            Role::Open | Role::Plain => {}
        }
        if let Some(args) = &args {
            self.scan_code(args.start, args.end);
        }
        match role {
            Role::Open => self.push(
                end,
                Kind::Open {
                    frame: Frame::Block,
                    counts: true,
                },
            ),
            Role::Else => self.push(end, Kind::Reopen),
            Role::Case => self.push(
                end,
                Kind::Open {
                    frame: Frame::Case,
                    counts: true,
                },
            ),
            _ => {}
        }
        end
    }

    /// A `@php` or `@verbatim` block: nothing inside is a directive, a
    /// tag, or a bracket to the formatter.
    fn scan_inert_block(
        &mut self,
        at: usize,
        name_end: usize,
        closer: &str,
        kind: RegionKind,
    ) -> usize {
        let terminator = find_directive(self.src, self.bytes, name_end, self.bytes.len(), closer);
        let end = terminator.as_ref().map_or(self.bytes.len(), |t| t.end);
        self.region(at, kind, terminator);
        end
    }
}

/// The tag name starting at `from`: a static name, or a dynamic
/// `{{ $tag }}` echo.
pub(crate) fn tag_name(src: &str, from: usize) -> Option<(String, usize)> {
    echoed_tag_name(src, from).or_else(|| static_tag_name(src, from))
}

fn echoed_tag_name(src: &str, from: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if !bytes[from..].starts_with(b"{{") {
        return None;
    }
    let close = find(bytes, from + 2, bytes.len(), b"}}")?;
    Some((src[from..close + 2].to_ascii_lowercase(), close + 2))
}

/// The next `@name` directive at or after `from`, honouring Blade's
/// word-boundary rule. A delimiter written inside a string literal counts,
/// because Blade's own scan for one is a non-greedy regex that knows
/// nothing about PHP: this has to agree with the reindenter and with the
/// compiler about where a block ends.
pub(crate) fn find_directive(
    src: &str,
    bytes: &[u8],
    from: usize,
    limit: usize,
    name: &str,
) -> Option<Range<usize>> {
    let mut i = from;
    while let Some(at) = find(bytes, i, limit, b"@") {
        i = at + 1;
        if boundary_before(bytes, at)
            && src[at + 1..].starts_with(name)
            && word_end(bytes, at + 1) == at + 1 + name.len()
        {
            return Some(at..at + 1 + name.len());
        }
    }
    None
}

/// The next `{{-- marker --}}` comment at or after `from`, bounded by
/// `limit`.
pub(crate) fn find_marker_comment(
    src: &str,
    bytes: &[u8],
    from: usize,
    limit: usize,
    marker: &str,
) -> Option<Range<usize>> {
    let mut i = from;
    while let Some(start) = find(bytes, i, limit, b"{{--") {
        let close = find(bytes, start + 4, limit, b"--}}")?;
        if src[start + 4..close].trim() == marker {
            return Some(start..close + 4);
        }
        i = close + 4;
    }
    None
}
