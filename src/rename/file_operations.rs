//! `workspace/willRenameFiles`: keeping the code in step with a rename or
//! move the user makes in the editor's file tree.
//!
//! A PHP file that declares one class is a class move: the class takes the
//! name PSR-4 gives the file's new path, and its references follow, the
//! same edits a rename of the class to that name would make.  A directory
//! is a namespace move, planned the way a rename of the namespace is.
//! The editor moves the files itself, so the edits leave the moving to it
//! and are all written against the files where they are before the move.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::code_actions::multi_file_edit;
use crate::composer::{resolve_namespace_from_directory, resolve_namespace_from_path};
use crate::util::{canonical_path_for_comparison, url_to_path};

use super::validate::is_name_token;

/// What a `workspace/willRenameFiles` request answers with: the edits to
/// apply before the files move, and the reasons any rename in the batch
/// was left without edits, for the user to read.  The files move either
/// way, so a refusal is a warning rather than an error.
pub(crate) struct FileRenameOutcome {
    pub(crate) edit: Option<WorkspaceEdit>,
    pub(crate) refusals: Vec<String>,
}

/// What one renamed path stands for.
enum PathMove {
    Class { old_fqn: String, new_fqn: String },
    Namespace { old: String, new: String },
}

/// The files one planned move rewrites in its own right: the declaring
/// file of a class, or everything under a directory.
enum Owned {
    File(PathBuf),
    Directory(PathBuf),
}

impl Owned {
    fn contains(&self, path: &Path) -> bool {
        match self {
            Owned::File(file) => file == path,
            Owned::Directory(dir) => path.starts_with(dir),
        }
    }
}

/// One planned move: its edits, and what it owns.
struct PlannedMove {
    owned: Owned,
    changes: HashMap<Uri, Vec<TextEdit>>,
}

impl Backend {
    /// The edits that keep the code in step with `renames`, made in the
    /// editor's file tree.
    pub(crate) fn handle_will_rename_files(&self, renames: &[FileRename]) -> FileRenameOutcome {
        let mut planned: Vec<PlannedMove> = Vec::new();
        let mut refusals = Vec::new();

        for rename in renames {
            let (Some(old_path), Some(new_path)) =
                (url_to_path(&rename.old_uri), url_to_path(&rename.new_uri))
            else {
                continue;
            };
            let old_path = canonical_path_for_comparison(&old_path);
            let new_path = canonical_path_for_comparison(&new_path);
            let Some((path_move, owned)) =
                self.path_move(rename.old_uri.as_str(), &old_path, &new_path)
            else {
                continue;
            };
            match self.plan_path_move(&path_move, &old_path, &new_path) {
                Ok(Some(changes)) => planned.push(PlannedMove { owned, changes }),
                Ok(None) => {}
                Err(message) => refusals.push(message),
            }
        }

        // Every move is planned against the workspace as it stands, which
        // only describes the result when none of them reaches into a file
        // another one moves.  Where one does, the moves disagree about
        // that file: a class moved away from a sibling that moves along
        // with it is given an import of the sibling at the namespace it
        // is leaving.
        let entangled = planned.iter().enumerate().any(|(i, plan)| {
            plan.changes.keys().any(|uri| {
                url_to_path(uri)
                    .map(|path| canonical_path_for_comparison(&path))
                    .is_some_and(|path| {
                        planned
                            .iter()
                            .enumerate()
                            .any(|(j, other)| i != j && other.owned.contains(&path))
                    })
            })
        });
        if entangled {
            refusals.push(
                "The moved files refer to each other, so PHPantom did not update their \
                 namespaces or references. Move them one at a time, or move their \
                 directory instead."
                    .to_string(),
            );
            return FileRenameOutcome {
                edit: None,
                refusals,
            };
        }

        let mut changes: HashMap<Uri, Vec<TextEdit>> = HashMap::new();
        for plan in planned {
            for (uri, edits) in plan.changes {
                changes.entry(uri).or_default().extend(edits);
            }
        }
        FileRenameOutcome {
            edit: (!changes.is_empty()).then(|| multi_file_edit(changes)),
            refusals,
        }
    }

