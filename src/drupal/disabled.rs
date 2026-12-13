//! The seam of a build without the `drupal` feature: the items and
//! `Backend` methods Drupal support exports, with the same signatures,
//! finding nothing.
//!
//! No project is a Drupal site, so no web root is scanned, the extraction
//! walk records nothing for Drupal, no span of a Drupal kind is ever
//! emitted, and the lookups are never asked about one.

#![allow(unused_imports)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::Atom;
use crate::class_lookup::ResolvedClassLoader;
use crate::completion::source::code_context::CodeContext;
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::php_type::PhpType;
use crate::references::member_scope::MemberScope;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::{ClassRefContext, ReceiverClass};
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolMap, SymbolSpan};
use crate::text_position::LineIndex;
#[cfg(feature = "twig")]
use crate::twig::variables::Origin;
use crate::type_engine::resolver::{ResolutionCtx, VarResolutionCtx};
use crate::types::*;

/// What a file's symbol map records for Drupal: nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FileFacts;

impl FileFacts {
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        0
    }

    pub(crate) fn builds_route_names(&self) -> bool {
        false
    }

    pub(crate) fn callback_looks_up_method(&self, _start: u32) -> Option<bool> {
        None
    }

    pub(crate) fn module_guarded_code(&self) -> impl Iterator<Item = (&str, u32, u32)> {
        std::iter::empty()
    }
}

/// What the walk keeps for Drupal while it reads a file: nothing.
pub(crate) struct ExtractionState;

impl ExtractionState {
    pub(crate) fn new(_enabled: bool, _content: &str, _file: DrupalFile) -> Self {
        Self
    }

    pub(crate) fn finish(self, _program: &Program<'_>, _content: &str) -> FileFacts {
        FileFacts
    }
}

/// What a file holds of Drupal hooks: nothing, in a project that is no
/// Drupal site.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DrupalFile {
    #[default]
    Other,
}

/// What a Drupal declaration file declares: never read.
pub(crate) struct Declared {
    pub(crate) spans: Vec<SymbolSpan>,
    pub(crate) container_values: Vec<crate::symbol_map::ContainerValueSite>,
    pub(crate) service_decorations: Vec<crate::symbol_map::ServiceDecoration>,
    pub(crate) facts: FileFacts,
}

/// Flushes nothing when dropped.
pub(crate) struct DrupalFieldFlush<'a>(std::marker::PhantomData<&'a ()>);

/// Adds no providers: no project is a Drupal site.
pub(crate) fn push_providers(
    _providers: &mut Vec<Box<dyn crate::virtual_members::VirtualMemberProvider>>,
) {
}

/// The documentation of a hook: never found.
pub(crate) enum HookDocumentation {}

impl HookDocumentation {
    pub(crate) fn parameter_type(
        &self,
        _index: usize,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<PhpType> {
        match *self {}
    }
}

/// The plugin types and their plugins: none.
#[derive(Default)]
pub(crate) struct PluginIndex;

impl PluginIndex {
    pub(crate) fn declares(&self, _manager: &str, _id: &str) -> Option<bool> {
        None
    }

    pub(crate) fn looks_up_own_way(&self, _manager: &str, _method: &str) -> bool {
        false
    }
}

/// The service and plugin IDs PHP code may define: none.
#[derive(Default)]
pub(crate) struct PhpServiceIds;

impl PhpServiceIds {
    pub(crate) fn declares_plugin(&self, _id: &str) -> bool {
        false
    }
}

/// The service IDs a site's services files declare: none.
#[derive(Default)]
pub(crate) struct DrupalServiceIds;

impl DrupalServiceIds {
    pub(crate) fn may_declare(&self, _id: &str) -> Option<bool> {
        None
    }
}

/// What a field type hint says: never anything.
pub(crate) enum FieldTypeHint {}

impl FieldTypeHint {
    pub(crate) fn specialisation(&self) -> Vec<PhpType> {
        match *self {}
    }
}

/// The extensions besides `.php` that Drupal treats as PHP source.
pub(crate) const DRUPAL_PHP_EXTENSIONS: [&str; 0] = [];

impl Backend {
    pub(crate) fn mark_drupal_project(&self) {}

