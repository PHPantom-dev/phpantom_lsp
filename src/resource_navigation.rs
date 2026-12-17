//! PHP symbol navigation from non-PHP resource files.
//!
//! YAML and XML often carry fully-qualified PHP class names in arbitrary
//! keys, values, attributes, and text. This module recognises those names
//! without knowing the schema of the file that contains them, then delegates
//! declaration lookup to the normal PHP class loader.
//!
//! Twig templates and XLIFF catalogues are resource documents too, read
//! only for the template names, and in a Symfony project the route names
//! and translation keys, they hold (see [`crate::twig`],
//! [`crate::symfony::routes`], and [`crate::symfony::translations`]).  A
//! template whose extension does not say so (`.html`) is one only under a
//! discovered root, so [`Backend::is_resource_uri`] has the last word.

use std::path::Path;

use tower_lsp_server::gen_lsp_types::{Location, Position};

use crate::Backend;
#[cfg(any(feature = "doctrine", feature = "symfony"))]
use crate::atom::atom;
#[cfg(any(feature = "doctrine", feature = "symfony"))]
use crate::symbol_map::{DocblockMemberRef, SymbolSpan};
use crate::symbol_map::{StringKeyKind, SubjectText, SymbolKind};

#[derive(Debug, PartialEq, Eq)]
enum ResourceSymbol {
    Class(String),
    Member {
        class_fqn: String,
        member_name: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ScannedResourceSymbol {
    pub(crate) class_fqn: String,
    pub(crate) class_start: usize,
    pub(crate) class_end: usize,
    pub(crate) member: Option<(String, usize, usize)>,
}

/// Whether `uri` names a YAML or XML document that can carry PHP symbols,
/// a Twig template, or an XLIFF translation catalogue.
pub(crate) fn is_resource_document(uri: &str) -> bool {
    let path = uri
        .split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .to_ascii_lowercase();

    [
        ".yaml",
        ".yml",
        ".xml",
        ".yaml.dist",
        ".yml.dist",
        ".xml.dist",
        ".xlf",
        ".xliff",
        ".graphqls",
    ]
    .iter()
    .any(|suffix| path.ends_with(suffix))
        || crate::twig::is_twig_uri(&path)
}

/// Whether `uri` is a resource document that holds no PHP class names: a
/// Twig template or an XLIFF catalogue.
pub(crate) fn is_symfony_only_document(uri: &str) -> bool {
    crate::twig::is_twig_uri(uri) || crate::symfony::is_xliff_uri(uri)
}

/// Whether a filesystem path is a resource document.
pub(crate) fn is_resource_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_resource_document)
}

#[cfg(any(feature = "doctrine", feature = "symfony"))]
/// A PHP property named by a configuration mapping, without its dollar sign.
pub(crate) fn property_span(class: &str, property: &str, start: usize) -> SymbolSpan {
    SymbolSpan {
        start: start as u32,
        end: (start + property.len()) as u32,
        kind: SymbolKind::MemberAccess {
            subject_text: SubjectText::owned(class.to_string()),
            member_name: atom(property),
            is_static: false,
            is_method_call: false,
            docblock_ref: DocblockMemberRef::No,
            is_array_callable: false,
            is_nullsafe: false,
            usage: crate::symbol_map::PropertyUse::Read,
        },
    }
}

impl Backend {
    /// Whether `uri` is a resource document (see
    /// [`crate::resource_navigation`]): one whose extension says so, a
    /// template whose extension alone does not, or a Yii project's
    /// `composer.json`, read for its `config-plugin`.
    pub(crate) fn is_resource_uri(&self, uri: &str) -> bool {
        crate::resource_navigation::is_resource_document(uri)
            || self.is_twig_template_uri(uri)
            || self.is_yii_config_plugin_uri(uri)
    }

    /// Resolve the fully-qualified PHP class or `Class::member` under the
    /// cursor in a YAML/XML document.
    pub(crate) fn resolve_resource_symbol_definition(
        &self,
        content: &str,
        position: Position,
    ) -> Option<Location> {
        match symbol_at(content, position)? {
            ResourceSymbol::Class(fqn) => self.class_or_virtual_type_location(&fqn),
            ResourceSymbol::Member {
                class_fqn,
                member_name,
            } => self.class_member_declaration_location(&class_fqn, &member_name, false),
        }
    }

