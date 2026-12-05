//! Rename of the names Magento's files and PHP spell alike: a layout's
//! block name, an event, an ACL resource, and a template.
//!
//! Each is a string key whose spans are edited as they stand, in the PHP
//! and in the XML, by the rename's string-key path.  An ACL resource and a
//! template are renamed after their `Vendor_Module::`, which is the
//! module's (see [`super::module_names`]): their spans cover the rest, and
//! a template written without its module is renamed as written.  A
//! template is declared by its files, which move with it, in the module and
//! in every theme that has a version of it.
//!
//! A name is renamed only where the project's own files declare it and no
//! installed package declares or uses it, as a WordPress hook is: a rename
//! would leave the package behind.  An event is renamed only where the
//! project dispatches it by name.  One it does not is fired by a package,
//! by a model's event prefix, or by a name put together at run time, none
//! of which a rename can follow.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tower_lsp_server::gen_lsp_types::{
    DocumentChange, Location, RenameFile, TextEdit, Uri, WorkspaceEdit,
};

use super::template_names::split_template_key;
use crate::Backend;
use crate::symbol_map::StringKeyKind;

/// Whether a name of `kind` is renamed as a string key, in the PHP and in
/// the XML alike.
pub(crate) fn is_renamed_as_key(kind: StringKeyKind) -> bool {
    matches!(
        kind,
        StringKeyKind::MagentoBlock
            | StringKeyKind::MagentoEvent
            | StringKeyKind::MagentoAclResource
            | StringKeyKind::MagentoTemplate
    )
}

/// The part of the key `key` the spans of `kind` spell and a rename
/// replaces: an ACL resource's or a template's after its module.
pub(crate) fn renamed_part(kind: StringKeyKind, key: &str) -> &str {
    match kind {
        StringKeyKind::MagentoAclResource | StringKeyKind::MagentoTemplate => {
            key.split_once("::").map_or(key, |(_, rest)| rest)
        }
        _ => key,
    }
}

/// Whether `text`, the source a span of `kind` covers, spells `part`, the
/// part of its key a rename replaces.  A template's path may be written
/// with a `/` first, which Magento drops.
pub(crate) fn spells_renamed_part(kind: StringKeyKind, text: &str, part: &str) -> bool {
    match kind {
        StringKeyKind::MagentoTemplate => text.trim_start_matches('/') == part,
        _ => text == part,
    }
}

/// Whether a name of `kind` can be renamed to `new_name`: the part of it
/// that [`renamed_part`] replaces.  `None` for a kind not renamed here.
pub(crate) fn is_valid_new_name(kind: StringKeyKind, new_name: &str) -> Option<bool> {
    let is_word = |name: &str| {
        !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    Some(match kind {
        StringKeyKind::MagentoBlock => super::layout_names::is_valid_block_name(new_name),
        // As the schema of `events.xml` and the resources' take them.
        StringKeyKind::MagentoEvent | StringKeyKind::MagentoAclResource => is_word(new_name),
        StringKeyKind::MagentoTemplate => is_valid_template_path(new_name),
        _ => return None,
    })
}

/// What a name of `kind` is called in a refusal.
pub(crate) fn name_noun(kind: StringKeyKind) -> &'static str {
    match kind {
        StringKeyKind::MagentoEvent => "event name",
        StringKeyKind::MagentoAclResource => "ACL resource name",
        StringKeyKind::MagentoTemplate => "template path",
        _ => "block name",
    }
}

/// Whether `path` is a template's path inside its module's `templates`
/// folder, one that can be written in a layout's attribute and a PHP
/// string as it is: folders and a `.phtml` file, without `..`.
fn is_valid_template_path(path: &str) -> bool {
    path.len() > ".phtml".len()
        && path.ends_with(".phtml")
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
}

/// The folder `file`, a template whose path is `path`, sits in: its
/// module's or its theme's `templates` folder.
fn templates_dir<'a>(file: &'a Path, path: &str) -> Option<&'a Path> {
    let mut dir = file;
    for _ in path.split('/') {
        dir = dir.parent()?;
    }
    Some(dir)
}

