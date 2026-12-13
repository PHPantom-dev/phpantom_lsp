//! File loading and member position lookup helpers.
//!
//! These functions locate the source file for a class and find the exact
//! position of a member declaration within it.  They are used by
//! `resolve_member_definition_with` after the declaring class has been
//! identified by the `declaring` module.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::Position;

use crate::Backend;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::types::ClassInfo;

use super::MemberKind;

impl Backend {
    /// Reload the raw (unmerged) `ClassInfo` for a candidate.
    ///
    /// Candidates returned by `resolve_target_classes` may be
    /// fully-resolved classes with virtual/mixin members baked into
    /// their `methods` list (this happens when `type_hint_to_classes_typed`
    /// calls `resolve_class_fully` to apply generic substitutions).
    /// `find_declaring_class` needs the raw class so it can trace
    /// member declarations through the real inheritance and mixin
    /// chain instead of short-circuiting on a merged method.
    ///
    /// Returns `Some(raw)` when a reload succeeds, or `None` when the
    /// class cannot be reloaded (e.g. synthetic/anonymous classes).
    pub(in crate::definition) fn reload_raw_class(
        candidate: &ClassInfo,
        all_classes: &[Arc<ClassInfo>],
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<ClassInfo> {
        let fqn = candidate.fqn();
        crate::class_lookup::find_class_by_fqn(all_classes, &fqn)
            .map(|arc| ClassInfo::clone(arc))
            .or_else(|| class_loader(Fqn::new(&fqn)).map(Arc::unwrap_or_clone))
    }

    /// Find the file URI and content for the file that contains a given class.
    ///
    /// `class_name` is an already resolved FQN, including when a global
    /// class's name has no namespace separator.
    ///
    /// Searches the `uri_classes_index` (which includes files loaded via PSR-4 by
    /// `find_or_load_class`) and returns `(uri, content)`.
    pub(crate) fn find_class_file_content(
        &self,
        class_name: &str,
        current_uri: &str,
        current_content: &str,
    ) -> Option<(String, String)> {
        let uri = self.find_class_file_uri(class_name, current_uri)?;

        // Get the file content.
        let file_content = if uri == current_uri {
            current_content.to_string()
        } else {
            self.get_file_content(&uri)?
        };

        Some((uri, file_content))
    }

    /// The URI of the file that declares `class_name`, without reading it.
    ///
    /// The lookup half of [`find_class_file_content`](Self::find_class_file_content),
    /// for callers that already hold the content or want it as a shared
    /// `Arc<String>` rather than a copy.
    pub(crate) fn find_class_file_uri(
        &self,
        class_name: &str,
        current_uri: &str,
    ) -> Option<String> {
        let class_name = class_name.trim_start_matches('\\');

        {
            let map = self.symbols.uri_classes_index.read();
            let class_in_file = |classes: &[Arc<ClassInfo>]| {
                classes
                    .iter()
                    .any(|class| class.fqn().eq_ignore_ascii_case(class_name))
            };

            // Check the current file first (common case: $this->method).
            if let Some(classes) = map.get(current_uri) {
                if class_in_file(classes) {
                    Some(current_uri.to_string())
                } else {
                    // Search other files.
                    map.iter()
                        .find(|(_, classes)| class_in_file(classes))
                        .map(|(u, _)| u.clone())
                }
            } else {
                map.iter()
                    .find(|(_, classes)| class_in_file(classes))
                    .map(|(u, _)| u.clone())
            }
        }
        .or_else(|| {
            // Fallback: the target file may have been closed (didClose
            // clears uri_classes_index) or was never opened.  Check fqn_uri_index
            // which survives close.
            self.symbols.fqn_uri_index.read().get(class_name).cloned()
        })
        .or_else(|| {
            // Last resort: resolve the class via PSR-4 mappings to get
            // the file URI.  This handles classes that were loaded into
            // fqn_index (via parse_and_cache_file) but whose uri_classes_index
            // entry was later cleared by didClose, and whose fqn_uri_index
            // entry was never created (parse_and_cache_content does not
            // populate fqn_uri_index).
            let workspace_root = self.workspace.workspace_root.read().clone()?;
            let mappings = self.workspace.psr4_mappings.read();
            let file_path =
                crate::composer::resolve_class_path(&mappings, &workspace_root, class_name)?;
            Some(crate::util::path_to_uri(&file_path))
        })
        .or_else(|| self.multi_file_class_uri(class_name))
    }

    /// Find the position of `class`'s member declaration (method,
    /// property, or constant) in `content`, the source of the file `class`
    /// is declared in.
    ///
    /// A declared member carries its name's offset; a virtual `@method` /
    /// `@property` member is found in the tag of `class`'s own docblock that
    /// declares it.
    pub(crate) fn find_member_position(
        content: &str,
        member_name: &str,
        kind: MemberKind,
        class: &ClassInfo,
    ) -> Option<Position> {
        let offset = class
            .member_name_offset(member_name, kind.as_str())
            .or_else(|| class.doc_tag_offset(member_name, kind.as_str()))?;
        if offset as usize > content.len() {
            return None;
        }
        let mut pos = crate::text_position::offset_to_position(content, offset as usize);
        // For properties, place the cursor on the first letter after `$` so
        // that a second go-to-definition triggers type-hint resolution.
        if kind == MemberKind::Property {
            pos.character += 1;
        }
        Some(pos)
    }
}
