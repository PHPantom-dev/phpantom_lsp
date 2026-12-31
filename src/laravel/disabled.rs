//! The seam of a build without the `laravel` feature: the items and
//! `Backend` methods Laravel support exports, with the same signatures,
//! finding nothing.
//!
//! No Laravel span is ever recorded and no class carries Laravel metadata,
//! so the lookups that key off them are never asked about one; they answer
//! as for a project that is not a Laravel application.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mago_syntax::cst::{
    ArgumentList, Assignment, Call, Expression, PartialArgumentList, Program, Property, class_like,
};
use tower_lsp_server::gen_lsp_types::{CompletionResponse, Hover, Location, Position};

use crate::Backend;
use crate::atom::Atom;
use crate::class_lookup::ResolvedClassLoader;
use crate::completion::source::code_context::CodeContext;
use crate::completion::source::string_call::StringCallContext;
use crate::parser::DocblockCtx;
use crate::php_type::PhpType;
use crate::resolution::ClassLoadHooks;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::{LaravelConfigResource, StringKeyKind, SymbolMap};
use crate::type_engine::MemoScope;
use crate::type_engine::resolver::{ResolutionCtx, VarResolutionCtx};
use crate::type_engine::subject_expr::SubjectExpr;
use crate::type_engine::variable::forward_walk::{
    EagerCallbackArgument, ForwardWalkCtx, ScopeState,
};
use crate::types::{ClassInfo, FactoryCount, LaravelMetadata, MethodInfo, ResolvedType};
use crate::virtual_members::ResolvedClassCache;

// ─── Names ──────────────────────────────────────────────────────────────────
//
// Plain class names, which the core compares against whether or not it can
// do anything Laravel-specific with what it finds.

pub(crate) const ELOQUENT_BUILDER_FQN: &str = "Illuminate\\Database\\Eloquent\\Builder";
pub(crate) const ELOQUENT_MODEL_FQN: &str = "Illuminate\\Database\\Eloquent\\Model";
/// The stand-in name the date helpers return. Nothing ever resolves to it.
pub(crate) const CONFIGURED_DATE_CLASS_FQN: &str = "phpantom-configured-laravel-date-class";

// ─── Class loading ─────────────────────────────────────────────────────────

pub(crate) const CLASS_LOAD_HOOKS: ClassLoadHooks = ClassLoadHooks {
    claim_name: |_, _| None,
    fallback: |_, _| None,
    aliases_of: |_, _| Vec::new(),
    refine: |_, class| class,
    refine_generation: |_| 0,
};

pub(crate) fn patch_stub_class(_class: &mut ClassInfo) -> bool {
    false
}

pub(crate) fn apply_laravel_patches(_class: &mut ClassInfo, _fqn: &str) {}

pub(crate) fn contract_concrete_mixin(_fqn: &str) -> Option<&'static str> {
    None
}

pub(crate) fn try_swap_custom_collection(
    cls: Arc<ClassInfo>,
    _base_fqn: &str,
    _generic_args: &[PhpType],
    _all_classes: &[Arc<ClassInfo>],
    _class_loader: &ResolvedClassLoader<'_>,
) -> Arc<ClassInfo> {
    cls
}

pub(crate) fn is_tagged_higher_order_proxy(_fqn: &str, _generic_args: &[PhpType]) -> bool {
    false
}

pub(crate) fn inject_higher_order_proxy_members(
    _result: &mut ClassInfo,
    _generic_args: &[PhpType],
    _class_loader: &ResolvedClassLoader<'_>,
    _cache: Option<&ResolvedClassCache>,
) {
}

pub(crate) fn try_inject_builder_scopes(
    _result: &mut ClassInfo,
    _raw_cls: &ClassInfo,
    _base_fqn: &str,
    _generic_args: &[PhpType],
    _class_loader: &ResolvedClassLoader<'_>,
) {
}

