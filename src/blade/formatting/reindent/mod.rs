//! Reindent-only formatting for Blade templates.
//!
//! [`crate::template::reindent`] lays the lines out; this is what Blade
//! adds to the HTML it reads. A block directive (`@if` … `@endif`) opens a
//! level, including any pair the template itself defines by writing an
//! `@end…` for it, and so does a bracket left open at the end of a line in
//! directive arguments, echoes, attribute values, and plain text alike, so
//! the contents of a multi-line `@props([` or `@if (` are indented and the
//! closing bracket returns to the opener's level. The children of `<html>`
//! stay at its level.
//!
//! Bodies of `<script>`, `<style>`, `@php`, `<?php … ?>`, and multi-line
//! comments are shifted as a block to the enclosing level with their own
//! relative indentation kept. Bodies of `<pre>`, `<textarea>`, and
//! `@verbatim`, and the lines between `{{-- blade-formatter-disable --}}`
//! and `{{-- blade-formatter-enable --}}`, are left byte for byte, their
//! closing line included: whitespace there is output.
//!
//! Regions Blade ignores directives in are read the way `crate::
//! blade::balance` reads them, and the block table is the same one the
//! unbalanced-directive diagnostic checks against, so the formatter and
//! the diagnostic cannot disagree about what closes what.

mod scanner;

use crate::template::TemplateFormatOptions;
use crate::template::reindent;

pub(super) use crate::template::reindent::{
    AttributeValue, OPAQUE_ELEMENTS, PRESERVED_ELEMENTS, attribute_head, find_closing_tag,
    is_component_name,
};
pub(super) use scanner::{find_directive, find_marker_comment, tag_name};

pub(super) const DISABLE_MARKER: &str = "blade-formatter-disable";
pub(super) const ENABLE_MARKER: &str = "blade-formatter-enable";

/// Reindent `content` with `options`.
pub fn reindent(content: &str, options: &TemplateFormatOptions) -> String {
    reindent::reindent(content, scanner::Blade::new(content), options)
}