impl Backend {
    /// Whether the name `key` of `kind` can be renamed: one the project's
    /// own files declare, and no installed package declares (see the module
    /// documentation).  A block name is judged by its declaration, as any
    /// symbol is.  The places a package's PHP names an event are read only
    /// by [`Self::magento_rename_refusal`], which a rename asks.
    pub(crate) fn magento_key_renameable(&self, kind: StringKeyKind, key: &str) -> bool {
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        match kind {
            StringKeyKind::MagentoBlock => true,
            StringKeyKind::MagentoEvent => {
                let dispatched =
                    self.magento_event_dispatch_locations(key)
                        .iter()
                        .any(|location| {
                            !self.is_installed_package_uri(location.uri.as_str(), &vendor_prefixes)
                        });
                dispatched
                    && !self
                        .magento_event_observer_uris(key)
                        .iter()
                        .any(|uri| self.is_installed_package_uri(uri, &vendor_prefixes))
            }
            StringKeyKind::MagentoAclResource => {
                let uris = self.magento_acl_resource_uris(key);
                !uris.is_empty()
                    && uris
                        .iter()
                        .all(|uri| !self.is_installed_package_uri(uri, &vendor_prefixes))
            }
            StringKeyKind::MagentoTemplate => {
                let files = self.magento_template_files(key);
                self.caps().file_rename
                    && !files.is_empty()
                    && files.iter().all(|file| {
                        !self.is_installed_package_uri(
                            &crate::util::path_to_uri(file),
                            &vendor_prefixes,
                        )
                    })
            }
            _ => false,
        }
    }

    /// Why the name `key` of `kind` cannot be renamed to `new_name`, read
    /// only once the rename is asked for: an event a package's PHP names,
    /// or a template whose new files would land on ones already there.
    pub(crate) fn magento_rename_refusal(
        &self,
        kind: StringKeyKind,
        key: &str,
        new_name: &str,
    ) -> Option<String> {
        match kind {
            StringKeyKind::MagentoEvent if self.installed_php_names(key) => Some(format!(
                "`{key}` is dispatched or observed by an installed package, so it cannot be renamed."
            )),
            StringKeyKind::MagentoTemplate => {
                let (module, _) = split_template_key(key)?;
                let new_key = format!("{module}::{new_name}");
                if new_key == key {
                    return None;
                }
                (!self.magento_template_files(&new_key).is_empty()).then(|| {
                    format!(
                        "Cannot rename to `{new_name}`: the template `{new_key}` already exists."
                    )
                })
            }
            _ => None,
        }
    }

    /// Whether a PHP file of an installed package spells `name` as a string
    /// literal.  No index holds what a package's methods dispatch, so the
    /// vendor folders are searched, once per rename of an event.
    fn installed_php_names(&self, name: &str) -> bool {
        // The list holds each folder's raw and canonical spelling.
        let mut vendor_dirs: Vec<PathBuf> = self
            .workspace
            .vendor_dir_paths
            .lock()
            .iter()
            .filter_map(|dir| dunce::canonicalize(dir).ok())
            .collect();
        vendor_dirs.sort_unstable();
        vendor_dirs.dedup();
        let filters = self.index_filters();
        let mut files: Vec<PathBuf> = vendor_dirs
            .iter()
            .flat_map(|dir| {
                crate::classmap_scanner::collect_php_files_gitignore(dir, &[], &filters, None)
            })
            .collect();
        files.sort_unstable();
        files.dedup();
        let quoted = [format!("'{name}'"), format!("\"{name}\"")];
        let finders: Vec<memchr::memmem::Finder<'_>> = quoted
            .iter()
            .map(|needle| memchr::memmem::Finder::new(needle.as_bytes()))
            .collect();
        !crate::parallel::map_in_blocks("magento-rename-scan", &files, 64, |file| {
            let bytes = crate::classmap_scanner::read_for_scan(file).ok()?;
            finders
                .iter()
                .any(|finder| finder.find(&bytes).is_some())
                .then_some(())
        })
        .is_empty()
    }

