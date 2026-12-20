//! The seam of a build without the `wordpress` feature: the items and
//! `Backend` methods WordPress support exports, with the same signatures,
//! finding nothing.
//!
//! No hook span is ever recorded, so the hook lookups are never asked about
//! one; they answer as for a name nothing fires or uses.

use std::path::{Path, PathBuf};

use mago_syntax::cst::ArgumentList;
use tower_lsp_server::gen_lsp_types::{CompletionResponse, DocumentHighlight, Location, Position};

use crate::Backend;
use crate::ci_map::CiMap;
use crate::completion::source::code_context::CodeContext;
use crate::php_type::PhpType;
use crate::symbol_map::{SymbolMap, SymbolSpan};
use crate::type_engine::type_ops::call_site_returns::CallArgs;
use crate::types::FunctionInfo;

/// A WordPress function whose arguments decide its return type. There is
/// none.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WordPressFunction {}

pub(crate) fn classify_call_site_function(_name: &str) -> Option<WordPressFunction> {
    None
}

pub(crate) fn call_site_return_type(
    function: WordPressFunction,
    _args: &CallArgs<'_>,
) -> Option<PhpType> {
    match function {}
}

pub(crate) fn hook_span(
    _written: &str,
    _argument_list: &ArgumentList<'_>,
    _content: &str,
) -> Option<SymbolSpan> {
    None
}

pub(crate) fn callable_parameters(_name: &str) -> &'static [(usize, &'static str)] {
    &[]
}

pub(crate) fn compares_callback(_name: &str) -> bool {
    false
}

pub(crate) fn emit_callback_entry_spans(
    _name: &str,
    _argument_list: &ArgumentList<'_>,
    _content: &str,
    _spans: &mut Vec<SymbolSpan>,
) {
}

pub(crate) fn is_hook_pattern(_key: &str) -> bool {
    false
}

pub(crate) fn is_valid_hook_name(_name: &str) -> bool {
    false
}

pub(crate) fn function_file_outranks(_new: &Path, _existing: &Path) -> bool {
    false
}

pub(crate) fn is_script_loader_noops_uri(_uri: &str) -> bool {
    false
}

/// The WordPress stubs among the stub files. They are never recognised.
pub(crate) enum WordPressStubs {}

impl WordPressStubs {
    pub(crate) fn apply(&self, _path: &Path, _function: &mut FunctionInfo) {
        match *self {}
    }
}

impl Backend {
    pub(crate) fn wordpress_stubs(&self, _classes: &CiMap<PathBuf>) -> Option<WordPressStubs> {
        None
    }

    pub(crate) fn sync_wordpress_constants(&self, _stubs_declare_wordpress: bool) {}

    pub(crate) fn note_wordpress_hooks(&self, _uri: &str, _map: &SymbolMap) {}

    pub(crate) fn forget_wordpress_hooks(&self, _uri: &str) {}

    pub(crate) fn holds_wordpress_hooks(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn forget_wordpress_dependency_hooks(&self) {}

    pub(crate) fn note_wordpress_template_renders(&self, _uri: &str, _map: &SymbolMap) {}

    pub(crate) fn forget_wordpress_template_renders(&self, _uri: &str) {}

    pub(crate) fn forget_wordpress_template_variables(&self) {}

    pub(crate) fn wordpress_template_variable_names(&self, _uri: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn wordpress_template_variables_seed(&self, _uri: &str) -> Vec<(String, PhpType)> {
        Vec::new()
    }

    pub(crate) fn wordpress_template_variable_type(
        &self,
        _uri: &str,
        _name: &str,
    ) -> Option<PhpType> {
        None
    }

    pub(crate) fn wordpress_template_variable_definitions(
        &self,
        _uri: &str,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn wordpress_hook_is_external(&self, _key: &str) -> bool {
        false
    }

    pub(crate) fn wordpress_hook_definitions(&self, _key: &str) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn wordpress_hook_references(
        &self,
        _key: &str,
        _include_declaration: bool,
        _literal_only: bool,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn wordpress_hook_highlights(
        &self,
        _map: &SymbolMap,
        _content: &str,
        _key: &str,
    ) -> Vec<DocumentHighlight> {
        Vec::new()
    }

    pub(crate) fn wordpress_hook_detail(&self, _key: &str) -> String {
        String::new()
    }

    pub(crate) fn try_wordpress_hook_completion(
        &self,
        _uri: &str,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        None
    }
}
