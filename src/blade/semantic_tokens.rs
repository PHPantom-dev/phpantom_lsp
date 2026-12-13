//! The semantic tokens Blade's own syntax gets: directives, echo
//! delimiters and comments.

use crate::Backend;
use crate::semantic_tokens::{AbsoluteToken, TT_COMMENT, TT_KEYWORD};

impl Backend {
    /// Scan Blade source for directives, echo delimiters, and comments and
    /// emit semantic tokens in original Blade coordinates.
    ///
    /// Token type assignments:
    /// - Blade directives (`@if`, `@foreach`, etc.) → `keyword`
    /// - Echo delimiters (`{{ }}`, `{!! !!}`) → `keyword`
    /// - Comment blocks (`{{-- ... --}}`) → `comment` (entire span)
    ///
    /// The regions Blade itself does not compile (`{{-- --}}` comments,
    /// `@verbatim` blocks, `@php` blocks) come from the same
    /// [`inert_regions`] scan the directive-balance check and the `@props`
    /// reader use, and a candidate `@` is read by the same
    /// [`directive_head`] rule the formatter applies, so a `@@if` escape or
    /// a `@{{ … }}` literal echo is coloured as the text it compiles to.
    ///
    /// [`inert_regions`]: crate::blade::signature::inert_regions
    /// [`directive_head`]: crate::blade::directives::directive_head
    pub(crate) fn blade_semantic_tokens(&self, content: &str) -> Vec<AbsoluteToken> {
        let known = self.blade.directives.read();
        use crate::blade::directives::{DirectiveHead, directive_head};
        use crate::blade::signature::{InertOpener, echo_delimiters, inert_regions, is_echo_start};

        let bytes = content.as_bytes();
        let lines = crate::text_position::LineIndex::new(content);
        let mut tokens = Vec::new();
        // A token cannot span lines, so a range covering several is one
        // token per line, each measured in UTF-16 units from its line start.
        let mut push = |token_type: u32, range: std::ops::Range<usize>| {
            let mut at = range.start;
            for segment in content[range.clone()].split_inclusive('\n') {
                let text = segment.trim_end_matches(['\n', '\r']);
                if !text.is_empty() {
                    let from = lines.position(at);
                    let to = lines.position(at + text.len());
                    tokens.push(AbsoluteToken {
                        line: from.line,
                        start_char: from.character,
                        length: to.character - from.character,
                        token_type,
                        modifiers: 0,
                    });
                }
                at += segment.len();
            }
        };
        let directive_at = |at: usize| match directive_head(content, bytes, at, bytes.len()) {
            DirectiveHead::Named { name, name_end, .. } => {
                (known.builtin(name).map(|d| at..at + 1 + d.len()), name_end)
            }
            DirectiveHead::None(end)
            | DirectiveHead::Escaped(end)
            | DirectiveHead::LiteralEcho(end) => (None, end),
        };

        let regions = inert_regions(content, true);
        let mut regions = regions.iter().peekable();
        let mut i = 0;
        while i < bytes.len() {
            while regions.peek().is_some_and(|region| region.span.end <= i) {
                regions.next();
            }
            if let Some(region) = regions.peek()
                && region.span.start <= i
            {
                if region.span.start == i {
                    match region.opener {
                        InertOpener::Comment => push(TT_COMMENT, region.span.clone()),
                        // The directives fencing the region are Blade;
                        // nothing between them is.
                        InertOpener::Verbatim
                        | InertOpener::PhpBlock
                        | InertOpener::PhpStatement => {
                            if let (Some(range), _) = directive_at(region.span.start) {
                                push(TT_KEYWORD, range);
                            }
                            let closer = match region.opener {
                                InertOpener::Verbatim => "@endverbatim".len(),
                                InertOpener::PhpBlock => "@endphp".len(),
                                _ => 0,
                            };
                            if region.terminated && closer > 0 {
                                push(TT_KEYWORD, region.span.end - closer..region.span.end);
                            }
                        }
                    }
                }
                i = region.span.end;
                regions.next();
                continue;
            }

            i = match bytes[i] {
                b'{' if is_echo_start(bytes, i) => {
                    let (open, _) = echo_delimiters(bytes, i);
                    push(TT_KEYWORD, i..i + open.len());
                    i + open.len()
                }
                b'}' if bytes[i..].starts_with(b"}}") && (i == 0 || bytes[i - 1] != b'}') => {
                    let len = if bytes[i..].starts_with(b"}}}") { 3 } else { 2 };
                    push(TT_KEYWORD, i..i + len);
                    i + len
                }
                b'!' if bytes[i..].starts_with(b"!!}") => {
                    push(TT_KEYWORD, i..i + 3);
                    i + 3
                }
                b'@' => {
                    let (range, end) = directive_at(i);
                    if let Some(range) = range {
                        push(TT_KEYWORD, range);
                    }
                    end
                }
                _ => i + 1,
            };
        }

        tokens
    }
}
