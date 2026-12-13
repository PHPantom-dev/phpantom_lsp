//! The seam of a build without the `tempest` feature: the items and
//! `Backend` methods Tempest support exports, with the same signatures,
//! finding nothing.
//!
//! No project is a Tempest project, so no file is a view, no route
//! attribute is recorded, and the lookups are never asked about either.

use std::sync::Arc;

use mago_syntax::cst::{Class, FunctionCall, Identifier};
use tower_lsp_server::gen_lsp_types::{
    CompletionItem, CompletionResponse, Definition, Hover, Location, Position,
};

use crate::Backend;
use crate::completion::named_args::NamedArgContext;
use crate::completion::source::code_context::CodeContext;
use crate::symbol_map::SymbolMap;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::template::source_map::TemplateSourceMap;
use crate::types::FileContext;

/// The variables a view's renders pass it. There is none.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Scope {}

/// What a file's symbol map records for Tempest's router: nothing.
#[derive(Clone, Debug, Default)]
pub(crate) struct FileRoutes;

impl FileRoutes {
    pub(crate) fn declares_routes(&self) -> bool {
        false
    }

    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        0
    }
}

#[derive(Default)]
pub(crate) struct FileRoutesBuilder;

impl FileRoutesBuilder {
    pub(crate) fn finish(self) -> FileRoutes {
        FileRoutes
    }
}

pub(crate) fn is_view(_uri: &str) -> bool {
    false
}

pub(crate) fn record_route_attributes(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_function_call(
    _call: &FunctionCall<'_>,
    _name: &Identifier<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

impl Backend {
    pub(crate) fn is_tempest_project(&self) -> bool {
        false
    }

    pub(crate) fn set_is_tempest(&self, _is_tempest: bool) {}

    pub(crate) fn set_is_tempest_database(&self, _is_tempest_database: bool) {}

    pub(crate) fn is_tempest_view(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn lower_tempest_view(
        &self,
        _uri: &str,
        _content: &str,
    ) -> Option<(String, TemplateSourceMap, Option<Arc<Scope>>)> {
        None
    }

    pub(crate) fn tempest_lowering_is_stale(
        &self,
        _uri: &str,
        _scope: Option<&Arc<Scope>>,
    ) -> bool {
        false
    }

    pub(crate) fn refresh_tempest_inference(&self) {}

    pub(crate) fn affects_tempest_inference(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn refresh_tempest_inference_after_edit(&self, _uri: &str) {}

    pub(crate) fn note_tempest_php_change(&self, _uri: &str) {}

    pub(crate) fn invalidate_tempest_views(&self) {}

    pub(crate) fn tempest_source_completion(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn tempest_view_named_completions(
        &self,
        _uri: &str,
        _context: &NamedArgContext,
        _content: &str,
        _position: Position,
        _file: &FileContext,
    ) -> Option<Vec<CompletionItem>> {
        None
    }

    pub(crate) fn tempest_route_named_completions(
        &self,
        _context: &NamedArgContext,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
    ) -> Option<Vec<CompletionItem>> {
        None
    }

    pub(crate) fn tempest_model_property_named_completions(
        &self,
        _context: &NamedArgContext,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
    ) -> Option<Vec<CompletionItem>> {
        None
    }

    pub(crate) fn tempest_model_property_string_completion(
        &self,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn tempest_route_string_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn tempest_path_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _ctx: &FileContext,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn tempest_view_argument_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn tempest_route_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn tempest_model_property_definition(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn tempest_view_definition(
        &self,
        _uri: &str,
        _name: &str,
        _relative: bool,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn tempest_view_references(
        &self,
        _uri: &str,
        _name: &str,
        _relative: bool,
        _snapshot: &[(String, Arc<SymbolMap>)],
        _include_declaration: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn tempest_view_argument_hover(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
    ) -> Option<Hover> {
        None
    }

    pub(crate) fn tempest_source_hover(&self, _uri: &str, _position: Position) -> Option<Hover> {
        None
    }

    pub(crate) fn tempest_component_definition(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<Definition> {
        None
    }

    pub(crate) fn tempest_route_parameter_scopes(
        &self,
        _map: &SymbolMap,
        _content: &str,
        _name: &str,
        _scope: u32,
    ) -> Vec<u32> {
        Vec::new()
    }

    pub(crate) fn extend_tempest_route_parameter_references(
        &self,
        _uri: &str,
        _name: &str,
        _scope: u32,
        _locations: &mut Vec<Location>,
    ) {
    }
}
