//! Hover on a Blade component tag and its attributes.
//!
//! A tag is HTML, so it has no position in the virtual PHP the rest of
//! hover reads; like go-to-definition on it, this reads the template's own
//! source (see `crate::definition::blade_component`).

use tower_lsp_server::gen_lsp_types::{Hover, Position};

use crate::Backend;
use crate::blade::component_members::{AttributeSource, ComponentTarget};
use crate::blade::component_tags::{TagKind, TagPart, TagToken, is_slot_tag_name, tag_token_at};
use crate::template::attribute_names::camel_case_attr_name;
use crate::text_position::{byte_range_to_lsp_range, position_to_byte_offset};

use crate::hover::formatting::make_hover;

impl Backend {
    /// What the component tag token at `position` names: the component a
    /// tag renders, or what one of its attributes fills.
    pub(crate) fn blade_component_hover(&self, uri: &str, position: Position) -> Option<Hover> {
        let content = self.get_file_content(uri)?;
        let offset = position_to_byte_offset(&content, position);
        let token = tag_token_at(&content, offset)?;
        if token.kind == TagKind::Blade && is_slot_tag_name(&token.name) {
            return None;
        }
        let target = self.component_target(token.kind, &token.name)?;
        let text = match &token.part {
            TagPart::Name | TagPart::ClosingName => self.component_hover_text(&token, &target),
            TagPart::Attribute { .. } => {
                self.attribute_hover_text(&target, &content[token.range.clone()])?
            }
            TagPart::Value { .. } => return None,
        };
        let mut hover = make_hover(text);
        hover.range = Some(byte_range_to_lsp_range(
            &content,
            token.range.start,
            token.range.end,
        ));
        Some(hover)
    }

    /// The component a tag renders: its class, its view, and its props.
    fn component_hover_text(&self, token: &TagToken, target: &ComponentTarget) -> String {
        let label = match target {
            ComponentTarget::Livewire { .. } => "Livewire component",
            _ => "Component",
        };
        let mut parts = vec![format!(
            "**{label}** `<{}{}>`",
            token.kind.prefix(),
            token.name
        )];
        match target {
            ComponentTarget::Class { fqn, .. } | ComponentTarget::Livewire { fqn } => {
                parts.push(format!("Class `\\{}`", fqn.trim_start_matches('\\')));
            }
            ComponentTarget::Anonymous { .. } => parts.push("Anonymous component".to_string()),
        }
        if let Some(view) = self.component_view(target) {
            let shown = self
                .blade_view_path(&view)
                .and_then(|path| crate::util::path_to_url(&path))
                .and_then(|url| self.workspace_relative_path(url.as_str()))
                .unwrap_or(view);
            parts.push(format!("View `{shown}`"));
        }
        let props: Vec<String> = self
            .component_attributes(target)
            .into_iter()
            .map(|attribute| format!("`{}`", attribute.name))
            .collect();
        if !props.is_empty() {
            parts.push(format!("Props: {}", props.join(", ")));
        }
        parts.join("\n\n")
    }

    /// What the attribute written as `written` fills in `target`.
    fn attribute_hover_text(&self, target: &ComponentTarget, written: &str) -> Option<String> {
        let attribute = self.component_attribute(target, written)?;
        let variable = camel_case_attr_name(written);
        let mut parts = vec![format!("**Attribute** `{}`", attribute.name)];
        if !attribute.detail.is_empty() {
            parts.push(format!("`{}`", attribute.detail));
        }
        let declared = match (target, &attribute.source) {
            (
                ComponentTarget::Class { fqn, .. } | ComponentTarget::Livewire { fqn },
                AttributeSource::Parameter { method },
            ) => format!(
                "Parameter `${variable}` of `\\{}::{method}()`",
                fqn.trim_start_matches('\\')
            ),
            (
                ComponentTarget::Class { fqn, .. } | ComponentTarget::Livewire { fqn },
                AttributeSource::Property,
            ) => format!(
                "Property `${variable}` of `\\{}`",
                fqn.trim_start_matches('\\')
            ),
            (ComponentTarget::Anonymous { view }, AttributeSource::Prop) => {
                format!("Declared in the `@props` of `{view}`")
            }
            (ComponentTarget::Anonymous { view }, _) => {
                format!("Read by `{view}` without a declaration")
            }
            _ => return None,
        };
        parts.push(declared);
        if attribute.required {
            parts.push("Required".to_string());
        }
        Some(parts.join("\n\n"))
    }
}
