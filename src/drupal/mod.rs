//! Drupal's own declarations, read the way Drupal reads them.
//!
//! Drupal builds a Symfony service container from YAML in Symfony's
//! service format, but finds the files itself: every module, theme, and
//! install profile under the web root declares its services in
//! `<name>.services.yml`, core in `core/core.services.yml`, and the site in
//! `sites/*/services.yml`.  Those are read by the same scan as Symfony's
//! configuration (see [`crate::symfony::resources`]), so service IDs and
//! container parameters work alike in both.  Nothing else Symfony declares
//! (translations, events) is read here, and routes are read from Drupal's
//! own routing files: Drupal declares those its own way.
//!
//! Drupal support is compiled only with the `drupal` Cargo feature.  The
//! core reaches it through the items this module exports and the `Backend`
//! methods named `*drupal*`, never through its submodules' internals.  With
//! the feature off they come from `disabled.rs`, with the same signatures,
//! and find nothing, so no call site needs a `#[cfg]` of its own.  See
//! "Framework Features" in `docs/ARCHITECTURE.md`.

#[cfg(feature = "drupal")]
pub(crate) mod base_fields;
#[cfg(feature = "drupal")]
pub(crate) mod calls;
#[cfg(feature = "drupal")]
pub(crate) mod completion;
#[cfg(feature = "drupal")]
pub(crate) mod computed_hooks;
#[cfg(feature = "drupal")]
pub(crate) mod config;
#[cfg(feature = "drupal")]
pub(crate) mod config_keys;
#[cfg(feature = "drupal")]
pub(crate) mod diagnostics;
#[cfg(feature = "drupal")]
pub(crate) mod elements;
#[cfg(feature = "drupal")]
pub(crate) mod extraction;
#[cfg(feature = "drupal")]
pub(crate) mod field_items;
#[cfg(feature = "drupal")]
pub(crate) mod field_storage;
#[cfg(feature = "drupal")]
pub(crate) mod fields;
#[cfg(feature = "drupal")]
pub(crate) mod forms;
#[cfg(feature = "drupal")]
pub(crate) mod hooks;
#[cfg(feature = "drupal")]
pub(crate) mod libraries;
#[cfg(feature = "drupal")]
pub(crate) mod links;
#[cfg(feature = "drupal")]
pub(crate) mod permissions;
#[cfg(feature = "drupal")]
pub(crate) mod plugins;
#[cfg(feature = "drupal")]
pub(crate) mod project;
#[cfg(feature = "drupal")]
pub(crate) mod references;
#[cfg(feature = "drupal")]
pub(crate) mod resources;
#[cfg(feature = "drupal")]
pub(crate) mod routing;
#[cfg(feature = "drupal")]
pub(crate) mod scan;
#[cfg(feature = "drupal")]
pub(crate) mod service_providers;
#[cfg(feature = "drupal")]
pub(crate) mod services;
#[cfg(feature = "drupal")]
pub(crate) mod sites;
#[cfg(feature = "drupal")]
pub(crate) mod template_variables;
#[cfg(feature = "drupal")]
pub(crate) mod theme_hooks;
#[cfg(feature = "drupal")]
pub(crate) mod types;
#[cfg(feature = "drupal")]
pub(crate) mod upcasting;

#[cfg(feature = "drupal")]
pub(crate) use calls::{
    try_resolve_config_object_type, try_resolve_drupal_service_type, try_resolve_entity_load_type,
    try_resolve_entity_query_call_type, try_resolve_entity_query_type,
    try_resolve_entity_storage_type, try_resolve_field_list_type, try_resolve_plugin_instance_type,
};
#[cfg(feature = "drupal")]
pub(crate) use extraction::ExtractionState;
#[cfg(feature = "drupal")]
pub(crate) use extraction::{
    emit_drupal_attached_array_spans, emit_drupal_attached_assignment_spans,
    emit_drupal_base_field_methods, emit_drupal_callback_assignment, emit_drupal_callback_spans,
    emit_drupal_computed_hook_sites, emit_drupal_config_target_entry_spans,
    emit_drupal_config_target_spans, emit_drupal_editable_config_spans,
    emit_drupal_entity_type_spans, emit_drupal_field_item_sites,
    emit_drupal_function_permission_spans, emit_drupal_hook_attribute_spans,
    emit_drupal_hook_doc_span, emit_drupal_plugin_declarations, emit_drupal_plugin_manager,
    emit_drupal_procedural_hook_span, emit_drupal_render_array_assignment,
    emit_drupal_render_array_spans, emit_drupal_render_element_assignment,
    emit_drupal_render_element_reads, emit_drupal_render_element_spans,
    emit_drupal_requirement_permission_spans, emit_drupal_route_attribute_spans,
    emit_drupal_route_builder_spans, emit_drupal_route_permission_spans, emit_drupal_route_span,
    emit_drupal_static_permission_spans, emit_drupal_static_plugin_span, emit_drupal_url_spans,
    hook_invocation, is_entity_type_attribute, is_hook_attribute, record_drupal_config_key_sites,
    record_drupal_config_list_sites, record_drupal_field_name_sites,
    record_drupal_hook_invocations, record_drupal_plugin_sites,
    record_drupal_route_parameter_sites,
};
#[cfg(feature = "drupal")]
pub(crate) use hooks::DrupalFile;
#[cfg(feature = "drupal")]
pub(crate) use project::*;
#[cfg(feature = "drupal")]
pub(crate) use resources::template_spans;
#[cfg(feature = "drupal")]
pub(crate) use scan::{DRUPAL_PHP_EXTENSIONS, scan_drupal_directories};
#[cfg(feature = "drupal")]
pub(crate) use sites::FileFacts;

#[cfg(not(feature = "drupal"))]
mod disabled;
#[cfg(not(feature = "drupal"))]
pub(crate) use disabled::*;

#[cfg(all(test, feature = "drupal"))]
mod tests;
