//! The fold regions Blade's own syntax gives a template.

use tower_lsp_server::gen_lsp_types::FoldingRange;

use crate::Backend;
use crate::folding::range_from_offsets;

impl Backend {
    /// Add fold regions the underlying PHP has no concept of: block directives
    /// (`@if`/`@endif` and friends, `@section`/`@endsection`,
    /// `@push`/`@endpush`, …) and `<x-component>`…`</x-component>` tag bodies.
    /// Reads the raw Blade source directly, so ranges land in Blade
    /// coordinates without any translation.
    pub(crate) fn push_blade_native_folds(&self, uri: &str, ranges: &mut Vec<FoldingRange>) {
        if !self.is_blade_file(uri) {
            return;
        }
        let Some(raw) = self.get_file_content_arc(uri) else {
            return;
        };
        let raw = raw.as_str();
        let known = &*self.blade.directives.read();
        let idx = crate::text_position::LineIndex::new(raw);

        for pair in super::balance::block_pairs(raw, known) {
            ranges.push(range_from_offsets(
                &idx,
                pair.opener.start as u32,
                pair.closer.end as u32,
                None,
            ));
        }

        // A tag with no closing tag of its own has no body to fold away.
        for tag in super::component_tags::tag_spans(raw) {
            if !tag.closed {
                continue;
            }
            ranges.push(range_from_offsets(
                &idx,
                tag.span.start as u32,
                tag.span.end as u32,
                None,
            ));
        }
    }
}
