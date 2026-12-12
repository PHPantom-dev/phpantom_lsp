//! The seam of a build without the `inertia` feature: the items and
//! `Backend` methods Inertia support exports, with the same signatures,
//! finding nothing.
//!
//! No call is recognised as rendering a page, so no page span is ever
//! recorded, and the page lookups are never asked about one.

use std::path::PathBuf;
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{CompletionResponse, Position};

use crate::Backend;
use crate::completion::source::code_context::CodeContext;
use crate::types::FileContext;

pub(crate) fn is_render_call(_clean_subject: &str, _member_name: &str) -> bool {
    false
}

pub(crate) fn is_render_function(_name: &str) -> bool {
    false
}

pub(crate) const ROUTE_PAGE_ARG: usize = 1;

pub(crate) fn is_route_call(_clean_subject: &str, _member_name: &str) -> bool {
    false
}

/// The Inertia page directories. There are none.
#[derive(Default)]
pub(crate) struct InertiaPages;

impl InertiaPages {
    pub(crate) fn page_file(&self, _name: &str) -> Option<PathBuf> {
        None
    }

    pub(crate) fn has_page(&self, _name: &str) -> Option<bool> {
        None
    }

    pub(crate) fn page_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn new_page_file(&self, _name: &str) -> Option<PathBuf> {
        None
    }
}

impl Backend {
    pub(crate) fn inertia_pages(&self) -> Arc<InertiaPages> {
        Arc::default()
    }

    pub(crate) fn inertia_prop_completion(
        &self,
        _content: &str,
        _position: Position,
        _code: &CodeContext<'_>,
        _ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        None
    }
}
