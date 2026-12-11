//! Strategy: Blade component tag and attribute completion.
//!
//! Always short-circuits once the cursor is confirmed to sit inside a
//! `<x-…>` or `<livewire:…>` tag: a component name and an attribute name
//! are both HTML, so nothing the rest of completion offers (class names,
//! variables, members) belongs there, and an empty list beats falling
//! through to them.
//!
//! Runs on the raw Blade buffer rather than the virtual PHP the rest of
//! completion works from, for the same reason directive-name completion
//! does (`src/blade/directive_completion.rs`): the preprocessor emits a
//! tag's call where the tag *closes*, and a half-typed tag name resolves
//! to no component at all, so neither the name nor a plain attribute ever
//! appears in the virtual PHP anywhere near where it is written.

use tower_lsp_server::gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionResponse,
    InsertTextFormat, Position, Range, TextEdit,
};

use crate::Backend;
use crate::blade::component_members::ComponentTarget;
use crate::blade::component_tags::{
    DYNAMIC_COMPONENT, TagContext, TagCursor, TagKind, TagPart, open_component_tag_at,
    tag_context_at, tag_token_at,
};
use crate::blade::discovery::LivewireTarget;
use crate::blade::wire_attributes::WireTarget;
use crate::text_position::{offset_to_position, position_to_byte_offset};

impl Backend {
    /// Complete the component name or attribute name the cursor is writing
    /// in `uri`'s raw Blade source, or the component or slot an attribute's
    /// value names.
    pub(super) fn blade_component_completion(
        &self,
        uri: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let content = self.get_file_content(uri)?;
        let offset = position_to_byte_offset(&content, position);
        if let Some(items) = self.blade_component_value_items(&content, offset, position) {
            return Some(CompletionResponse::CompletionItemList(items));
        }
        let ctx = tag_context_at(&content, offset)?;
        let prefix = content.get(ctx.token_start..offset)?.to_lowercase();
        // The edit is in the template's own coordinates, and it replaces
        // what is already typed: a component name holds dots and an
        // attribute name holds hyphens, neither of which an editor treats
        // as part of the word it would otherwise replace.
        let range = Range {
            start: offset_to_position(&content, ctx.token_start),
            end: position,
        };

        let items = match ctx.cursor {
            TagCursor::Name => {
                let mut items = Vec::new();
                // A tag in a component's body may be one of its slots.
                if ctx.kind == TagKind::Blade {
                    let slots = self.enclosing_slot_names(&content, ctx.token_start);
                    items.extend(name_items(
                        slots.iter().map(|slot| format!("slot:{slot}")),
                        CompletionItemKind::Field,
                        "slot",
                        &prefix,
                        range,
                    ));
                }
                items.extend(self.blade_component_name_items(ctx.kind, &prefix, range));
                items
            }
            TagCursor::Attribute => self.blade_component_attribute_items(&ctx, &prefix, range),
        };
        Some(CompletionResponse::CompletionItemList(items))
    }

    /// Complete a component tag's value that names something: the
    /// component `<x-dynamic-component component="…">` renders, and the
    /// slot of the enclosing component a `<x-slot:…>` or `<x-slot
    /// name="…">` fills.
    fn blade_component_value_items(
        &self,
        content: &str,
        offset: usize,
        position: Position,
    ) -> Option<Vec<CompletionItem>> {
        let token = tag_token_at(content, offset)?;
        if token.kind != TagKind::Blade {
            return None;
        }
        let slot_name = token.name.strip_prefix("slot:");
        let value_of = |attribute: &str| match &token.part {
            TagPart::Value { attribute: written } => written == attribute,
            _ => false,
        };
        let start = token.range.start;
        let range = Range {
            start: offset_to_position(content, start),
            end: position,
        };
        let prefix = content.get(start..offset)?;
        if token.name == DYNAMIC_COMPONENT && value_of("component") {
            return Some(self.blade_component_name_items(TagKind::Blade, prefix, range));
        }
        let names_slot = (token.name == "slot" && value_of("name"))
            || (slot_name.is_some() && token.part == TagPart::Name && offset >= start + 5);
        if !names_slot {
            return None;
        }
        // In `<x-slot:ti|`, only the part after the colon is the slot's.
        let (start, prefix) = match slot_name {
            Some(_) => (start + 5, &prefix[5..]),
            None => (start, prefix),
        };
        let range = Range {
            start: offset_to_position(content, start),
            end: position,
        };
        let slots = self.enclosing_slot_names(content, token.tag_start);
        Some(name_items(
            slots.into_iter(),
            CompletionItemKind::Field,
            "slot",
            prefix,
            range,
        ))
    }

