//! Go-to-definition on a Blade component tag.
//!
//! `<x-alert>`, `<flux:button>` and `<livewire:counter>` are HTML, and the virtual PHP the
//! rest of go-to-definition works from emits a tag's call where the tag
//! *closes* rather than where its name is written, so the tag name has no
//! position in it to resolve from. This reads the raw Blade buffer
//! instead, the same way component completion does.
//!
//! A Livewire view's `wire:model` and `wire:click` values are HTML too, and
//! name a member of its component the same way. So do a tag's attribute
//! names, the slot names `<x-slot>` fills, and the component
//! `<x-dynamic-component component="…">` renders, and a custom directive
//! (`@datetime`), which the preprocessor lowers to a marker call.

use tower_lsp_server::gen_lsp_types::{Location, Position, Range};

use crate::Backend;
use crate::blade::component_tags::{
    DYNAMIC_COMPONENT, TagKind, TagPart, is_slot_tag_name, open_component_tag_at, tag_token_at,
};
use crate::blade::directives::{boundary_before, is_word_byte};
use crate::blade::discovery::LivewireTarget;
use crate::blade::wire_attributes::{WireCursor, WireTarget, wire_cursor_at};
use crate::template::attribute_names::camel_case_attr_name;
use crate::text_position::position_to_byte_offset;

impl Backend {
    /// The declaration the component tag token at `position` names: the
    /// class backing it, or, for an anonymous component, the template
    /// Laravel renders in its place; the parameter, property or `@props`
    /// entry an attribute fills; the place a component's view reads the
    /// slot a `<x-slot>` fills.  In a `wire:` attribute's value, the member
    /// of the Livewire component it names.  On a custom directive, the
    /// service provider registration that defines it.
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
        let Some(token) = tag_token_at(&content, offset) else {
            return self.custom_directive_definition(&content, offset);
        };
        let slot = token.kind == TagKind::Blade && is_slot_tag_name(&token.name);
        match &token.part {
            TagPart::Name | TagPart::ClosingName if slot => {
                let name = token.name.strip_prefix("slot:")?;
                self.slot_definition(&content, token.tag_start, &camel_case_attr_name(name))
            }
            TagPart::Name | TagPart::ClosingName => {
                self.component_tag_location(token.kind, &token.name)
            }
            TagPart::Attribute { .. } if slot => None,
            TagPart::Attribute { .. } => {
                let target = self.component_target(token.kind, &token.name)?;
                self.component_attribute_location(&target, &content[token.range.clone()])
            }
            TagPart::Value { attribute } if slot && attribute == "name" => {
                self.slot_definition(&content, token.tag_start, &content[token.range.clone()])
            }
            TagPart::Value { attribute }
                if token.kind == TagKind::Blade
                    && token.name == DYNAMIC_COMPONENT
                    && attribute == "component" =>
            {
                self.component_tag_location(TagKind::Blade, &content[token.range.clone()])
            }
            TagPart::Value { .. } => None,
        }
    }

    /// The declaration the tag written as `name` under `kind` renders.
    fn component_tag_location(&self, kind: TagKind, name: &str) -> Option<Location> {
        if name.is_empty() {
            return None;
        }
        match kind.blade_name(name) {
            None => self.livewire_component_location(name),
            Some(name) => self
                .blade_component_fqn(&name)
                .and_then(|fqn| self.class_declaration_location(&fqn))
                .or_else(|| self.anonymous_component_template(&name)),
        }
    }

    /// Where the view of the component around the `<x-slot>` starting at
    /// `slot_start` reads the slot `name`.
    fn slot_definition(&self, content: &str, slot_start: usize, name: &str) -> Option<Location> {
        let component = open_component_tag_at(content, slot_start)?;
        let target = self.component_target(component.kind, &component.name)?;
        self.component_slot_location(&target, name)
    }

    /// The `Blade::directive()` or `Blade::if()` registration of the
    /// custom directive the cursor is on.
    fn custom_directive_definition(&self, content: &str, offset: usize) -> Option<Location> {
        let bytes = content.as_bytes();
        let mut start = offset.min(bytes.len());
        while start > 0 && is_word_byte(bytes[start - 1]) {
            start -= 1;
        }
        if start == 0 || bytes[start - 1] != b'@' || !boundary_before(bytes, start - 1) {
            return None;
        }
        if !crate::blade::directive_completion::is_html_position(content, start - 1) {
            return None;
        }
        let registered = {
            let directives = self.blade.directives.read();
            let (name, _) = directives.custom(&content[start..])?;
            directives.registration_of(name)?.to_string()
        };
        let site = self
            .laravel
            .provider_resources
            .read()
            .custom_directive_sites
            .iter()
            .rev()
            .find(|(name, _)| *name == registered)
            .map(|(_, site)| site.clone())?;
        let uri = crate::util::path_to_url(&site.path)?;
        let source = self.get_file_content(uri.as_str())?;
        let position = crate::text_position::offset_to_position(&source, site.offset as usize);
        Some(Location {
            uri,
            range: Range {
                start: position,
                end: position,
            },
        })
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
