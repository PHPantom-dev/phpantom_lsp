//! Completing a path a directory at a time: the entries of the directory
//! the typed path has reached, offered as replacements for the literal.

use std::path::{Path, PathBuf};

use tower_lsp_server::gen_lsp_types::*;

use crate::text_position::offset_to_position;

/// How many entries of one directory are offered.
///
/// Bounds the work per keystroke in directories nobody browses by hand —
/// `storage/framework/views` holds one file per compiled template.  Segments
/// already typed narrow the listing before the cap applies, so reaching it
/// means the answer was never going to be found by scrolling.
const MAX_ENTRIES: usize = 500;

/// The directory whose entries the cursor is completing, and the text typed
/// so far.
pub(crate) struct DirectoryContext {
    /// Directory the segment being typed is relative to.
    pub(crate) directory: PathBuf,
    /// The segments already typed and terminated with `/`, kept so the
    /// replacement text can carry them back into the literal.
    pub(crate) typed_directories: String,
    /// The partial entry name after the last `/`.
    pub(crate) prefix: String,
    /// Byte offset just after the opening quote of the argument.
    pub(crate) content_start_offset: usize,
}

impl DirectoryContext {
    /// The context for `typed`, the literal so far, relative to `base`.
    pub(crate) fn new(base: &Path, typed: &str, content_start_offset: usize) -> Self {
        // A leading separator is concatenation in PHP rather than a new
        // root, so it belongs to neither the directories walked nor the name
        // being typed.
        let typed = typed.trim_start_matches(['/', '\\']);
        let (typed_directories, prefix) = match typed.rfind(['/', '\\']) {
            Some(last) => (&typed[..=last], &typed[last + 1..]),
            None => ("", typed),
        };
        Self {
            directory: base.join(typed_directories),
            typed_directories: typed_directories.to_string(),
            prefix: prefix.to_string(),
            content_start_offset,
        }
    }
}

/// One candidate entry of the directory being completed.
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) is_directory: bool,
}

/// The entries of `ctx.directory` whose names start with what has been typed,
/// directories first and alphabetical within each group, and whether the
/// listing was cut short by [`MAX_ENTRIES`].
///
/// Directories lead because they are the only entries a further segment can
/// be typed under, so the ordering matches the order the path is written in.
pub(crate) fn matching_entries(ctx: &DirectoryContext) -> (Vec<Entry>, bool) {
    let Ok(read_dir) = std::fs::read_dir(&ctx.directory) else {
        return (Vec::new(), false);
    };

    let prefix = ctx.prefix.to_ascii_lowercase();
    let mut entries: Vec<Entry> = read_dir
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !prefix.is_empty() && !name.to_ascii_lowercase().starts_with(&prefix) {
                return None;
            }
            Some(Entry {
                name,
                is_directory: entry.file_type().is_ok_and(|kind| kind.is_dir()),
            })
        })
        .collect();

    entries.sort_by(|a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    let truncated = entries.len() > MAX_ENTRIES;
    entries.truncate(MAX_ENTRIES);
    (entries, truncated)
}

/// Complete the path `typed` so far, relative to `base`, with the entries of
/// the directory it has reached: `asset('css/|')` lists `public/css/`.
/// `content_start` is where the literal's contents start.
pub(crate) fn directory_entry_completion(
    base: &Path,
    typed: &str,
    content_start: usize,
    content: &str,
    position: Position,
) -> Option<CompletionResponse> {
    entry_completion(
        &DirectoryContext::new(base, typed, content_start),
        content,
        position,
    )
}

pub(crate) fn entry_completion(
    ctx: &DirectoryContext,
    content: &str,
    position: Position,
) -> Option<CompletionResponse> {
    // The whole literal so far is replaced, so a `/` in the middle of a
    // completion does not break the editor's word-based filtering.
    let edit_range = Range {
        start: offset_to_position(content, ctx.content_start_offset),
        end: position,
    };

    let (entries, truncated) = matching_entries(ctx);
    let items: Vec<CompletionItem> = entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            // A directory completes to a path that is still being typed,
            // so it keeps its separator and the next segment follows on.
            let new_text = if entry.is_directory {
                format!("{}{}/", ctx.typed_directories, entry.name)
            } else {
                format!("{}{}", ctx.typed_directories, entry.name)
            };
            CompletionItem {
                label: entry.name,
                kind: Some(if entry.is_directory {
                    CompletionItemKind::Folder
                } else {
                    CompletionItemKind::File
                }),
                sort_text: Some(format!("{:05}", index)),
                filter_text: Some(new_text.clone()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range: edit_range,
                    new_text,
                })),
                ..Default::default()
            }
        })
        .collect();

    if items.is_empty() {
        return None;
    }
    // A cut-short listing is reported as such, so the editor asks again
    // as the name narrows rather than presenting the cap as the answer.
    Some(CompletionResponse::CompletionList(CompletionList {
        is_incomplete: truncated,
        items,
        apply_kind: None,
        item_defaults: None,
    }))
}
