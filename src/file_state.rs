//! What one parse of a file produced, kept as one record per URI.
//!
//! A parse publishes the file's symbol map, parse errors, imports,
//! namespaces, resolved names, Pest bindings and (for a template) its
//! lowering together, by replacing the file's [`FileState`] as a whole, and
//! closing or deleting the file removes it in one call.  A reader therefore
//! never sees one parse's symbol map next to another parse's imports, and a
//! field added here is published and removed with the rest.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use crate::ParseErrorEntry;
use crate::names::OwnedResolvedNames;
use crate::symbol_map::SymbolMap;
use crate::template::source_map::TemplateSourceMap;
use crate::types::{NamespaceSpan, SymbolImports};

/// Everything the last parse of one file left behind.
#[derive(Clone, Default)]
pub(crate) struct FileState {
    /// The file's precomputed symbol spans.  `None` until a parse
    /// succeeds: a file the parser panics on keeps only its error, so the
    /// next request parses it again.
    pub(crate) symbol_map: Option<Arc<SymbolMap>>,
    /// Errors from the Mago parser, as `(message, start, end)`.  When the
    /// parser panics, a single "could not parse" entry.
    pub(crate) parse_errors: Vec<ParseErrorEntry>,
    /// The file's `use` statement mappings (short name → fully qualified
    /// name).  For example, `use Klarna\Rest\Resource;` produces
    /// `"Resource" → "Klarna\Rest\Resource"`.
    pub(crate) use_map: HashMap<String, String>,
    /// The file's `use function` and `use const` imports, kept apart from
    /// the class imports in [`Self::use_map`].
    pub(crate) symbol_imports: SymbolImports,
    /// Byte-offset → FQN lookups for every identifier in the file,
    /// produced by `mago-names`.
    pub(crate) resolved_names: Option<Arc<OwnedResolvedNames>>,
    /// The namespace blocks declared in the file.  Single-namespace files
    /// have exactly one entry; multi-namespace files (using
    /// `namespace Foo { }` blocks) have one entry per block.
    pub(crate) namespaces: Vec<NamespaceSpan>,
    /// The classes and traits a test file binds to itself with a `uses(…)`
    /// or `pest()->extends(…)` that has no `->in(…)`.
    pub(crate) pest_uses: Option<Arc<[String]>>,
    /// What a Blade template lowers to.
    pub(crate) template: Option<TemplateFileState>,
    /// The editor buffer this state was parsed from, for an open file whose
    /// parse read the buffer that was current then.
    ///
    /// Every edit stores the buffer as a new `Arc`, so its allocation names
    /// the revision, and a request compares it against the buffer it holds
    /// to tell whether the parse has caught up with the edit.  Held weakly:
    /// the text is freed with the buffer, but the allocation stays, so its
    /// address cannot name a later revision.
    pub(crate) parsed_buffer: Option<Weak<String>>,
}

/// A template's lowering.
#[derive(Clone)]
pub(crate) struct TemplateFileState {
    /// The virtual PHP the template lowers to.  Shared rather than owned:
    /// every request against a template reads this text, and a template's
    /// virtual PHP is several times the size of the template itself.
    pub(crate) virtual_php: Arc<String>,
    /// Maps virtual PHP positions back to the template's.
    pub(crate) source_map: Arc<TemplateSourceMap>,
}

/// Every file's state, keyed by URI.
pub(crate) type FileStates = HashMap<String, Arc<FileState>>;

impl FileState {
    /// A copy of this state with `symbol_map` in place of its own.
    pub(crate) fn with_symbol_map(&self, symbol_map: Arc<SymbolMap>) -> Self {
        Self {
            symbol_map: Some(symbol_map),
            ..self.clone()
        }
    }

    /// Whether this state was parsed from `buffer`, the `Arc` an open
    /// file's text is stored in.
    pub(crate) fn parsed_from(&self, buffer: &Arc<String>) -> bool {
        self.parsed_buffer
            .as_ref()
            .is_some_and(|parsed| std::ptr::eq(parsed.as_ptr(), Arc::as_ptr(buffer)))
    }

    /// The text this state's parse read, when `buffer` is the open file's
    /// buffer it was parsed from: the buffer, or for a template the virtual
    /// PHP that parse lowered it to.  `None` once an edit replaced the
    /// buffer.
    pub(crate) fn text_read_from<'a>(&'a self, buffer: &'a Arc<String>) -> Option<&'a Arc<String>> {
        self.parsed_from(buffer).then_some(match &self.template {
            Some(lowering) => &lowering.virtual_php,
            None => buffer,
        })
    }

    /// The class imports in force at `offset`.
    pub(crate) fn use_map_at(&self, offset: u32) -> &HashMap<String, String> {
        self.import_block_at(offset)
            .map_or(&self.use_map, |span| &span.use_map)
    }

    /// The `use function` and `use const` imports in force at `offset`.
    pub(crate) fn symbol_imports_at(&self, offset: u32) -> &SymbolImports {
        self.import_block_at(offset)
            .map_or(&self.symbol_imports, |span| &span.symbol_imports)
    }

    /// The block whose imports apply at `offset`, or `None` when the
    /// file-wide tables do. A file with a single namespace keeps its imports
    /// there, and its one span is synthesized without any.
    fn import_block_at(&self, offset: u32) -> Option<&NamespaceSpan> {
        (self.namespaces.len() > 1)
            .then(|| NamespaceSpan::containing(&self.namespaces, offset))
            .flatten()
    }
}