    /// Go-to-definition in a YAML/XML document: the PHP class or member
    /// under the cursor, or else what the file's symbol map records there:
    /// the declarations of a string key (a Symfony service ID or container
    /// parameter), a property a validation mapping names, or a constraint
    /// class it names by its short name.
    pub(crate) fn resolve_resource_definition(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Vec<Location> {
        if self.is_yii_config_plugin_uri(uri)
            && let Some(locations) =
                self.resolve_yii_config_plugin_definition(uri, content, position)
        {
            return locations;
        }
        if let Some(location) = self.resolve_resource_symbol_definition(content, position) {
            return vec![location];
        }
        // An attribute read off a Twig variable leads to the member it reads,
        // which only the variable's type tells.
        if self.is_twig_template_uri(uri) && self.is_twig_project() {
            let offset = crate::text_position::position_to_offset(content, position);
            let members = self.twig_attribute_definitions(uri, content, offset as usize);
            if !members.is_empty() {
                return members;
            }
        }
        let Some(span) = self.lookup_symbol_at_position(uri, content, position) else {
            return Vec::new();
        };
        match span.kind {
            SymbolKind::ServiceArgument {
                name,
                targets,
                native_type,
            } => self
                .service_argument_declarations(uri, &name, &targets, native_type)
                .into_iter()
                .filter_map(|declaration| declaration.location(self))
                .collect(),
            // A block name means something only where it is written, which
            // the key alone does not say.
            SymbolKind::StringKey {
                kind: StringKeyKind::TwigBlock,
                key,
                ..
            } if self.is_twig_project() => {
                self.twig_block_definitions(uri, Some(span.start as usize), &key)
            }
            // So is a template variable, which is the template's own.
            SymbolKind::StringKey {
                kind: StringKeyKind::TwigVariable,
                key,
                ..
            } if self.is_twig_project() => {
                self.twig_variable_definitions(uri, Some(span.start as usize), &key)
            }
            // An `events.xml` that observes an event leads to the places
            // that dispatch it.
            SymbolKind::StringKey {
                kind: StringKeyKind::MagentoEvent,
                key,
                is_write: true,
                ..
            } if self.is_magento_project()
                && let dispatches = self.magento_event_dispatch_locations(&key)
                && !dispatches.is_empty() =>
            {
                dispatches
            }
            // A plugin's or an observer's name leads from a declaration to
            // those it is merged over, which the key alone does not say.
            SymbolKind::StringKey { kind, key, .. }
                if self.is_magento_project()
                    && let Some(locations) =
                        self.magento_name_definitions(kind, &key, uri, span.start) =>
            {
                locations
            }
            SymbolKind::StringKey { kind, key, .. } if self.string_key_kind_enabled(kind) => {
                crate::definition::resolve_string_key(self, &kind, &key, uri)
            }
            // The method of a Drupal `service:method` handler, of the
            // service's class.
            SymbolKind::MemberAccess {
                subject_text: ref subject @ SubjectText::Owned { .. },
                member_name,
                ..
            } if let Some(service) = subject.synthesised().and_then(|subject| {
                subject
                    .strip_prefix('@')
                    .or_else(|| crate::drupal::routing::service_of_subject(subject))
            }) =>
            {
                self.symfony_service_classes(service)
                    .iter()
                    .filter_map(|class| {
                        self.class_member_declaration_location(class, &member_name, false)
                    })
                    .fold(Vec::new(), |mut locations, location| {
                        if !locations.contains(&location) {
                            locations.push(location);
                        }
                        locations
                    })
            }
            SymbolKind::MemberAccess {
                subject_text: ref subject @ SubjectText::Owned { .. },
                member_name,
                is_method_call,
                ..
            } => {
                // A Magento file may name the method of a virtual type, or
                // of a block another layout declares.
                let subject = subject.synthesised().unwrap_or_default();
                let classes = if self.is_magento_project() {
                    self.magento_subject_classes(subject)
                } else {
                    vec![subject.to_string()]
                };
                let mut locations: Vec<Location> = Vec::new();
                for class in classes {
                    if let Some(location) = self.class_member_declaration_location(
                        &class,
                        &member_name,
                        !is_method_call,
                    ) && !locations.contains(&location)
                    {
                        locations.push(location);
                    }
                }
                locations
            }
            SymbolKind::ClassReference {
                name, is_fqn: true, ..
            } => self
                .class_or_virtual_type_location(&name)
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Where the class `fqn` is declared, or, for a Magento virtual type,
    /// where `di.xml` first declares it.
    fn class_or_virtual_type_location(&self, fqn: &str) -> Option<Location> {
        self.class_declaration_location(fqn)
            .or_else(|| self.magento_virtual_type_locations(fqn).into_iter().next())
    }
}

fn symbol_at(content: &str, position: Position) -> Option<ResourceSymbol> {
    let offset = crate::text_position::position_to_offset(content, position) as usize;
    let previous_offset = offset.checked_sub(1);

    for symbol in scan_symbols(content) {
        if contains_cursor(
            symbol.class_start,
            symbol.class_end,
            offset,
            previous_offset,
        ) {
            return Some(ResourceSymbol::Class(symbol.class_fqn));
        }
        if let Some((member_name, member_start, member_end)) = symbol.member
            && contains_cursor(member_start, member_end, offset, previous_offset)
        {
            return Some(ResourceSymbol::Member {
                class_fqn: symbol.class_fqn,
                member_name,
            });
        }
    }
    None
}

pub(crate) fn scan_symbols(content: &str) -> Vec<ScannedResourceSymbol> {
    let bytes = content.as_bytes();
    let mut cursor = 0usize;
    let mut symbols = Vec::new();

    while cursor < bytes.len() {
        if !is_name_start(bytes[cursor]) || (cursor > 0 && is_name_char(bytes[cursor - 1])) {
            cursor += 1;
            continue;
        }

        let class_start = cursor;
        let mut class_end = cursor + 1;
        while class_end < bytes.len() && is_name_char(bytes[class_end]) {
            class_end += 1;
        }

        let raw_name = &content[class_start..class_end];
        if raw_name.contains('\\') && !raw_name.ends_with('\\') {
            let fqn = normalize_fqn(raw_name);
            if is_class_fqn(&fqn) {
                let member = if bytes.get(class_end) == Some(&b':')
                    && bytes.get(class_end + 1) == Some(&b':')
                {
                    let member_start = class_end + 2;
                    let member_end = scan_identifier(bytes, member_start);
                    if member_end > member_start {
                        Some((
                            content[member_start..member_end].to_string(),
                            member_start,
                            member_end,
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                };
                symbols.push(ScannedResourceSymbol {
                    class_fqn: fqn,
                    class_start,
                    class_end,
                    member,
                });
            }
        }

        cursor = class_end;
    }

    symbols
}

fn contains_cursor(start: usize, end: usize, offset: usize, previous: Option<usize>) -> bool {
    (start..end).contains(&offset) || previous.is_some_and(|offset| (start..end).contains(&offset))
}

fn is_name_start(byte: u8) -> bool {
    byte == b'\\' || byte == b'_' || byte.is_ascii_alphabetic() || !byte.is_ascii()
}

fn is_name_char(byte: u8) -> bool {
    byte == b'\\' || byte == b'_' || byte.is_ascii_alphanumeric() || !byte.is_ascii()
}

fn scan_identifier(bytes: &[u8], start: usize) -> usize {
    if !bytes
        .get(start)
        .is_some_and(|byte| *byte == b'_' || byte.is_ascii_alphabetic() || !byte.is_ascii())
    {
        return start;
    }

    let mut end = start + 1;
    while end < bytes.len()
        && (bytes[end] == b'_' || bytes[end].is_ascii_alphanumeric() || !bytes[end].is_ascii())
    {
        end += 1;
    }
    end
}

fn normalize_fqn(raw: &str) -> String {
    let mut normalized = String::with_capacity(raw.len());
    let mut previous_was_separator = false;

    for character in raw.trim_matches('\\').chars() {
        if character == '\\' {
            if !previous_was_separator {
                normalized.push(character);
            }
            previous_was_separator = true;
        } else {
            normalized.push(character);
            previous_was_separator = false;
        }
    }

    normalized
}

fn is_class_fqn(name: &str) -> bool {
    let mut segments = name.split('\\');
    let Some(first) = segments.next() else {
        return false;
    };
    if !is_identifier(first) {
        return false;
    }

    let mut has_namespace = false;
    for segment in segments {
        has_namespace = true;
        if !is_identifier(segment) {
            return false;
        }
    }
    has_namespace
}

fn is_identifier(value: &str) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first == '_' || first.is_alphabetic())
        && characters.all(|character| character == '_' || character.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_classes_without_knowing_yaml_keys() {
        let content = "anything: App\\UseCase\\Run\n";
        assert_eq!(
            symbol_at(content, Position::new(0, 18)),
            Some(ResourceSymbol::Class("App\\UseCase\\Run".to_string()))
        );
    }

    #[test]
    fn scans_xml_text_and_attributes() {
        let content = r#"<item handler="App\Handler\Run">App\Handler\Fallback</item>"#;
        assert_eq!(
            symbol_at(content, Position::new(0, 21)),
            Some(ResourceSymbol::Class("App\\Handler\\Run".to_string()))
        );
        assert_eq!(
            symbol_at(content, Position::new(0, 39)),
            Some(ResourceSymbol::Class("App\\Handler\\Fallback".to_string()))
        );
    }

    #[test]
    fn scans_class_members_and_yaml_escaped_names() {
        let content = r#"callback: "App\\Handler\\Run::handle""#;
        assert_eq!(
            symbol_at(content, Position::new(0, 32)),
            Some(ResourceSymbol::Member {
                class_fqn: "App\\Handler\\Run".to_string(),
                member_name: "handle".to_string(),
            })
        );
    }

    #[test]
    fn ignores_short_and_malformed_names() {
        assert_eq!(symbol_at("handler: Run", Position::new(0, 10)), None);
        assert_eq!(symbol_at("path: folder\\-file", Position::new(0, 9)), None);
        assert_eq!(
            symbol_at("prefix: App\\Handler\\", Position::new(0, 14)),
            None
        );
    }
}
