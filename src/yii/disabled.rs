//! The seam of a build without the `yii` feature: the items and `Backend`
//! methods Yii support exports, with the same signatures, finding nothing.
//!
//! No project is a Yii application, so the extraction walk records nothing
//! for Yii, no span of a Yii kind is ever emitted, and the lookups are
//! never asked about one.

#![allow(unused_imports)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mago_syntax::cst::sequence::TokenSeparatedSequence;
use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::Atom;
use crate::class_lookup::ResolvedClassLoader;
use crate::completion::source::code_context::CodeContext;
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::diagnostics::unknown_members::UnknownMemberPass;
use crate::diagnostics::unknown_members::access::MemberAccessSite;
use crate::parser::DocblockCtx;
use crate::php_type::PhpType;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::type_engine::resolver::ResolutionCtx;
use crate::types::*;

/// What a file's symbol map records for Yii: nothing.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileFacts;

impl FileFacts {
    pub(crate) fn writes_definitions(&self) -> bool {
        false
    }

    pub(crate) fn sets_unread_view_parameters(&self) -> bool {
        false
    }

    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        0
    }
}

/// What the extraction walk keeps for Yii: nothing.
pub(crate) struct ExtractionState<'a>(std::marker::PhantomData<&'a Path>);

impl<'a> ExtractionState<'a> {
    pub(crate) fn new(_dir: Option<&'a Path>) -> Self {
        ExtractionState(std::marker::PhantomData)
    }

    pub(crate) fn finish(self) -> FileFacts {
        FileFacts
    }
}

/// The scope the walk was in outside a class-like: nothing to restore.
pub(crate) struct ClassScope;

/// What the hover of a message ID shows.
pub(crate) struct MessageDetail {
    pub(crate) category: String,
    pub(crate) text: Option<(String, String)>,
    pub(crate) locales: Vec<String>,
}

