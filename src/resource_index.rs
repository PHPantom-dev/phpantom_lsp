//! The symbol maps of resource documents, and what they declare to the
//! framework indexes.
//!
//! A YAML or XML file, a Twig template, or an XLIFF catalogue has no PHP
//! parse; its symbol map is built here from the names it holds (see
//! [`crate::resource_navigation`]) and published like a PHP file's, so go
//! to definition, Find References and rename read it the same way.

use std::path::PathBuf;
use std::sync::Arc;

use crate::Backend;
use crate::atom::atom;
use crate::framework::FrameworkScan;
use crate::resource_navigation::scan_symbols;
use crate::symbol_map::{
    ClassRefContext, StringKeyKind, SubjectText, SymbolKind, SymbolMap, SymbolSpan,
};

/// How many resource files a worker claims at a time: enough that the
/// shared counter stays off the hot path for the many small YAML files,
/// few enough that the workers share out a tail of large templates.
const RESOURCE_BLOCK: usize = 16;

/// Where a resource file's content comes from.
enum ResourceSource<'a> {
    /// Read already, for Twig root discovery.
    Read(&'a Arc<String>),
    /// Still on disk.
    Path(&'a std::path::Path),
}

impl Backend {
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
        } else if self.published_symbol_map(uri).is_some() {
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
        let (symbol_map, scan) = self.resource_symbol_map(uri, content);
        self.record_framework_scans(scan);
        let symbol_map = Arc::new(symbol_map);
        self.publish_symbol_maps([(uri.to_string(), Arc::clone(&symbol_map))]);
        self.reindex_references_for_symbol_maps_batch(vec![(uri.to_string(), symbol_map)]);
    }

    /// Index resource files discovered during the workspace walk, reading
    /// and scanning them on parallel workers and publishing them in one
    /// merge.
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
            crate::parallel::map_in_blocks(
                "resource-read",
                &candidates,
                RESOURCE_BLOCK,
                |(uri, path)| {
                    let open = self.open_files.read().get(uri.as_str()).cloned();
                    let content = match open {
                        Some(content) => content,
                        None => Arc::new(crate::util::read_file_to_string(path).ok()?),
                    };
                    Some((uri, content))
                },
            )
        } else {
            Vec::new()
        };
        self.note_twig_sources(
            candidates
                .iter()
                .map(|(uri, content)| (uri.as_str(), content.as_str())),
        );

        // The candidates' contents are read already; the other files are
        // read on the workers that scan them.
        let work: Vec<(&String, ResourceSource<'_>)> = candidates
            .iter()
            .filter(|(uri, _)| self.is_resource_uri(uri))
            .map(|(uri, content)| (*uri, ResourceSource::Read(content)))
            .chain(
                others
                    .into_iter()
                    .map(|(uri, path)| (uri, ResourceSource::Path(path))),
            )
            .collect();
        let scanned = crate::parallel::map_in_blocks(
            "resource-index",
            &work,
            RESOURCE_BLOCK,
            |(uri, source)| {
                let read;
                let content = match source {
                    ResourceSource::Read(content) => content.as_str(),
                    ResourceSource::Path(path) => {
                        read = crate::util::read_file_to_string(path).ok()?;
                        read.as_str()
                    }
                };
                Some(((*uri).clone(), self.resource_symbol_map(uri, content)))
            },
        );
        let mut scans = Vec::new();
        let maps: Vec<(String, Arc<SymbolMap>)> = scanned
            .into_iter()
            .map(|(uri, (map, scan))| {
                scans.extend(scan);
                (uri, Arc::new(map))
            })
            .collect();
        self.record_framework_scans(scans);
        if maps.is_empty() {
            return;
        }

        self.publish_symbol_maps(maps.iter().cloned());
        self.reindex_references_for_symbol_maps_batch(maps);
    }

    /// The synthetic symbol map of the resource document `uri`, beside
    /// what it declares to the framework indexes, which the caller records.
    fn resource_symbol_map(&self, uri: &str, content: &str) -> (SymbolMap, Option<FrameworkScan>) {
        let mut mapping_spans = Vec::new();
        let scan = self.scan_framework_document(uri, content, Some(&mut mapping_spans));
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
            let map = SymbolMap {
                spans,
                source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
                ..SymbolMap::default()
            };
            return (map, scan);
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
        } else if self.is_magento_project() && crate::magento::module_names::names_modules(uri) {
            spans = crate::magento::module_names::module_name_spans(uri, content);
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
        if self.is_magento_project() && crate::magento::acl::names_acl_resources(uri) {
            spans.extend(crate::magento::acl::acl_resource_spans(uri, content));
            if crate::magento::acl::is_menu_uri(uri) {
                spans.extend(crate::magento::menu::menu_item_spans(content));
            }
        }
        if self.is_magento_project() && crate::magento::routes::names_url_paths(uri) {
            spans.extend(self.magento_url_path_spans(uri, content));
        }
        if self.is_magento_project() && crate::magento::view_files::is_email_templates_uri(uri) {
            spans.extend(crate::magento::view_files::email_template_spans(content));
        }
        if self.is_magento_project() && crate::magento::db_schema::is_db_schema_uri(uri) {
            spans.extend(crate::magento::db_schema::db_schema_spans(content));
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
                spans.extend(crate::magento::layout_names::layout_name_spans(content));
                spans.extend(crate::magento::view_files::asset_spans(content));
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
        (map, scan)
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
