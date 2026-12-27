//! The seam of a build without the `magento` feature: the items and
//! `Backend` methods Magento support exports, with the same signatures,
//! finding nothing.
//!
//! No project is a Magento project, so no component is registered, the
//! extraction walk records nothing for Magento, no span of a Magento kind
//! is ever emitted, and the lookups are never asked about one.

#![allow(unused_imports)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::ResolvedClassLoader;
use crate::code_lens::MethodLens;
use crate::completion::source::code_context::CodeContext;
use crate::composer::ComposerPackage;
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::diagnostics::unknown_members::UnknownMemberPass;
use crate::php_type::PhpType;
use crate::resolution::ClassLoadHooks;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::{StringKeyKind, SymbolMap, SymbolSpan};
use crate::text_position::LineIndex;
use crate::type_engine::resolver::{ResolutionCtx, VarResolutionCtx};
use crate::type_engine::subject_expr::SubjectExpr;
use crate::types::*;

impl UnknownMemberPass<'_> {
    pub(crate) fn magento_rejects_call(
        &self,
        _name: &str,
        _classes: &[Arc<ClassInfo>],
        _has_magic_call: impl Fn(usize) -> bool,
    ) -> bool {
        false
    }
}

/// The area a Magento key is limited to: none exists.
pub(crate) enum Area {}

impl Area {
    pub(crate) fn folder(self) -> &'static str {
        match self {}
    }
}

/// A virtual type's name under the cursor: never found.
pub(crate) struct VirtualTypeSite {
    pub(crate) name: String,
    pub(crate) range: Range,
}

/// Where a Magento project keeps its templates' extension.
pub(crate) const TEMPLATE_EXTENSION: &str = "phtml";

/// Nothing to claim, refine, or fall back to: no class is generated.
pub(crate) const CLASS_LOAD_HOOKS: ClassLoadHooks = ClassLoadHooks {
    claim_name: |_, _| None,
    fallback: |_, _| None,
    aliases_of: |_, _| Vec::new(),
    refine: |_, class| class,
    refine_generation: |_| 0,
};

impl Backend {
    pub(crate) fn is_magento_project(&self) -> bool {
        false
    }

