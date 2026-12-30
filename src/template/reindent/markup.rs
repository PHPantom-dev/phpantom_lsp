//! The first pass over a template: every opener, closer, region, and
//! bracket becomes an [`Event`] at its byte offset, in template order,
//! for the walker to replay against its stack.
//!
//! The HTML is read here. Everything the template language adds to it,
//! its [`Dialect`] reads, pushing events of its own.

use std::ops::Range;

use crate::text_position::LineIndex;
use crate::text_scan::{find, find_byte};

use super::elements::{
    INLINE_ELEMENTS, VOID_ELEMENTS, element_region_kind, implied_ends, is_component_name,
};
use super::{After, Event, Frame, Kind, Region, RegionKind, Style};

/// What a template language adds to the HTML it is written in.
pub(crate) trait Dialect<'a>: Sized {
    const STYLE: Style;

    /// Scan the construct of the language that starts at `at`, in the text
    /// of the template or between the attributes of a tag, and return the
    /// offset to go on from. `None` when none starts there.
    fn scan_construct(scanner: &mut Scanner<'a, Self>, at: usize) -> Option<usize>;

    /// Scan the byte at `at` of plain text and return the offset to go on
    /// from.
    fn scan_text(scanner: &mut Scanner<'a, Self>, at: usize) -> usize;

    /// Scan an attribute value, without its quotes.
    fn scan_value(scanner: &mut Scanner<'a, Self>, start: usize, end: usize);

    /// The name of an element that the template computes, where one starts
    /// at `at`, and the offset it ends at.
    fn computed_tag_name(scanner: &Scanner<'a, Self>, at: usize) -> Option<(String, usize)>;

    /// The `quote` that ends the attribute value whose text starts at
    /// `from`.
    fn closing_quote(scanner: &Scanner<'a, Self>, from: usize, quote: u8) -> Option<usize> {
        find_byte(scanner.bytes, from, quote)
    }

    /// Scan an attribute value without quotes, which ends at `end` when
    /// nothing of the language is in it, and return where it does end.
    fn scan_unquoted_value(_scanner: &mut Scanner<'a, Self>, _start: usize, end: usize) -> usize {
        end
    }

    /// Record what a stretch of the template that is kept or moved whole
    /// opens and closes for the lines after it.
    fn skip_stretch(_scanner: &mut Scanner<'a, Self>, _stretch: Range<usize>) {}
}

/// One open bracket the scanner has seen and not yet closed.
struct OpenBracket {
    byte: u8,
    /// The `Open` event it emitted, when it counts (a `(` only counts
    /// when it ends its line).
    event: Option<usize>,
}

pub(crate) struct Scanner<'a, D> {
    pub(crate) src: &'a str,
    pub(crate) bytes: &'a [u8],
    pub(crate) dialect: D,
    lines: LineIndex<'a>,
    events: Vec<Event>,
    brackets: Vec<OpenBracket>,
}

impl<'a, D: Dialect<'a>> Scanner<'a, D> {
    pub(super) fn new(src: &'a str, dialect: D) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            dialect,
            lines: LineIndex::new(src),
            events: Vec::new(),
            brackets: Vec::new(),
        }
    }

    fn line_of(&self, offset: usize) -> usize {
        self.lines.line_of(offset)
    }

    /// Whether only spaces, tabs, and a carriage return follow `from` on
    /// its line.
    fn rest_of_line_blank(&self, from: usize) -> bool {
        self.bytes[from..]
            .iter()
            .take_while(|b| **b != b'\n')
            .all(|b| matches!(b, b' ' | b'\t' | b'\r'))
    }

    pub(crate) fn push(&mut self, at: usize, kind: Kind) {
        self.events.push(Event { at, kind });
    }

    pub(super) fn scan(mut self) -> Vec<Event> {
        let mut i = 0;
        while i < self.bytes.len() {
            i = match D::scan_construct(&mut self, i) {
                Some(end) => end,
                None if self.bytes[i] == b'<' => self.scan_markup(i),
                None => D::scan_text(&mut self, i),
            };
        }
        self.events
    }

    // ── Brackets and strings ────────────────────────────────────────

    #[cfg(feature = "laravel")]
    pub(crate) fn has_open_bracket(&self) -> bool {
        !self.brackets.is_empty()
    }

    pub(crate) fn open_bracket(&mut self, at: usize) -> usize {
        let byte = self.bytes[at];
        // A parenthesis is call syntax as often as it is a block, and its
        // contents are continuation lines unless the author broke the
        // line right after it.
        let counts = byte != b'(' || self.rest_of_line_blank(at + 1);
        let event = counts.then(|| {
            self.push(
                at,
                Kind::Open {
                    frame: Frame::Bracket(byte),
                    counts: true,
                },
            );
            self.events.len() - 1
        });
        self.brackets.push(OpenBracket { byte, event });
        at + 1
    }

    pub(crate) fn close_bracket(&mut self, at: usize) -> usize {
        let opener = match self.bytes[at] {
            b')' => b'(',
            b']' => b'[',
            _ => b'{',
        };
        let Some(index) = self.brackets.iter().rposition(|b| b.byte == opener) else {
            return at + 1;
        };
        let open = self.brackets.drain(index..).next().unwrap_or(OpenBracket {
            byte: opener,
            event: None,
        });
        if let Some(event) = open.event {
            if self.line_of(self.events[event].at) == self.line_of(at) {
                // Opened and closed on one line: no line is inside it.
                self.events[event].kind = Kind::Dead;
            } else {
                self.push(at, Kind::CloseBracket(opener));
            }
        }
        at + 1
    }

    /// Skip the string literal opening at `at`, when it closes on the
    /// same line before `limit`; an apostrophe in prose closes nothing.
    pub(crate) fn skip_string(&self, at: usize, limit: usize) -> Option<usize> {
        let quote = self.bytes[at];
        let mut i = at + 1;
        while i < limit {
            match self.bytes[i] {
                b'\n' => return None,
                b'\\' => i += 2,
                b if b == quote => return Some(i + 1),
                _ => i += 1,
            }
        }
        None
    }

    // ── Regions ─────────────────────────────────────────────────────

    /// Record a region opened at `at`, unless it opens and closes on one
    /// line, in which case no line is inside it and there is nothing to
    /// do.
    pub(crate) fn region(&mut self, at: usize, kind: RegionKind, terminator: Option<Range<usize>>) {
        if let Some(terminator) = &terminator
            && self.line_of(terminator.start) == self.line_of(at)
        {
            return;
        }
        self.push(at, Kind::Region(Region { kind, terminator }));
    }

    /// Record the region opened at `at` whose terminator is the next
    /// `close` from `from` on, and return the offset past it.
    fn delimited_region(&mut self, at: usize, from: usize, close: &[u8]) -> usize {
        let terminator =
            find(self.bytes, from, self.bytes.len(), close).map(|start| start..start + close.len());
        let end = terminator.as_ref().map_or(self.bytes.len(), |t| t.end);
        self.region(at, D::STYLE.comment_region, terminator);
        D::skip_stretch(self, at..end);
        end
    }

    // ── Markup ──────────────────────────────────────────────────────

    fn scan_markup(&mut self, at: usize) -> usize {
        let rest = &self.bytes[at..];
        if rest.starts_with(b"<!--") {
            return self.delimited_region(at, at + 4, b"-->");
        }
        if rest.starts_with(b"<?") {
            return self.delimited_region(at, at + 2, b"?>");
        }
        if rest.starts_with(b"<!") {
            return find_byte(self.bytes, at, b'>').map_or(self.bytes.len(), |gt| gt + 1);
        }
        if rest.starts_with(b"</") {
            let Some((name, name_end)) = self.tag_name(at + 2) else {
                return at + 1;
            };
            let end = find_byte(self.bytes, name_end, b'>').map_or(self.bytes.len(), |gt| gt + 1);
            self.push(at, Kind::CloseElement(name));
            return end;
        }
        match self.tag_name(at + 1) {
            Some((name, name_end)) => self.scan_tag(at, name, name_end),
            None => at + 1,
        }
    }

    /// The name of the element whose tag names it at `from`: one written
    /// out, or one the template computes.
    fn tag_name(&self, from: usize) -> Option<(String, usize)> {
        D::computed_tag_name(self, from).or_else(|| static_tag_name(self.src, from))
    }

    fn scan_tag(&mut self, lt: usize, name: String, name_end: usize) -> usize {
        let tag_line = self.line_of(lt);
        let ended = implied_ends(&name);
        if !ended.is_empty() {
            self.push(lt, Kind::ImpliedEnds(ended));
        }
        let open_tag = self.events.len();
        self.push(
            name_end,
            Kind::Open {
                frame: Frame::OpenTag,
                counts: true,
            },
        );

        let mut i = name_end;
        let (gt, self_closing) = loop {
            while i < self.bytes.len() && self.bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let Some(&byte) = self.bytes.get(i) else {
                // An unterminated tag: its attributes run to the end.
                return self.bytes.len();
            };
            if let Some(end) = D::scan_construct(self, i) {
                i = end;
                continue;
            }
            i = match byte {
                b'>' => break (i, false),
                b'/' if self.bytes.get(i + 1) == Some(&b'>') => break (i, true),
                b'/' => i + 1,
                b'\'' | b'"' => self.scan_attribute_value(i),
                b'(' | b'[' | b'{' => self.open_bracket(i),
                b')' | b']' | b'}' => self.close_bracket(i),
                b if is_attr_name_char(b as char) || b == b'$' => self.scan_attribute(i),
                _ => i + 1,
            };
        };

        let end = gt + if self_closing { 2 } else { 1 };
        let pops = self.line_of(gt) != tag_line;
        if !pops {
            self.events[open_tag].kind = Kind::Dead;
        }

        let after = if self_closing || VOID_ELEMENTS.contains(&name.as_str()) {
            After::Nothing
        } else if let Some(kind) = element_region_kind(&name) {
            match find_closing_tag(self.src, end, &name) {
                Some(terminator) => {
                    let resume = terminator.end;
                    let after = if self.line_of(terminator.start) == self.line_of(gt) {
                        After::Nothing
                    } else {
                        After::Region(Region {
                            kind,
                            terminator: Some(terminator),
                        })
                    };
                    self.push(gt, Kind::TagEnd { pops, after });
                    D::skip_stretch(self, end..resume);
                    return resume;
                }
                None => After::Region(Region {
                    kind,
                    terminator: None,
                }),
            }
        } else if D::STYLE.unindented_elements.contains(&name.as_str()) {
            After::Element {
                name,
                counts: false,
            }
        } else {
            // Prose rather than structure, which its closing tag has to be
            // told apart from what it is in all the same.
            let is_prose = (INLINE_ELEMENTS.contains(&name.as_str()) || is_component_name(&name))
                && self.text_follows(end);
            After::Element {
                name,
                counts: !is_prose,
            }
        };
        let unterminated_region = matches!(&after, After::Region(r) if r.terminator.is_none());
        self.push(gt, Kind::TagEnd { pops, after });
        if unterminated_region {
            self.bytes.len()
        } else {
            end
        }
    }

    /// Whether text, rather than another tag or the end of the line,
    /// follows the opening tag ending at `from`.
    fn text_follows(&self, from: usize) -> bool {
        self.bytes[from..]
            .iter()
            .find(|b| !matches!(b, b' ' | b'\t'))
            .is_some_and(|b| !matches!(b, b'<' | b'\n' | b'\r'))
    }

    /// An attribute, with its value when it has one.
    fn scan_attribute(&mut self, at: usize) -> usize {
        match attribute_head(self.bytes, at, self.bytes.len()).1 {
            AttributeValue::None(end) => end,
            AttributeValue::Unquoted(value) => D::scan_unquoted_value(self, value.start, value.end),
            AttributeValue::Quoted(quote_at) => self.scan_attribute_value(quote_at),
        }
    }

    /// A quoted attribute value. One that runs across lines is a frame:
    /// its lines are indented inside it, and the closing quote returns to
    /// the attribute's level.
    fn scan_attribute_value(&mut self, quote_at: usize) -> usize {
        let quote = self.bytes[quote_at];
        let Some(close) = D::closing_quote(self, quote_at + 1, quote) else {
            return quote_at + 1;
        };
        if self.line_of(quote_at) == self.line_of(close) {
            D::scan_value(self, quote_at + 1, close);
            return close + 1;
        }
        // A value whose content starts on the next line is a block, one
        // level in; a value whose content starts on the attribute's own
        // line continues at the attribute's level.
        let block = self.rest_of_line_blank(quote_at + 1);
        self.push(
            quote_at,
            Kind::Open {
                frame: Frame::Quote,
                counts: block,
            },
        );
        D::scan_value(self, quote_at + 1, close);
        self.push(close, Kind::CloseQuote);
        close + 1
    }
}

/// The characters a tag name is spelled with, a component's included.
/// Dots separate directories (`forms.input`), a double colon a package
/// namespace (`pkg::calendar`), and `<x-slot:title>` names a slot the same
/// way.
pub(crate) fn is_tag_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | ':' | '_')
}

