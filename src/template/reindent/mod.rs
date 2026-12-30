//! Reindenting a template, for every template language written in HTML.
//!
//! Every line keeps its content and its line breaks; only the leading
//! whitespace changes. That needs no formatter for the CSS, JavaScript,
//! and PHP embedded in a template, and it cannot change what a template
//! renders, since HTML collapses leading whitespace everywhere except in
//! the few places that are left untouched.
//!
//! The model is a stack of open constructs. Each one adds a level of
//! indentation to the lines inside it:
//!
//! - a block of the template language (`@if` … `@endif`);
//! - an HTML or component element with a body (`<div>` … `</div>`),
//!   except an inline element or component that is followed by text on its
//!   own line, which is prose rather than structure;
//! - the attribute list of an opening tag that spans several lines, with
//!   the `>` or `/>` back at the tag's own level;
//! - a `{`, `[`, or `(` left open at the end of a line, wherever the
//!   language counts one, so the contents of a multi-line `x-data="{` are
//!   indented and the closing bracket returns to the opener's level;
//! - an attribute value that runs across lines.
//!
//! A `case` body is one more level inside its `switch`, an `else` sits at
//! its `if`'s level, and a closer that is the first thing on a line is
//! written at the level of the construct it closes.
//!
//! What a block does to the elements around it stays inside it, because it
//! only happens some of the time. An element that is left open in one, the
//! conditional-wrapper idiom, indents nothing after it, and a closing tag
//! in one ends no element from outside. The exception is an element that
//! every branch of an `if` with an `else` leaves open: it is still open
//! after the block, though it indents nothing there either.
//!
//! Some stretches are not laid out line by line but kept or moved whole,
//! as their [`RegionKind`] says.
//!
//! Two passes do the work. [`markup`] reads the HTML and asks the
//! [`Dialect`] about everything the language adds to it, and the walker
//! replays the events that come out against the stack.

mod elements;
mod markup;
mod walker;

use std::ops::Range;

#[cfg(feature = "laravel")]
pub(crate) use elements::{OPAQUE_ELEMENTS, PRESERVED_ELEMENTS, is_component_name};
#[cfg(feature = "laravel")]
pub(crate) use markup::{
    AttributeValue, attribute_head, find_closing_tag, is_attr_name_char, is_tag_name_char,
    static_tag_name,
};
pub(crate) use markup::{Dialect, Scanner};
use walker::{Walker, finish_file};

use super::TemplateFormatOptions;

/// Reindent `content`, written in the language `dialect` reads.
pub(crate) fn reindent<'a, D: Dialect<'a>>(
    content: &'a str,
    dialect: D,
    options: &TemplateFormatOptions,
) -> String {
    let events = Scanner::new(content, dialect).scan();
    let mut out = Walker::new(content, options, &D::STYLE).walk(&events);
    finish_file(&mut out, content, options);
    out
}

/// How a template language is laid out, where that is a matter of style.
pub(crate) struct Style {
    /// The delimiters of a comment, the language's own first.
    pub(crate) comments: &'static [(&'static str, &'static str)],
    /// How a comment written over several lines is laid out.
    pub(crate) comment_region: RegionKind,
    /// Elements whose children stay at the element's own level.
    pub(crate) unindented_elements: &'static [&'static str],
    /// Whether the constructs that open on one line indent what is in them
    /// by one level together, rather than by one each.
    pub(crate) one_level_per_line: bool,
}

// ── Events ──────────────────────────────────────────────────────────

/// What a stretch of a template between an opener and its terminator is
/// to the formatter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RegionKind {
    /// Byte for byte, its closing line included.
    Preserve,
    /// Byte for byte up to the terminator, whose line is laid out like
    /// any other when the terminator starts it.
    #[cfg_attr(not(feature = "twig"), expect(dead_code))]
    PreserveBody,
    /// Shifted as a block to one level inside the opener, with its own
    /// relative indentation kept.
    IndentPreserve,
    /// Shifted as a block by as much as the line it opens on, so that a
    /// construct written over several lines keeps the layout it has.
    Follow,
}

/// A stretch of a template that is kept or moved whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Region {
    pub(crate) kind: RegionKind,
    /// The terminator token, or `None` when the region runs to the end of
    /// the template.
    pub(crate) terminator: Option<Range<usize>>,
}

/// An open construct on the walker's stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Frame {
    /// An element with a body, by lower-cased name.
    Element(String),
    /// The attribute list of an opening tag whose `>` is on a later line.
    OpenTag,
    /// A block of the template language.
    Block,
    /// The body of a `case` or `default`.
    Case,
    /// A bracket left open at the end of a line, by its opening byte.
    Bracket(u8),
    /// An attribute value that runs across lines.
    Quote,
}

/// What the `>` of an opening tag does once the attribute list is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum After {
    Nothing,
    Element { name: String, counts: bool },
    Region(Region),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A construct opens; the frame is pushed at this offset.
    Open { frame: Frame, counts: bool },
    /// `</name>`.
    CloseElement(String),
    /// An opening tag that ends these elements when they are the innermost
    /// ones, as the next `<li>` does the one before it.
    ImpliedEnds(&'static [&'static str]),
    /// The `>` or `/>` of an opening tag. `pops` when the tag's name is on
    /// an earlier line, so an `OpenTag` frame is waiting for it.
    TagEnd { pops: bool, after: After },
    /// `@endif` and every other block closer.
    CloseBlock,
    /// `else` and its relatives, which end one branch of a block.  One of
    /// the branches is sure to be taken when it is `exhaustive`.  A
    /// `Reopen` follows.
    Else { exhaustive: bool },
    /// The next branch of a block starts.
    Reopen,
    /// A closing bracket, by the byte that opened it.
    CloseBracket(u8),
    /// The closing quote of a multi-line attribute value.
    CloseQuote,
    /// `@break`, which ends a `case` body after its own line.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    Break,
    /// `case` and `default`: closes the previous case body, if any, and is
    /// followed by an `Open` for the new one.
    Case,
    /// A region begins.
    Region(Region),
    /// A bracket that closed on the line it opened on; nothing to do.
    Dead,
}

/// Something the scanner found, at the offset where it takes effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) at: usize,
    pub(crate) kind: Kind,
}
