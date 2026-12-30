//! The seam of a build without the `twig` feature: the items and `Backend`
//! methods Twig support exports, with the same signatures, finding nothing.
//!
//! No project uses Twig and no file is a template, so the extraction walk
//! records nothing for Twig, no span of a Twig kind is ever emitted, and
//! the lookups are never asked about one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::config::FormattingConfig;
use crate::formatting::FormattingStrategy;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::{ReceiverClass, StringKeyKind, SymbolSpan};
use crate::template::TemplateFormatOptions;

/// What a file's symbol map records for Twig: nothing.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileFacts;

impl FileFacts {
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        0
    }
}

/// The filters and functions the project can use: none.
pub(crate) struct TwigCallables;

impl TwigCallables {
    pub(crate) fn declares(&self, _kind: StringKeyKind, _name: &str) -> Option<bool> {
        None
    }
}

pub(crate) fn is_twig_uri(_uri: &str) -> bool {
    false
}

pub(crate) fn is_twig_path(_path: &Path) -> bool {
    false
}

pub(crate) fn is_template_candidate_uri(_uri: &str) -> bool {
    false
}

pub(crate) fn is_template_candidate_path(_path: &Path) -> bool {
    false
}

pub(crate) fn looks_like_template_name(_name: &str) -> bool {
    false
}

pub(crate) fn is_twig_variable_name(_name: &str) -> bool {
    false
}

pub(crate) fn emit_twig_callable_attributes(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn emit_twig_callable_instantiation(
    _class: &Expression<'_>,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn emit_twig_global_declarations(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn note_twig_loader_class(_class: &Class<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_template_action_context(_method: &Method<'_>, _ctx: &mut ExtractionCtx<'_>) {}

pub(crate) fn record_twig_email_context(
    _object: &Expression<'_>,
    _argument_list: &ArgumentList<'_>,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn record_twig_render_context(
    _receiver: ReceiverClass,
    _object: &Expression<'_>,
    _member_name: &str,
    _argument_list: &ArgumentList<'_>,
    _template_start: usize,
    _ctx: &mut ExtractionCtx<'_>,
) {
}

pub(crate) fn discover_twig_templates(
    _backend: &Backend,
    _workspace_root: &Path,
    _path_filters: &[PathBuf],
) -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn format_twig_content(
    _strategy: &FormattingStrategy,
    _content: &str,
    _file_path: &Path,
    _workspace_root: Option<&Path>,
    _config: &FormattingConfig,
    _options: &TemplateFormatOptions,
    _cancelled: &AtomicBool,
) -> Result<Option<String>, String> {
    Ok(None)
}

impl Backend {
    pub(crate) fn is_twig_project(&self) -> bool {
        false
    }

    pub(crate) fn set_is_twig(&self, _is_twig: bool) {}

    pub(crate) fn is_twig_template_uri(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn is_twig_template_name(&self, _name: &str) -> bool {
        false
    }

    pub(crate) fn twig_template_file(&self, _name: &str) -> Option<PathBuf> {
        None
    }

    pub(crate) fn twig_has_seen(&self, _path: &Path) -> bool {
        true
    }

    pub(crate) fn record_twig_source(&self, _uri: &str, _content: &str) -> bool {
        false
    }

    pub(crate) fn note_twig_sources<'a>(&self, _sources: impl Iterator<Item = (&'a str, &'a str)>) {
    }

    pub(crate) fn remove_twig_source(&self, _uri: &str) -> bool {
        false
    }

    pub(crate) fn refresh_other_twig_templates(&self, _uri: &str) {}

    pub(crate) fn twig_template_names(&self) -> Option<Vec<String>> {
        None
    }

    pub(crate) fn rediagnose_template_namers(&self, _before: Option<Vec<String>>) {}

    pub(crate) fn twig_template_spans(
        &self,
        _uri: &str,
        _content: &str,
        _is_symfony: bool,
    ) -> Vec<SymbolSpan> {
        Vec::new()
    }

    pub(crate) fn twig_template_completion(
        &self,
        _uri: &str,
        _content: &str,
        _cursor: usize,
        _position: Position,
    ) -> Option<CompletionResponse> {
        None
    }

    pub(crate) fn twig_callables(&self) -> Arc<TwigCallables> {
        Arc::new(TwigCallables)
    }

    pub(crate) fn forget_vendor_twig_callables(&self) {}

    #[cfg(feature = "laravel")]
    pub(crate) fn twig_callable_names(&self, _kind: StringKeyKind) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn twig_callable_definitions(
        &self,
        _kind: StringKeyKind,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn twig_callable_detail(&self, _kind: StringKeyKind, _name: &str) -> String {
        String::new()
    }

    pub(crate) fn twig_block_definitions(
        &self,
        _uri: &str,
        _offset: Option<usize>,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn twig_block_references(
        &self,
        _uri: &str,
        _offset: Option<usize>,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn twig_block_detail(
        &self,
        _uri: &str,
        _offset: Option<usize>,
        _name: &str,
    ) -> String {
        String::new()
    }

    pub(crate) fn twig_variable_definitions(
        &self,
        _uri: &str,
        _offset: Option<usize>,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn twig_variable_references(
        &self,
        _uri: &str,
        _offset: Option<usize>,
        _name: &str,
    ) -> Vec<Location> {
        Vec::new()
    }

    pub(crate) fn twig_variable_detail(
        &self,
        _uri: &str,
        _offset: Option<usize>,
        _name: &str,
    ) -> String {
        String::new()
    }

    pub(crate) fn format_twig_content(
        &self,
        _strategy: &FormattingStrategy,
        _file_path: &Path,
        _content: &str,
        _options: &TemplateFormatOptions,
        _cancelled: &AtomicBool,
    ) -> Result<Option<String>, String> {
        Ok(None)
    }

    pub(crate) fn twig_attribute_hover(
        &self,
        _uri: &str,
        _content: &str,
        _offset: usize,
    ) -> Option<Hover> {
        None
    }

    pub(crate) fn twig_attribute_definitions(
        &self,
        _uri: &str,
        _content: &str,
        _offset: usize,
    ) -> Vec<Location> {
        Vec::new()
    }
}
