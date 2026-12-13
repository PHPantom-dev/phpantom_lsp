//! What the symbol map of one of Symfony's YAML or XML configuration files,
//! or of a translation catalogue, records.

use crate::symbol_map::SymbolSpan;

use super::FileFacts;

/// What a container configuration file declares.
pub(crate) struct ConfigDeclarations {
    pub(crate) spans: Vec<SymbolSpan>,
    pub(crate) facts: FileFacts,
    /// Whether the file tags a service `twig.loader`.
    pub(crate) declares_twig_loader: bool,
}

/// What the container configuration file `config` declares, when it is
/// one: its services, parameters, tags, buses, the methods its services
/// call, and the routes it declares or imports.
pub(crate) fn container_config_declarations(
    config: &str,
    content: &str,
) -> Option<ConfigDeclarations> {
    if !super::resources::is_container_config_uri(config) {
        return None;
    }
    let declares_twig_loader = super::tags::tags_twig_loader(content);
    // A bus is declared by a key under `config/packages/`, which is a
    // configuration key too; the bus is the one that means something, and
    // the first of two spans over the same text is the one kept.
    let mut slots = super::tags::tag_slots(config, content);
    slots.extend(super::messenger::bus_slots(config, content));
    let mut spans = super::slot_spans(content, slots);
    let declared = super::resources::container_declarations(config, content);
    spans.extend(declared.spans);
    spans.extend(super::service_calls::service_call_spans(config, content));
    let mut facts = FileFacts {
        container_values: declared.values,
        service_decorations: declared.decorations,
        ..FileFacts::default()
    };
    if super::routes::is_routing_config_uri(config) {
        let (routes, imports) = super::routes::routing_declarations(config, content);
        spans.extend(routes);
        facts.route_imports = imports;
    } else if config.contains("/config/packages/")
        && super::config_tree::configures_foreign_router_resource(config, content)
    {
        // The router loads its routes from somewhere else than the routing
        // files, which is a loader whose routes cannot be read.
        facts.note_unreadable_routes();
    }
    Some(ConfigDeclarations {
        spans,
        facts,
        declares_twig_loader,
    })
}

/// Add what a resource file holds for Symfony besides its container
/// configuration: the keys of a translation catalogue, a validation or
/// serializer mapping's names, and a bundle's configuration keys.  `uri` is
/// where the file is, and `config` where it is read as being, under the
/// configuration directory the kernel keeps.
pub(crate) fn extend_resource_spans(
    uri: &str,
    config: &str,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    spans.extend(super::translations::catalogue_spans(uri, content));
    if super::validation::is_validation_mapping_uri(config) {
        spans.extend(super::validation::validation_spans(config, content));
    }
    if super::serializer::is_serializer_mapping_uri(config) {
        spans.extend(super::serializer::serializer_mapping_spans(config, content));
    }
    if super::config_tree::is_bundle_config_uri(config) {
        spans.extend(super::config_tree::config_key_spans(content));
    }
}

/// Note that the routes of the PHP configuration file `uri` cannot all be
/// read, when it configures the router to load them from somewhere else
/// than the routing files.
pub(crate) fn note_foreign_router_resource(
    uri: &str,
    program: &mago_syntax::cst::Program<'_>,
    content: &str,
    resolved: &crate::names::OwnedResolvedNames,
    facts: &mut FileFacts,
) {
    if uri.contains("/config/packages/")
        && super::config_tree::php_configures_foreign_router_resource(program, content, resolved)
    {
        facts.note_unreadable_routes();
    }
}
