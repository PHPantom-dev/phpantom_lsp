//! Where a template's imports go.
//!
//! A template's imports are not where the virtual PHP it lowers to holds
//! them: a PHP template's are the native `use` statements before its markup,
//! and a Blade template's are its `@use` directives, which the preprocessor
//! hoists into the prologue.  A new import is planned against the template's
//! own text and written in its syntax.

use tower_lsp_server::gen_lsp_types::{Position, Range, TextEdit};

use crate::completion::use_edit::{ExistingImport, FirstImport, UseBlockInfo};
use crate::template::source_map::TemplateSourceMap;

/// Where a Blade template's imports go, in the virtual-PHP coordinates
/// every edit is planned in.
///
/// A template imports with `@use('App\Models\Widget')` on a line of its
/// own, and a new one is anchored at the **end** of the line it follows:
/// the directive lowers to nothing, so the start of its line shares a
/// virtual column with the text that comes after it and the trip back
/// through the source map cannot tell the two apart.  The end of a line
/// is unambiguous in both directions.
#[derive(Debug, Clone)]
pub(crate) struct TemplateUseBlock {
    /// The end of the line each existing `@use` sits on, in the order
    /// [`UseBlockInfo::existing`] lists them.
    pub(crate) line_ends: Vec<Position>,
    /// Where an import that precedes every existing one goes.
    pub(crate) top: TemplateTop,
}

/// Where a template takes an import that precedes every `@use` it has.
///
/// Blade compiles `@use` to a PHP `use` statement where it stands, and PHP
/// rejects one inside a block, so the import has to stay out of whatever
/// the template's first line opens.
#[derive(Debug, Clone, Copy)]
pub(crate) enum TemplateTop {
    /// A PHP template can always put a native import before its markup.
    PhpTemplate,
    /// The start of the template, which the import is written before.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    LineStart(Position),
    /// Just inside the `@php` / `<?php` block the template opens with,
    /// where the import is a PHP `use` statement rather than a directive.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    PhpBlock(Position),
    /// The end of the line on which the directive the template opens with
    /// closes: a directive that lowers to nothing at all (`@use`,
    /// `@inject`) leaves no virtual column for the template's start, and
    /// opens no block for the import to land in.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    LineEnd(Position),
}

impl TemplateUseBlock {
    /// Every position [`Self::import_edit`] may write an import at.
    pub(crate) fn anchors(&self) -> impl Iterator<Item = Position> + '_ {
        let top = match self.top {
            TemplateTop::PhpTemplate => Position::default(),
            TemplateTop::LineStart(at) | TemplateTop::PhpBlock(at) | TemplateTop::LineEnd(at) => at,
        };
        self.line_ends.iter().copied().chain(std::iter::once(top))
    }

    /// The edit that imports `import` (a name, or a name behind its
    /// `function` / `const` modifier) as `@use('import')`, or under `alias`
    /// as `@use('import', 'alias')`.
    ///
    /// `key` is the import's sort key, compared against the `existing`
    /// imports' keys ([`UseBlockInfo::existing`]).  The import follows the
    /// last directive it sorts behind, written at the end of that
    /// directive's line, and goes to the top of the template when it sorts
    /// before all of them.  Anchoring on the line that comes *before* the
    /// new import rather than the one that comes after is what keeps the
    /// position addressable in the virtual PHP.
    pub(crate) fn import_edit(
        &self,
        existing: &[ExistingImport],
        key: &str,
        import: &str,
        alias: Option<&str>,
    ) -> TextEdit {
        let directive = || match alias {
            Some(alias) => format!("@use('{import}', '{alias}')"),
            None => format!("@use('{import}')"),
        };

        let comes_before = |existing: &str| {
            (UseBlockInfo::key_group(existing), existing) < (UseBlockInfo::key_group(key), key)
        };
        let anchor = existing
            .iter()
            .zip(&self.line_ends)
            .filter(|(existing, _)| comes_before(&existing.key))
            .map(|(_, end)| *end)
            .next_back();

        let (position, new_text) = match (anchor, self.top) {
            (_, TemplateTop::PhpTemplate) => (
                Position::default(),
                format!(
                    "<?php use {import}{}; ?>\n",
                    alias.map_or_else(String::new, |alias| format!(" as {alias}"))
                ),
            ),
            (Some(end), _) => (end, format!("\n{}", directive())),
            (None, TemplateTop::LineStart(start)) => (start, format!("{}\n", directive())),
            (None, TemplateTop::PhpBlock(inside)) => (
                inside,
                match alias {
                    Some(alias) => format!("\nuse {import} as {alias};"),
                    None => format!("\nuse {import};"),
                },
            ),
            (None, TemplateTop::LineEnd(end)) => (end, format!("\n{}", directive())),
        };
        TextEdit {
            range: Range {
                start: position,
                end: position,
            },
            new_text,
        }
    }
}

/// [`crate::completion::use_edit::analyze_use_block`] for a template, read
/// from the template's own text.  `map` is the template's source map, or
/// `None` for a template that was never lowered.
pub(crate) fn analyze_template_use_block(
    template: &str,
    map: Option<&TemplateSourceMap>,
) -> UseBlockInfo {
    if map.is_some_and(|map| map.copied.is_some()) {
        return UseBlockInfo {
            existing: Vec::new(),
            fallback: FirstImport::Inline(Position::default()),
            has_namespace: false,
            indent: String::new(),
            template: Some(TemplateUseBlock {
                line_ends: Vec::new(),
                top: TemplateTop::PhpTemplate,
            }),
        };
    }
    crate::blade::analyze_blade_use_block(template, map)
}