/// The characters an HTML attribute name is spelled with, which is a
/// wider set than a tag name's: `wire:model.live`, `x-on:keydown`, and
/// `@click` are all legal there.
pub(crate) fn is_attr_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | ':' | '_' | '@')
}

/// The tag name written out at `from`, lower-cased, and where it ends.
pub(crate) fn static_tag_name(src: &str, from: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if !bytes.get(from)?.is_ascii_alphabetic() {
        return None;
    }
    let mut end = from;
    while end < bytes.len() && is_tag_name_char(bytes[end] as char) {
        end += 1;
    }
    Some((src[from..end].to_ascii_lowercase(), end))
}

/// The closing tag `</name>` at or after `from`, case-insensitively.
pub(crate) fn find_closing_tag(src: &str, from: usize, name: &str) -> Option<Range<usize>> {
    let bytes = src.as_bytes();
    let mut i = from;
    while let Some(at) = find(bytes, i, bytes.len(), b"</") {
        let name_end = at + 2 + name.len();
        if src
            .get(at + 2..name_end)
            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
            && bytes
                .get(name_end)
                .is_none_or(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            let gt = find_byte(bytes, name_end, b'>').unwrap_or(bytes.len() - 1);
            return Some(at..gt + 1);
        }
        i = at + 2;
    }
    None
}

