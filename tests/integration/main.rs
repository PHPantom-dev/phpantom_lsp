mod common;

#[path = "../phoxite/refactor_refusals.rs"]
mod phoxite_refactor_refusals;

mod analyze_code_filter;
mod analyze_composer_layout;
#[cfg(feature = "laravel")]
mod analyze_laravel_schema;
mod analyze_resolutions;
mod analyze_unused_private_member;
mod array_func_generics;
mod array_key_types;
#[cfg(feature = "laravel")]
mod blade;
#[cfg(feature = "laravel")]
mod blade_backing_class;
#[cfg(feature = "laravel")]
mod blade_call_site_inference;
#[cfg(feature = "laravel")]
mod blade_component_members;
#[cfg(feature = "laravel")]
mod blade_components;
#[cfg(feature = "laravel")]
mod blade_custom_directives;
pub mod blade_debug;
pub mod blade_error;
#[cfg(feature = "laravel")]
mod blade_filament_views;
#[cfg(feature = "laravel")]
mod blade_imports;
#[cfg(feature = "laravel")]
mod blade_installed_directives;
#[cfg(feature = "laravel")]
mod blade_layout;
#[cfg(feature = "laravel")]
mod blade_preprocessing;
#[cfg(feature = "laravel")]
pub mod blade_regression;
#[cfg(feature = "laravel")]
mod blade_render_sites;
#[cfg(feature = "laravel")]
mod blade_sections;
#[cfg(feature = "laravel")]
mod blade_shared_vars;
#[cfg(feature = "laravel")]
mod blade_unknown_components;
mod builtin_return_types;
mod call_hierarchy;
mod callable_invocation;
mod callable_strings;
mod class_alias;
mod classmap_scanner;
mod claude_code_diagnostics;
mod client_settings;
mod code_action_add_iterable_type;
mod code_action_add_override;
mod code_action_add_return_type_will_change;
mod code_action_add_throws;
#[cfg(feature = "laravel")]
mod code_action_blade;
mod code_action_change_visibility;
mod code_action_convert_switch_to_match;
mod code_action_convert_to_instance_variable;
mod code_action_convert_to_interpolation;
mod code_action_create_missing_route;
mod code_action_create_missing_view;
mod code_action_create_test;
mod code_action_data_provider;
mod code_action_explicit_nullable;
mod code_action_extract_function;
mod code_action_extract_interface;
mod code_action_extract_variable;
mod code_action_fix_return_type;
mod code_action_generate_constructor;
mod code_action_generate_getter_setter;
mod code_action_generate_property_hooks;
mod code_action_implement_methods;
mod code_action_import_alias;
mod code_action_import_class;
mod code_action_inline_method;
mod code_action_inline_variable;
#[cfg(feature = "laravel")]
mod code_action_insert_translation_key;
mod code_action_kind_filter;
mod code_action_parent_call;
mod code_action_promote_constructor_param;
mod code_action_pull_up_method;
mod code_action_remove_override;
mod code_action_remove_parameter;
mod code_action_remove_unreachable;
mod code_action_remove_unused_import;
mod code_action_remove_unused_member;
mod code_action_remove_unused_member_phpstan;
mod code_action_remove_unused_return_type;
mod code_action_replace_fqcn;
mod code_action_simplify_null;
mod code_action_sort_use_statements;
mod code_action_update_docblock;
mod code_lens;
mod completion_access_kind;
mod completion_anonymous_classes;
mod completion_array_access_generics;
mod completion_array_callable;
mod completion_array_shapes;
mod completion_assertion_variables;
mod completion_attributes;
mod completion_basic;
#[cfg(feature = "laravel")]
mod completion_blade;
mod completion_callable_invocation;
mod completion_callable_snippets;
mod completion_catch;
mod completion_class_declaration;
mod completion_class_name_context;
mod completion_class_names;
mod completion_class_root;
mod completion_closure_param_inference;
mod completion_comments;
mod completion_compound_narrowing;
mod completion_conditional_classes;
mod completion_cross_file;
mod completion_deprecated;
mod completion_dnf_return_type;
#[cfg(feature = "laravel")]
mod completion_eloquent_attributes;
#[cfg(feature = "laravel")]
mod completion_eloquent_model_attributes;
mod completion_enums;
mod completion_expected_type;
mod completion_expected_values;
mod completion_first_class_callable;
mod completion_foreach_collections;
mod completion_generators;
mod completion_generics;
mod completion_guard_clauses;
mod completion_in_array_narrowing;
mod completion_inheritance;
#[cfg(feature = "laravel")]
mod completion_laravel;
#[cfg(feature = "laravel")]
mod completion_laravel_aliases;
#[cfg(feature = "laravel")]
mod completion_laravel_auth;
#[cfg(feature = "laravel")]
mod completion_laravel_collection_properties;
#[cfg(feature = "laravel")]
mod completion_laravel_facade;
#[cfg(feature = "laravel")]
mod completion_laravel_higher_order_proxies;
#[cfg(feature = "laravel")]
mod completion_laravel_storage;
mod completion_magic_methods;
mod completion_match_expression;
mod completion_methods;
mod completion_mixins;
mod completion_multiline_chains;
mod completion_multiline_return;
mod completion_named_args;
mod completion_namespaced_functions;
mod completion_namespaces;
mod completion_non_composer_discovery;
mod completion_object_shapes;
mod completion_param_closure_this;
mod completion_parent;
mod completion_phpdoc;
mod completion_phpdoc_generation;
mod completion_properties;
mod completion_property_chains;
mod completion_spread_operator;
mod completion_strings;
mod completion_stub_functions;
mod completion_switch;
mod completion_template_bounds;
mod completion_ternary;
mod completion_throws;
mod completion_traits;
mod completion_type_aliases;
mod completion_type_guard_narrowing;
mod completion_type_hints;
mod completion_unset;
mod completion_variable_names;
mod completion_variables;
mod composer_autoload_edge_cases;
mod container_invocation;
mod crash_sandbox;
mod crlf_edits;
mod declaration;
#[cfg(feature = "laravel")]
mod definition_blade;
mod definition_builtin_stubs;
mod definition_classes;
mod definition_codeception;
mod definition_constants;
#[cfg(feature = "laravel")]
mod definition_laravel;
mod definition_members;
mod definition_object_shapes;
mod definition_offsets;
mod definition_phpunit_covers;
mod definition_phpunit_test_methods;
mod definition_resource_files;
mod definition_self_static;
mod definition_type_hints;
mod definition_unions;
mod definition_variables;
mod diag_forward_walk_build_phase;
mod diag_forward_walk_closures;
mod diag_forward_walk_complex_expr;
mod diag_timing;
mod diagnostics_argument_count;
mod diagnostics_assertion_variables;
#[cfg(feature = "laravel")]
mod diagnostics_blade;
#[cfg(feature = "laravel")]
mod diagnostics_blade_call_site;
#[cfg(feature = "laravel")]
mod diagnostics_blade_signature;
mod diagnostics_clone_with;
mod diagnostics_compound_narrowing;
mod diagnostics_data_providers;
mod diagnostics_dead_catches;
mod diagnostics_deprecated;
mod diagnostics_destructuring_offsets;
mod diagnostics_discarded_results;
mod diagnostics_docblock_native_mismatch;
mod diagnostics_dynamic_member_names;
#[cfg(feature = "laravel")]
mod diagnostics_eloquent_unknown_members;
mod diagnostics_enum_errors;
mod diagnostics_enum_from;
mod diagnostics_implementation_errors;
mod diagnostics_incompatible_method_tags;
mod diagnostics_incompatible_override;
mod diagnostics_invalid_class_kind;
mod diagnostics_match_type_errors;
mod diagnostics_member_visibility;
mod diagnostics_missing_return;
mod diagnostics_newer_builtins;
mod diagnostics_override_attribute;
mod diagnostics_parent_calls;
mod diagnostics_partial_union_members;
mod diagnostics_property_discriminant;
mod diagnostics_property_type_errors;
mod diagnostics_psr4_mismatch;
mod diagnostics_pull;
mod diagnostics_reachability;
mod diagnostics_readonly_writes;
mod diagnostics_return_type_errors;
mod diagnostics_string_conversions;
mod diagnostics_subtype_members;
mod diagnostics_syntax_errors;
mod diagnostics_trait_property_conflicts;
mod diagnostics_type_errors;
mod diagnostics_undefined_variables;
mod diagnostics_unhandled_exceptions;
mod diagnostics_unhandled_match;
mod diagnostics_uninitialized_property;
mod diagnostics_unknown_classes;
mod diagnostics_unknown_functions;
mod diagnostics_unknown_members;
mod diagnostics_unreachable_code;
mod diagnostics_unused_parameters;
mod diagnostics_unused_private_member;
mod diagnostics_unused_variables;
mod diagnostics_void_results;
mod docblock_types;
#[cfg(feature = "doctrine")]
mod doctrine_dql;
#[cfg(feature = "doctrine")]
mod doctrine_entity_fields;
#[cfg(feature = "doctrine")]
mod doctrine_queries;
#[cfg(feature = "doctrine")]
mod doctrine_repositories;
mod document_highlight;
mod document_links;
mod document_symbols;
#[cfg(feature = "laravel")]
mod document_symbols_blade;
#[cfg(feature = "drupal")]
mod drupal_callbacks;
#[cfg(feature = "drupal")]
mod drupal_config;
#[cfg(feature = "drupal")]
mod drupal_config_keys;
#[cfg(feature = "drupal")]
mod drupal_directories;
#[cfg(feature = "drupal")]
mod drupal_entities;
#[cfg(feature = "drupal")]
mod drupal_events;
#[cfg(feature = "drupal")]
mod drupal_fields;
#[cfg(feature = "drupal")]
mod drupal_hooks;
#[cfg(feature = "drupal")]
mod drupal_libraries;
#[cfg(feature = "drupal")]
mod drupal_mixed_workspace;
#[cfg(feature = "drupal")]
mod drupal_permissions;
#[cfg(feature = "drupal")]
mod drupal_plugins;
#[cfg(feature = "drupal")]
mod drupal_render_elements;
#[cfg(feature = "drupal")]
mod drupal_return_types;
#[cfg(feature = "drupal")]
mod drupal_routes;
#[cfg(feature = "drupal")]
mod drupal_services;
#[cfg(feature = "drupal")]
mod drupal_theme_hooks;
mod duplicate_class_declarations;
mod duplicate_function_declarations;
mod expression_evaluation_order;
mod file_paths;
mod fix_cli;
#[cfg(feature = "laravel")]
mod folding_blade;
mod folding_ranges;
#[cfg(feature = "laravel")]
mod formatting_blade;
mod formatting_range;
#[cfg(feature = "twig")]
mod formatting_twig;
mod framework_resources;
mod global_constant_objects;
mod global_tags;
mod hover;
mod implementation;
mod include_variables;
mod indexing_include;
mod indexing_phar;
mod indexing_workspace_folders;
#[cfg(feature = "inertia")]
mod inertia;
mod inlay_hints;
#[cfg(feature = "laravel")]
mod laravel_app_facade_container;
#[cfg(feature = "laravel")]
mod laravel_assets;
#[cfg(feature = "laravel")]
mod laravel_binding_precedence;
#[cfg(feature = "laravel")]
mod laravel_commands;
#[cfg(feature = "laravel")]
mod laravel_config_keys;
#[cfg(feature = "laravel")]
mod laravel_config_values;
#[cfg(feature = "laravel")]
mod laravel_connection_names;
#[cfg(feature = "laravel")]
mod laravel_container_bindings;
#[cfg(feature = "laravel")]
mod laravel_contract_concrete;
#[cfg(feature = "laravel")]
mod laravel_custom_builder;
#[cfg(feature = "laravel")]
mod laravel_date_factory;
#[cfg(feature = "laravel")]
mod laravel_eloquent_magic;
#[cfg(feature = "laravel")]
mod laravel_env_keys;
#[cfg(feature = "laravel")]
mod laravel_facade_resolution;
#[cfg(feature = "laravel")]
mod laravel_gates;
#[cfg(feature = "laravel")]
mod laravel_macro_facade;
#[cfg(feature = "laravel")]
mod laravel_macros;
#[cfg(feature = "laravel")]
mod laravel_mass_assignment;
#[cfg(feature = "laravel")]
mod laravel_middleware;
#[cfg(feature = "laravel")]
mod laravel_migration_columns;
#[cfg(feature = "laravel")]
mod laravel_modules;
#[cfg(feature = "laravel")]
mod laravel_morph_columns;
#[cfg(feature = "laravel")]
mod laravel_morph_map;
#[cfg(feature = "laravel")]
mod laravel_named_resources;
#[cfg(feature = "laravel")]
mod laravel_path_helpers;
#[cfg(feature = "laravel")]
mod laravel_provider_refresh;
#[cfg(feature = "laravel")]
mod laravel_queue_names;
#[cfg(feature = "laravel")]
mod laravel_rate_limiters;
#[cfg(feature = "laravel")]
mod laravel_references;
#[cfg(feature = "laravel")]
mod laravel_related_files;
#[cfg(feature = "laravel")]
mod laravel_request_input;
#[cfg(feature = "laravel")]
mod laravel_request_keys;
#[cfg(feature = "laravel")]
mod laravel_resource_registrations;
#[cfg(feature = "laravel")]
mod laravel_route_controller;
#[cfg(feature = "laravel")]
mod laravel_route_discovery;
#[cfg(feature = "laravel")]
mod laravel_route_folio;
#[cfg(feature = "laravel")]
mod laravel_route_macros;
#[cfg(feature = "laravel")]
mod laravel_route_names;
#[cfg(feature = "laravel")]
mod laravel_route_ownership;
#[cfg(feature = "laravel")]
mod laravel_route_params;
#[cfg(feature = "laravel")]
mod laravel_schema_macro_startup;
#[cfg(feature = "laravel")]
mod laravel_storage_disk_names;
#[cfg(feature = "laravel")]
mod laravel_string_key_call_sites;
#[cfg(feature = "laravel")]
mod laravel_string_key_non_laravel_gate;
#[cfg(feature = "laravel")]
mod laravel_subproject;
#[cfg(feature = "laravel")]
mod laravel_trans_loader;
#[cfg(feature = "laravel")]
mod laravel_trans_types;
#[cfg(feature = "laravel")]
mod laravel_translation_depth;
#[cfg(feature = "laravel")]
mod laravel_translation_keys;
#[cfg(feature = "laravel")]
mod laravel_unique_ids;
#[cfg(feature = "laravel")]
mod laravel_validated_shape;
#[cfg(feature = "laravel")]
mod laravel_validation_strings;
#[cfg(feature = "laravel")]
mod laravel_view_names;
#[cfg(feature = "laravel")]
mod livewire_components;
mod lsp_concurrency;
mod lsp_progress_tokens;
mod lsp_refresh_resilience;
mod lsp_registration_resilience;
mod lsp_wire_smoke;
#[cfg(feature = "magento")]
mod magento_acl_resources;
#[cfg(feature = "magento")]
mod magento_config_paths;
#[cfg(feature = "magento")]
mod magento_core_docblocks;
#[cfg(feature = "magento")]
mod magento_data_fixtures;
#[cfg(feature = "magento")]
mod magento_data_objects;
#[cfg(feature = "magento")]
mod magento_db_tables;
#[cfg(feature = "magento")]
mod magento_declaration_names;
#[cfg(feature = "magento")]
mod magento_di;
#[cfg(feature = "magento")]
mod magento_di_argument_actions;
#[cfg(feature = "magento")]
mod magento_di_constants;
#[cfg(feature = "magento")]
mod magento_events;
#[cfg(feature = "magento")]
mod magento_extension_attributes;
#[cfg(feature = "magento")]
mod magento_generated_classes;
#[cfg(feature = "magento")]
mod magento_hook_actions;
#[cfg(feature = "magento")]
mod magento_layout_methods;
#[cfg(feature = "magento")]
mod magento_layout_names;
#[cfg(feature = "magento")]
mod magento_layout_overrides;
#[cfg(feature = "magento")]
mod magento_menu_items;
#[cfg(feature = "magento")]
mod magento_module_declarations;
#[cfg(feature = "magento")]
mod magento_module_names;
#[cfg(feature = "magento")]
mod magento_plugins;
#[cfg(feature = "magento")]
mod magento_preference_actions;
#[cfg(feature = "magento")]
mod magento_preferred_members;
#[cfg(feature = "magento")]
mod magento_return_types;
#[cfg(feature = "magento")]
mod magento_routes;
#[cfg(feature = "magento")]
mod magento_runtime_checks;
#[cfg(feature = "magento")]
mod magento_template_names;
#[cfg(feature = "magento")]
mod magento_template_overrides;
#[cfg(feature = "magento")]
mod magento_templates;
#[cfg(feature = "magento")]
mod magento_ui_components;
#[cfg(feature = "magento")]
mod magento_view_files;
#[cfg(feature = "magento")]
mod magento_view_model_actions;
#[cfg(feature = "magento")]
mod magento_virtual_types;
#[cfg(feature = "magento")]
mod magento_webapi_actions;
#[cfg(feature = "magento")]
mod magento_webapi_docblocks;
#[cfg(feature = "magento")]
mod magento_xml_names;
mod magic_call_arguments;
mod mock_method_names;
mod mockery_mocks;
mod move_cli;
mod narrowing_body_guards;
mod narrowing_branch_values;
mod narrowing_condition_proofs;
mod narrowing_enum_cases;
mod narrowing_flow_tracking;
mod narrowing_nested_short_circuit;
mod narrowing_same_short_name;
mod narrowing_unseen_writes;
#[cfg(any(feature = "drupal", feature = "magento"))]
mod navigation_helpers;
mod override_stubs;
mod param_out;
mod parser;
mod pest_test_case;
mod php_version;
mod position_encoding_robustness;
mod preg_match_shapes;
mod private_members_on_subclass;
mod prophecy;
mod references;
#[cfg(feature = "laravel")]
mod references_laravel_macros;
#[cfg(feature = "laravel")]
mod references_laravel_trans;
mod reflection_property_types;
mod rename_class;
mod rename_class_moves;
mod rename_conflicts;
mod rename_file_operations;
mod rename_import_alias;
mod rename_member;
mod rename_namespace;
mod rename_symbols;
mod rename_variable;
mod reparse_symbol_eviction;
mod return_type_resolution;
mod self_out;
mod semantic_tokens;
mod server_lifecycle;
mod signature_change_detection;
mod signature_from_call_site;
mod signature_help;
mod smoke;
mod stub_path_overlays;
mod stub_paths;
mod symbol_reference;
#[cfg(feature = "symfony")]
mod symfony_constraint_options;
#[cfg(feature = "symfony")]
mod symfony_container;
#[cfg(feature = "symfony")]
mod symfony_container_types;
#[cfg(feature = "symfony")]
mod symfony_events;
#[cfg(feature = "symfony")]
mod symfony_form_options;
#[cfg(feature = "symfony")]
mod symfony_forms;
#[cfg(feature = "symfony")]
mod symfony_routes;
#[cfg(feature = "symfony")]
mod symfony_serializer_groups;
#[cfg(feature = "symfony")]
mod symfony_service_calls;
#[cfg(feature = "symfony")]
mod symfony_sylius;
#[cfg(feature = "symfony")]
mod symfony_templates;
#[cfg(feature = "symfony")]
mod symfony_translations;
#[cfg(feature = "tempest")]
mod tempest;
#[cfg(feature = "tempest")]
mod tempest_builtin_documentation;
#[cfg(feature = "tempest")]
mod tempest_component_attributes;
#[cfg(feature = "tempest")]
mod tempest_context;
#[cfg(feature = "tempest")]
mod tempest_context_edges;
#[cfg(feature = "tempest")]
mod tempest_discovery;
#[cfg(feature = "tempest")]
mod tempest_dynamic_components;
#[cfg(feature = "tempest")]
mod tempest_model_properties;
#[cfg(feature = "tempest")]
mod tempest_paths;
#[cfg(feature = "tempest")]
mod tempest_routes;
#[cfg(feature = "tempest")]
mod tempest_view_parameters;
mod trait_self_generics;
#[cfg(feature = "twig")]
mod twig_blocks;
#[cfg(feature = "twig")]
mod twig_callables;
#[cfg(feature = "twig")]
mod twig_templates;
#[cfg(feature = "twig")]
mod twig_variable_types;
#[cfg(feature = "twig")]
mod twig_variables;
mod type_definition;
mod type_hierarchy;
mod watched_files;
#[cfg(feature = "wordpress")]
mod wordpress_hooks;
#[cfg(feature = "wordpress")]
mod wordpress_templates;
mod workspace_diagnostics;
mod workspace_symbols;
#[cfg(feature = "yii")]
mod yii_active_record;
#[cfg(feature = "yii")]
mod yii_aliases;
#[cfg(feature = "yii")]
mod yii_array_paths;
#[cfg(feature = "yii")]
mod yii_assets;
#[cfg(feature = "yii")]
mod yii_config_plugin;
#[cfg(feature = "yii")]
mod yii_css_classes;
#[cfg(feature = "yii")]
mod yii_definitions;
#[cfg(feature = "yii")]
mod yii_events;
#[cfg(feature = "yii")]
mod yii_forms;
#[cfg(feature = "yii")]
mod yii_params;
#[cfg(feature = "yii")]
mod yii_queries;
#[cfg(feature = "yii")]
mod yii_routes;
#[cfg(feature = "yii")]
mod yii_translations;
#[cfg(feature = "yii")]
mod yii_view_parameters;
#[cfg(feature = "yii")]
mod yii_views;