pub(crate) fn emit_yii_active_record_spans(
    _object: &Expression<'_>,
    _method: &str,
    _arguments: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_yii_asset_bundle_spans(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_yii_definition_spans(
    _elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    _start: u32,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_yii_form_property_spans(
    _method: &str,
    _arguments: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_yii_route_argument_spans(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn mark_yii_param_reads_optional(_from: usize, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn note_yii_query_assignment<'a>(
    _assign: &'a Assignment<'a>,
    _ctx: &mut ExtractionCtx<'a>,
    _scope_start: u32,
) {
}

pub(crate) fn record_yii_alias(_literal: &LiteralString<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_yii_css_class_sites(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_yii_param_read(_access: &ArrayAccess<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_yii_query_chain<'a>(
    _chain: &'a Expression<'a>,
    _ctx: &mut ExtractionCtx<'a>,
    _scope_start: u32,
) {
}

pub(crate) fn record_yii_route_chain(_chain: &Expression<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_yii_translator_sites(
    _object: &Expression<'_>,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_yii_url_argument_sites(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_yii_view_sites(
    _object: &Expression<'_>,
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn enter_class_like<'m>(
    _class: Option<&Class<'_>>,
    _span: mago_span::Span,
    _members: impl Iterator<Item = &'m ClassLikeMember<'m>>,
    _ctx: &mut ExtractionCtx<'_>,
) -> ClassScope {
    ClassScope
}

pub(crate) fn leave_class_like(_scope: ClassScope, _ctx: &mut ExtractionCtx<'_>) {}

impl Backend {
    pub(crate) fn collect_yii_view_parameter_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_yii_relation_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_yii_query_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_yii_definition_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_yii_definition_key_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_yii_config_plugin_diagnostics(
        &self,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_yii_event_listener_diagnostics(
        &self,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn find_yii_view_references(
        &self,
        _key: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn forget_yii_messages(&self) {}

    pub(crate) fn forget_yii_package_definitions(&self) {}

    pub(crate) fn forget_yii_package_groups(&self) {}

    pub(crate) fn forget_yii_package_listeners(&self) {}

    pub(crate) fn forget_yii_params(&self) {}

    pub(crate) fn forget_yii_schema(&self) {}

    pub(crate) fn is_yii_config_plugin_file(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn is_yii_config_plugin_uri(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn is_yii_project(&self) -> bool {
        false
    }

    pub(crate) fn note_yii_config_change(&self, _uri: &str) {}

    pub(crate) fn resolve_yii_asset_definitions(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn resolve_yii_config_plugin_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Vec<Location>> {
        None
    }

    pub(crate) fn resolve_yii_view_definitions(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn set_is_yii(&self, _is_yii: bool) {}

    pub(crate) fn try_yii_active_record_completion(
        &self,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_alias_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_array_path_completion(
        &self,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_asset_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_config_plugin_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_css_class_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_definition_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_form_property_completion(
        &self,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_param_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_query_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_route_param_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_view_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_yii_view_parameter_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn yii_alias_definitions(&self, _name: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_alias_detail(&self, _name: &str) -> Option<String> {
        None
    }

    pub(crate) fn yii_alias_folds(&self, _uri: &str, _content: &str) -> Vec<FoldingRange> {
        Vec::new()
    }

    pub(crate) fn yii_alias_links(
        &self,
        _uri: &str,
        _content: &str,
    ) -> Vec<(usize, usize, PathBuf)> {
        Vec::new()
    }

    pub(crate) fn yii_array_path_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn yii_asset_display(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn yii_asset_file(&self, _key: &str) -> Option<PathBuf> {
        None
    }

    pub(crate) fn yii_asset_file_exists(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn yii_column_detail(
        &self,
        _record: &ClassInfo,
        _name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<String> {
        None
    }

    pub(crate) fn yii_column_location(
        &self,
        _record: &ClassInfo,
        _name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<tower_lsp_server::gen_lsp_types::Location> {
        None
    }

    pub(crate) fn yii_defined_class(&self, _fqn: &str) -> Option<Arc<ClassInfo>> {
        None
    }

    pub(crate) fn yii_definition_argument_detail(
        &self,
        _class: &str,
        _method: &str,
        _name: &str,
    ) -> String {
        String::new()
    }

    pub(crate) fn yii_definition_argument_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_definition_locations(&self, _fqn: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_definition_parameters(
        &self,
        _fqn: &str,
        _method: &str,
    ) -> Option<Vec<String>> {
        None
    }

    pub(crate) fn yii_event_listener_locations(&self, _fqn: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_handler_arguments(&self, _handler: &str) -> Option<Vec<String>> {
        None
    }

    pub(crate) fn yii_handler_paths(&self, _handler: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn yii_listener_method_offsets(&self, _uri: &str, _content: &str) -> Vec<u32> {
        Vec::new()
    }

    pub(crate) fn yii_message_definitions(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_message_detail(&self, _key: &str) -> MessageDetail {
        MessageDetail {
            category: String::new(),
            text: None,
            locales: Vec::new(),
        }
    }

    pub(crate) fn yii_message_ids(&self, _category: Option<&str>) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn yii_message_key_spellings(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn yii_param_definitions(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_param_detail(&self, _key: &str) -> Option<String> {
        None
    }

    pub(crate) fn yii_params_type(&self, _uri: &str) -> Option<PhpType> {
        None
    }

    pub(crate) fn yii_query_definition(
        &self,
        _uri: &str,
        _content: &str,
        _offset: u32,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn yii_query_hover(
        &self,
        _uri: &str,
        _content: &str,
        _offset: u32,
    ) -> Option<Hover> {
        None
    }

    pub(crate) fn yii_receives_params(&self, _path: &Path) -> bool {
        false
    }

    pub(crate) fn yii_relation_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn yii_route_argument_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_route_paths(&self, _name: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn yii_url_argument_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_view_dir_exists(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn yii_view_display(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn yii_view_exists(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn yii_view_file(&self, _key: &str) -> Option<PathBuf> {
        None
    }

    pub(crate) fn yii_view_parameter_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_view_parameter_type(&self, _key: &str) -> Option<PhpType> {
        None
    }

    pub(crate) fn yii_view_renders_of(&self, _path: &Path) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn yii_alias_declarations(
        &self,
    ) -> Vec<(
        String,
        std::path::PathBuf,
        tower_lsp_server::gen_lsp_types::Range,
    )> {
        Vec::new()
    }

    pub(crate) fn yii_param_declared(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn yii_message_declared(&self, _category: Option<&str>, _id: &str) -> Option<bool> {
        None
    }

    pub(crate) fn yii_message_category(&self, _category: Option<&str>) -> String {
        String::new()
    }
}

pub(crate) mod forms {
    use super::*;
    pub(crate) fn form_model_classes(
        _classes: Vec<Arc<ClassInfo>>,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<Arc<ClassInfo>> {
        Vec::new()
    }

    pub(crate) fn form_model_class_names(
        _fqns: Vec<String>,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<String> {
        Vec::new()
    }
}

pub(crate) mod active_record {
    use super::*;
    pub(crate) fn is_record(_class: &ClassInfo, _class_loader: &ResolvedClassLoader<'_>) -> bool {
        false
    }

    pub(crate) fn declared_relations(
        _method: &Method<'_>,
        _doc_ctx: Option<&DocblockCtx<'_>>,
    ) -> Option<Box<[RecordRelation]>> {
        None
    }

    pub(crate) fn declared_table(_method: &Method<'_>) -> Option<Atom> {
        None
    }

    pub(crate) fn relation_getter_return_type(
        declared: Option<PhpType>,
        _method: &Method<'_>,
        _doc_ctx: Option<&DocblockCtx<'_>>,
    ) -> Option<PhpType> {
        declared
    }
}

pub(crate) mod array_helper {
    use super::*;

    /// An `ArrayHelper` method that reads a key path. None is recognised.
    pub(crate) enum PathMethod {}
    pub(crate) fn call_return_type(
        _method: &PathMethod,
        _args: &[&str],
        _arg_type: &dyn Fn(&str) -> Option<PhpType>,
        _ctx: &ResolutionCtx<'_>,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn path_method(_class: &str, _method: &str) -> Option<&'static PathMethod> {
        None
    }
}

pub(crate) mod translations {
    use super::*;

    pub(crate) fn split_message_key(key: &str) -> (Option<&str>, &str) {
        (None, key)
    }
}

pub(crate) mod definitions {
    use super::*;

    pub(crate) fn split_definition_argument_key(key: &str) -> (&str, &str, &str) {
        (key, "", "")
    }
}

pub(crate) mod routes {
    use super::*;
    pub(crate) fn handler_key(_class: &str, _method: &str) -> String {
        String::new()
    }

    pub(crate) fn is_route_argument_attribute(_class_name: &str) -> bool {
        false
    }

    pub(crate) fn split_route_argument_key(key: &str) -> (&str, &str) {
        (key, "")
    }

    pub(crate) fn split_url_argument_key(key: &str) -> (&str, &str) {
        (key, "")
    }
}

pub(crate) mod params {
    use super::*;
    pub(crate) fn param_key_display(_key: &str) -> String {
        String::new()
    }
}

pub(crate) mod view_parameters {
    use super::*;

    pub(crate) fn split_parameter_key(key: &str) -> (&str, &str) {
        (key, "")
    }
}

impl UnknownMemberPass<'_> {
    pub(crate) fn report_unknown_yii_attribute(
        &self,
        _access: &MemberAccessSite,
        _classes: &[Arc<ClassInfo>],
        _out: &mut Vec<Diagnostic>,
    ) {
    }
}
