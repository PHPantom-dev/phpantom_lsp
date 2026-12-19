//! The seam of a build without the `symfony` feature: the items and
//! `Backend` methods Symfony support exports, with the same signatures,
//! finding nothing.
//!
//! No project is a Symfony one, so the extraction walk records nothing for
//! Symfony, no span of a Symfony kind is ever emitted, and the lookups are
//! never asked about one.

use std::borrow::Cow;

use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::Atom;
use crate::class_lookup::ResolvedClassLoader;
use crate::completion::source::code_context::CodeContext;
use crate::completion::string_keys::ArgumentSlot;
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::names::OwnedResolvedNames;
use crate::php_type::PhpType;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::{ReceiverClass, StringKeyKind, SymbolMap, SymbolSpan};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::types::{ClassInfo, FileContext, ResolvedType};

/// What a file's symbol map records for Symfony: nothing.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileFacts {}

impl FileFacts {
    pub(crate) fn declares_names(&self, _enabled: &impl Fn(StringKeyKind) -> bool) -> bool {
        false
    }

    pub(crate) fn keys_events_by_constant(&self) -> bool {
        false
    }

    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        0
    }
}

/// What the walk keeps for Symfony while it reads a file: nothing.
#[derive(Default)]
pub(crate) struct ExtractionState;

impl ExtractionState {
    pub(crate) fn finish(self) -> FileFacts {
        FileFacts {}
    }
}

/// What a container lookup returns: never made.
#[expect(dead_code, reason = "no container lookup is made without Symfony")]
pub(crate) enum ContainerLookup {
    Classes(Vec<std::sync::Arc<ClassInfo>>),
    Type(PhpType),
    Service(PhpType),
}

/// The routes the project has: none, and no name can be judged.
pub(crate) struct RouteWorld;

impl RouteWorld {
    pub(crate) fn can_judge(&self, _key: &str) -> bool {
        false
    }
}

/// What a container configuration file declares: never read.
pub(crate) struct ConfigDeclarations {
    pub(crate) spans: Vec<SymbolSpan>,
    pub(crate) facts: FileFacts,
    pub(crate) declares_twig_loader: bool,
}

/// A class constant subscribers key their maps by: never found.
pub(crate) struct EventConstant {
    pub name: Atom,
    pub declaration: Location,
    pub event: String,
    pub use_site: (String, u32),
}

/// The class constants that hold one event name: none.
#[derive(Default)]
pub(crate) struct EventConstants {
    pub constants: Vec<EventConstant>,
    pub keys: Vec<Location>,
}

/// A Messenger handler: never registered.
pub(crate) struct MessengerHandlerSite {
    pub handler: Atom,
    pub method: Atom,
}

/// Reads no event names.
pub(crate) struct EventConstantReader;

impl EventConstantReader {
    pub(crate) fn visit(
        &mut self,
        _uri: &str,
        _map: &SymbolMap,
        _visit: &mut impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
    }
}

pub(crate) fn is_xliff_uri(_uri: &str) -> bool {
    false
}

pub(crate) fn is_translation_setup_uri(_uri: &str) -> bool {
    false
}

pub(crate) fn is_validation_mapping_uri(_uri: &str) -> bool {
    false
}

pub(crate) fn split_translation_key(key: &str) -> (&str, &str) {
    ("", key)
}

pub(crate) fn catalogue_spans(_uri: &str, _content: &str) -> Vec<SymbolSpan> {
    Vec::new()
}

pub(crate) fn container_config_declarations(
    _config: &str,
    _content: &str,
) -> Option<ConfigDeclarations> {
    None
}

pub(crate) fn extend_resource_spans(
    _uri: &str,
    _config: &str,
    _content: &str,
    _spans: &mut Vec<SymbolSpan>,
) {
}

pub(crate) fn note_foreign_router_resource(
    _uri: &str,
    _program: &Program<'_>,
    _content: &str,
    _resolved: &OwnedResolvedNames,
    _facts: &mut FileFacts,
) {
}

pub(crate) fn building_container_index() -> bool {
    false
}

#[cfg(feature = "twig")]
pub(crate) fn twig_route_spans(_content: &str, _kind: StringKeyKind) -> Vec<SymbolSpan> {
    Vec::new()
}

#[cfg(feature = "twig")]
pub(crate) fn twig_translation_spans(_content: &str) -> Vec<SymbolSpan> {
    Vec::new()
}

#[cfg(feature = "twig")]
pub(crate) fn twig_route_name_start(_content: &str, _cursor: usize) -> Option<usize> {
    None
}

#[cfg(feature = "twig")]
pub(crate) fn drupal_twig_route_name_start(_content: &str, _cursor: usize) -> Option<usize> {
    None
}

#[cfg(feature = "twig")]
pub(crate) fn twig_translation_completion(
    _content: &str,
    _cursor: usize,
) -> Option<(usize, String)> {
    None
}

pub(crate) fn attribute_argument_key(
    _attribute: &str,
    _slot: ArgumentSlot<'_>,
    _literal: &str,
    _literal_start: usize,
    _is_symfony: bool,
) -> Option<Option<(StringKeyKind, usize)>> {
    None
}

pub(crate) fn instantiation_argument_key(_class: &str, _index: usize) -> Option<StringKeyKind> {
    None
}