    /// The slots of the component whose body the tag starting at `at`
    /// sits in.
    fn enclosing_slot_names(&self, content: &str, at: usize) -> Vec<String> {
        let Some(component) = open_component_tag_at(content, at) else {
            return Vec::new();
        };
        self.component_target(component.kind, &component.name)
            .map(|target| self.component_slot_names(&target))
            .unwrap_or_default()
    }

    /// Complete an `@aware` entry's name with the props of the components
    /// the template at `uri` is rendered inside of.
    pub(super) fn blade_aware_completion(
        &self,
        uri: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let content = self.get_file_content(uri)?;
        let offset = position_to_byte_offset(&content, position);
        let start = crate::blade::directive_completion::aware_key_at(&content, offset)?;
        let prefix = content.get(start..offset)?;
        let listed: Vec<String> = crate::blade::signature::extract_aware(&content)
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| entry.name_offset != start)
            .map(|entry| entry.name)
            .collect();
        let mut names: Vec<String> = Vec::new();
        for parent in self.enclosing_components_of_template(uri) {
            if matches!(parent, ComponentTarget::Livewire { .. }) {
                continue;
            }
            for attribute in self.component_attributes(&parent) {
                if !listed.contains(&attribute.variable) && !names.contains(&attribute.variable) {
                    names.push(attribute.variable);
                }
            }
        }
        let range = Range {
            start: offset_to_position(&content, start),
            end: position,
        };
        Some(CompletionResponse::CompletionItemList(name_items(
            names.into_iter(),
            CompletionItemKind::Field,
            "prop of an enclosing component",
            prefix,
            range,
        )))
    }

    /// Complete the property a `wire:model` value binds, or the action a
    /// `wire:click` (or another event listener) calls, from the Livewire
    /// component the template at `uri` renders with.
    pub(super) fn blade_wire_completion(
        &self,
        uri: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let content = self.get_file_content(uri)?;
        let offset = position_to_byte_offset(&content, position);
        let cursor = crate::blade::wire_attributes::wire_cursor_at(&content, offset)?;
        let class = self.livewire_view_component(uri)?;
        let range = Range {
            start: offset_to_position(&content, cursor.start),
            end: position,
        };
        let prefix = &content[cursor.start..offset];
        let kind = match cursor.target {
            WireTarget::Property => CompletionItemKind::Property,
            WireTarget::Action => CompletionItemKind::Method,
        };
        let items = self
            .wire_candidates(&class, cursor.target)
            .into_iter()
            .filter(|candidate| candidate.name.starts_with(prefix))
            .enumerate()
            .map(|(index, candidate)| CompletionItem {
                kind: Some(kind),
                detail: Some(candidate.detail),
                sort_text: Some(format!("{index:05}")),
                filter_text: Some(candidate.name.clone()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: candidate.name.clone(),
                })),
                label: candidate.name,
                ..CompletionItem::default()
            })
            .collect();
        Some(CompletionResponse::CompletionItemList(items))
    }

    /// The component names a tag of `kind` can be written with.
    fn blade_component_name_items(
        &self,
        kind: TagKind,
        prefix: &str,
        range: Range,
    ) -> Vec<CompletionItem> {
        let discovery = self.blade_discovery();
        if kind == TagKind::Livewire {
            return livewire_name_items(&discovery.livewire_names(), prefix, range);
        }
        // `(name, the class backing it)`. A name with no class is an
        // anonymous component: a template Laravel renders through
        // `AnonymousComponent`, with no declaration to point at.
        let mut names: Vec<(String, Option<&String>)> = discovery
            .components
            .iter()
            .map(|(name, fqn)| (name.clone(), Some(fqn)))
            .collect();
        let views: Vec<String> = discovery.views.keys().cloned().collect();
        let anonymous = self.anonymous_component_namespaces();
        for name in crate::blade::component_names::component_tag_names(&views, &anonymous) {
            // A template whose name a class already answers to is that
            // class's view, not a component of its own.
            if !discovery.components.contains_key(&name) {
                names.push((name, None));
            }
        }
        // A `<flux:…>` tag can only name a component in Flux's namespace,
        // and is written without it.
        let mut names: Vec<(String, Option<&String>)> = names
            .into_iter()
            .filter_map(|(name, fqn)| Some((kind.tag_name_for(&name)?.to_string(), fqn)))
            .collect();
        names.sort_by(|a, b| a.0.cmp(&b.0));

        names
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .enumerate()
            .map(|(index, (name, fqn))| CompletionItem {
                label: name.clone(),
                kind: Some(match fqn {
                    Some(_) => CompletionItemKind::Class,
                    None => CompletionItemKind::Module,
                }),
                detail: Some(match fqn {
                    Some(fqn) => format!("\\{}", fqn.trim_matches('\\')),
                    None => "anonymous component".to_string(),
                }),
                sort_text: Some(format!("{index:05}")),
                filter_text: Some(name.clone()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: name.clone(),
                })),
                ..CompletionItem::default()
            })
            .collect()
    }

    /// The attributes the component `ctx` names accepts, offered both
    /// plain (a string literal) and `:` prefixed (a PHP expression).
    fn blade_component_attribute_items(
        &self,
        ctx: &TagContext,
        prefix: &str,
        range: Range,
    ) -> Vec<CompletionItem> {
        let attributes = self
            .component_target(ctx.kind, &ctx.name)
            .map(|target| self.component_attributes(&target))
            .unwrap_or_default();

        let mut items = Vec::with_capacity(attributes.len() * 2);
        for (index, attribute) in attributes.iter().enumerate() {
            for bound in [false, true] {
                let label = if bound {
                    format!(":{}", attribute.name)
                } else {
                    attribute.name.clone()
                };
                if !label.starts_with(prefix) {
                    continue;
                }
                items.push(CompletionItem {
                    kind: Some(CompletionItemKind::Field),
                    detail: Some(attribute.detail.clone()),
                    // Required attributes first, in declaration order,
                    // since a tag missing one is reported as a missing
                    // argument.
                    sort_text: Some(format!(
                        "{}{index:05}{}",
                        u8::from(!attribute.required),
                        u8::from(bound)
                    )),
                    filter_text: Some(label.clone()),
                    text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                        range,
                        new_text: format!("{label}=\"$1\""),
                    })),
                    insert_text_format: Some(InsertTextFormat::Snippet),
                    label,
                    ..CompletionItem::default()
                });
            }
        }
        items
    }
}

