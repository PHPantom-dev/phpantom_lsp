//! The seam of a build without the `doctrine` feature: the items and
//! `Backend` methods Doctrine support exports, with the same signatures,
//! finding nothing.
//!
//! No mapping file is indexed, the extraction walk records no DQL and no
//! entity field, no value is ever a query builder carrying its DQL, and no
//! repository gains magic finders.

#![allow(unused_imports)]

use std::sync::Arc;

use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::ResolvedClassLoader;
use crate::completion::source::code_context::CodeContext;
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::diagnostics::unknown_members::UnknownMemberPass;
use crate::diagnostics::unknown_members::access::MemberAccessSite;
use crate::php_type::PhpType;
use crate::symbol_map::SymbolMap;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::type_engine::resolver::{ResolutionCtx, VarResolutionCtx};
use crate::type_engine::variable::forward_walk::{ForwardWalkCtx, ScopeState};
use crate::types::*;
use crate::virtual_members::ResolvedClassCache;

/// What a file's symbol map records for Doctrine: nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FileFacts;

impl FileFacts {
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        0
    }

    pub(crate) fn has_dql_names(&self) -> bool {
        false
    }
}

/// What the walk keeps for Doctrine while it reads a file: nothing.
pub(crate) struct ExtractionState<'a>(std::marker::PhantomData<&'a ()>);

impl ExtractionState<'_> {
    pub(crate) fn new(_enabled: bool) -> Self {
        Self(std::marker::PhantomData)
    }

    pub(crate) fn finish(self) -> FileFacts {
        FileFacts
    }
}

pub(crate) mod query {
    /// The DQL a query builder has built.  No value carries one.
    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub struct QueryBuilderState {
        pub(in crate::doctrine) never: std::convert::Infallible,
    }
}

pub(crate) fn note_dql_body<'a>(
    _scope_start: u32,
    _statements: &'a [Statement<'a>],
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn note_dql_method<'a>(
    _scope_start: u32,
    _method: &'a Method<'a>,
    _ctx: &mut ExtractionCtx<'a>,
) {
}

pub(crate) fn note_builder_assignment(_assign: &Assignment<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_dql_call<'a>(
    _object: &'a Expression<'a>,
    _method: &str,
    _method_start: u32,
    _arguments: &'a ArgumentList<'a>,
    _ctx: &mut ExtractionCtx<'a>,
    _scope_start: u32,
) {
}

pub(crate) fn record_dql_instantiation(
    _class: &Expression<'_>,
    _arguments: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
    _scope_start: u32,
) {
}

pub(crate) fn record_dql_passes<'a>(
    _method_start: u32,
    _arguments: &'a ArgumentList<'a>,
    _ctx: &mut ExtractionCtx<'a>,
    _scope_start: u32,
) {
}

pub(crate) fn finish_dql(_ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_entity_field_spans(
    _object: &Expression<'_>,
    _method: &str,
    _arguments: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn process_dql_builder_call<'b>(
    _expr: &'b Expression<'b>,
    _scope: &mut ScopeState,
    _ctx: &ForwardWalkCtx<'_>,
) {
}

pub(crate) fn managed_entity_classes(
    _receivers: Vec<Arc<ClassInfo>>,
    _class_loader: &ResolvedClassLoader<'_>,
    _cache: &ResolvedClassCache,
) -> Vec<Arc<ClassInfo>> {
    Vec::new()
}

pub(crate) fn managed_entity_names(
    _receiver: &PhpType,
    _local_classes: &[Arc<ClassInfo>],
    _class_loader: &ResolvedClassLoader<'_>,
    _cache: &ResolvedClassCache,
) -> Vec<String> {
    Vec::new()
}

pub(crate) fn association_targets(
    _receivers: Vec<Arc<ClassInfo>>,
    _field: &str,
    _class_loader: &ResolvedClassLoader<'_>,
    _cache: Option<&ResolvedClassCache>,
) -> Vec<Arc<ClassInfo>> {
    Vec::new()
}

pub(crate) fn dql_builder_alias_entities(
    state: &query::QueryBuilderState,
    _alias: &str,
    _ctx: &ResolutionCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    match state.never {}
}

pub(crate) fn query_at_call(
    _method_name: &str,
    _text_args: &str,
    _receiver: &[ResolvedType],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn repository_at_call(
    _owner: &ClassInfo,
    _method_name: &str,
    _args: &[&str],
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn builder_returned_by(
    _owner: &ClassInfo,
    _method: &MethodInfo,
    _declared: &PhpType,
    _ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    None
}

pub(crate) fn try_resolve_create_query_type(
    _owner: &ClassInfo,
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_query_result_type(
    _method_name: &str,
    _receiver: &[ResolvedType],
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_dql_builder_call(
    _method_name: &str,
    _receiver: &[ResolvedType],
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

pub(crate) fn try_resolve_builder_owner_call(
    _owner: &ClassInfo,
    _receiver: &[ResolvedType],
    _method_name: &str,
    _argument_list: &ArgumentList<'_>,
    _ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    None
}

impl Backend {
    pub(crate) fn with_confirmed_dql(
        &self,
        _uri: &str,
        published: Arc<SymbolMap>,
    ) -> Arc<SymbolMap> {
        published
    }

    pub(crate) fn retire_confirmed_dql_maps(&self) {}

    pub(crate) fn try_entity_field_completion(
        &self,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_dql_field_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn try_dql_entity_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn collect_dql_syntax_diagnostics(
        &self,
        _ctx: &FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }
}

impl UnknownMemberPass<'_> {
    pub(crate) fn doctrine_rejects_call(
        &self,
        _base: &[Arc<ClassInfo>],
        _classes: &[Arc<ClassInfo>],
        _has_magic_call: impl Fn(usize) -> bool,
    ) -> bool {
        false
    }

    pub(crate) fn report_unmapped_field(
        &self,
        _access: &MemberAccessSite,
        _classes: &[Arc<ClassInfo>],
        _out: &mut Vec<Diagnostic>,
    ) {
    }
}
