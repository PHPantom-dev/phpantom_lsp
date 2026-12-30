//! The indentation of a Twig template, from the nesting of its HTML
//! elements and Twig blocks.
//!
//! [`crate::template::reindent`] lays the lines out; this is what Twig
//! adds to the HTML it reads.

use std::ops::Range;

use crate::template::TemplateFormatOptions;
use crate::template::reindent::{Dialect, Frame, Kind, RegionKind, Scanner, Style, reindent};
use crate::twig::syntax::{Stretch, Tag, TagKind, stretches};

use super::tags::{Role, TemplateTags};

/// Reindent `content`, whose tags are `tags`, with `options`.
pub(super) fn lay_out(
    content: &str,
    tags: TemplateTags,
    options: &TemplateFormatOptions,
) -> String {
    reindent(content, Twig { tags }, options)
}

/// The element that Symfony's `form_start()` and `form_end()` write the
/// tags of.
const FORM: &str = "form";

/// The Twig half of the scanner.
struct Twig {
    tags: TemplateTags,
}

impl<'a> Dialect<'a> for Twig {
    const STYLE: Style = Style {
        comments: &[("{#", "#}"), ("<!--", "-->")],
        comment_region: RegionKind::Follow,
        unindented_elements: &[],
        one_level_per_line: true,
    };

    fn scan_construct(scanner: &mut Scanner<'a, Self>, at: usize) -> Option<usize> {
        if scanner.bytes[at] != b'{' {
            return None;
        }
        let index = scanner.dialect.tags.index_at(at)?;
        Some(scanner.scan_twig_tag(index))
    }

    fn scan_text(_scanner: &mut Scanner<'a, Self>, at: usize) -> usize {
        at + 1
    }

    fn scan_value(scanner: &mut Scanner<'a, Self>, start: usize, end: usize) {
        let mut i = start;
        while i < end {
            i = match Self::scan_construct(scanner, i) {
                Some(past) => past,
                None => match scanner.bytes[i] {
                    b'\'' | b'"' => scanner.skip_string(i, end).unwrap_or(i + 1),
                    b'(' | b'[' | b'{' => scanner.open_bracket(i),
                    b')' | b']' | b'}' => scanner.close_bracket(i),
                    _ => i + 1,
                },
            };
        }
    }

    fn computed_tag_name(scanner: &Scanner<'a, Self>, at: usize) -> Option<(String, usize)> {
        let (tag, _) = scanner.dialect.tags.get(scanner.dialect.tags.index_at(at)?);
        // The tags of one element may well compute its name in different
        // ways (`<{{ tag|default('h2') }}>` … `</{{ tag }}>`).
        (tag.kind == TagKind::Print).then(|| ("{{}}".to_string(), tag.end))
    }

    fn closing_quote(scanner: &Scanner<'a, Self>, from: usize, quote: u8) -> Option<usize> {
        let mut i = from;
        while let Some(&byte) = scanner.bytes.get(i) {
            if byte == quote {
                return Some(i);
            }
            let tag = (byte == b'{')
                .then(|| scanner.dialect.tags.index_at(i))
                .flatten();
            i = tag.map_or(i + 1, |index| scanner.dialect.tags.get(index).0.end);
        }
        None
    }

    fn scan_unquoted_value(scanner: &mut Scanner<'a, Self>, start: usize, _end: usize) -> usize {
        let mut i = start;
        while let Some(&byte) = scanner.bytes.get(i) {
            if byte.is_ascii_whitespace() || byte == b'>' {
                break;
            }
            i = Self::scan_construct(scanner, i).unwrap_or(i + 1);
        }
        i
    }

    fn skip_stretch(scanner: &mut Scanner<'a, Self>, stretch: Range<usize>) {
        for index in scanner.dialect.tags.indexes_in(stretch.clone()) {
            let tags = &scanner.dialect.tags;
            let kind = match tags.get(index).1 {
                Role::Opens(closer) if tags.get(closer).0.start >= stretch.end => Kind::Open {
                    frame: Frame::Block,
                    counts: true,
                },
                Role::Closes(opener) if tags.get(opener).0.start < stretch.start => {
                    Kind::CloseBlock
                }
                _ => continue,
            };
            scanner.push(stretch.end, kind);
        }
    }
}

impl<'a> Scanner<'a, Twig> {
    /// Record what the tag at `index` does to the lines around it, and
    /// return the offset to go on from.
    fn scan_twig_tag(&mut self, index: usize) -> usize {
        let (tag, role) = self.dialect.tags.get(index);
        match role {
            Role::Closes(_) => self.push(tag.start, Kind::CloseBlock),
            Role::EndsForm => self.push(tag.start, Kind::CloseElement(FORM.to_string())),
            Role::Splits { exhaustive } => self.push(tag.start, Kind::Else { exhaustive }),
            Role::Case => self.push(tag.start, Kind::Case),
            Role::Ignores(last) => {
                let end = self.dialect.tags.ignored_until(last);
                self.region(
                    tag.start,
                    RegionKind::Preserve,
                    last.map(|_| last_delimiter(end)),
                );
                Twig::skip_stretch(self, tag.end..end);
                return end;
            }
            Role::Plain | Role::Opens(_) | Role::Keeps(..) | Role::StartsForm => {}
        }
        if self.src[tag.start..tag.end].contains('\n') {
            let kind = if has_string_across_lines(self.src, &tag) {
                RegionKind::Preserve
            } else {
                RegionKind::Follow
            };
            self.region(tag.start, kind, Some(last_delimiter(tag.end)));
        }
        let opened = |frame| Kind::Open {
            frame,
            counts: true,
        };
        match role {
            Role::Opens(_) => self.push(tag.end, opened(Frame::Block)),
            Role::StartsForm => self.push(tag.end, opened(Frame::Element(FORM.to_string()))),
            Role::Case => self.push(tag.end, opened(Frame::Case)),
            Role::Splits { .. } => self.push(tag.end, Kind::Reopen),
            Role::Keeps(kind, closer) => {
                let (closer, _) = self.dialect.tags.get(closer);
                self.region(tag.end, kind, Some(closer.start..closer.end));
                return closer.end;
            }
            Role::Plain | Role::Closes(_) | Role::Ignores(_) | Role::EndsForm => {}
        }
        tag.end
    }
}

/// The closing delimiter of the tag that ends at `end`.
fn last_delimiter(end: usize) -> Range<usize> {
    end - 2..end
}

/// Whether a string in the tag `tag` runs across lines.  The whitespace in
/// one is part of its value.
fn has_string_across_lines(content: &str, tag: &Tag) -> bool {
    tag.kind != TagKind::Comment
        && stretches(content.as_bytes(), tag.code(content))
            .any(|(stretch, range)| stretch == Stretch::String && content[range].contains('\n'))
}
