//! Laravel support, and the seam the core reaches it through.
//!
//! Laravel support is compiled only with the `laravel` Cargo feature, which
//! also covers Blade templates (`crate::blade`) and Livewire components: as
//! things stand, the support for each assumes the others. The core reaches
//! it through the items this module exports and the `Backend` methods
//! defined under it, never through its submodules. With the feature on they
//! are the implementation below; with it off they come from `disabled.rs`,
//! with the same signatures, and find nothing, so no call site needs a
//! `#[cfg]` of its own. See "Framework Features" in `docs/ARCHITECTURE.md`.
//!
//! What the support covers:
//!
//! - Eloquent models, their factories, builders, relations and collections
//!   get the members Laravel gives them at runtime, and the type engine
//!   follows them through calls (see `virtual_members`, `rhs_calls` and
//!   `return_types`).
//! - The names a string stands for (routes, config keys, views,
//!   translations, gates, middleware, …) navigate, complete and are checked
//!   (see `symbol_map`, `completion` and `diagnostics`).
//! - Project facts are read from the service providers, config files,
//!   migrations and schema dumps (see `backend`).

#[cfg(feature = "laravel")]
pub(crate) mod backend;
#[cfg(feature = "laravel")]
pub(crate) mod code_actions;
#[cfg(feature = "laravel")]
mod code_lens;
#[cfg(feature = "laravel")]
pub(crate) mod completion;
#[cfg(feature = "laravel")]
pub(crate) mod diagnostics;
#[cfg(feature = "laravel")]
pub(crate) mod hover;
#[cfg(feature = "laravel")]
mod macro_references;
#[cfg(feature = "laravel")]
pub(crate) mod member_definition;
#[cfg(feature = "laravel")]
pub(crate) mod publish_candidates;
#[cfg(feature = "laravel")]
pub(crate) mod references;
#[cfg(feature = "laravel")]
mod relation_callbacks;
#[cfg(feature = "laravel")]
pub(crate) mod return_types;
#[cfg(feature = "laravel")]
pub(crate) mod rhs_calls;
#[cfg(feature = "laravel")]
pub(crate) mod stub_patches;
#[cfg(feature = "laravel")]
pub(crate) mod symbol_map;
#[cfg(feature = "laravel")]
pub mod virtual_members;

#[cfg(feature = "laravel")]
pub(crate) use backend::{
    CLASS_LOAD_HOOKS, LaravelState, LaravelWatchClassifier, LaravelWatchedChanges,
    discover_laravel_resources,
};
#[cfg(feature = "laravel")]
pub(crate) use diagnostics::mass_assignment::{mentions_assignment, mentions_unguard};
#[cfg(feature = "laravel")]
pub(crate) use diagnostics::string_keys::LaravelDeclaredKeys;
#[cfg(feature = "laravel")]
pub(crate) use hover::hover_command_own_param;
#[cfg(feature = "laravel")]
pub(crate) use references::EloquentMagicMember;
#[cfg(feature = "laravel")]
pub(crate) use relation_callbacks::{eager_callback_arguments, infer_relation_callback_params};
#[cfg(feature = "laravel")]
pub(crate) use return_types::{
    laravel_helper_call_classes, replace_support_carbon_return, resolve_auth_user_at_call,
    resolve_request_accessor_at_call, resolve_validated_shape_at_call,
};
#[cfg(feature = "laravel")]
pub(crate) use rhs_calls::{
    laravel_helper_call, try_resolve_command_accessor_type, try_resolve_config_method_type,
    try_resolve_container_make_type, try_resolve_request_accessor_type,
    try_resolve_trans_method_type, try_resolve_validated_shape,
};
#[cfg(feature = "laravel")]
pub(crate) use stub_patches::patch as patch_stub_class;
#[cfg(feature = "laravel")]
pub(crate) use symbol_map::extraction::{
    connection_assignment_receiver, emit_laravel_assignment_spans, emit_laravel_attribute_spans,
    emit_laravel_function_call_spans, emit_laravel_instantiation_spans,
    emit_laravel_method_call_spans, emit_laravel_route_group_spans, emit_laravel_static_call_spans,
    emit_route_actions, record_connection_property, record_view_property,
};
#[cfg(feature = "laravel")]
pub(crate) use symbol_map::resources::{
    RESOURCE_FACADES, config_key as resource_config_key, is_implicit_resource_name,
    resource_from_config_key,
};
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::collection_projection::{
    ProjectionMethod, collection_property_return,
};
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::helpers::extends_eloquent_builder;
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::patches::{
    apply_laravel_patches, contract_concrete_mixin, narrow_conditionable_value_binding,
};
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::request_input::input_accessor;
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::validated_shape::shape_bearing_method;
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::validation_rules::{RulesMemoGuard, with_rules_memo};
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::where_property::collect_column_names;
#[cfg(feature = "laravel")]
pub(crate) use virtual_members::{
    CONFIGURED_DATE_CLASS_FQN, ELOQUENT_BUILDER_FQN, ELOQUENT_MODEL_FQN, LaravelAliasSlot,
    LaravelCacheState, LaravelFacadeProvider, LaravelFactoryProvider, LaravelModelProvider,
    attribute_entry_offset, canonical_view_name, carry_factory_count, class_has_relation_method_ci,
    classify_relationship_typed, collect_path_helper_links, container_make_key_param,
    custom_builder_fqn, declared_model_factory, declaring_method_names, expand_model_type,
    extends_eloquent_model, extract_laravel_metadata, extract_laravel_trait_metadata,
    facade_concrete_class, factory_model_type, find_all_config_references, find_config_references,
    find_json_trans_references, find_route_registration_references, fluent_factory_count,
    has_attribute_setter, has_inheritable_model_metadata, has_model_type_operator,
    has_scope_attribute, inherit_model_metadata, inherit_model_trait_metadata,
    inherit_model_trait_methods, inject_higher_order_proxy_members, is_accessor_or_mutator_method,
    is_factory_class, is_has_factory_trait, is_tagged_higher_order_proxy,
    macro_closure_this_target, model_builder_type, model_to_factory_fqn, new_alias_slot,
    qualify_cast_type, queue_name_usages, related_model_type, relation_query_method,
    relationship_has_default, relationship_return_type, replace_eloquent_collections_in_param_type,
    replace_eloquent_collections_in_type, resolve_config_key_definition_fallback,
    resolve_factory_count_return, resolve_factory_count_return_ast, resolve_laravel_string_key,
    resolve_path_helper_definition, resolve_request_field_definition, tag_static_factory_call,
    try_inject_builder_scopes, try_inject_mixin_builder_scopes, try_swap_custom_collection,
    where_property_method_to_column,
};

#[cfg(not(feature = "laravel"))]
mod disabled;
#[cfg(not(feature = "laravel"))]
pub(crate) use disabled::*;
