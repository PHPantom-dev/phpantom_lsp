//! Laravel's string-keyed names: config keys, route and view names,
//! container bindings, gate abilities, morph aliases, Artisan commands and
//! macros, each written as a string literal the symbol map makes navigable.
//!
//! Each file covers one family.  `spans` holds the primitive they all emit
//! through, and `receivers` the receiver spellings that gate them.

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::atom::bytes_to_str;
use crate::symbol_map::extraction::string_spans::*;
use crate::symbol_map::extraction::{ExtractionCtx, expr_to_subject_text, is_identifier};
use crate::symbol_map::{
    DocblockMemberRef, ReceiverClass, SubjectText, SymbolKind, SymbolSpan, TypedReceiverSite,
};
use crate::util::strip_fqn_prefix;

mod attributes;
mod commands;
mod config;
mod config_resources;
mod connections;
mod container;
mod facade_calls;
mod gates;
mod hooks;
mod macros;
mod method_calls;
mod morph;
mod receivers;
mod route_actions;
mod routes;
mod views;

pub(crate) use attributes::*;
pub(crate) use commands::*;
pub(crate) use config::*;
pub(crate) use config_resources::*;
pub(crate) use connections::record_connection_property;
pub(crate) use container::*;
pub(crate) use facade_calls::*;
pub(crate) use gates::*;
pub(crate) use hooks::*;
pub(crate) use macros::*;
pub(crate) use method_calls::*;
pub(crate) use morph::*;
pub(crate) use receivers::*;
pub(crate) use route_actions::{emit_route_actions, route_action_at};
pub(crate) use routes::*;
pub(crate) use views::*;

pub(crate) use config::{config_keys_written_by, is_config_repository_method};
pub(crate) use connections::{connection_assignment_receiver, laravel_selection_method};
pub(crate) use container::{container_entry_key, is_laravel_container_expr};
pub(crate) use facade_calls::{
    argument_takes_name_keys, argument_takes_name_list, facade_static_call_arg_kind,
    facade_static_call_array_key_kind, helper_function_accepts_name_list,
    helper_function_first_arg_kind, is_url_asset_method,
};
pub(crate) use gates::is_gate_check_method;
pub(crate) use method_calls::{
    MethodReceiver, instance_method_arg_kind, is_can_method, is_middleware_method,
};
pub(crate) use morph::{MORPH_TYPES_ARG, is_morph_types_query_method};
pub(crate) use receivers::{chain_roots_at_facade, matches_laravel_class, matches_laravel_facade};
pub(crate) use routes::{
    ROUTE_HTTP_METHODS, is_request_route_pattern_method, is_route_facade_pattern_method,
    is_route_name_method,
};
pub(crate) use views::{is_render_each_method, view_factory_names_view_at};