    pub(crate) fn magento_judges_string_keys(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn magento_extension_attribute_code_references(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _include_declaration: bool,
    ) -> Option<Vec<Location>> {
        None
    }

    pub(crate) fn magento_preferred_locations(&self, _uri: &str, _fqn: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_preferred_method_owner(
        &self,
        _class: &ClassInfo,
        _name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
        _cache: Option<&crate::virtual_members::ResolvedClassCache>,
    ) -> Option<Arc<ClassInfo>> {
        None
    }

    pub(crate) fn with_magento_preferred_method_owners(
        &self,
        candidates: Vec<Arc<ClassInfo>>,
        _name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
        _cache: Option<&crate::virtual_members::ResolvedClassCache>,
    ) -> Vec<Arc<ClassInfo>> {
        candidates
    }

    pub(crate) fn with_magento_preferred_classes(
        &self,
        candidates: Vec<Arc<ClassInfo>>,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<Arc<ClassInfo>> {
        candidates
    }

    pub(crate) fn magento_name_definitions(
        &self,
        _kind: StringKeyKind,
        _key: &str,
        _uri: &str,
        _offset: u32,
    ) -> Option<Vec<Location>> {
        None
    }

    pub(crate) fn clear_magento_projects(&self) {}

    pub(crate) fn collect_add_magento_view_model_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_add_magento_webapi_route_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_create_magento_observer_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_create_magento_plugin_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_create_magento_preference_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_create_magento_service_interface_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_fix_magento_module_name_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_give_magento_di_argument_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_magento_object_type_string_edits(
        &self,
        _old_fqn: &str,
        _new_fqn: &str,
        _changes: &mut HashMap<Uri, Vec<TextEdit>>,
    ) {
    }

    pub(crate) fn collect_magento_plugin_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_magento_registration_diagnostics(
        &self,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_magento_runtime_diagnostics(
        &self,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_magento_webapi_docblock_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_magento_webapi_docblock_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_magento_xml_diagnostics(
        &self,
        _uri_str: &str,
        _content: &str,
        _out: &mut Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
    ) {
    }

    pub(crate) fn collect_make_magento_xml_method_public_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_override_magento_layout_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_override_magento_template_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn detect_magento_project(
        &self,
        _root: &Path,
        _vendor_dir: &str,
        _package: Option<&ComposerPackage>,
    ) -> bool {
        false
    }

    pub(crate) fn extend_magento_resource_spans(
        &self,
        _uri: &str,
        _content: &str,
        _spans: &mut Vec<crate::symbol_map::SymbolSpan>,
    ) {
    }

    pub(crate) fn is_magento_virtual_type(&self, _name: &str) -> bool {
        false
    }

    pub(crate) fn link_magento_extension_attribute_references(
        &self,
        _sym: &SymbolSpan,
        _uri: &str,
        _content: &str,
        _include_declaration: bool,
        _locations: &mut Vec<Location>,
    ) {
    }

    pub(crate) fn link_magento_object_type_references(
        &self,
        _name: &str,
        _include_declaration: bool,
        _locations: &mut Vec<Location>,
    ) {
    }

    pub(crate) fn link_magento_plugin_references(
        &self,
        _sym: &SymbolSpan,
        _uri: &str,
        _content: &str,
        _locations: &mut Vec<Location>,
    ) {
    }

    pub(crate) fn link_magento_route_references(
        &self,
        _sym: &SymbolSpan,
        _uri: &str,
        _locations: &mut Vec<Location>,
    ) {
    }

    pub(crate) fn magento_acl_resource_detail(&self, _id: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_acl_resource_exists(&self, _id: &str) -> Option<bool> {
        None
    }

    pub(crate) fn magento_acl_resource_locations(&self, _id: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_acl_resource_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_acl_resource_references(
        &self,
        _id: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_acl_xml_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_asset_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_asset_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_asset_exists(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn magento_asset_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_column_completion(
        &self,
        _content: &str,
        _literal_start: usize,
        _cursor: usize,
        _position: Position,
    ) -> Option<tower_lsp_server::gen_lsp_types::CompletionResponse> {
        None
    }

    pub(crate) fn magento_config_path_detail(&self, _path: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_config_structure_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_data_fixture_completion(
        &self,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_data_fixture_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_data_fixture_exists(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn magento_data_fixture_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_db_name_locations(
        &self,
        _kind: StringKeyKind,
        _key: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_db_name_references(
        &self,
        _kind: StringKeyKind,
        _key: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_db_schema_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<tower_lsp_server::gen_lsp_types::CompletionResponse> {
        None
    }

    pub(crate) fn magento_declaration_spans(
        &self,
        _uri: &str,
        _content: &str,
    ) -> Option<Vec<crate::symbol_map::SymbolSpan>> {
        None
    }

    pub(crate) fn magento_di_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_email_template_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_email_template_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_email_template_exists(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn magento_email_template_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_event_detail(&self, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_event_dispatch_locations(&self, _name: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_events_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_extension_attribute_locations(
        &self,
        _fqn: &str,
        _method: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_generated_class_source(&self, _fqn: &str) -> Option<String> {
        None
    }

    pub(crate) fn magento_judges_xml(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn magento_key_renameable(&self, _kind: StringKeyKind, _key: &str) -> bool {
        false
    }

    pub(crate) fn magento_key_rename_locations(
        &self,
        _kind: StringKeyKind,
        _key: &str,
    ) -> Option<Vec<Location>> {
        None
    }

    pub(crate) fn magento_layout_declared_names(&self, _kind: StringKeyKind) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_layout_name_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_layout_name_definitions(
        &self,
        _kind: StringKeyKind,
        _key: &str,
        _uri: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_layout_name_detail(&self, _kind: StringKeyKind, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_layout_name_references(
        &self,
        _kind: StringKeyKind,
        _key: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_layout_template_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_menu_item_detail(&self, _id: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_menu_item_locations(&self, _id: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_menu_item_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_menu_item_references(
        &self,
        _id: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_menu_xml_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_module_detail(&self, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_module_exists(&self, _name: &str) -> Option<bool> {
        None
    }

    pub(crate) fn magento_module_locations(&self, _name: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_module_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_module_references(
        &self,
        _name: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_module_xml_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_name_locations(&self, _kind: StringKeyKind, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_name_references(
        &self,
        _string_key_kind: StringKeyKind,
        _key: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_object_type_locations(&self, _name: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_object_type_named(
        &self,
        _uri: &str,
        _span: &SymbolSpan,
    ) -> Option<String> {
        None
    }

    pub(crate) fn magento_object_type_references(
        &self,
        _name: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_plugin_hover_lines(&self, _class: &str, _method: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_plugin_method_definitions(
        &self,
        _uri: &str,
        _offset: u32,
        _name: &str,
    ) -> Option<Vec<Location>> {
        None
    }

    pub(crate) fn magento_preference_hover_lines(&self, _name: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_rename_refusal(
        &self,
        _kind: StringKeyKind,
        _key: &str,
        _new_name: &str,
    ) -> Option<String> {
        None
    }

    pub(crate) fn magento_subject_classes(&self, _subject: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_table_column_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_table_detail(&self, _table: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_table_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_template_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_template_exists(&self, _key: &str) -> Option<bool> {
        None
    }

    pub(crate) fn magento_template_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_template_rename_edit(
        &self,
        _key: &str,
        _new_name: &str,
        _changes: HashMap<Uri, Vec<TextEdit>>,
    ) -> Result<WorkspaceEdit, String> {
        Ok(WorkspaceEdit {
            changes: Some(_changes),
            ..WorkspaceEdit::default()
        })
    }

    pub(crate) fn magento_template_variables(
        &self,
        _uri: &str,
    ) -> Option<Vec<(&'static str, PhpType)>> {
        None
    }

    pub(crate) fn magento_template_variable_type(
        &self,
        _uri: &str,
        _name: &str,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn magento_ui_component_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_ui_component_definitions(
        &self,
        _name: &str,
        _uri: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_ui_component_detail(&self, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_ui_component_exists(&self, _name: &str) -> Option<bool> {
        None
    }

    pub(crate) fn magento_ui_component_file_references(
        &self,
        _uri: &str,
        _include_declaration: bool,
    ) -> Option<Vec<Location>> {
        None
    }

    pub(crate) fn magento_ui_component_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_ui_component_references(
        &self,
        _name: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_url_path_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn magento_url_path_key_references(
        &self,
        _key: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_url_path_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_url_paths(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_url_path_xml_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_virtual_type_at(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<VirtualTypeSite> {
        None
    }

    pub(crate) fn magento_virtual_type_class(&self, _name: &str) -> Option<String> {
        None
    }

    pub(crate) fn magento_virtual_type_locations(&self, _name: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn magento_virtual_type_renameable(&self, _name: &str) -> bool {
        false
    }

    pub(crate) fn magento_virtual_type_rename_edit(
        &self,
        _name: &str,
        _new_name: &str,
    ) -> Result<Option<WorkspaceEdit>, String> {
        Ok(None)
    }

    pub(crate) fn magento_xml_class_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn magento_xml_method_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn note_magento_block_source(&self, _uri: &str, _content: &str) {}

    pub(crate) fn note_magento_component_changes<'a>(
        &self,
        _paths: impl IntoIterator<Item = &'a str>,
    ) {
    }

    pub(crate) fn note_magento_file_change(&self, _uri: &str) {}

    pub(crate) fn note_magento_webapi_php_change(&self, _uri: &str) {}

    pub(crate) fn reads_magento_xml_names(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn rediscover_magento_components(&self) {}

    pub(crate) fn try_magento_app_config_module_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_magento_block_data_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: tower_lsp_server::gen_lsp_types::Position,
        _code: &crate::completion::source::code_context::CodeContext<'_>,
        _ctx: &crate::types::FileContext,
    ) -> Option<tower_lsp_server::gen_lsp_types::CompletionResponse> {
        None
    }

    pub(crate) fn try_magento_constant_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &crate::completion::source::code_context::CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_magento_template_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &crate::completion::source::code_context::CodeContext<'_>,
        _ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn visit_magento_config_path_declarations(
        &self,
        _kind: StringKeyKind,
        _visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
    }

    pub(crate) fn visit_magento_event_declarations(
        &self,
        _kind: StringKeyKind,
        _visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
    }

    pub(crate) fn push_magento_observer_lenses(
        &self,
        _uri: &str,
        _class: &ClassInfo,
        _index: &LineIndex,
        _lenses: &mut Vec<CodeLens>,
    ) {
    }

    pub(crate) fn push_magento_class_lenses(
        &self,
        _uri: &str,
        _class: &ClassInfo,
        _index: &LineIndex,
        _lenses: &mut Vec<CodeLens>,
    ) {
    }

    pub(crate) fn magento_method_lenses(&self, _class: &ClassInfo) -> Vec<MethodLens> {
        Vec::new()
    }

    pub(crate) fn magento_virtual_type_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn magento_component_counts(&self) -> (usize, usize) {
        (0, 0)
    }

    pub(crate) fn magento_named_hover<'k>(
        &self,
        _kind: crate::symbol_map::StringKeyKind,
        _key: &'k str,
    ) -> (&'k str, &'static str, String) {
        (_key, "", String::new())
    }
}

pub(crate) mod acl {
    use super::*;

    pub(crate) fn is_resource_id(_id: &str) -> bool {
        false
    }

    pub(crate) fn push_resource_spans(
        _id: &str,
        _start: usize,
        _is_write: bool,
        _out: &mut Vec<SymbolSpan>,
    ) {
    }
}

pub(crate) mod data_fixtures {
    use super::*;

    pub(crate) fn names_method(_reference: &str) -> bool {
        false
    }

    pub(crate) fn push_fixture_spans(_reference: &str, _start: u32, _out: &mut Vec<SymbolSpan>) {}
}

pub(crate) mod data_object {
    use super::*;

    pub(crate) fn magic_accessor_return_type(
        _class: &ClassInfo,
        _method: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<PhpType> {
        None
    }
}

pub(crate) mod db_schema {
    use super::*;

    pub(crate) fn column_key(_table: &str, _column: &str) -> String {
        String::new()
    }

    pub(crate) fn is_db_name(_name: &str) -> bool {
        false
    }
}

pub(crate) mod di {
    use super::*;

    pub(crate) fn is_di_uri(_uri: &str) -> bool {
        false
    }
}

pub(crate) mod events {
    use super::*;

    pub(crate) fn is_events_uri(_uri: &str) -> bool {
        false
    }
}

pub(crate) mod extension_attributes {
    use super::*;

    pub(crate) fn is_extension_attributes_uri(_uri: &str) -> bool {
        false
    }
}

pub(crate) mod rename {
    use super::*;

    pub(crate) fn is_renamed_as_key(_kind: StringKeyKind) -> bool {
        false
    }

    pub(crate) fn is_valid_new_name(_kind: StringKeyKind, _new_name: &str) -> Option<bool> {
        None
    }

    pub(crate) fn name_noun(_kind: StringKeyKind) -> &'static str {
        "name"
    }

    pub(crate) fn renamed_part(_kind: StringKeyKind, _key: &str) -> &str {
        _key
    }

    pub(crate) fn spells_renamed_part(_kind: StringKeyKind, _text: &str, _part: &str) -> bool {
        false
    }
}

pub(crate) mod routes {
    use super::*;

    pub(crate) fn split_area(_key: &str) -> (Option<Area>, &str) {
        (None, _key)
    }

    pub(crate) fn url_path_key(_written: &str) -> Option<String> {
        None
    }
}

pub(crate) mod view_files {
    use super::*;

    pub(crate) fn split_email_template_key(_key: &str) -> Option<(Area, &str, &str)> {
        None
    }
}

pub(crate) mod xml_names {
    use super::*;

    pub(crate) fn is_class_name(_name: &str) -> bool {
        false
    }
}

pub(crate) fn drop_generated_code(_root: &Path, _classmap: &mut HashMap<String, PathBuf>) {}

pub(crate) fn emit_magento_enabled_modules(
    _elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_magento_module_registration(
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_magento_string_constant(
    _constant: &ClassLikeConstant<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_magento_template_call(
    _object: &Expression<'_>,
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_magento_template_property(
    _property: &Property<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn try_resolve_block_data_type(
    _object: &Expression<'_>,
    _method_name: &str,
    _argument_list: Option<&ArgumentList<'_>>,
    _owners: &[Arc<ClassInfo>],
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_block_lookup_type(
    _method_name: &str,
    _argument_list: Option<&ArgumentList<'_>>,
    _owners: &[Arc<ClassInfo>],
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn block_data_type(
    _base: &SubjectExpr,
    _method_name: &str,
    _text_args: &str,
    _receiver: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn block_lookup_type(
    _method_name: &str,
    _text_args: &str,
    _receiver: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn try_resolve_extension_attributes_type(
    _method_name: &str,
    _owners: &[Arc<ClassInfo>],
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn extension_attributes_call_type(
    _method_name: &str,
    _receiver: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}
