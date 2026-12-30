//! How the reindenter classifies HTML elements: the ones without a
//! closing tag, the ones that flow with text, and the ones whose body is
//! kept or shifted whole.

use super::RegionKind;

/// Elements that never have a closing tag.
pub(super) const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Elements that flow with text, so one followed by text on its line is
/// prose and indents nothing.
pub(super) const INLINE_ELEMENTS: &[&str] = &[
    "a", "abbr", "b", "bdi", "bdo", "cite", "code", "data", "dfn", "em", "i", "kbd", "mark", "q",
    "rp", "rt", "ruby", "s", "samp", "small", "span", "strong", "sub", "sup", "time", "u", "var",
];

/// Elements whose body is kept as it is: their whitespace is rendered
/// (`<pre>`, `<textarea>`).
pub(crate) const PRESERVED_ELEMENTS: &[&str] = &["pre", "textarea"];

/// Elements whose body is another language, shifted as a block rather
/// than reindented line by line.
pub(crate) const OPAQUE_ELEMENTS: &[&str] = &["script", "style"];

/// The elements that the opening tag of `name` ends when they are open
/// right around it, because HTML lets their closing tags be left out.
pub(super) fn implied_ends(name: &str) -> &'static [&'static str] {
    match name {
        "li" => &["li"],
        "p" => &["p"],
        "dt" | "dd" => &["dt", "dd"],
        "option" => &["option"],
        "optgroup" => &["option", "optgroup"],
        "td" | "th" => &["td", "th"],
        "tr" => &["td", "th", "tr"],
        "tbody" | "tfoot" => &["td", "th", "tr", "thead", "tbody"],
        _ => &[],
    }
}

pub(super) fn element_region_kind(name: &str) -> Option<RegionKind> {
    if PRESERVED_ELEMENTS.contains(&name) {
        Some(RegionKind::Preserve)
    } else if OPAQUE_ELEMENTS.contains(&name) {
        Some(RegionKind::IndentPreserve)
    } else {
        None
    }
}

/// `<x-alert>`, `<flux:button>`, `<livewire:counter>`, and any custom
/// element: a name with a dash or a colon.
pub(crate) fn is_component_name(name: &str) -> bool {
    name.contains('-') || name.contains(':')
}
