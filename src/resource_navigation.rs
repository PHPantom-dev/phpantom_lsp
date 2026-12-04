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

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{Location, Position};

use crate::Backend;
use crate::atom::atom;
use crate::symbol_map::{
    ClassRefContext, DocblockMemberRef, StringKeyKind, SubjectText, SymbolKind, SymbolMap,
    SymbolSpan,
};

#[derive(Debug, PartialEq, Eq)]
enum ResourceSymbol {
    Class(String),
    Member {
        class_fqn: String,
        member_name: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
struct ScannedResourceSymbol {
    class_fqn: String,
    class_start: usize,
    class_end: usize,
    member: Option<(String, usize, usize)>,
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
        ".twig",
        ".xlf",
        ".xliff",
        ".graphqls",
    ]
    .iter()
    .any(|suffix| path.ends_with(suffix))
}

/// Whether `uri` is a resource document that holds no PHP class names: a
/// Twig template or an XLIFF catalogue.
pub(crate) fn is_symfony_only_document(uri: &str) -> bool {
    crate::symfony::routes::is_twig_uri(uri) || crate::symfony::translations::is_xliff_uri(uri)
}

/// Whether a filesystem path is a resource document.
pub(crate) fn is_resource_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_resource_document)
}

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
        },
    }
}

impl Backend {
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
            SymbolKind::StringKey { kind, key, .. } if self.string_key_kind_enabled(kind) => {
                crate::virtual_members::laravel::resolve_laravel_string_key(self, &kind, &key, uri)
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
                // A Magento file may name the method of a virtual type.
                let subject = subject.synthesised().unwrap_or_default();
                let class = if self.is_magento_project() {
                    std::borrow::Cow::Owned(self.magento_named_class(subject))
                } else {
                    std::borrow::Cow::Borrowed(subject)
                };
                self.class_member_declaration_location(&class, &member_name, !is_method_call)
                    .into_iter()
                    .collect()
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

    /// Replace one resource document's synthetic symbol map and reference
    /// contributions.  A file that can be a Twig template is remembered for
    /// root discovery first, which may make it a template or stop it being
    /// one.
    pub(crate) fn update_resource_symbol_index(&self, uri: &str, content: &str) {
        self.note_twig_source(uri, content);
        self.note_drupal_config_document(uri, Some(content));
        self.note_magento_file_change(uri);
        if self.is_resource_uri(uri) {
            self.publish_resource_symbol_index(uri, content);
        } else if self.symbol_map_for(uri).is_some() {
            // It stopped being a template.
            if self.open_files.read().contains_key(uri) {
                self.update_ast(uri, content);
            } else {
                self.clear_file_maps(uri);
            }
        }
    }

    /// Replace one resource document's synthetic symbol map and reference
    /// contributions, leaving root discovery alone.
    pub(crate) fn publish_resource_symbol_index(&self, uri: &str, content: &str) {
        let symbol_map = Arc::new(self.resource_symbol_map(uri, content));
        self.publish_symbol_maps([(uri.to_string(), Arc::clone(&symbol_map))]);
        self.reindex_references_for_symbol_maps_batch(vec![(uri.to_string(), symbol_map)]);
    }

    /// Index resource files discovered during the workspace walk.
    ///
    /// The files that can be Twig templates are read first, all of them, so
    /// that the roots are discovered before any template is named.
    pub(crate) fn index_resource_paths_batch(&self, files: &[(String, PathBuf)]) {
        // An XLIFF catalogue holds nothing but Symfony names, and a template
        // nothing but Twig's, so neither is even read in another project.
        let is_symfony = self.is_symfony_project();
        let is_twig = self.is_twig_project();
        let (candidates, others): (Vec<_>, Vec<_>) = files
            .iter()
            .filter(|(uri, _)| {
                (is_symfony || !crate::symfony::translations::is_xliff_uri(uri))
                    && (is_twig || !crate::symfony::routes::is_twig_uri(uri))
            })
            .partition(|(uri, _)| crate::twig::roots::is_candidate_uri(uri));
        // An open file is read from its buffer.
        let candidates: Vec<(&String, Arc<String>)> = if is_twig {
            candidates
                .into_iter()
                .filter_map(|(uri, path)| {
                    let open = self.open_files.read().get(uri).cloned();
                    let content = match open {
                        Some(content) => content,
                        None => Arc::new(crate::util::read_file_to_string(path).ok()?),
                    };
                    Some((uri, content))
                })
                .collect()
        } else {
            Vec::new()
        };
        self.note_twig_sources(
            candidates
                .iter()
                .map(|(uri, content)| (uri.as_str(), content.as_str())),
        );

        let candidate_maps = candidates
            .iter()
            .filter(|(uri, _)| self.is_resource_uri(uri))
            .map(|(uri, content)| {
                (
                    (*uri).clone(),
                    Arc::new(self.resource_symbol_map(uri, content)),
                )
            });
        let other_maps = others.into_iter().filter_map(|(uri, path)| {
            let content = crate::util::read_file_to_string(path).ok()?;
            Some((
                uri.clone(),
                Arc::new(self.resource_symbol_map(uri, &content)),
            ))
        });
        let maps: Vec<(String, Arc<SymbolMap>)> = candidate_maps.chain(other_maps).collect();
        if maps.is_empty() {
            return;
        }

        self.publish_symbol_maps(maps.iter().cloned());
        self.reindex_references_for_symbol_maps_batch(maps);
    }

    fn resource_symbol_map(&self, uri: &str, content: &str) -> SymbolMap {
        let mut mapping_spans = Vec::new();
        self.index_framework_with_property_spans(uri, content, Some(&mut mapping_spans));
        let is_symfony = self.is_symfony_project();
        let is_template = self.is_twig_template_uri(uri);
        if is_template || crate::symfony::translations::is_xliff_uri(uri) {
            let spans = if is_template {
                if self.is_twig_project() {
                    self.twig_template_spans(uri, content, is_symfony)
                } else if self.is_drupal_project() {
                    let mut spans = crate::symfony::routes::twig_route_spans(
                        content,
                        StringKeyKind::DrupalRoute,
                    );
                    let parameters = crate::drupal::routing::twig_parameter_spans(content, &spans);
                    spans.extend(parameters);
                    spans.extend(crate::drupal::libraries::twig_library_spans(content));
                    spans.sort_by_key(|span| span.start);
                    spans
                } else {
                    Vec::new()
                }
            } else if is_symfony {
                crate::symfony::translations::catalogue_spans(uri, content)
            } else {
                Vec::new()
            };
            return SymbolMap {
                spans,
                source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
                ..SymbolMap::default()
            };
        }

        let mut spans = Vec::new();
        let mut container_values = Vec::new();
        let mut service_decorations = Vec::new();
        let mut route_imports = Vec::new();
        let mut drupal_routes = Vec::new();
        let mut declares_twig_loader = false;
        // A file under a configuration directory the kernel moved is read
        // as the same file under `config/`.
        let config_uri = if is_symfony {
            self.symfony_config_uri(uri)
        } else {
            std::borrow::Cow::Borrowed(uri)
        };
        let config = config_uri.as_ref();
        // A Drupal declaration file is Drupal's, also in a Drupal site that
        // requires Symfony's container and has a `config` directory on the
        // way to it, as core's `config` module does.
        if let Some(file) = self.drupal_declaration_file(uri) {
            match file {
                crate::drupal::DeclarationFile::Services => {
                    let declared = crate::symfony::resources::container_declarations(uri, content);
                    spans = declared.spans;
                    spans.extend(crate::symfony::service_calls::service_call_spans(
                        uri, content,
                    ));
                    container_values = declared.values;
                    service_decorations = declared.decorations;
                }
                crate::drupal::DeclarationFile::Routing => {
                    spans = crate::symfony::routes::drupal_routing_spans(content);
                    spans.extend(crate::drupal::routing::routing_value_spans(content));
                    let (parameters, routes) = crate::drupal::routing::routing_routes(content);
                    spans.extend(parameters);
                    drupal_routes = routes;
                }
                crate::drupal::DeclarationFile::Links => {
                    spans = crate::drupal::links::links_route_spans(content);
                    spans.extend(crate::drupal::links::links_parameter_spans(content));
                }
                crate::drupal::DeclarationFile::Permissions => {
                    spans = crate::drupal::permissions::permissions_spans(content);
                }
                crate::drupal::DeclarationFile::Libraries => {
                    if let Some(extension) = crate::drupal::libraries::libraries_file_extension(uri)
                    {
                        spans = crate::drupal::libraries::libraries_file_spans(extension, content);
                    }
                }
                crate::drupal::DeclarationFile::Info => {
                    spans = crate::drupal::libraries::info_file_spans(content);
                }
            }
        } else if self.is_magento_project() && crate::magento::di::is_di_uri(uri) {
            spans = crate::magento::di_document::di_spans(content);
        } else if self.is_magento_project() && crate::magento::events::is_events_uri(uri) {
            spans = crate::magento::events::event_spans(content);
        } else if self.is_magento_project()
            && crate::magento::config_paths::declares_config_paths(uri)
        {
            spans = self.magento_config_path_spans(uri, content);
        } else if is_symfony && crate::symfony::resources::is_container_config_uri(config) {
            declares_twig_loader = crate::symfony::tags::tags_twig_loader(content);
            // A bus is declared by a key under `config/packages/`, which is
            // a configuration key too; the bus is the one that means
            // something, and the first of two spans over the same text is
            // the one kept.
            let mut slots = crate::symfony::tags::tag_slots(config, content);
            slots.extend(crate::symfony::messenger::bus_slots(config, content));
            spans = crate::symfony::slot_spans(content, slots);
            let declared = crate::symfony::resources::container_declarations(config, content);
            spans.extend(declared.spans);
            spans.extend(crate::symfony::service_calls::service_call_spans(
                config, content,
            ));
            container_values = declared.values;
            service_decorations = declared.decorations;
            if crate::symfony::routes::is_routing_config_uri(config) {
                let (routes, imports) =
                    crate::symfony::routes::routing_declarations(config, content);
                spans.extend(routes);
                route_imports = imports;
            } else if config.contains("/config/packages/")
                && crate::symfony::config_tree::configures_foreign_router_resource(config, content)
            {
                // The router loads its routes from somewhere else than the
                // routing files, which is a loader whose routes cannot be
                // read.
                route_imports.push(crate::symbol_map::RouteImport {
                    resource: None,
                    loader: None,
                    name_prefix: String::new(),
                });
            }
        }
        if self.is_magento_project()
            && let Some(kind) = crate::magento::xml_names::xml_kind(uri)
        {
            spans.extend(crate::magento::xml_names::xml_name_spans(kind, content));
            if kind == crate::magento::xml_names::XmlKind::Layout {
                spans.extend(crate::magento::template_names::layout_template_spans(
                    content,
                    |class| self.magento_named_class(class),
                ));
            }
        }
        if is_symfony {
            spans.extend(crate::symfony::translations::catalogue_spans(uri, content));
            if crate::symfony::validation::is_validation_mapping_uri(config) {
                spans.extend(crate::symfony::validation::validation_spans(
                    config, content,
                ));
            }
            if crate::symfony::serializer::is_serializer_mapping_uri(config) {
                spans.extend(crate::symfony::serializer::serializer_mapping_spans(
                    config, content,
                ));
            }
            if crate::symfony::config_tree::is_bundle_config_uri(config) {
                spans.extend(crate::symfony::config_tree::config_key_spans(content));
            }
        }
        spans.extend(mapping_spans);
        for symbol in scan_symbols(content) {
            spans.push(SymbolSpan {
                start: symbol.class_start as u32,
                end: symbol.class_end as u32,
                kind: SymbolKind::ClassReference {
                    name: atom(&symbol.class_fqn),
                    is_fqn: true,
                    context: ClassRefContext::Other,
                },
            });

            if let Some((member_name, member_start, member_end)) = symbol.member {
                spans.push(SymbolSpan {
                    start: member_start as u32,
                    end: member_end as u32,
                    kind: SymbolKind::MemberAccess {
                        subject_text: SubjectText::owned(symbol.class_fqn),
                        member_name: atom(&member_name),
                        is_static: false,
                        is_method_call: true,
                        docblock_ref: crate::symbol_map::DocblockMemberRef::No,
                        is_array_callable: false,
                        is_nullsafe: false,
                    },
                });
            }
        }
        spans.sort_by_key(|span| span.start);
        spans.dedup_by(|b, a| a.start == b.start && a.end == b.end);

        // A field storage file declares a configurable field wherever it
        // is; which ones count is decided as the field index takes them.
        let drupal_fields = (self.is_drupal_project()
            && crate::drupal::field_storage::is_field_storage_uri(uri))
        .then(|| crate::drupal::field_storage::read_field_storage(content))
        .flatten()
        .map(|storage| {
            Box::new(crate::symbol_map::DrupalFieldSites {
                storage: Some(storage),
                ..Default::default()
            })
        });

        let mut map = SymbolMap {
            spans,
            drupal_fields,
            container_values,
            service_decorations,
            route_imports,
            drupal_routes,
            declares_twig_loader,
            source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
            ..SymbolMap::default()
        };
        map.rebuild_span_indices();
        map
    }
}

impl Backend {
    /// The spans of a Twig template: the names it is loaded by, the
    /// templates, blocks, filters, functions, and variables it names, the
    /// route names it reads, Drupal's inside a Drupal web root and
    /// Symfony's elsewhere in a Symfony project, and in a Symfony project
    /// its translation keys.
    fn twig_template_spans(&self, uri: &str, content: &str, is_symfony: bool) -> Vec<SymbolSpan> {
        let roots = self.twig_roots();
        let names = crate::util::uri_to_path(uri)
            .map(|path| roots.template_names(&path))
            .unwrap_or_default();
        let mut spans = crate::twig::templates::template_declaration_spans(names);
        // A Drupal site that requires Symfony's container is a Symfony
        // project too, but the templates in its web root name Drupal's
        // routes.  A Symfony application beside it keeps its own.
        let route_kind = if self.is_in_drupal_web_root(uri) {
            Some(StringKeyKind::DrupalRoute)
        } else if is_symfony {
            Some(StringKeyKind::SymfonyRoute)
        } else if self.is_drupal_project() {
            Some(StringKeyKind::DrupalRoute)
        } else {
            None
        };
        if let Some(kind) = route_kind {
            let routes = crate::symfony::routes::twig_route_spans(content, kind);
            spans.extend(crate::drupal::routing::twig_parameter_spans(
                content, &routes,
            ));
            spans.extend(routes);
        }
        if self.is_drupal_project() {
            spans.extend(crate::drupal::libraries::twig_library_spans(content));
        }
        if is_symfony {
            spans.extend(crate::symfony::translations::twig_translation_spans(
                content,
            ));
        }
        spans.extend(crate::twig::templates::twig_template_spans(
            content,
            |name| roots.is_template_name(name),
        ));
        spans.extend(crate::twig::blocks::twig_block_spans(content));
        // The `parent` of a `parent()` is the block it renders, rather than
        // the function Twig declares it as.
        let callables: Vec<SymbolSpan> = crate::twig::callables::twig_callable_spans(content)
            .into_iter()
            .filter(|callable| {
                !spans
                    .iter()
                    .any(|span| span.start < callable.end && callable.start < span.end)
            })
            .collect();
        spans.extend(callables);
        let variables: Vec<SymbolSpan> = crate::twig::variables::twig_variable_spans(content)
            .into_iter()
            .filter(|variable| {
                !spans
                    .iter()
                    .any(|span| span.start < variable.end && variable.start < span.end)
            })
            .collect();
        spans.extend(variables);
        spans.sort_by_key(|span| span.start);
        spans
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

fn scan_symbols(content: &str) -> Vec<ScannedResourceSymbol> {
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