    pub(crate) fn index_drupal_web_root(
        &self,
        _web_root: &Path,
        _filters: &Arc<crate::classmap_scanner::IndexFilters>,
        _progress: Option<&crate::progress::ScanProgress>,
    ) {
    }

    pub(crate) fn drupal_field_scope(&self, _key: &str) -> Option<MemberScope> {
        None
    }

    pub(crate) fn is_drupal_field_missing_somewhere(&self, _key: &str) -> bool {
        false
    }

    pub(crate) fn is_drupal_declaration_file(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn drupal_declaration_completion(
        &self,
        _uri: &str,
        _content: &str,
        _cursor: usize,
        _position: Position,
    ) -> Option<Result<CompletionResponse, (StringKeyKind, usize)>> {
        None
    }

    pub(crate) fn reads_drupal_libraries(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn collect_drupal_route_parameter_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_drupal_callback_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn clear_drupal_web_roots(&self) {}

    #[cfg(feature = "twig")]
    pub(crate) fn collect_drupal_template_received(&self, _uri: &str, _origins: &mut Vec<Origin>) {}

    pub(crate) fn drupal_annotation_class(
        &self,
        _uri: &str,
        _name: &str,
        _offset: u32,
        _imported: impl FnOnce(&str) -> bool,
    ) -> Option<String> {
        None
    }

    pub(crate) fn drupal_annotation_class_at(
        &self,
        _uri: &str,
        _name: &str,
        _is_fqn: bool,
        _context: ClassRefContext,
        _offset: u32,
    ) -> Option<String> {
        None
    }

    pub(crate) fn drupal_callback_names_invokable(
        &self,
        _name: &str,
        _services: &std::cell::OnceCell<DrupalServiceIds>,
    ) -> bool {
        false
    }

    pub(crate) fn drupal_config_detail(&self, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn drupal_config_key_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn drupal_config_key_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_config_key_response(
        &self,
        _names: &[String],
        _content: &str,
        _key_start: usize,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn drupal_config_locations(&self, _name: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_config_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_config_names_of(
        &self,
        _ty: &PhpType,
        _editable: bool,
        _class_loader: &crate::class_lookup::ResolvedClassLoader<'_>,
    ) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_declaration_files(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    pub(crate) fn drupal_declarations(&self, _uri: &str, _content: &str) -> Option<Declared> {
        None
    }

    pub(crate) fn drupal_documented_hooks(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_field_flush(&self) -> DrupalFieldFlush<'_> {
        DrupalFieldFlush(std::marker::PhantomData)
    }

    pub(crate) fn drupal_field_keys_match(&self, _a: &str, _b: &str) -> bool {
        false
    }

    pub(crate) fn drupal_field_locations(
        &self,
        _receiver: &ClassInfo,
        _name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_field_name_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn drupal_field_name_locations(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_file(&self, _uri: &str) -> DrupalFile {
        DrupalFile::Other
    }

    pub(crate) fn drupal_hook_definitions(
        &self,
        _uri: &str,
        _start: u32,
        _key: &str,
    ) -> Vec<tower_lsp_server::gen_lsp_types::Location> {
        Vec::new()
    }

    pub(crate) fn drupal_hook_documentation(
        &self,
        _key: &str,
    ) -> Vec<tower_lsp_server::gen_lsp_types::Location> {
        Vec::new()
    }

    pub(crate) fn drupal_hook_documentation_function(
        &self,
        _content: &str,
        _decl_start: u32,
        _method: Option<&str>,
        _class_fqn: &str,
    ) -> Option<HookDocumentation> {
        None
    }

    pub(crate) fn drupal_hook_documented_function(
        &self,
        _hook: &str,
    ) -> Option<crate::types::FunctionInfo> {
        None
    }

    pub(crate) fn drupal_hook_function_completion(
        &self,
        _uri: &str,
        _content: &str,
        _cursor: usize,
        _position: Position,
        _ctx: &FileContext,
    ) -> Option<Vec<CompletionItem>> {
        None
    }

    pub(crate) fn drupal_hook_of_function<'m>(
        &self,
        _map: &'m crate::symbol_map::SymbolMap,
        _span: &crate::symbol_map::SymbolSpan,
    ) -> Option<&'m crate::symbol_map::SymbolSpan> {
        None
    }

    pub(crate) fn drupal_hook_or_function<'m>(
        &self,
        _map: &'m crate::symbol_map::SymbolMap,
        _span: &'m crate::symbol_map::SymbolSpan,
    ) -> &'m crate::symbol_map::SymbolSpan {
        _span
    }

    pub(crate) fn drupal_hook_php_files(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    pub(crate) fn drupal_hook_references(
        &self,
        _key: &str,
        _include_declaration: bool,
    ) -> Vec<tower_lsp_server::gen_lsp_types::Location> {
        Vec::new()
    }

    pub(crate) fn drupal_library_builders(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_library_detail(&self, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn drupal_permission_detail(&self, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn drupal_php_service_ids(&self) -> Arc<PhpServiceIds> {
        Default::default()
    }

    pub(crate) fn drupal_plugin_definitions(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_plugin_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn drupal_plugin_ids(&self, _manager: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_plugin_implementations(&self, _class: &str) -> Vec<Atom> {
        Vec::new()
    }

    pub(crate) fn drupal_plugin_index(&self) -> Arc<PluginIndex> {
        Default::default()
    }

    pub(crate) fn drupal_plugin_manager_of(
        &self,
        _classes: &[String],
        _loader: &ResolvedClassLoader<'_>,
    ) -> Option<Atom> {
        None
    }

    pub(crate) fn drupal_receiver_entity_types(
        &self,
        _ty: &PhpType,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_receiver_field_names(
        &self,
        _ty: &PhpType,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_render_element_definitions(&self, _name: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_render_element_detail(&self, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn drupal_route_aliases(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_route_paths(&self, _name: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_route_patterns(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_service_ids(&self) -> DrupalServiceIds {
        Default::default()
    }

    pub(crate) fn drupal_service_replacements(&self, _id: &str) -> Vec<Atom> {
        Vec::new()
    }

    #[cfg(feature = "twig")]
    pub(crate) fn drupal_template_attribute_type(
        &self,
        _uri: &str,
        _name: &str,
    ) -> Option<&'static str> {
        None
    }

    #[cfg(feature = "twig")]
    pub(crate) fn drupal_template_default_type(
        &self,
        _uri: &str,
        _name: &str,
    ) -> Option<&'static str> {
        None
    }

    #[cfg(feature = "twig")]
    pub(crate) fn drupal_template_default_variables(
        &self,
        _uri: &str,
    ) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    pub(crate) fn drupal_theme_hook_definitions(&self, _written: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_theme_hook_detail(&self, _written: &str) -> String {
        String::new()
    }

    #[cfg(feature = "laravel")]
    pub(crate) fn drupal_theme_hook_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn drupal_theme_variable_definitions(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn drupal_upcast_parameters(
        &self,
        _class: &str,
        _method: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<(String, Atom, bool)> {
        Vec::new()
    }

    pub(crate) fn forget_drupal_service_definitions(&self, _uri: &str) {}

    pub(crate) fn forget_drupal_service_provider(&self, _uri: &str) {}

    pub(crate) fn has_drupal_module(&self, _name: &str) -> bool {
        false
    }

    pub(crate) fn is_closed_drupal_test_fixture(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn is_drupal_example_or_test_code(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn is_drupal_project(&self) -> bool {
        false
    }

    pub(crate) fn is_drupal_read_only_uri(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn is_in_drupal_web_root(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn note_drupal_class_graph_changes(&self, _changed: &[&str]) {}

    pub(crate) fn note_drupal_config_changes(
        &self,
        _changes: &[tower_lsp_server::gen_lsp_types::FileEvent],
    ) {
    }

    pub(crate) fn note_drupal_config_document(&self, _uri: &str, _content: Option<&str>) {}

    pub(crate) fn note_drupal_entity_type_test_sources(
        &self,
        _uri: &str,
        _map: Option<&SymbolMap>,
    ) {
    }

    pub(crate) fn note_drupal_field_sources(&self, _uri: &str, _map: Option<&SymbolMap>) {}

    pub(crate) fn note_drupal_field_storage(
        &self,
        _uri: &str,
        _content: &str,
        _facts: &mut FileFacts,
    ) {
    }

    pub(crate) fn note_drupal_hook_declarations(
        &self,
        _uri: &str,
        _map: Option<&crate::symbol_map::SymbolMap>,
    ) {
    }

    pub(crate) fn note_drupal_library_builder_sources(
        &self,
        _uri: &str,
        _map: Option<&crate::symbol_map::SymbolMap>,
    ) {
    }

    pub(crate) fn note_drupal_plugin_sources(&self, _uri: &str, _map: Option<&SymbolMap>) {}

    pub(crate) fn note_drupal_routes(&self, _uri: &str, _map: Option<&SymbolMap>) {}

    pub(crate) fn note_drupal_theme_hook_sources(&self, _uri: &str, _map: Option<&SymbolMap>) {}

    pub(crate) fn note_drupal_theme_suggestions(&self, _map: &crate::symbol_map::SymbolMap) {}

    pub(crate) fn note_drupal_theme_watched_changes(
        &self,
        _changes: &[tower_lsp_server::gen_lsp_types::FileEvent],
    ) -> bool {
        false
    }

    pub(crate) fn refresh_drupal_service_definitions(&self, _uri: &str, _content: &str) {}

    pub(crate) fn refresh_drupal_service_provider(&self, _uri: &str, _content: &str) {}

    pub(crate) fn try_drupal_annotation_permission_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_callback_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_config_key_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_config_name_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_display_type_completion(
        &self,
        _content: &str,
        _position: tower_lsp_server::gen_lsp_types::Position,
        _code: &crate::completion::source::code_context::CodeContext<'_>,
    ) -> Option<tower_lsp_server::gen_lsp_types::CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_library_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_permission_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_render_element_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_route_parameter_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_drupal_theme_hook_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }
}

pub(crate) mod config {
    use super::*;

    pub(crate) fn uses_config_form_trait(
        _class: &crate::types::ClassInfo,
        _class_loader: &crate::class_lookup::ResolvedClassLoader<'_>,
    ) -> bool {
        false
    }
}

pub(crate) mod config_keys {
    use super::*;

    pub(crate) fn config_key(_name: &str, _path: &str) -> String {
        String::new()
    }

    pub(crate) fn split_config_key(_key: &str) -> (&str, &str) {
        ("", _key)
    }
}

pub(crate) mod field_items {
    use super::*;

    pub(crate) use super::FieldTypeHint;

    pub(crate) fn apply_to_field_type(
        _result: &mut ClassInfo,
        _hint: &FieldTypeHint,
        _class_loader: &ResolvedClassLoader<'_>,
    ) {
    }

    pub(crate) fn field_type_hint(
        _class: &ClassInfo,
        _generic_args: &[PhpType],
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<FieldTypeHint> {
        None
    }
}

pub(crate) mod fields {
    use super::*;

    pub(crate) const FIELDABLE_ENTITY: &str = "Drupal\\Core\\Entity\\FieldableEntityInterface";

    pub(crate) fn field_key(_entity_types: &[String], _name: &str) -> String {
        String::new()
    }

    pub(crate) fn field_name_call(_method: &str) -> Option<&'static str> {
        None
    }

    pub(crate) fn split_field_key(_key: &str) -> (&str, &str) {
        ("", _key)
    }
}

pub(crate) mod forms {
    use super::*;

    pub(crate) fn form_callback_classes(
        _classes: Vec<Arc<ClassInfo>>,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<Arc<ClassInfo>> {
        Vec::new()
    }

    pub(crate) fn form_callback_class_names(
        _fqns: Vec<String>,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn names_own_method(
        _class: &ClassInfo,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> bool {
        false
    }
}

pub(crate) mod libraries {
    use super::*;

    pub(crate) fn judge_library(
        _declared: &[String],
        _builders: &[String],
        _key: &str,
    ) -> Option<bool> {
        None
    }

    #[cfg(feature = "twig")]
    pub(crate) fn twig_library_name_start(_content: &str, _cursor: usize) -> Option<usize> {
        None
    }

    #[cfg(feature = "twig")]
    pub(crate) fn twig_library_spans(_content: &str) -> Vec<SymbolSpan> {
        Vec::new()
    }
}

pub(crate) mod plugins {
    use super::*;

    pub(crate) use super::PluginIndex;

    pub(crate) const CONSTRAINTS: &str = "Drupal\\Core\\Validation\\ConstraintManager";

    pub(crate) fn instance_classes(
        _backend: &Backend,
        _owner: &ClassInfo,
        _method_name: &str,
        _id: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        None
    }

    pub(crate) fn may_catch_missing_plugin(_content: &str) -> bool {
        false
    }

    pub(crate) fn plugin_key(_manager: &str, _id: &str) -> String {
        String::new()
    }

    pub(crate) fn split_plugin_key(_key: &str) -> (&str, &str) {
        ("", _key)
    }

    pub(crate) fn static_call_manager(_class: &str, _method: &str) -> Option<&'static str> {
        None
    }
}

pub(crate) mod routing {
    use super::*;

    pub(crate) fn service_of_subject(_subject: &str) -> Option<&str> {
        None
    }

    pub(crate) fn split_route_parameter_key(_key: &str) -> (&str, &str) {
        ("", _key)
    }

    #[cfg(feature = "twig")]
    pub(crate) fn twig_parameter_spans(_content: &str, _routes: &[SymbolSpan]) -> Vec<SymbolSpan> {
        Vec::new()
    }
}

pub(crate) mod theme_hooks {
    use super::*;

    pub(crate) fn split_theme_variable_key(_key: &str) -> (&str, &str) {
        ("", _key)
    }
}

pub(crate) mod types {
    use super::*;

    pub(crate) fn config_object_type(
        _backend: &Backend,
        _owner: &ClassInfo,
        _method_name: &str,
        _name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
        _cache: Option<&crate::virtual_members::ResolvedClassCache>,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn entity_query_type(
        _backend: &Backend,
        _class: &str,
        _method_name: &str,
        _id: &str,
        _uri: Option<&str>,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn field_list_type(
        _backend: &Backend,
        _owner: &ClassInfo,
        _method_name: &str,
        _name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
        _cache: Option<&crate::virtual_members::ResolvedClassCache>,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn load_type(
        _method_name: &str,
        _receiver: &[ResolvedType],
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn query_call_type(
        _method_name: &str,
        _receiver: &[ResolvedType],
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn service_classes(
        _backend: &Backend,
        _class: &str,
        _method_name: &str,
        _id: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        None
    }

    pub(crate) fn storage_type(
        _backend: &Backend,
        _owner: &ClassInfo,
        _method_name: &str,
        _id: &str,
        _uri: Option<&str>,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<Vec<(Arc<ClassInfo>, PhpType)>> {
        None
    }
}

pub(crate) mod upcasting {
    use super::*;

    pub(crate) fn hinted_class(_hint: &PhpType) -> Option<&str> {
        None
    }
}

pub(crate) fn hook_invocation(_method: &str, _index: usize) -> Option<(ReceiverClass, bool)> {
    None
}

pub(crate) fn is_config_lookup(_class: &str, _method: &str) -> bool {
    false
}

pub(crate) fn is_config_target_class(_class: &str) -> bool {
    false
}

pub(crate) fn is_entity_query(_class: &str, _method: &str) -> bool {
    false
}

pub(crate) fn is_entity_type_attribute(_attribute: &str) -> bool {
    false
}

pub(crate) fn is_service_lookup(_class: &str, _method: &str) -> bool {
    false
}

pub(crate) fn is_url_class(_class: &str) -> bool {
    false
}

pub(crate) fn is_views_route_name(_name: &str) -> bool {
    false
}

pub(crate) fn matches_route_pattern(_pattern: &str, _name: &str) -> bool {
    false
}

pub(crate) fn static_route_argument(_class: &str, _method: &str) -> Option<usize> {
    None
}

pub(crate) fn template_spans(_content: &str) -> Vec<SymbolSpan> {
    Vec::new()
}

pub(crate) fn try_resolve_config_object_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_drupal_service_type(
    _owner_fqn: &str,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_entity_load_type(
    _method_name: &str,
    _receiver: &[ResolvedType],
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_entity_query_call_type(
    _method_name: &str,
    _receiver: &[ResolvedType],
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_entity_query_type(
    _owner_fqn: &str,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_entity_storage_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_field_list_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_plugin_instance_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn emit_drupal_entity_type_spans(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_drupal_render_element_spans(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_drupal_plugin_declarations(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_drupal_plugin_manager(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_drupal_plugin_sites(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_static_plugin_span(
    _class: &str,
    _method: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_render_element_reads(
    _elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_render_element_assignment(
    _assign: &Assignment<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_route_attribute_spans(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_drupal_route_builder_spans(
    _members: &Sequence<'_, ClassLikeMember<'_>>,
    _name_offset: u32,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_base_field_methods(
    _members: &Sequence<'_, ClassLikeMember<'_>>,
    _name_offset: u32,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_field_item_sites(
    _members: &Sequence<'_, ClassLikeMember<'_>>,
    _name_offset: u32,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_render_array_spans(
    _elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_render_array_assignment(
    _assignment: &Assignment<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_hook_doc_span(_function: &Function<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_drupal_procedural_hook_span(
    _function: &Function<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_hook_attribute_spans(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_drupal_hook_invocations(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_computed_hook_sites(
    _members: &Sequence<'_, ClassLikeMember<'_>>,
    _name_offset: u32,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_url_spans(
    _class: &Expression<'_>,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_route_permission_spans(
    _class: &Expression<'_>,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_requirement_permission_spans(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_static_permission_spans(
    _class: &str,
    _method: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_function_permission_spans(
    _written: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_config_target_spans(
    _class: &Expression<'_>,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_drupal_field_name_sites(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_drupal_config_key_sites(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_config_target_entry_spans(
    _elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_drupal_config_list_sites(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_editable_config_spans(
    _members: &Sequence<'_, ClassLikeMember<'_>>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_route_span(
    _index: usize,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_drupal_route_parameter_sites(
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_attached_array_spans(
    _elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_attached_assignment_spans(
    _assign: &Assignment<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_callback_spans(
    _elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_drupal_callback_assignment(
    _assign: &Assignment<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) mod services {
    use super::*;

    pub(crate) use super::{DrupalServiceIds, PhpServiceIds};

    pub(crate) const SERVICE_CONTAINERS: [&str; 0] = [];
}

pub(crate) mod hooks {
    use super::*;

    pub(crate) use super::HookDocumentation;
}
