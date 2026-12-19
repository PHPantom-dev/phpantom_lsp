//! Symfony's service container, router, translator, forms, validation,
//! serializer, Messenger, and bundle configuration: the service IDs,
//! parameters, route names, translation keys, templates, and configuration
//! keys a project declares, and where.
//!
//! Every declaration and every use is a
//! [`StringKey`](crate::symbol_map::SymbolKind::StringKey) span in some
//! file's symbol map: YAML and XML configuration and translation catalogues
//! through the resource symbol maps (see `resources`, `routes`,
//! `translations`, and `config_tree`), and PHP through symbol-map
//! extraction (see `extraction`).  The files that declare a name are
//! tracked by [`crate::declarations`], which Yii, Drupal, Magento, Tempest
//! and Twig declare their names through too.
//!
//! Event names, Messenger bus names, and serializer groups are string keys
//! too (see `tags`, `messenger`, and `serializer`).  A form type's options
//! are read from its class and the classes it builds on whenever they are
//! asked for (see `form_options`).  Form fields, validation mappings, the
//! listener methods an event subscription names, and the methods a service
//! definition's `calls:` names name a class's members, so they are member
//! accesses instead (see `forms`, `validation`, and `service_calls`).  The
//! services Sylius' ResourceBundle registers for each resource are worked
//! out from the resources' configuration (see `sylius`).  The
//! Messenger handlers a project registers, and what a service or parameter
//! declaration gives its name, a class or a value, are recorded beside the
//! spans of the file that declares them, in its [`FileFacts`].
//!
//! Symfony support is compiled only with the `symfony` Cargo feature.  The
//! core reaches it through the items this module exports and the `Backend`
//! methods named `*symfony*`, never through its submodules.  With the
//! feature off they come from `disabled.rs`, with the same signatures, and
//! find nothing, so no call site needs a `#[cfg]` of its own.  Drupal,
//! which requires the feature, reads Symfony's container and routes through
//! the submodules.  See "Framework Features" in `docs/ARCHITECTURE.md`.

#[cfg(feature = "symfony")]
mod bundle_templates;
#[cfg(feature = "symfony")]
pub(crate) mod bundles;
#[cfg(feature = "symfony")]
pub(crate) mod completion;
#[cfg(feature = "symfony")]
pub(crate) mod config_tree;
#[cfg(feature = "symfony")]
pub(crate) mod container;
#[cfg(feature = "symfony")]
mod diagnostics;
#[cfg(feature = "symfony")]
pub(crate) mod event_constants;
#[cfg(feature = "symfony")]
pub(crate) mod extraction;
#[cfg(feature = "symfony")]
mod facts;
#[cfg(feature = "symfony")]
pub(crate) mod form_options;
#[cfg(feature = "symfony")]
pub(crate) mod forms;
#[cfg(feature = "symfony")]
pub(crate) mod kernel;
#[cfg(feature = "symfony")]
pub(crate) mod messenger;
#[cfg(feature = "symfony")]
mod project;
#[cfg(feature = "symfony")]
mod resource_maps;
#[cfg(feature = "symfony")]
pub(crate) mod resources;
#[cfg(feature = "symfony")]
mod rhs_calls;
#[cfg(feature = "symfony")]
pub(crate) mod route_world;
#[cfg(feature = "symfony")]
pub(crate) mod routes;
#[cfg(feature = "symfony")]
pub(crate) mod serializer;
#[cfg(feature = "symfony")]
pub(crate) mod service_arguments;
#[cfg(feature = "symfony")]
pub(crate) mod service_calls;
#[cfg(feature = "symfony")]
mod slots;
#[cfg(feature = "symfony")]
pub(crate) mod sylius;
#[cfg(feature = "symfony")]
pub(crate) mod tags;
#[cfg(feature = "symfony")]
pub(crate) mod translations;
#[cfg(feature = "symfony")]
pub(crate) mod validation;

#[cfg(feature = "symfony")]
pub(crate) use completion::{
    attribute_argument_key, function_argument_key, instantiation_argument_key,
};
#[cfg(feature = "symfony")]
pub(crate) use container::{ContainerLookup, building_index as building_container_index};
#[cfg(feature = "symfony")]
pub(crate) use extraction::{
    ExtractionState, emit_symfony_attribute_spans, emit_symfony_class_spans,
    emit_symfony_function_call_span, emit_symfony_instantiation_spans,
    note_route_configurator_assignment, note_routing_configurator_parameter,
    record_symfony_call_sites, record_symfony_declared_value, record_symfony_unreadable_routes,
    symfony_route_name_prefix, uses_symfony_configurators,
};
#[cfg(feature = "symfony")]
pub(crate) use facts::{
    ContainerValue, ContainerValueSite, EventConstantKey, FileFacts, MessengerHandlerSite,
    RouteImport, ServiceDecoration,
};
#[cfg(feature = "symfony")]
pub(crate) use project::SymfonyState;
#[cfg(feature = "symfony")]
pub(crate) use resource_maps::{
    container_config_declarations, extend_resource_spans, note_foreign_router_resource,
};
#[cfg(feature = "symfony")]
pub(crate) use rhs_calls::{try_resolve_container_lookup_type, try_resolve_handle_trait_type};
#[cfg(feature = "symfony")]
pub(crate) use route_world::RouteWorld;
#[cfg(feature = "symfony")]
pub(crate) use routes::{drupal_twig_route_name_start, twig_route_name_start, twig_route_spans};
#[cfg(feature = "symfony")]
pub(crate) use slots::{ConfigFormat, NameSlot, config_format, slot_spans};
#[cfg(feature = "symfony")]
pub(crate) use translations::{
    catalogue_spans, is_translation_setup_uri, is_xliff_uri, split_translation_key,
    twig_translation_completion, twig_translation_spans,
};
#[cfg(feature = "symfony")]
pub(crate) use validation::is_validation_mapping_uri;

#[cfg(not(feature = "symfony"))]
mod disabled;
#[cfg(not(feature = "symfony"))]
pub(crate) use disabled::*;

#[cfg(all(test, feature = "symfony"))]
mod tests;
