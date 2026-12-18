//! The seam of a build without the `laravel` feature: the items and
//! `Backend` methods Blade support exports, with the same signatures,
//! finding nothing.
//!
//! No file is a Blade template, so the template paths the core takes for
//! one are never reached with one; they answer as for a plain PHP file.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tower_lsp_server::gen_lsp_types::{Diagnostic, Range, TextEdit};

use crate::completion::use_edit::{UseBlockInfo, analyze_use_block};
use crate::template::source_map::TemplateSourceMap;

// ─── Names ──────────────────────────────────────────────────────────────────

/// Whether `name` is a function the lowering declared for itself rather
/// than one the template wrote.  Only the wrapper any template's body sits
/// in is.
pub fn is_synthetic_function(name: &str) -> bool {
    name == crate::template::WRAPPER_FUNCTION
}

pub fn is_scope_class(_name: &str) -> bool {
    false
}

pub fn is_blade_file(_uri: &str) -> bool {
    false
}

pub fn discover_view_paths(_workspace_root: &Path) -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn with_marker_stubs(
    index: crate::ci_map::CiMap<&'static str>,
) -> crate::ci_map::CiMap<&'static str> {
    index
}

pub(crate) fn forwards_scope(_name: &str) -> bool {
    false
}

/// The name space a Blade block name lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Section,
    Stack,
}

/// The variables a template's renders give it.  No template has any.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BladeScope {}

// ─── Imports ────────────────────────────────────────────────────────────────

pub(crate) fn analyze_blade_use_block(
    template: &str,
    _map: Option<&TemplateSourceMap>,
) -> UseBlockInfo {
    analyze_use_block(template)
}

pub(crate) fn find_use_directive(
    _template: &str,
    _fqn: &str,
    _alias: &str,
) -> Option<std::ops::Range<usize>> {
    None
}

pub(crate) fn collect_use_directive_edits(
    _content: &str,
    _moved: &dyn Fn(&str) -> Option<String>,
    _edits: &mut Vec<TextEdit>,
) {
}

pub(crate) fn range_touches_template_import(
    _template: &str,
    _range: &Range,
    _unused: &[Diagnostic],
) -> bool {
    false
}

pub(crate) fn build_use_directive_deletion_edit(
    _template: &str,
    _range: &Range,
    _removed_import_lines: &HashSet<usize>,
    _all_removed_ranges: &[Range],
) -> Option<TextEdit> {
    None
}

// ─── Formatting ─────────────────────────────────────────────────────────────

pub mod formatting {
    //! Blade formatting, which has no template to format.

    use std::path::Path;
    use std::sync::atomic::AtomicBool;

    use tower_lsp_server::gen_lsp_types::FormattingOptions;

    use crate::Backend;
    use crate::composer;
    use crate::config::FormattingConfig;

    /// How a Blade template is formatted: not at all.
    #[derive(Debug)]
    pub struct BladeFormattingStrategy;

    impl BladeFormattingStrategy {
        pub fn is_disabled(&self) -> bool {
            true
        }

        pub fn describe(&self) -> &'static str {
            "formatting disabled"
        }
    }

    /// The options a template is reindented with.
    #[derive(Debug, Clone, Default)]
    pub struct BladeFormatOptions;

    pub fn cli_options(_indent: String) -> BladeFormatOptions {
        BladeFormatOptions
    }

    pub fn options_from_lsp(_options: &FormattingOptions) -> BladeFormatOptions {
        BladeFormatOptions
    }

    pub fn resolve_blade_strategy(
        _workspace_root: Option<&Path>,
        _config: &FormattingConfig,
        _composer_json: Option<&composer::ComposerPackage>,
        _bin_dir: Option<&str>,
        _php_version: crate::types::PhpVersion,
    ) -> BladeFormattingStrategy {
        BladeFormattingStrategy
    }

    pub fn format_blade_content(
        _strategy: &BladeFormattingStrategy,
        _content: &str,
        _file_path: &Path,
        _workspace_root: Option<&Path>,
        _config: &FormattingConfig,
        _options: &BladeFormatOptions,
        _cancelled: &AtomicBool,
    ) -> Result<Option<String>, String> {
        Ok(None)
    }

    pub(crate) fn uses_blade_formatter(_workspace_root: &Path) -> bool {
        false
    }

    impl Backend {
        pub(crate) fn resolve_blade_formatting_strategy(&self) -> BladeFormattingStrategy {
            BladeFormattingStrategy
        }

        pub(crate) fn format_blade_content(
            &self,
            _strategy: &BladeFormattingStrategy,
            _file_path: &Path,
            _content: &str,
            _options: &BladeFormatOptions,
            _cancelled: &AtomicBool,
        ) -> Result<Option<String>, String> {
            Ok(None)
        }
    }
}

