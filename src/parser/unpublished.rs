//! A file parsed for one consumer, without the indexes learning of it.
//!
//! [`Backend::update_ast`] publishes what it parses, and what is published
//! decides what other files are judged by: a trait's `$this`, for one, takes
//! the type of every indexed class that uses the trait.  A command-line run
//! limited to part of a project has to read the odd file outside its
//! selection without that, so it parses the file into an
//! [`UnpublishedFile`] and resolves its code against
//! [`Backend::unpublished_file_context`].

use std::sync::Arc;

use crate::Backend;
use crate::backend::file_access::namespace_and_spans;
use crate::symbol_map::SymbolMap;
use crate::types::{ClassInfo, FileContext, FunctionInfo, ReparsedFile};

use super::AstIndexParseResult;

/// The parse of a file that no index holds.
pub(crate) struct UnpublishedFile {
    /// The text the parse read: a template's virtual PHP, else the source.
    pub(crate) text: Arc<String>,
    pub(crate) symbol_map: Arc<SymbolMap>,
    /// The file's names and imports, without its declarations.
    scope: FileContext,
    classes: Vec<Arc<ClassInfo>>,
    functions: Vec<FunctionInfo>,
}

impl Backend {
    /// Parse `content`, the text of `uri`, without publishing anything.
    /// `None` when the parser cannot read it.
    pub(crate) fn parse_unpublished(&self, uri: &str, content: String) -> Option<UnpublishedFile> {
        let AstIndexParseResult::Update(update) =
            self.parse_ast_index_update_for_index(uri, &content)
        else {
            return None;
        };
        let update = *update;
        let (namespace, namespace_spans) = namespace_and_spans(&update.namespace_spans);
        Some(UnpublishedFile {
            text: update
                .template
                .map_or_else(|| Arc::new(content), |lowering| lowering.virtual_php),
            symbol_map: update.symbol_map,
            scope: FileContext {
                use_map: update.use_map,
                symbol_imports: update.symbol_imports,
                namespace,
                namespace_spans,
                resolved_names: Some(update.resolved_names),
                pest_uses: self.pest_uses_with(uri, update.pest_uses),
                uri: Some(Arc::from(uri)),
                ..FileContext::default()
            },
            classes: update.classes,
            functions: update.functions,
        })
    }

    /// [`file_context`](Self::file_context) for `file`, whose own classes
    /// and functions the index does not hold.
    pub(crate) fn unpublished_file_context(&self, file: &UnpublishedFile) -> FileContext {
        self.with_reparsed_file(
            &file.scope,
            ReparsedFile {
                classes: file.classes.clone(),
                functions: file.functions.clone(),
            },
        )
    }
}