    /// The edit that renames the template `key` to the path `new_name`:
    /// `changes`, the edits of the places that name it, with its files
    /// moved, the module's and each theme's, and an edit of a moved file
    /// made to it where it lands.
    pub(crate) fn magento_template_rename_edit(
        &self,
        key: &str,
        new_name: &str,
        changes: HashMap<Uri, Vec<TextEdit>>,
    ) -> Result<WorkspaceEdit, String> {
        let (_, path) = split_template_key(key).ok_or_else(|| format!("`{key}` is no template"))?;
        let mut moved: HashMap<Uri, Uri> = HashMap::new();
        let mut renames = Vec::new();
        for file in self.magento_template_files(key) {
            let Some(target) = templates_dir(&file, path).map(|dir| dir.join(new_name)) else {
                continue;
            };
            if target == file {
                continue;
            }
            if target.exists() {
                return Err(format!(
                    "Cannot rename to `{new_name}`: `{}` already exists.",
                    target.display()
                ));
            }
            let (Some(old_uri), Some(new_uri)) = (
                crate::util::path_to_url(&file),
                crate::util::path_to_url(&target),
            ) else {
                continue;
            };
            moved.insert(old_uri.clone(), new_uri.clone());
            renames.push(DocumentChange::RenameFile(RenameFile {
                old_uri,
                new_uri,
                options: None,
                annotation_id: None,
            }));
        }
        let edits: Vec<(Uri, Vec<TextEdit>)> = changes
            .into_iter()
            .map(|(uri, edits)| (moved.get(&uri).cloned().unwrap_or(uri), edits))
            .collect();
        Ok(crate::code_actions::document_changes_edit(renames, edits))
    }

    /// The places a rename of the name `key` of `kind` edits, when they are
    /// not the ones Find References lists: an ACL resource's declarations
    /// are listed over the whole ID, and a template's over the start of its
    /// files, but only the part a span covers is renamed, and the spans
    /// hold every place.
    pub(crate) fn magento_key_rename_locations(
        &self,
        kind: StringKeyKind,
        key: &str,
    ) -> Option<Vec<Location>> {
        if !matches!(
            kind,
            StringKeyKind::MagentoAclResource | StringKeyKind::MagentoTemplate
        ) {
            return None;
        }
        let reference_key = crate::reference_index::string_key_reference_key(kind, key);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        Some(crate::virtual_members::laravel::find_string_key_usages(
            &kind, key, self, &snapshot, true,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_path_is_folders_and_a_phtml_file() {
        assert!(is_valid_template_path("cart.phtml"));
        assert!(is_valid_template_path("cart/summary-box.phtml"));
        assert!(!is_valid_template_path(".phtml"));
        assert!(!is_valid_template_path("cart.php"));
        assert!(!is_valid_template_path("/cart.phtml"));
        assert!(!is_valid_template_path("../cart.phtml"));
        assert!(!is_valid_template_path("cart//summary.phtml"));
        assert!(!is_valid_template_path("Acme_Shop::cart.phtml"));
        assert!(!is_valid_template_path("cart summary.phtml"));
    }

    #[test]
    fn a_template_sits_in_the_folder_its_path_starts_from() {
        let file = Path::new("module/view/frontend/templates/cart/summary.phtml");
        assert_eq!(
            templates_dir(file, "cart/summary.phtml"),
            Some(Path::new("module/view/frontend/templates"))
        );
    }

    #[test]
    fn the_renamed_part_is_after_the_module() {
        assert_eq!(
            renamed_part(StringKeyKind::MagentoAclResource, "Acme_Shop::carts"),
            "carts"
        );
        assert_eq!(
            renamed_part(StringKeyKind::MagentoTemplate, "Acme_Shop::cart/a.phtml"),
            "cart/a.phtml"
        );
        assert_eq!(
            renamed_part(StringKeyKind::MagentoEvent, "acme_checked_out"),
            "acme_checked_out"
        );
        assert!(spells_renamed_part(
            StringKeyKind::MagentoTemplate,
            "/cart.phtml",
            "cart.phtml"
        ));
    }
}
