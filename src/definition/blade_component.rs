//! Go-to-definition on a Blade component tag.
//!
//! `<x-alert>`, `<flux:button>` and `<livewire:counter>` are HTML, and the virtual PHP the
//! rest of go-to-definition works from emits a tag's call where the tag
//! *closes* rather than where its name is written, so the tag name has no
//! position in it to resolve from. This reads the raw Blade buffer
//! instead, the same way component completion does.
//!
//! A Livewire view's `wire:model` and `wire:click` values are HTML too, and
//! name a member of its component the same way.

use tower_lsp_server::gen_lsp_types::{Location, Position, Range};

use crate::Backend;
use crate::blade::component_tags::{TagCursor, tag_context_at};
use crate::blade::discovery::LivewireTarget;
use crate::blade::wire_attributes::{WireCursor, WireTarget, wire_cursor_at};
use crate::text_position::position_to_byte_offset;

impl Backend {
    /// The declaration the component tag at `position` names: the class
    /// backing it, or, for an anonymous component, the template Laravel
    /// renders in its place.  In a `wire:` attribute's value, the member of
    /// the Livewire component it names.
    pub(crate) fn blade_component_tag_definition(
        &self,
        uri: &str,
        position: Position,
    ) -> Option<Location> {
        let content = self.get_file_content(uri)?;
        let offset = position_to_byte_offset(&content, position);
        if let Some(cursor) = wire_cursor_at(&content, offset) {
            return self.wire_member_definition(uri, &cursor);
        }
        let ctx = tag_context_at(&content, offset)?;
        if ctx.cursor != TagCursor::Name || ctx.name.is_empty() {
            return None;
        }
        match ctx.kind.blade_name(&ctx.name) {
            None => self.livewire_component_location(&ctx.name),
            Some(name) => self
                .blade_component_fqn(&name)
                .and_then(|fqn| self.class_declaration_location(&fqn))
                .or_else(|| self.anonymous_component_template(&name)),
        }
    }

    /// The property or action a `wire:` attribute value names, in the
    /// Livewire component the template at `uri` renders with.
    fn wire_member_definition(&self, uri: &str, cursor: &WireCursor) -> Option<Location> {
        if cursor.name.is_empty() {
            return None;
        }
        let class = self.livewire_view_component(uri)?;
        self.class_member_declaration_location(
            &class.fqn(),
            &cursor.name,
            cursor.target == WireTarget::Property,
        )
    }

    /// Where the Livewire component `name` is declared: its class, or the
    /// file a view-based component writes its class in.
    pub(crate) fn livewire_component_location(&self, name: &str) -> Option<Location> {
        match self.livewire_component_target(name)? {
            LivewireTarget::Class(fqn) => self.class_declaration_location(&fqn),
            LivewireTarget::File(path) => Some(Location {
                uri: crate::util::path_to_url(&path)?,
                range: Range::default(),
            }),
        }
    }

    /// The template a tag no class answers for renders, at its first
    /// character: an anonymous component has no declaration to point at,
    /// so the file itself is the definition.
    fn anonymous_component_template(&self, tag: &str) -> Option<Location> {
        let view = self.anonymous_component_view(tag, &self.anonymous_component_namespaces())?;
        let discovery = self.blade_discovery();
        let path = discovery.views.get(&view)?;
        Some(Location {
            uri: crate::util::path_to_url(path)?,
            range: Range::default(),
        })
    }
}
