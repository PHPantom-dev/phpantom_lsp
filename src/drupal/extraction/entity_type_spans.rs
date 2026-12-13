//! The entity types a Drupal entity class declares, by attribute or by the
//! annotation older code uses.

use super::annotation_entries;
use crate::drupal::sites::EntityTypeSite;
use crate::parser::resolved_string_literal;
use crate::symbol_map::StringKeyKind;
use crate::symbol_map::docblock::get_docblock_text_with_offset;
use crate::symbol_map::extraction::prelude::*;
use crate::symbol_map::extraction::string_spans::push_string_key_span;
use crate::symbol_map::extraction::{attribute_arguments, attributes_named};
use crate::symfony::extraction::message_class;

pub(super) const CONTENT_STORAGE: &str = "Drupal\\Core\\Entity\\Sql\\SqlContentEntityStorage";
pub(super) const CONFIG_STORAGE: &str = "Drupal\\Core\\Config\\Entity\\ConfigEntityStorage";

/// An entity type attribute and the annotation older code writes instead,
/// with the storage a declaration that names none gets.
struct EntityTypeKind {
    attribute: &'static str,
    /// The annotation's opening, matched by short name, the way Drupal's
    /// annotation discovery reads it.
    annotation: &'static str,
    default_storage: Option<&'static str>,
}

const ENTITY_TYPE_KINDS: [EntityTypeKind; 3] = [
    EntityTypeKind {
        attribute: "Drupal\\Core\\Entity\\Attribute\\ContentEntityType",
        annotation: "@ContentEntityType(",
        default_storage: Some(CONTENT_STORAGE),
    },
    EntityTypeKind {
        attribute: "Drupal\\Core\\Entity\\Attribute\\ConfigEntityType",
        annotation: "@ConfigEntityType(",
        default_storage: Some(CONFIG_STORAGE),
    },
    EntityTypeKind {
        attribute: "Drupal\\Core\\Entity\\Attribute\\EntityType",
        annotation: "@EntityType(",
        default_storage: None,
    },
];

/// Whether `attribute`, a resolved class name, is one of the attributes
/// that declare an entity type.
pub(crate) fn is_entity_type_attribute(attribute: &str) -> bool {
    let attribute = attribute.trim_start_matches('\\');
    ENTITY_TYPE_KINDS
        .iter()
        .any(|kind| kind.attribute.eq_ignore_ascii_case(attribute))
}

/// Record the entity type `class` declares: a span over its ID, and the
/// class and storage the ID stands for, and a span over the permission its
/// `admin_permission` names.
pub(crate) fn emit_drupal_entity_type_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.drupal {
        return;
    }
    let mut found = Vec::new();
    let mut admin_permissions = Vec::new();
    for kind in &ENTITY_TYPE_KINDS {
        for attribute in attributes_named(&class.attribute_lists, kind.attribute, ctx) {
            let mut id = None;
            let mut declared = DeclaredEntityType::of_kind(kind);
            for (parameter, value) in attribute_arguments(attribute, &["id"]) {
                match parameter {
                    "id" => id = resolved_string_literal(value, ctx.content),
                    "handlers" => {
                        if let Some(named) = handler_class(value, "storage", ctx) {
                            declared.storage = Some(named);
                        }
                    }
                    "entity_keys" => declared.keys = string_pairs(value, ctx.content),
                    "revision_metadata_keys" => {
                        declared.revision_metadata_keys = string_pairs(value, ctx.content);
                    }
                    "translatable" => declared.translatable = is_true(value),
                    "bundle_entity_type" => {
                        declared.bundle_entity_type = resolved_string_literal(value, ctx.content)
                            .map(|(bundle, _, _)| bundle.to_string());
                    }
                    "admin_permission" => {
                        push_string_key_span(
                            StringKeyKind::DrupalPermission,
                            false,
                            false,
                            value,
                            ctx.content,
                            &mut admin_permissions,
                        );
                    }
                    _ => {}
                }
            }
            if let Some((key, start, end)) = id.filter(|(key, _, _)| !key.is_empty()) {
                declared.id = key.to_string();
                declared.start = start as u32;
                declared.end = end as u32;
                found.push(declared);
            }
        }
    }
    if found.is_empty()
        && let Some((doc, offset)) = get_docblock_text_with_offset(ctx.trivias, ctx.content, class)
        && doc.contains("EntityType(")
    {
        found.extend(annotation_entity_type(doc, offset));
        if !found.is_empty() {
            admin_permissions.extend(annotation_admin_permission(doc, offset));
        }
    }
    if found.is_empty() {
        return;
    }
    ctx.spans.extend(admin_permissions);
    let Some(fqn) = ctx
        .resolved_name_at(class.name.span.start.offset)
        .map(|fqn| crate::atom::atom(fqn.trim_start_matches('\\')))
    else {
        return;
    };
    for declared in found {
        ctx.spans.push(SymbolSpan {
            start: declared.start,
            end: declared.end,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::DrupalEntityType,
                key: declared.id,
                is_write: true,
                is_optional: false,
            },
        });
        ctx.drupal_state.entity_types.push(EntityTypeSite {
            start: declared.start,
            class: fqn,
            storage: declared.storage.map(|storage| crate::atom::atom(&storage)),
            keys: declared.keys,
            revision_metadata_keys: declared.revision_metadata_keys,
            translatable: declared.translatable,
            content: declared.content,
            bundle_entity_type: declared.bundle_entity_type,
        });
    }
}