// ─── Backend ────────────────────────────────────────────────────────────────

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{
    CodeActionParams, CodeActionResponse, CompletionResponse, DocumentSymbol, FoldingRange, Hover,
    Location, Position,
};

use crate::Backend;

impl crate::symbol_map::SymbolMap {
    pub(crate) fn renders_named_view(&self) -> bool {
        false
    }
}

impl Backend {
    pub(crate) fn is_blade_file(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn blade_template_content(&self, _uri: &str) -> Option<Arc<String>> {
        None
    }

    pub(crate) fn note_blade_language(&self, _uri: &str, _language_id: &str) {}

    pub(crate) fn forget_blade_uri(&self, _uri: &str) {}

    pub(crate) fn multi_file_class_names_in(&self, _uri: &str) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn multi_file_class_uri(&self, _name: &str) -> Option<String> {
        None
    }

    pub(crate) fn lower_blade_template(
        &self,
        _uri: &str,
        _content: &str,
    ) -> Option<crate::parser::TemplateLowering> {
        None
    }

    pub(crate) fn is_stale_blade_scope(&self, _uri: &str, scope: &BladeScope) -> bool {
        match *scope {}
    }

    pub(crate) fn refresh_blade_injected_vars(&self) {}

    pub(crate) fn refresh_blade_inference_for_caller(&self, _caller_uri: &str) {}

    pub(crate) fn reinfer_blade_and_its_renders(&self, _uri: &str, _content: &str) {}

    pub(crate) fn missing_view_file(&self, _view_key: &str) -> Option<PathBuf> {
        None
    }

    pub(crate) fn livewire_component_location(&self, _name: &str) -> Option<Location> {
        None
    }

    pub(crate) fn blade_block_definitions(
        &self,
        _uri: &str,
        _kind: BlockKind,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn blade_block_references(
        &self,
        _uri: &str,
        _kind: BlockKind,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn blade_component_tag_definition(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<Location> {
        None
    }

    pub(crate) fn blade_echo_delimiter_definition(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<Option<Location>> {
        None
    }

    pub(crate) fn blade_echo_delimiter_hover(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<Hover> {
        None
    }

    pub(crate) fn blade_component_hover(&self, _uri: &str, _position: Position) -> Option<Hover> {
        None
    }

    pub(crate) fn blade_outline_symbols(&self, _uri: &str) -> Vec<DocumentSymbol> {
        Vec::new()
    }

    pub(crate) fn blade_semantic_tokens(
        &self,
        _content: &str,
    ) -> Vec<crate::semantic_tokens::AbsoluteToken> {
        Vec::new()
    }

    pub(crate) fn push_blade_native_folds(&self, _uri: &str, _ranges: &mut Vec<FoldingRange>) {}

    pub(crate) fn blade_directive_prefix_at(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<String> {
        None
    }

    pub(crate) fn complete_blade_directive(&self, _prefix: &str) -> CompletionResponse {
        CompletionResponse::CompletionItemList(Vec::new())
    }

    pub(crate) fn blade_component_completion(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn blade_wire_completion(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn blade_aware_completion(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn blade_block_name_completion(
        &self,
        _uri: &str,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn collect_create_missing_component_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_add_component_prop_actions(
        &self,
        _uri: &str,
        _content: &str,
        _params: &CodeActionParams,
        _out: &mut Vec<CodeActionResponse>,
    ) {
    }

    pub(crate) fn collect_blade_call_site_diagnostics(
        &self,
        _ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        _uri: &str,
        _content: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_blade_signature_diagnostics(
        &self,
        _ctx: &crate::diagnostics::helpers::FileDiagnosticContext,
        _uri: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_blade_directive_diagnostics(
        &self,
        _uri: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_blade_component_tag_diagnostics(
        &self,
        _uri: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_blade_unknown_component_diagnostics(
        &self,
        _uri: &str,
        _out: &mut Vec<Diagnostic>,
    ) {
    }

    pub(crate) fn collect_blade_wire_diagnostics(&self, _uri: &str, _out: &mut Vec<Diagnostic>) {}

    pub(crate) fn collect_blade_section_diagnostics(&self, _uri: &str, _out: &mut Vec<Diagnostic>) {
    }
}
