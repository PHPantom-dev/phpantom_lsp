//! What the symbol maps of a Drupal site's resource files record: its
//! Twig templates, the declaration files of its extensions, and its field
//! storage configuration.

use crate::Backend;
use crate::symbol_map::{ContainerValueSite, ServiceDecoration, StringKeyKind, SymbolSpan};

use super::{DeclarationFile, FileFacts};

/// What a Drupal declaration file declares.
pub(crate) struct Declared {
    pub(crate) spans: Vec<SymbolSpan>,
    /// What a services file's declarations give a service or a parameter.
    pub(crate) container_values: Vec<ContainerValueSite>,
    /// The services a services file says decorate another.
    pub(crate) service_decorations: Vec<ServiceDecoration>,
    /// The routes a routing file declares.
    pub(crate) facts: FileFacts,
}

/// The route names, route parameters, and libraries a Drupal site's Twig
/// template names, sorted by `start`.
pub(crate) fn template_spans(content: &str) -> Vec<SymbolSpan> {
    let mut spans = crate::symfony::routes::twig_route_spans(content, StringKeyKind::DrupalRoute);
    let parameters = super::routing::twig_parameter_spans(content, &spans);
    spans.extend(parameters);
    spans.extend(super::libraries::twig_library_spans(content));
    spans.sort_by_key(|span| span.start);
    spans
}

impl Backend {
    /// What the file `uri` declares, when it is a Drupal declaration file.
    ///
    /// A Drupal declaration file is Drupal's, also in a Drupal site that
    /// requires Symfony's container and has a `config` directory on the way
    /// to it, as core's `config` module does.
    pub(crate) fn drupal_declarations(&self, uri: &str, content: &str) -> Option<Declared> {
        let mut declared = Declared {
            spans: Vec::new(),
            container_values: Vec::new(),
            service_decorations: Vec::new(),
            facts: FileFacts::default(),
        };
        match self.drupal_declaration_file(uri)? {
            DeclarationFile::Services => {
                let container = crate::symfony::resources::container_declarations(uri, content);
                declared.spans = container.spans;
                declared
                    .spans
                    .extend(crate::symfony::service_calls::service_call_spans(
                        uri, content,
                    ));
                declared.container_values = container.values;
                declared.service_decorations = container.decorations;
            }
            DeclarationFile::Routing => {
                declared.spans = crate::symfony::routes::drupal_routing_spans(content);
                declared
                    .spans
                    .extend(super::routing::routing_value_spans(content));
                let (parameters, routes) = super::routing::routing_routes(content);
                declared.spans.extend(parameters);
                declared.facts.routes = routes;
            }
            DeclarationFile::Links => {
                declared.spans = super::links::links_route_spans(content);
                declared
                    .spans
                    .extend(super::links::links_parameter_spans(content));
            }
            DeclarationFile::Permissions => {
                declared.spans = super::permissions::permissions_spans(content);
            }
            DeclarationFile::Libraries => {
                if let Some(extension) = super::libraries::libraries_file_extension(uri) {
                    declared.spans = super::libraries::libraries_file_spans(extension, content);
                }
            }
            DeclarationFile::Info => {
                declared.spans = super::libraries::info_file_spans(content);
            }
        }
        Some(declared)
    }

    /// Record in `facts` the configurable field the file `uri` declares,
    /// when it is a field storage file.  One declares its field wherever it
    /// is; which ones count is decided as the field index takes them.
    pub(crate) fn note_drupal_field_storage(
        &self,
        uri: &str,
        content: &str,
        facts: &mut FileFacts,
    ) {
        if !self.is_drupal_project() || !super::field_storage::is_field_storage_uri(uri) {
            return;
        }
        if let Some(storage) = super::field_storage::read_field_storage(content) {
            facts.fields = Some(Box::new(super::sites::DrupalFieldSites {
                storage: Some(storage),
                ..Default::default()
            }));
        }
    }
}