/// What an entity type attribute or annotation declares, before the class
/// it is written on is known.
pub(super) struct DeclaredEntityType {
    pub(super) id: String,
    /// The range of the ID in the file.
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) storage: Option<String>,
    pub(super) keys: Vec<(String, String)>,
    pub(super) revision_metadata_keys: Vec<(String, String)>,
    pub(super) translatable: bool,
    pub(super) content: bool,
    pub(super) bundle_entity_type: Option<String>,
}

impl DeclaredEntityType {
    /// A declaration of `kind` that writes nothing yet.
    fn of_kind(kind: &EntityTypeKind) -> Self {
        Self {
            id: String::new(),
            start: 0,
            end: 0,
            storage: kind.default_storage.map(str::to_string),
            keys: Vec::new(),
            revision_metadata_keys: Vec::new(),
            translatable: false,
            content: kind.default_storage == Some(CONTENT_STORAGE),
            bundle_entity_type: None,
        }
    }
}

/// The `'key' => 'value'` pairs of an array literal whose keys and values
/// are both strings, in order.
fn string_pairs(array: &Expression<'_>, content: &str) -> Vec<(String, String)> {
    let Some(entries) = crate::parser::array_literal_elements(array) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let ArrayElement::KeyValue(entry) = entry else {
                return None;
            };
            let (key, _, _) = resolved_string_literal(entry.key, content)?;
            let (value, _, _) =
                crate::parser::resolved_string_literal_including_empty(entry.value, content)?;
            Some((key.to_string(), value.to_string()))
        })
        .collect()
}

/// Whether `value` is the literal `true`, in any case.
fn is_true(value: &Expression<'_>) -> bool {
    match value {
        Expression::Literal(Literal::True(_)) => true,
        Expression::ConstantAccess(access) => access.name.value().eq_ignore_ascii_case(b"true"),
        _ => false,
    }
}

/// The class a `handlers` array gives the handler `name`, as a class
/// constant or a string.
fn handler_class(handlers: &Expression<'_>, name: &str, ctx: &ExtractionCtx<'_>) -> Option<String> {
    let entries = crate::parser::array_literal_elements(handlers)?;
    entries.iter().find_map(|entry| {
        let ArrayElement::KeyValue(entry) = entry else {
            return None;
        };
        let (key, _, _) = resolved_string_literal(entry.key, ctx.content)?;
        (key == name)
            .then(|| message_class(entry.value, ctx))
            .flatten()
    })
}

/// The entity type an `@ContentEntityType(…)`-family annotation in the
/// docblock `doc`, which starts at `offset` in the file, declares, with the
/// ID's range in the file.
pub(super) fn annotation_entity_type(doc: &str, offset: u32) -> Option<DeclaredEntityType> {
    let (body, kind) = ENTITY_TYPE_KINDS.iter().find_map(|kind| {
        let at = doc.find(kind.annotation)?;
        Some((at + kind.annotation.len(), kind))
    })?;
    let mut id = None;
    let mut declared = DeclaredEntityType::of_kind(kind);
    for entry in annotation_entries(doc, body) {
        let value = &doc[entry.value_start..entry.value_end];
        match (entry.path.as_slice(), entry.key, entry.quoted) {
            ([], "id", true) => id = Some((entry.value_start, entry.value_end)),
            ([], "translatable", false) => {
                declared.translatable = value.eq_ignore_ascii_case("true")
            }
            ([], "bundle_entity_type", true) => {
                declared.bundle_entity_type = Some(value.to_string());
            }
            (["handlers"], "storage", true) => {
                declared.storage = Some(value.trim_start_matches('\\').to_string());
            }
            (["entity_keys"], key, true) => {
                declared.keys.push((key.to_string(), value.to_string()))
            }
            (["revision_metadata_keys"], key, true) => declared
                .revision_metadata_keys
                .push((key.to_string(), value.to_string())),
            _ => {}
        }
    }
    let (start, end) = id?;
    declared.id = doc[start..end].to_string();
    declared.start = offset + start as u32;
    declared.end = offset + end as u32;
    (!declared.id.is_empty()).then_some(declared)
}

/// The span of the permission the `admin_permission` of an entity type
/// annotation in the docblock `doc`, which starts at `offset` in the file,
/// names.
fn annotation_admin_permission(doc: &str, offset: u32) -> Option<SymbolSpan> {
    let body = ENTITY_TYPE_KINDS
        .iter()
        .find_map(|kind| Some(doc.find(kind.annotation)? + kind.annotation.len()))?;
    let entry = annotation_entries(doc, body)
        .into_iter()
        .find(|entry| entry.path.is_empty() && entry.key == "admin_permission" && entry.quoted)?;
    let key = &doc[entry.value_start..entry.value_end];
    (!key.is_empty()).then(|| SymbolSpan {
        start: offset + entry.value_start as u32,
        end: offset + entry.value_end as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::DrupalPermission,
            key: key.to_string(),
            is_write: false,
            is_optional: false,
        },
    })
}