pub(crate) fn try_inject_mixin_builder_scopes(
    _result: &mut ClassInfo,
    _raw_cls: &ClassInfo,
    _generic_args: &[PhpType],
    _class_loader: &ResolvedClassLoader<'_>,
) {
}

// ─── Parsing ────────────────────────────────────────────────────────────────

pub(crate) fn extract_laravel_metadata<'a>(
    _class: &class_like::Class<'a>,
    _methods: &[MethodInfo],
    _used_traits: &[Atom],
    _use_generics: &[(Atom, Vec<PhpType>)],
    _content: &str,
    _doc_ctx: Option<&DocblockCtx<'a>>,
) -> LaravelMetadata {
    LaravelMetadata::default()
}

pub(crate) fn extract_laravel_trait_metadata<'a>(
    _trait_def: &class_like::Trait<'a>,
    _methods: &[MethodInfo],
    _content: &str,
    _doc_ctx: Option<&DocblockCtx<'_>>,
) -> Option<Box<LaravelMetadata>> {
    None
}

pub(crate) fn has_attribute_setter(
    _return_type: Option<&PhpType>,
    _method: &mago_syntax::cst::Method<'_>,
    _doc_ctx: Option<&DocblockCtx<'_>>,
) -> bool {
    false
}

pub(crate) fn has_scope_attribute(_method: &class_like::method::Method<'_>) -> bool {
    false
}

pub(crate) fn relationship_has_default(
    _return_type: Option<&PhpType>,
    _method: &class_like::method::Method<'_>,
) -> bool {
    false
}

pub(crate) fn relationship_return_type<'a>(
    declared: Option<PhpType>,
    _method: &class_like::method::Method<'a>,
    _doc_ctx: Option<&DocblockCtx<'a>>,
) -> Option<PhpType> {
    declared
}

pub(crate) fn qualify_cast_type(cast_type: &str, _resolve: impl Fn(&str) -> String) -> String {
    cast_type.to_string()
}

// ─── Model metadata and inheritance ────────────────────────────────────────

pub(crate) fn has_inheritable_model_metadata(_meta: &LaravelMetadata) -> bool {
    false
}

pub(crate) fn inherit_model_metadata(_child: &mut LaravelMetadata, _parent: &LaravelMetadata) {}

pub(crate) fn inherit_model_trait_metadata(
    _class: &mut ClassInfo,
    _source: &ClassInfo,
    _depth: u32,
    _class_loader: &ResolvedClassLoader<'_>,
) {
}

pub(crate) fn inherit_model_trait_methods(
    _class: &mut ClassInfo,
    _names: &crate::atom::AtomSet,
    _class_loader: &ResolvedClassLoader<'_>,
) {
}

pub(crate) fn is_factory_class(_class_name: &str) -> bool {
    false
}

pub(crate) fn is_has_factory_trait(_trait_name: &str) -> bool {
    false
}

pub(crate) fn model_to_factory_fqn(model_fqn: &str) -> String {
    model_fqn.to_string()
}

pub(crate) fn declared_model_factory(
    _model: &ClassInfo,
    _class_loader: &ResolvedClassLoader<'_>,
) -> Option<String> {
    None
}