pub(crate) fn function_argument_key(_function: &str, _index: usize) -> Option<StringKeyKind> {
    None
}

pub(crate) fn try_resolve_container_lookup_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_handle_trait_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn record_symfony_call_sites(
    _object: &Expression<'_>,
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) -> bool {
    false
}

pub(crate) fn emit_symfony_class_spans(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_symfony_attribute_spans(
    _class_name: &str,
    _argument_list: &PartialArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_symfony_function_call_span(
    _name_offset: u32,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_symfony_instantiation_spans(
    _class: &Expression<'_>,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn note_route_configurator_assignment(
    _assign: &Assignment<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn note_routing_configurator_parameter(
    _param: &FunctionLikeParameter<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_symfony_declared_value(
    _receiver: ReceiverClass,
    _member_name: &str,
    _start: u32,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn symfony_route_name_prefix(
    _receiver: &Expression<'_>,
    _ctx: &ExtractionCtx<'_>,
) -> Option<String> {
    None
}

pub(crate) fn record_symfony_unreadable_routes(_name_prefix: String, _ctx: &mut ExtractionCtx<'_>) {
}

pub(crate) fn uses_symfony_configurators(_namespace: &str, _ctx: &mut ExtractionCtx<'_>) -> bool {
    false
}

impl Backend {
    pub(crate) fn is_symfony_project(&self) -> bool {
        false
    }

    pub(crate) fn set_is_symfony(&self, _is_symfony: bool) {}

    pub(crate) fn symfony_config_uri<'a>(&self, uri: &'a str) -> Cow<'a, str> {
        Cow::Borrowed(uri)
    }

    pub(crate) fn symfony_config_unread(&self) -> bool {
        false
    }

    pub(crate) fn refresh_symfony_kernel_config(&self) {}

    pub(crate) fn is_symfony_kernel_source(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn forget_symfony_bundle_declarations(&self) {}

    pub(crate) fn forget_symfony_judged_translation_domains(&self) {}

    pub(crate) fn forget_vendor_form_classes(&self) {}

    pub(crate) fn forget_symfony_event_constant_names(&self) {}

    pub(crate) fn invalidate_container_index(&self, _typed_only: bool) {}

    pub(crate) fn prepare_container_index(&self) {}

    pub(crate) fn note_container_declarations(&self, _uri: &str, _map: Option<&SymbolMap>) {}

    pub(crate) fn container_lookup(
        &self,
        _owner: &ClassInfo,
        _method_name: &str,
        _key: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<ContainerLookup> {
        None
    }

    pub(crate) fn visit_sylius_resource_declarations(
        &self,
        _kind: StringKeyKind,
        _visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
    }

    pub(crate) fn symfony_service_classes(&self, _id: &str) -> Vec<Atom> {
        Vec::new()
    }

    pub(crate) fn service_resource_classes(
        &self,
        _uri: &str,
        _namespace: &str,
        _directory: &str,
        _excludes: &[Atom],
    ) -> Vec<Atom> {
        Vec::new()
    }

    pub(crate) fn visit_bundle_declarations(
        &self,
        _kind: StringKeyKind,
        _visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
    }

    pub(crate) fn visit_symfony_route_declarations(
        &self,
        _visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
    }

    pub(crate) fn symfony_routes(&self) -> (Vec<String>, RouteWorld) {
        (Vec::new(), RouteWorld)
    }

    pub(crate) fn symfony_event_constant_reader(&self) -> EventConstantReader {
        EventConstantReader
    }

    pub(crate) fn symfony_event_listener_count(&self, _name: &str) -> usize {
        0
    }

    pub(crate) fn names_event_constant(&self, _constant: &str) -> bool {
        false
    }

    pub(crate) fn symfony_event_constant_at(
        &self,
        _declaration: &Location,
        _constant: &str,
    ) -> Option<EventConstant> {
        None
    }

    pub(crate) fn symfony_event_constants_named(&self, _name: &str) -> EventConstants {
        EventConstants::default()
    }

    pub(crate) fn symfony_translation_domains(&self) -> Vec<String> {
        Vec::new()
    }

    #[cfg(feature = "twig")]
    pub(crate) fn symfony_translation_messages(&self, _domain: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn symfony_translation_messages_at(
        &self,
        _uri: &str,
        _content: &str,
        _literal_start: usize,
    ) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn symfony_domain_locations(&self, _domain: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn symfony_judged_translation_domains(&self) -> std::sync::Arc<[String]> {
        std::sync::Arc::default()
    }

    pub(crate) fn symfony_handled_messages(&self, _uri: &str, _handler: Atom) -> Vec<(Atom, Atom)> {
        Vec::new()
    }

    pub(crate) fn symfony_message_handlers(
        &self,
        _message: &ClassInfo,
    ) -> Vec<MessengerHandlerSite> {
        Vec::new()
    }

    pub(crate) fn form_option_definition(
        &self,
        _uri: &str,
        _content: &str,
        _offset: u32,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn symfony_php_string_completion(
        &self,
        _uri: &str,
        _content: &str,
        _literal_start: usize,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_symfony_form_option_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn symfony_resource_completion(
        &self,
        _uri: &str,
        _content: &str,
        _cursor: usize,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn collect_form_option_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_constraint_option_diagnostics(
        &self,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }
}