/// Completion items for Livewire component names: a class-based component
/// shows its class, a view-based one the file it is written in.
pub(crate) fn livewire_name_items(
    names: &[(String, LivewireTarget)],
    prefix: &str,
    range: Range,
) -> Vec<CompletionItem> {
    names
        .iter()
        .filter(|(name, _)| name.starts_with(prefix))
        .enumerate()
        .map(|(index, (name, target))| {
            let (kind, detail) = match target {
                LivewireTarget::Class(fqn) => (
                    CompletionItemKind::Class,
                    format!("\\{}", fqn.trim_matches('\\')),
                ),
                LivewireTarget::File(path) => (
                    CompletionItemKind::File,
                    path.file_name()
                        .map(|file| file.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
            };
            CompletionItem {
                label: name.clone(),
                kind: Some(kind),
                detail: Some(detail),
                sort_text: Some(format!("{index:05}")),
                filter_text: Some(name.clone()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: name.clone(),
                })),
                ..CompletionItem::default()
            }
        })
        .collect()
}

/// Completion items for plain names, in the order given, that start with
/// `prefix`.
fn name_items(
    names: impl Iterator<Item = String>,
    kind: CompletionItemKind,
    detail: &str,
    prefix: &str,
    range: Range,
) -> Vec<CompletionItem> {
    names
        .filter(|name| name.starts_with(prefix))
        .enumerate()
        .map(|(index, name)| CompletionItem {
            kind: Some(kind),
            detail: Some(detail.to_string()),
            sort_text: Some(format!("{index:05}")),
            filter_text: Some(name.clone()),
            text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                range,
                new_text: name.clone(),
            })),
            label: name,
            ..CompletionItem::default()
        })
        .collect()
}