pub(crate) fn factory_model_type(
    _class: &ClassInfo,
    _class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn extends_eloquent_model(
    _class: &ClassInfo,
    _class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    false
}

pub(crate) fn class_has_relation_method_ci(_class: &ClassInfo, _name: &str) -> bool {
    false
}

/// The kind of an Eloquent relation. A return type is never one.
pub(crate) enum RelationshipKind {}

pub(crate) fn classify_relationship_typed(_return_type: &PhpType) -> Option<RelationshipKind> {
    None
}

pub(crate) fn is_accessor_or_mutator_method(_class: &ClassInfo, _method_name: &str) -> bool {
    false
}

pub(crate) fn where_property_method_to_column(_method_name: &str) -> Option<String> {
    None
}

pub(crate) fn collect_column_names(_class: &ClassInfo) -> Vec<String> {
    Vec::new()
}

pub(crate) fn custom_builder_fqn(
    _class: &ClassInfo,
    _class_loader: &ResolvedClassLoader<'_>,
) -> Option<String> {
    None
}

pub(crate) fn facade_concrete_class(
    _class: &ClassInfo,
    _class_loader: &ResolvedClassLoader<'_>,
    _cache: Option<&ResolvedClassCache>,
) -> Option<Arc<ClassInfo>> {
    None
}

pub(crate) fn declaring_method_names(_use_name: &str) -> impl Iterator<Item = String> {
    std::iter::empty()
}

pub(crate) fn macro_closure_this_target(_content: &str, _cursor_offset: u32) -> Option<String> {
    None
}

// ─── Types ──────────────────────────────────────────────────────────────────

pub(crate) fn has_model_type_operator(_ty: &PhpType) -> bool {
    false
}

pub(crate) fn expand_model_type(ty: &PhpType, _class_loader: &ResolvedClassLoader<'_>) -> PhpType {
    ty.clone()
}

pub(crate) fn replace_eloquent_collections_in_type(
    _ty: &PhpType,
    _class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn replace_eloquent_collections_in_param_type(
    _ty: &PhpType,
    _class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn replace_support_carbon_return(
    _ty: &PhpType,
    _configured_class: &str,
) -> Option<PhpType> {
    None
}

pub(crate) fn relation_query_method(_name: &str) -> Option<&'static str> {
    None
}

pub(crate) fn infer_relation_callback_params(
    _receivers: &[ResolvedType],
    _method_name: &str,
    _arg_idx: usize,
    _argument_list: &ArgumentList<'_>,
    _scope: &ScopeState,
    _ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<PhpType>> {
    None
}

pub(crate) fn eager_callback_arguments<'a>(
    _call: &Call<'a>,
    _arg_idx: usize,
    _scope: &ScopeState,
    _ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<EagerCallbackArgument<'a>>> {
    None
}

pub(crate) fn narrow_conditionable_value_binding(
    _method: &MethodInfo,
    _subs: &mut HashMap<String, PhpType>,
    _value_arg: &dyn Fn() -> Option<PhpType>,
) {
}

// ─── Call resolution ────────────────────────────────────────────────────────

pub(crate) fn laravel_helper_call_classes(
    _func_name: &str,
    _text_args: &str,
    _ctx: &ResolutionCtx<'_>,
) -> Option<Vec<Arc<ClassInfo>>> {
    None
}

pub(crate) fn resolve_auth_user_at_call(
    _base: &SubjectExpr,
    _user_args: &str,
    _owners: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<Vec<Arc<ClassInfo>>> {
    None
}

pub(crate) fn resolve_request_accessor_at_call(
    _method_name: &str,
    _text_args: &str,
    _owners: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn resolve_validated_shape_at_call(
    _base: &SubjectExpr,
    _method_name: &str,
    _text_args: &str,
    _owners: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn laravel_helper_call(
    _name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_command_accessor_type(
    _class: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn container_make_key_param(_method_name: &str) -> Option<&'static str> {
    None
}

pub(crate) fn try_resolve_container_make_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_config_method_type(
    _owner_fqn: &str,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_trans_method_type(
    _owner_fqn: &str,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

/// How a request method reads its input. No method is one.
#[derive(Clone, Copy)]
pub(crate) enum InputAccessor {}

pub(crate) fn input_accessor(_method: &str) -> Option<InputAccessor> {
    None
}

pub(crate) fn try_resolve_request_accessor_type(
    _owner: &ClassInfo,
    accessor: InputAccessor,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _arg_refs: &[&str],
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    match accessor {}
}

/// A call that can carry a validated-array shape. No call is one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShapeCall {}

impl ShapeCall {
    pub(crate) fn is_validate(self) -> bool {
        match self {}
    }
}

pub(crate) fn shape_bearing_method(_method: &str) -> Option<ShapeCall> {
    None
}

pub(crate) fn try_resolve_validated_shape(
    _owner: &ClassInfo,
    call: ShapeCall,
    _object: &Expression<'_>,
    _arg_refs: &[&str],
    _ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    match call {}
}

/// A collection method that projects its items. No method is one.
#[derive(Clone, Copy)]
pub(crate) enum ProjectionMethod {}

impl ProjectionMethod {
    pub(crate) fn from_name(_name: &str) -> Option<Self> {
        None
    }
}

pub(crate) fn collection_property_return(
    _owner: &ClassInfo,
    _receiver: Option<&PhpType>,
    projection: ProjectionMethod,
    _args: &[&str],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    match projection {}
}

pub(crate) fn carry_factory_count(
    _results: &mut [ResolvedType],
    _receiver: &[ResolvedType],
    _count: FactoryCount,
) {
}

pub(crate) fn fluent_factory_count(
    _receiver: &[ResolvedType],
    _method: &str,
    _first_arg: Option<&str>,
    _first_arg_type: &dyn Fn() -> Option<PhpType>,
    _ctx: &ResolutionCtx<'_>,
) -> Option<FactoryCount> {
    None
}

pub(crate) fn tag_static_factory_call(
    _results: &mut [ResolvedType],
    _method: &str,
    _first_arg: Option<&str>,
    _first_arg_type: &dyn Fn() -> Option<PhpType>,
    _ctx: &ResolutionCtx<'_>,
) {
}

pub(crate) fn resolve_factory_count_return(
    _receiver: &SubjectExpr,
    _method_name: &str,
    _owners: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<(Vec<Arc<ClassInfo>>, PhpType)> {
    None
}

pub(crate) fn resolve_factory_count_return_ast(
    _receiver: &Expression<'_>,
    _method_name: &str,
    _owners: &[ResolvedType],
    _content: &str,
    _ctx: &ResolutionCtx<'_>,
) -> Option<(Vec<Arc<ClassInfo>>, PhpType)> {
    None
}

/// The memo form-request rules are read through while one target is
/// resolved. There are no rules to memoise.
pub(crate) type RulesMemoGuard = ();

pub(crate) fn with_rules_memo(_scope: MemoScope) -> RulesMemoGuard {}

// ─── Symbol map ─────────────────────────────────────────────────────────────

pub(crate) fn emit_laravel_instantiation_spans<'a>(
    _class: &'a Expression<'a>,
    _class_text: &str,
    _args: &'a ArgumentList<'a>,
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn emit_laravel_function_call_spans<'a>(
    _name_clean: &str,
    _name_offset: u32,
    _argument_list: &'a ArgumentList<'a>,
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn emit_laravel_method_call_spans<'a>(
    _object: &'a Expression<'a>,
    _member_name: &str,
    _argument_list: &'a ArgumentList<'a>,
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn emit_laravel_route_group_spans<'a>(
    _object: &'a Expression<'a>,
    _member_name: &str,
    _argument_list: &'a ArgumentList<'a>,
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn emit_route_actions(
    _program: &Program<'_>,
    _route_file: bool,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_laravel_static_call_spans<'a>(
    _clean_subject: &str,
    _semantic_subject: &str,
    _member_name: &str,
    _argument_list: &'a ArgumentList<'a>,
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn emit_laravel_attribute_spans(
    _class_name: &str,
    _semantic_class_name: &str,
    _arg_list: &PartialArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_laravel_assignment_spans<'a>(
    _assign: &'a Assignment<'a>,
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn record_connection_property(_property: &Property<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_view_property(_property: &Property<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn connection_assignment_receiver<'ast, 'arena>(
    _assign: &'ast Assignment<'arena>,
) -> Option<&'ast Expression<'arena>> {
    None
}

pub(crate) fn canonical_view_name(name: &str) -> std::borrow::Cow<'_, str> {
    std::borrow::Cow::Borrowed(name)
}

pub(crate) fn resource_config_key(_kind: LaravelConfigResource, short_name: &str) -> String {
    short_name.to_string()
}

pub(crate) fn is_implicit_resource_name(_kind: LaravelConfigResource, _name: &str) -> bool {
    false
}

pub(crate) fn resource_from_config_key(_full_key: &str) -> Option<(LaravelConfigResource, &str)> {
    None
}

pub(crate) fn mentions_assignment(_map: &SymbolMap) -> bool {
    false
}

pub(crate) fn mentions_unguard(_map: &SymbolMap) -> bool {
    false
}

// ─── Navigation ─────────────────────────────────────────────────────────────

pub(crate) fn hover_command_own_param(
    _content: &str,
    _offset: usize,
    _name: &str,
    _is_option: bool,
) -> Option<Hover> {
    None
}

pub(crate) fn resolve_laravel_string_key(
    _backend: &Backend,
    _kind: &StringKeyKind,
    _key: &str,
    _uri: &str,
) -> Vec<Location> {
    Vec::new()
}

pub(crate) fn resolve_config_key_definition_fallback(
    _backend: &Backend,
    _uri: &str,
    _content: &str,
    _position: Position,
) -> Option<Location> {
    None
}

pub(crate) fn resolve_request_field_definition(
    _backend: &Backend,
    _uri: &str,
    _content: &str,
    _position: Position,
) -> Option<Location> {
    None
}

pub(crate) fn resolve_path_helper_definition(
    _backend: &Backend,
    _content: &str,
    _position: Position,
) -> Option<Location> {
    None
}

pub(crate) fn collect_path_helper_links(
    _backend: &Backend,
    _content: &str,
    _program: &Program<'_>,
) -> Vec<(usize, usize, PathBuf)> {
    Vec::new()
}

pub(crate) fn find_json_trans_references(
    _backend: &Backend,
    _uri: &str,
    _content: &str,
    _position: Position,
    _include_declaration: bool,
) -> Option<Vec<Location>> {
    None
}

pub(crate) fn find_config_references(
    _backend: &Backend,
    _uri: &str,
    _content: &str,
    _position: Position,
    _include_declaration: bool,
) -> Option<Vec<Location>> {
    None
}

pub(crate) fn find_route_registration_references(
    _backend: &Backend,
    _uri: &str,
    _content: &str,
    _position: Position,
    _include_declaration: bool,
) -> Option<Vec<Location>> {
    None
}

pub(crate) fn find_all_config_references(
    _backend: &Backend,
    _target_kind: &StringKeyKind,
    _target_key: &str,
    _snapshot: &[(String, Arc<SymbolMap>)],
    _include_declaration: bool,
) -> Vec<Location> {
    Vec::new()
}

pub(crate) fn queue_name_usages(
    _backend: &Backend,
    _uri: &str,
    _key: &str,
    _snapshot: &[(String, Arc<SymbolMap>)],
) -> Vec<Location> {
    Vec::new()
}

/// A model method used under a magic name. No method is.
pub(crate) enum EloquentMagicMember {}

impl EloquentMagicMember {
    pub(crate) fn use_name(&self) -> Atom {
        match *self {}
    }

    pub(crate) fn use_name_after_rename(&self, _new_name: &str) -> Option<String> {
        match *self {}
    }
}

// ─── Project facts ──────────────────────────────────────────────────────────

// ─── Startup and edits ──────────────────────────────────────────────────────

pub(crate) fn discover_laravel_resources(_backend: &Backend) {}

/// The translations, schema dumps and migrations a watched batch touched.
/// Without Laravel, none.
#[derive(Default)]
pub(crate) struct LaravelWatchedChanges;

impl LaravelWatchedChanges {
    pub(crate) fn is_empty(&self) -> bool {
        true
    }

    pub(crate) fn rebuild_schema(&mut self) {}
}

/// Sorts the events of a watched batch in a Laravel project, which this
/// never is.
pub(crate) enum LaravelWatchClassifier {}

impl LaravelWatchClassifier {
    pub(crate) fn new(_backend: &Backend, _root: &Path) -> Option<Self> {
        None
    }

    pub(crate) fn classify(
        &mut self,
        _change: &tower_lsp_server::gen_lsp_types::FileEvent,
        _is_open: bool,
        _filters: &crate::classmap_scanner::IndexFilters,
        _batch: &mut LaravelWatchedChanges,
    ) -> bool {
        match *self {}
    }
}

impl crate::diagnostics::unknown_members::UnknownMemberPass<'_> {
    pub(crate) fn eloquent_rejects_call(
        &self,
        _access: &crate::diagnostics::unknown_members::access::MemberAccessSite,
        _classes: &[Arc<ClassInfo>],
        _types: &[PhpType],
        _has_magic_call: impl Fn(usize) -> bool,
    ) -> bool {
        false
    }

    pub(crate) fn eloquent_rejects_missing_attributes(&self, _class: &ClassInfo) -> bool {
        false
    }
}

impl Backend {
    pub(crate) async fn run_laravel_startup(
        &self,
        _root: &Path,
        _progress: &crate::progress::ScanProgress,
    ) {
    }

    pub(crate) async fn build_template_index(&self, _indexing: crate::backend::StartupGuard) {}

    pub(crate) async fn build_laravel_indexes(&self) {}

    pub(crate) fn set_laravel_project(&self, _is_laravel: bool) {}

    pub(crate) fn set_runtime_permission_package(&self, _present: bool) {}

    pub(crate) fn clear_laravel_config_facts(&self) {}

    pub(crate) fn laravel_module_paths(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn rebuild_laravel_providers(&self) {}

    pub(crate) fn refresh_laravel_before_parse(&self, _uri: &str, _content: &str) {}

    pub(crate) fn refresh_laravel_after_parse(&self, _uri: &str, _content: &str) {}

    pub(crate) fn forget_laravel_runtime_config_keys(&self, _uri: &str) {}

    pub(crate) fn forget_laravel_file_contributions(&self, _uri: &str) {}

    pub(crate) fn forget_laravel_class_catalogs(&self) {}

    pub(crate) fn invalidate_laravel_string_keys(&self, _uri: &str, _content: &str) {}

    pub(crate) fn forget_laravel_keys_read_before(
        &self,
        _published: &[crate::parser::ast_publish::PreparedAstIndexUpdate],
        _evicted: &[String],
    ) {
    }

    pub(crate) fn refresh_laravel_after_reindex(
        &self,
        _changes: &[(
            String,
            std::path::PathBuf,
            tower_lsp_server::gen_lsp_types::FileChangeType,
        )],
        _classes_changed: bool,
    ) {
    }

    pub(crate) fn refresh_laravel_config_writes<'a>(
        &self,
        _maps: impl IntoIterator<Item = (&'a str, &'a SymbolMap)>,
    ) {
    }

    pub(crate) fn refresh_all_published_laravel_candidates(&self) -> bool {
        false
    }

    pub(crate) fn refresh_batch_laravel_candidates(
        &self,
        _prepared: &mut [crate::parser::ast_publish::PreparedAstIndexUpdate],
        _all_old_fqns: &[String],
        _all_new_fqns: &[String],
    ) -> Vec<(String, Arc<SymbolMap>)> {
        Vec::new()
    }

    pub(crate) fn note_indexed_pivot_relationships(
        &self,
        _updates: &[crate::parser::AstIndexUpdate],
    ) {
    }

    pub(crate) fn forget_watched_laravel_translations(&self, _changes: &LaravelWatchedChanges) {}

    pub(crate) fn note_watched_laravel_registry_file(
        &self,
        _uri: &str,
        _path: &Path,
        _batch: &mut LaravelWatchedChanges,
    ) {
    }

    pub(crate) fn apply_watched_laravel_registry_changes(&self, _changes: &LaravelWatchedChanges) {}

    pub(crate) fn apply_watched_laravel_schema_changes(
        &self,
        _root: &Path,
        _changes: &LaravelWatchedChanges,
    ) {
    }

    pub(crate) fn clear_morph_column_spans(&self) {}

    pub(crate) fn evict_morph_column_spans(&self, _uri: &str) {}

    pub(crate) fn morph_column_spans_for(
        &self,
        _uri: &str,
        _map: &Arc<SymbolMap>,
    ) -> Arc<Vec<crate::symbol_map::SymbolSpan>> {
        Arc::default()
    }

    // ─── Project facts ──────────────────────────────────────────────────

    pub(crate) fn laravel_strict_attributes(&self) -> bool {
        false
    }

    pub(crate) fn configured_auth_provider_models(&self) -> Arc<[String]> {
        Arc::from([])
    }

    pub(crate) fn container_alias_concrete_fqn(&self, _key: &str) -> Option<String> {
        None
    }

    pub(crate) fn container_make_class(
        &self,
        _owner: &ClassInfo,
        _key: &str,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<Arc<ClassInfo>> {
        None
    }

    pub(crate) fn container_make_classes_for_type(
        &self,
        _owner: &ClassInfo,
        _key_type: impl FnOnce() -> Option<PhpType>,
        _class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<Vec<Arc<ClassInfo>>> {
        None
    }

    pub(crate) fn facade_macro_concrete(&self, _target: &str) -> Option<String> {
        None
    }

    pub(crate) fn resolve_config_type(&self, _dotted_key: &str) -> Option<PhpType> {
        None
    }

    pub(crate) fn resolve_trans_type(&self, _key: &str) -> Option<PhpType> {
        None
    }

    pub(crate) fn cached_view_names(&self) -> Arc<[String]> {
        Arc::from([])
    }

    pub(crate) fn rate_limiter_location(&self, _name: &str) -> Option<Location> {
        None
    }

    pub(crate) fn is_missing_asset_name(&self, _kind: StringKeyKind, _key: &str) -> bool {
        false
    }

    pub(crate) fn view_string_literal_is_unknown(&self, _literal: &str) -> bool {
        false
    }

    // ─── Diagnostics ────────────────────────────────────────────────────

    // ─── Navigation ─────────────────────────────────────────────────────

    pub(crate) fn eloquent_array_entry_location(
        &self,
        _lookup: &crate::definition::member::MemberLookup<'_>,
        _declaring_fqn: &str,
        _entry_name: &str,
        _class: &ClassInfo,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn timestamp_constant_location(
        &self,
        _lookup: &crate::definition::member::MemberLookup<'_>,
        _model: &ClassInfo,
        _property_name: &str,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn macro_definition_location(&self, _fqn: &str, _name: &str) -> Option<Location> {
        None
    }

    pub(crate) fn eloquent_relation_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn validation_string_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn validation_string_hover(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Hover> {
        None
    }

    pub(crate) fn laravel_string_key_hover(
        &self,
        _kind: &StringKeyKind,
        _key: &str,
        _uri: &str,
    ) -> Option<(&'static str, String)> {
        None
    }

    pub(crate) fn try_model_property_hover(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Hover> {
        None
    }

    pub(crate) fn eloquent_magic_member_at(
        &self,
        _uri: &str,
        _offset: u32,
        _member_name: &str,
    ) -> Option<EloquentMagicMember> {
        None
    }

    pub(crate) fn eloquent_magic_references_batch(
        &self,
        members: &[&EloquentMagicMember],
        _restrict_to: Option<&std::collections::HashSet<Arc<str>>>,
    ) -> Vec<Vec<Location>> {
        members.iter().map(|member| match **member {}).collect()
    }

    pub(crate) fn is_eloquent_relationship_in(
        &self,
        _scope: &crate::references::member_scope::MemberScope,
        _member_name: &str,
    ) -> bool {
        false
    }

    pub(crate) fn find_laravel_macro_references(
        &self,
        _uri: &str,
        _span_start: u32,
        _name: &str,
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn append_laravel_macro_registration_locations(
        &self,
        _locations: &mut Vec<Location>,
        _name: &str,
        _targets: Option<&crate::references::member_scope::MemberScope>,
    ) {
    }

    pub(crate) fn append_unique_laravel_macro_registration_location(
        &self,
        _locations: &mut Vec<Location>,
        _name: &str,
    ) {
    }

    pub(crate) fn collect_macro_declaring_targets(
        &self,
        _seed_fqns: &[String],
        _member_name: &str,
    ) -> Option<Vec<String>> {
        None
    }

    pub(crate) fn shared_route_action(&self, _classes: &[String], _method: &str) -> bool {
        false
    }

    pub(crate) fn laravel_route_method_lenses(
        &self,
        _class: &ClassInfo,
    ) -> Vec<crate::code_lens::MethodLens> {
        Vec::new()
    }

    pub(crate) fn push_laravel_related_lenses(
        &self,
        _uri: &str,
        _class: &ClassInfo,
        _index: &crate::text_position::LineIndex,
        _lenses: &mut Vec<tower_lsp_server::gen_lsp_types::CodeLens>,
    ) {
    }

    // ─── Completion ─────────────────────────────────────────────────────

    pub(crate) fn model_property_completion(
        &self,
        _sc: &StringCallContext,
        _param_type: &PhpType,
        _ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn view_string_completion(
        &self,
        _sc: &StringCallContext,
        _param_type: &PhpType,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_command_param_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _file_ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_eloquent_model_attribute_completion(
        &self,
        _content: &str,
        _position: Position,
        _ctx: &crate::types::FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_eloquent_string_completion(
        &self,
        _content: &str,
        _position: Position,
        _ctx: &crate::types::FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_laravel_route_controller_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_laravel_route_action_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_laravel_string_key_completion_in_file(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _file_ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_morph_column_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_path_helper_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_request_input_key_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &crate::types::FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_route_param_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _file_ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_translation_argument_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_validation_string_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &crate::types::FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    // ─── Code actions and diagnostics run as function pointers ──────────

    pub(crate) fn collect_create_missing_route_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &tower_lsp_server::gen_lsp_types::CodeActionParams,
        _out: &mut Vec<tower_lsp_server::gen_lsp_types::CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_insert_translation_key_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &tower_lsp_server::gen_lsp_types::CodeActionParams,
        _out: &mut Vec<tower_lsp_server::gen_lsp_types::CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_eloquent_query_diagnostics(
        &self,
        _ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
    ) {
    }

    pub(crate) fn collect_mass_assignment_diagnostics(
        &self,
        _ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
    ) {
    }

    pub(crate) fn collect_validation_string_diagnostics(
        &self,
        _ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
    ) {
    }

    pub(crate) fn collect_invalid_command_param_diagnostics(
        &self,
        _ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
    ) {
    }

    pub(crate) fn resolve_laravel_search_name(
        _target_class: &ClassInfo,
        _lookup_class: &ClassInfo,
        _effective_name: &str,
        _class_loader: &ResolvedClassLoader<'_>,
        _cache: Option<&ResolvedClassCache>,
    ) -> Option<(String, ClassInfo, String)> {
        None
    }
}

/// What the project declares for the Laravel kinds of string key: nothing
/// is judged without the Laravel support.
pub(crate) struct LaravelDeclaredKeys<'a>(std::marker::PhantomData<&'a ()>);

impl<'a> LaravelDeclaredKeys<'a> {
    pub(crate) fn enumerate(
        _backend: &'a Backend,
        _names: impl Fn(&dyn Fn(StringKeyKind) -> bool) -> bool,
    ) -> Self {
        Self(std::marker::PhantomData)
    }

    pub(crate) fn judge(
        &self,
        _kind: StringKeyKind,
        _key: &str,
    ) -> crate::diagnostics::string_keys::Verdict {
        None
    }

    pub(crate) fn gate_ability_problem(
        &self,
        _ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _ability: &str,
        _span_start: u32,
    ) -> Option<String> {
        None
    }
}
