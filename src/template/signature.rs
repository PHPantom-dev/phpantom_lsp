//! The docblock a template declares the variables it expects in.
//!
//! A template's signature is either the docblock marked
//! `@bladestan-signature`, wherever it sits, or the first docblock in the
//! file when only the template's prelude precedes it.  Template languages
//! differ in which text is inert and in what a prelude may hold, so callers
//! pass the source with their inert regions blanked, and a recogniser for the
//! prelude tokens of their own syntax.

use std::ops::Range;

use crate::php_type::PhpType;

/// The byte range of the docblock a template writes its signature in, and
/// whether it is the explicit `@bladestan-signature` form.
///
/// `masked` is the source with the template language's inert regions
/// blanked, offsets unchanged.  `prelude_token` returns the length of a
/// token of the template language's own that `rest` opens with and that may
/// precede an implicit signature, beyond the PHP open and close tags and
/// `use` imports every template allows.
pub(crate) fn signature_docblock(
    masked: &str,
    prelude_token: impl Fn(&str) -> Option<usize>,
) -> Option<(Range<usize>, bool)> {
    if let Some(range) = find_explicit_signature_docblock_from(masked, 0) {
        return Some((range, true));
    }
    find_leading_docblock(masked, prelude_token).map(|range| (range, false))
}

/// The signature's `@var` declarations, as (name without `$`, declared
/// type) pairs in source order and deduplicated.  `masked` and
/// `prelude_token` are as for [`signature_docblock`].
#[cfg(feature = "tempest")]
pub(crate) fn declarations(
    content: &str,
    masked: &str,
    prelude_token: impl Fn(&str) -> Option<usize>,
) -> Vec<(String, PhpType)> {
    match signature_docblock(masked, prelude_token) {
        Some((range, _)) => parse_var_declarations(&content[range]),
        None => Vec::new(),
    }
}

/// The byte range of the first docblock at or after `from` carrying a
/// `@bladestan-signature` marker. The marker may sit anywhere in the block,
/// so a leading description line is fine.
pub(crate) fn find_explicit_signature_docblock_from(
    masked: &str,
    mut from: usize,
) -> Option<Range<usize>> {
    while let Some(range) = next_docblock(masked, from) {
        if masked[range.clone()].contains("@bladestan-signature") {
            return Some(range);
        }
        from = range.end;
    }
    None
}

/// The byte range of the first docblock in the file, provided nothing but
/// whitespace, block delimiters, imports and the template's own prelude
/// tokens precedes it.
///
/// A docblock that appears *after* template code is a local annotation
/// about one statement, not the template's contract, so it does not become
/// an implicit signature. Imports are allowed to precede it because a
/// signature written with short class names needs them.
fn find_leading_docblock(
    masked: &str,
    prelude_token: impl Fn(&str) -> Option<usize>,
) -> Option<Range<usize>> {
    let mut rest = masked;
    let mut offset = 0;
    loop {
        let trimmed = rest.trim_start();
        offset += rest.len() - trimmed.len();
        rest = trimmed;

        if rest.starts_with("/**") {
            let range = next_docblock(masked, offset)?;
            return Some(range);
        }

        // Skip the delimiters a signature block is wrapped in and the
        // `use` imports its type names rely on.
        let skipped = ["<?php", "?>"]
            .iter()
            .find_map(|token| rest.strip_prefix(token).map(|_| token.len()))
            .or_else(|| {
                rest.strip_prefix("use ")
                    .and_then(|after| after.find(';').map(|end| 4 + end + 1))
            })
            .or_else(|| prelude_token(rest))?;
        offset += skipped;
        rest = &rest[skipped..];
    }
}

/// The byte range of the first `/** … */` docblock at or after `from`.
fn next_docblock(content: &str, from: usize) -> Option<Range<usize>> {
    let start = from + content[from..].find("/**")?;
    let end = content[start + 3..]
        .find("*/")
        .map(|i| start + 3 + i + 2)
        .unwrap_or(content.len());
    Some(start..end)
}

/// Every `@var Type $name` tag in a docblock as a (name without `$`, type)
/// pair, in source order and deduplicated.
pub(crate) fn parse_var_declarations(docblock: &str) -> Vec<(String, PhpType)> {
    let mut vars: Vec<(String, PhpType)> = Vec::new();
    for (name, ty) in crate::type_engine::variable::forward_walk::parse_var_docblock_pairs(docblock)
    {
        let name = name.trim_start_matches('$').to_string();
        if name.is_empty() || vars.iter().any(|(existing, _)| existing == &name) {
            continue;
        }
        vars.push((name, ty));
    }
    vars
}