    /// The class or namespace a rename of `old_path` to `new_path` moves,
    /// or `None` when it moves neither.
    fn path_move(
        &self,
        old_uri: &str,
        old_path: &Path,
        new_path: &Path,
    ) -> Option<(PathMove, Owned)> {
        // The paths are canonical, so the root they are placed under has to
        // be too.
        let workspace_root = canonical_path_for_comparison(&self.workspace_root().read().clone()?);
        let mappings = self.psr4_mappings().read().clone();

        if old_path.is_dir() {
            let old = resolve_namespace_from_directory(&mappings, &workspace_root, old_path)??;
            let new = resolve_namespace_from_directory(&mappings, &workspace_root, new_path)??;
            if old == new || !is_name_token(&new) || !self.directory_declares(old_path, &old) {
                return None;
            }
            return Some((
                PathMove::Namespace { old, new },
                Owned::Directory(old_path.to_path_buf()),
            ));
        }

        if old_path.extension().and_then(|e| e.to_str()) != Some("php") {
            return None;
        }

        // An installed package is Composer's to lay out, and a file
        // declaring several classes has no one class for its name to
        // follow.
        let canonical_uri = crate::util::path_to_uri(old_path);
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        if self.is_installed_package_uri(old_uri, &vendor_prefixes)
            || self.is_installed_package_uri(&canonical_uri, &vendor_prefixes)
        {
            return None;
        }
        let classes = self
            .shared_classes_for_uri(old_uri)
            .or_else(|| self.shared_classes_for_uri(&canonical_uri))?;
        let [class] = classes.as_slice() else {
            return None;
        };
        let old_fqn = class.fqn().to_string();
        let old_short = crate::util::short_name(&old_fqn);
        let old_namespace = old_fqn.rfind('\\').map(|i| &old_fqn[..i]);

        // The namespace follows the path only where the file already
        // followed it: a class whose namespace never matched its directory
        // keeps the namespace it chose.
        let path_namespace = |path: &Path| {
            resolve_namespace_from_path(&mappings, &workspace_root, path).map(|(ns, _)| ns)
        };
        let namespace_follows_path = match path_namespace(old_path) {
            Some(expected) => {
                expected.as_deref().map(str::to_ascii_lowercase)
                    == old_namespace.map(str::to_ascii_lowercase)
            }
            None => true,
        };
        let new_namespace = match path_namespace(new_path) {
            Some(ns) if namespace_follows_path => ns,
            _ => old_namespace.map(str::to_string),
        };

        // Likewise the class takes the file's new name only when it was
        // named after the file.
        let old_stem = old_path.file_stem().and_then(|s| s.to_str());
        let new_stem = new_path.file_stem().and_then(|s| s.to_str());
        let new_short = match new_stem {
            Some(stem)
                if old_stem == Some(old_short)
                    && new_path.extension().and_then(|e| e.to_str()) == Some("php")
                    && !stem.contains('\\')
                    && is_name_token(stem) =>
            {
                stem
            }
            _ => old_short,
        };

        if new_namespace
            .as_deref()
            .is_some_and(|ns| !is_name_token(ns))
        {
            return None;
        }
        let new_fqn = match new_namespace {
            Some(ns) => format!("{ns}\\{new_short}"),
            None => new_short.to_string(),
        };
        if new_fqn == old_fqn {
            return None;
        }
        Some((
            PathMove::Class { old_fqn, new_fqn },
            Owned::File(old_path.to_path_buf()),
        ))
    }

    /// Whether a class of `namespace` (or of one nested in it) is declared
    /// under `dir`: the directory holds that namespace, rather than merely
    /// sitting where PSR-4 would put it.
    fn directory_declares(&self, dir: &Path, namespace: &str) -> bool {
        let prefix = format!("{namespace}\\");
        self.symbols.fqn_uri_index.read().iter().any(|(fqn, uri)| {
            fqn.get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(&prefix))
                && crate::util::uri_to_path(uri)
                    .is_some_and(|path| canonical_path_for_comparison(&path).starts_with(dir))
        })
    }

    /// The edits of one move, against the files as they are before it.
    fn plan_path_move(
        &self,
        path_move: &PathMove,
        old_path: &Path,
        new_path: &Path,
    ) -> Result<Option<HashMap<Uri, Vec<TextEdit>>>, String> {
        match path_move {
            PathMove::Class { old_fqn, new_fqn } => {
                let locations = self.class_move_locations(old_fqn)?;
                self.class_move_changes(old_fqn, new_fqn, &locations)
            }
            PathMove::Namespace { old, new } => {
                let directory_moves: Vec<(Uri, Uri)> = crate::util::path_to_url(old_path)
                    .zip(crate::util::path_to_url(new_path))
                    .into_iter()
                    .collect();
                self.namespace_move_changes(old, new, &directory_moves)
            }
        }
    }
}