/// Where an attribute's value starts, once its name and any `=` have
/// been lexed.
pub(crate) enum AttributeValue {
    /// A boolean attribute, or one whose `=` is not followed by a value:
    /// the attribute ends at this offset.
    None(usize),
    /// A quoted value opens at this offset (the quote byte itself).
    Quoted(usize),
    /// An unquoted value, as far as it runs.
    Unquoted(Range<usize>),
}

/// Lex one attribute's name and, when present, where its value begins.
/// `limit` bounds the scan.
pub(crate) fn attribute_head(
    bytes: &[u8],
    at: usize,
    limit: usize,
) -> (Range<usize>, AttributeValue) {
    let mut i = at;
    while i < limit && (is_attr_name_char(bytes[i] as char) || bytes[i] == b'$') {
        i += 1;
    }
    let name = at..i;
    let mut j = i;
    while j < limit && bytes[j].is_ascii_whitespace() {
        j += 1;
    }
    if bytes.get(j) != Some(&b'=') {
        return (name, AttributeValue::None(i));
    }
    j += 1;
    while j < limit && bytes[j].is_ascii_whitespace() {
        j += 1;
    }
    match bytes.get(j) {
        Some(b'\'' | b'"') => (name, AttributeValue::Quoted(j)),
        Some(_) => {
            // An unquoted value runs to whitespace or the tag's end.
            let mut k = j;
            while k < limit && !bytes[k].is_ascii_whitespace() && bytes[k] != b'>' {
                k += 1;
            }
            (name, AttributeValue::Unquoted(j..k))
        }
        None => (name, AttributeValue::None(j)),
    }
}
