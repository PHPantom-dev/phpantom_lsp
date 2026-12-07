//! Static files and email templates: the view files a layout's `<head>` and
//! an `email_templates.xml` name.
//!
//! ```xml
//! <head>
//!     <css src="Acme_Shop::css/cart.css"/>
//!     <script src="Acme_Shop::js/cart.js"/>
//! </head>
//! ```
//!
//! ```xml
//! <template id="acme_shop_cart_reminder" file="cart_reminder.html" module="Acme_Shop" area="frontend"/>
//! ```
//!
//! A `<css>`, `<script>`, `<link>`, or `<remove>` in a layout's `<head>`
//! names a static file.  Written after `Vendor_Module::`, it is the module's,
//! which Magento looks for in each theme's `Vendor_Module/web` and then in
//! the module's `view/<area>/web` and `view/base/web`; without one, in each
//! theme's `web` and then in `lib/web` (the static file rule of
//! `Magento\Framework\View\Design\Fallback\RulePool`).  A `.css` file may be
//! compiled from the `.less` file of the same name.  The name is a
//! [`StringKeyKind::MagentoAsset`] key, the name as written, and a module's
//! file that is nowhere is reported: Magento fails to deploy and serve it.
//! One without a module is not, since a theme the project does not have
//! may provide it.  A URL (`src_type="url"` or `"controller"`) is no file.
//!
//! An email template's `file` is in its module's `view/<area>/email`, or in
//! the `Vendor_Module/email` folder of a theme of that area (the email
//! template rule).  It is a [`StringKeyKind::MagentoEmailTemplate`] key that
//! holds the area and the module too, and a file the module and its area's
//! themes all lack is reported: Magento throws when it sends the email.
//!
//! Both are looked up on disk as they are asked for, a handful of files at
//! a time, so nothing is kept.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tower_lsp_server::gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionList, CompletionResponse,
    Location, Position, Range, TextEdit,
};

use super::template_names::{module_view_dirs, push_module_path_spans};
use super::{Area, MagentoComponents};
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::xml::{TypingSite, XmlEvent};

/// The elements of a layout's `<head>` whose `src` names a static file.
const ASSET_ELEMENTS: [&str; 4] = ["css", "script", "link", "remove"];

/// The `src_type`s that make an asset's `src` a URL rather than a file.
const REMOTE_SOURCE_TYPES: [&str; 2] = ["url", "controller"];

/// The folder of a module's or a theme's static files.
const WEB_DIR: &str = "web";

/// The folder of a module's or a theme's email templates.
const EMAIL_DIR: &str = "email";

/// Whether `uri` names a module's `etc/email_templates.xml`.
pub(crate) fn is_email_templates_uri(uri: &str) -> bool {
    uri.ends_with("/etc/email_templates.xml")
}

/// The key of the static file `src` names: as written, without the
/// whitespace around it.  `None` for a URL, a path from the root, and a
/// name whose module part is spelled like no module.
fn asset_key(src: &str) -> Option<String> {
    let src = src.trim();
    if src.is_empty() || src.contains("://") || src.starts_with('/') {
        return None;
    }
    if let Some((module, path)) = src.split_once("::")
        && (!super::module_names::is_module_name(module) || path.is_empty() || path.contains("::"))
    {
        return None;
    }
    Some(src.to_string())
}

/// The module and the path of a static file's key, the module `None` for a
/// file of a theme or `lib/web`.
pub(crate) fn split_asset_key(key: &str) -> (Option<&str>, &str) {
    match key.split_once("::") {
        Some((module, path)) => (Some(module), path),
        None => (None, key),
    }
}

/// The key of the email template `file` of `module` in `area`:
/// `area/Vendor_Module::file`.
fn email_template_key(area: &str, module: &str, file: &str) -> String {
    format!("{area}/{module}::{file}")
}

/// The area, the module, and the file of an email template's key.
pub(crate) fn split_email_template_key(key: &str) -> Option<(Area, &str, &str)> {
    let (area, rest) = key.split_once('/')?;
    let (module, file) = rest.split_once("::")?;
    Some((Area::from_folder(area)?, module, file))
}

/// The spans of the static files `content`, a layout, names in its
/// `<head>`: the module part of each name is a module name.
pub(crate) fn asset_spans(content: &str) -> Vec<SymbolSpan> {
    let mut spans = Vec::new();
    let mut in_head = false;
    for event in crate::xml::read(content) {
        match event {
            XmlEvent::Start(element) if element.name() == "head" => in_head = !element.is_empty,
            XmlEvent::End("head") => in_head = false,
            XmlEvent::Start(element) if in_head && ASSET_ELEMENTS.contains(&element.name()) => {
                let remote = element
                    .attribute(&["src_type"])
                    .is_some_and(|kind| REMOTE_SOURCE_TYPES.contains(&kind.value.trim()));
                if remote {
                    continue;
                }
                let Some(src) = element
                    .attribute(&["src"])
                    .and_then(|value| value.trimmed(content))
                else {
                    continue;
                };
                let Some(key) = asset_key(&src.value) else {
                    continue;
                };
                let raw = &content[src.start..src.end];
                push_module_path_spans(
                    StringKeyKind::MagentoAsset,
                    key,
                    raw,
                    src.start,
                    &mut spans,
                );
            }
            _ => {}
        }
    }
    spans
}

/// The spans of the template files `content`, an `email_templates.xml`,
/// names: each `<template>`'s `file`, read in its `module` and `area`.
pub(crate) fn email_template_spans(content: &str) -> Vec<SymbolSpan> {
    let mut spans = Vec::new();
    for event in crate::xml::read(content) {
        let XmlEvent::Start(element) = event else {
            continue;
        };
        if element.name() != "template" {
            continue;
        }
        let value = |name: &str| {
            element
                .attribute(&[name])
                .and_then(|value| value.trimmed(content))
        };
        let (Some(file), Some(module), Some(area)) =
            (value("file"), value("module"), value("area"))
        else {
            continue;
        };
        if !super::module_names::is_module_name(&module.value)
            || Area::from_folder(&area.value).is_none()
        {
            continue;
        }
        spans.push(SymbolSpan {
            start: file.start as u32,
            end: file.end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::MagentoEmailTemplate,
                key: email_template_key(&area.value, &module.value, &file.value),
                is_write: false,
                is_optional: false,
            },
        });
    }
    spans
}

/// The folders a static file of `module` (of a theme or `lib/web` for
/// `None`) may be in, in the order Magento looks: each theme's, then the
/// module's own or `lib_web`.
fn asset_dirs(
    components: &MagentoComponents,
    module: Option<&str>,
    lib_web: &[PathBuf],
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = components
        .themes()
        .iter()
        .map(|theme| match module {
            Some(module) => theme.dir.join(module).join(WEB_DIR),
            None => theme.dir.join(WEB_DIR),
        })
        .collect();
    match module {
        Some(module) => {
            if let Some(module) = components.module(module) {
                dirs.extend(module_view_dirs(&module.dir, WEB_DIR));
            }
        }
        None => dirs.extend(lib_web.iter().cloned()),
    }
    dirs
}

/// The folders an email template of `module` in `area` may be in: each
/// theme of the area's, then the module's own.
fn email_dirs(components: &MagentoComponents, area: Area, module: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = components
        .themes()
        .iter()
        .filter(|theme| theme.area == area)
        .map(|theme| theme.dir.join(module).join(EMAIL_DIR))
        .collect();
    if let Some(module) = components.module(module) {
        dirs.push(module.dir.join("view").join(area.folder()).join(EMAIL_DIR));
    }
    dirs
}

/// The file `path` names in each of `dirs` that has one, and the `.less`
/// file a `.css` one is compiled from.
fn files_in(dirs: &[PathBuf], path: &str) -> Vec<PathBuf> {
    if !crate::util::is_contained_relative_path(Path::new(path)) {
        return Vec::new();
    }
    let less = path.strip_suffix(".css").map(|stem| format!("{stem}.less"));
    let mut files = Vec::new();
    for dir in dirs {
        for path in std::iter::once(path).chain(less.as_deref()) {
            let file = dir.join(path);
            if file.is_file() {
                files.push(file);
            }
        }
    }
    files
}

/// Which files a static file's name may complete to, by the element it is
/// written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileFilter {
    /// A `<css>`: `.css` files, and the `.less` files compiled to one,
    /// leaving out the partials (`_module.less`) another file imports.
    Css,
    /// A `<script>`: `.js` files.
    Script,
    /// A data fixture: `.php` files, leaving out the `_rollback.php` files
    /// Magento runs after the fixture of the same name, and the tests
    /// beside the fixtures.
    Php,
    /// Anything else: every file.
    Any,
}

impl FileFilter {
    fn of(element: &str) -> Self {
        match element {
            "css" => Self::Css,
            "script" => Self::Script,
            _ => Self::Any,
        }
    }

    /// The name the file `name` is completed as, or `None` for one that is
    /// not offered.
    fn name(self, name: &str) -> Option<String> {
        match self {
            Self::Css => {
                if name.ends_with(".css") {
                    Some(name.to_string())
                } else {
                    let stem = name.strip_suffix(".less")?;
                    (!stem.starts_with('_')).then(|| format!("{stem}.css"))
                }
            }
            Self::Script => name.ends_with(".js").then(|| name.to_string()),
            Self::Php => (name.ends_with(".php")
                && !name.ends_with("_rollback.php")
                && !name.ends_with("Test.php"))
            .then(|| name.to_string()),
            Self::Any => Some(name.to_string()),
        }
    }
}

/// The entries of the folder `typed` reaches below each of `dirs` whose
/// names start with what is typed after its last `/`: each folder's name,
/// and the name each file is completed as, sorted and without repeats.
pub(crate) fn folder_entries(
    dirs: &[PathBuf],
    typed: &str,
    filter: FileFilter,
) -> Vec<(String, bool)> {
    let (folder, partial) = typed.rsplit_once('/').unwrap_or(("", typed));
    if !folder.is_empty() && !crate::util::is_contained_relative_path(Path::new(folder)) {
        return Vec::new();
    }
    let partial = partial.as_bytes();
    let mut entries: BTreeSet<(String, bool)> = BTreeSet::new();
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir.join(folder)) else {
            continue;
        };
        for entry in read.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let Some(name) = (if is_dir {
                Some(name)
            } else {
                filter.name(&name)
            }) else {
                continue;
            };
            if name
                .as_bytes()
                .get(..partial.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(partial))
            {
                entries.insert((name, is_dir));
            }
        }
    }
    entries.into_iter().collect()
}

/// A completion of the name being typed from `start` to `position` with
/// `items`, each `(label, text, kind)`.  The list is incomplete, since a
/// folder's entries are offered a folder at a time.
pub(crate) fn path_response(
    items: Vec<(String, String, CompletionItemKind)>,
    content: &str,
    start: usize,
    position: Position,
) -> Option<CompletionResponse> {
    if items.is_empty() {
        return None;
    }
    let range = Range {
        start: crate::text_position::offset_to_position(content, start),
        end: position,
    };
    let items = items
        .into_iter()
        .enumerate()
        .map(|(index, (label, new_text, kind))| CompletionItem {
            label,
            kind: Some(kind),
            sort_text: Some(format!("{index:05}")),
            filter_text: Some(new_text.clone()),
            text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                range,
                new_text,
            })),
            ..CompletionItem::default()
        })
        .collect();
    Some(CompletionResponse::CompletionList(CompletionList {
        is_incomplete: true,
        items,
        apply_kind: None,
        item_defaults: None,
    }))
}

/// The completion items of `entries`, below `before` (what is written
/// ahead of the folder the entries are in).
pub(crate) fn entry_items(
    before: &str,
    typed: &str,
    entries: Vec<(String, bool)>,
) -> Vec<(String, String, CompletionItemKind)> {
    let folder = typed.rsplit_once('/').map_or("", |(folder, _)| folder);
    let folder = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    entries
        .into_iter()
        .map(|(name, is_dir)| {
            if is_dir {
                let text = format!("{before}{folder}{name}/");
                (format!("{name}/"), text, CompletionItemKind::Folder)
            } else {
                let text = format!("{before}{folder}{name}");
                (name, text, CompletionItemKind::File)
            }
        })
        .collect()
}

/// The opening tag the cursor at `cursor` is in, read whole.
fn tag_at(content: &str, cursor: usize) -> Option<crate::xml::Element<'_>> {
    let start = content.get(..cursor)?.rfind('<')?;
    let end = cursor + content.get(cursor..)?.find('>')? + 1;
    match crate::xml::read(content.get(start..end)?).next()? {
        XmlEvent::Start(element) => Some(element),
        _ => None,
    }
}

impl Backend {
    /// The `lib/web` folder of each of the workspace's Magento projects:
    /// the store's own, or the one in the package that deploys it.
    fn magento_lib_web_dirs(&self) -> Vec<PathBuf> {
        self.magento
            .projects
            .read()
            .iter()
            .filter_map(|(root, vendor_dir, _)| {
                let vendor = root.join(vendor_dir);
                [
                    root.join("lib/web"),
                    vendor.join("magento/magento2-base/lib/web"),
                    vendor.join("mage-os/magento2-base/lib/web"),
                ]
                .into_iter()
                .find(|dir| dir.is_dir())
            })
            .collect()
    }

    /// The files of the static file `key` names, each theme's first.
    pub(crate) fn magento_asset_files(&self, key: &str) -> Vec<PathBuf> {
        let (module, path) = split_asset_key(key);
        let lib_web = if module.is_none() {
            self.magento_lib_web_dirs()
        } else {
            Vec::new()
        };
        files_in(
            &asset_dirs(&self.magento_components(), module, &lib_web),
            path,
        )
    }

    /// Whether the static file `key` names is in its module or a theme.
    /// `None` for one without a module, and of a module the project lacks,
    /// which are not known to be missing.
    pub(crate) fn magento_asset_exists(&self, key: &str) -> Option<bool> {
        let module = split_asset_key(key).0?;
        self.magento_components().module(module)?;
        Some(!self.magento_asset_files(key).is_empty())
    }

    /// The files of the email template `key` names, each theme's first.
    pub(crate) fn magento_email_template_files(&self, key: &str) -> Vec<PathBuf> {
        let Some((area, module, file)) = split_email_template_key(key) else {
            return Vec::new();
        };
        files_in(&email_dirs(&self.magento_components(), area, module), file)
    }

    /// Whether the email template `key` names is in its module or a theme
    /// of its area.  `None` for a module the project lacks.
    pub(crate) fn magento_email_template_exists(&self, key: &str) -> Option<bool> {
        let (_, module, _) = split_email_template_key(key)?;
        self.magento_components().module(module)?;
        Some(!self.magento_email_template_files(key).is_empty())
    }

    /// The start of each of `files`.
    fn magento_file_locations(files: &[PathBuf]) -> Vec<Location> {
        files
            .iter()
            .filter_map(|file| crate::util::path_to_url(file))
            .map(|uri| crate::definition::point_location(uri, Position::new(0, 0)))
            .collect()
    }

    /// The start of every file of the static file `key` names.
    pub(crate) fn magento_asset_locations(&self, key: &str) -> Vec<Location> {
        Self::magento_file_locations(&self.magento_asset_files(key))
    }

    /// The start of every file of the email template `key` names.
    pub(crate) fn magento_email_template_locations(&self, key: &str) -> Vec<Location> {
        Self::magento_file_locations(&self.magento_email_template_files(key))
    }

    /// The hover text of a name whose files are `files`: the files.
    pub(crate) fn magento_files_detail(&self, files: &[PathBuf]) -> String {
        if files.is_empty() {
            return "No file is there".to_string();
        }
        files
            .iter()
            .map(|file| {
                let uri = crate::util::path_to_uri(file);
                let shown = self
                    .workspace_relative_path(&uri)
                    .unwrap_or_else(|| file.to_string_lossy().into_owned());
                format!("- `{shown}`")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The hover text of the static file `key` names: its files.
    pub(crate) fn magento_asset_detail(&self, key: &str) -> String {
        self.magento_files_detail(&self.magento_asset_files(key))
    }

    /// The hover text of the email template `key` names: its files.
    pub(crate) fn magento_email_template_detail(&self, key: &str) -> String {
        self.magento_files_detail(&self.magento_email_template_files(key))
    }

    /// Complete a static file's name in the `src` of a layout's `<css>`,
    /// `<script>`, `<link>`, or `<remove>`, a folder at a time: below a
    /// module's name, its files; without one, the files of the themes and
    /// `lib/web`, and the modules.
    pub(crate) fn magento_asset_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project()
            || super::xml_names::xml_kind(uri) != Some(super::xml_names::XmlKind::Layout)
        {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let TypingSite::Attribute {
            element,
            attribute: "src",
            start,
        } = crate::xml::typing_site(content, cursor)?
        else {
            return None;
        };
        if !ASSET_ELEMENTS.contains(&element) {
            return None;
        }
        let filter = FileFilter::of(element);
        let typed = content.get(start..cursor)?;
        let components = self.magento_components();
        let items = match typed.split_once("::") {
            Some((module, path)) => {
                components.module(module)?;
                let dirs = asset_dirs(&components, Some(module), &[]);
                entry_items(
                    &format!("{module}::"),
                    path,
                    folder_entries(&dirs, path, filter),
                )
            }
            None => {
                let dirs = asset_dirs(&components, None, &self.magento_lib_web_dirs());
                let mut items = entry_items("", typed, folder_entries(&dirs, typed, filter));
                if !typed.contains('/') {
                    let typed = typed.as_bytes();
                    items.extend(
                        components
                            .modules()
                            .iter()
                            .filter(|module| {
                                module
                                    .name
                                    .as_bytes()
                                    .get(..typed.len())
                                    .is_some_and(|head| head.eq_ignore_ascii_case(typed))
                            })
                            .map(|module| {
                                let text = format!("{}::", module.name);
                                (text.clone(), text, CompletionItemKind::Module)
                            }),
                    );
                }
                items
            }
        };
        path_response(items, content, start, position)
    }

    /// Complete an email template's `file` in an `email_templates.xml`, a
    /// folder at a time, from the files of the module and the area the
    /// `<template>` names.
    pub(crate) fn magento_email_template_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() || !is_email_templates_uri(uri) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let TypingSite::Attribute {
            element: "template",
            attribute: "file",
            start,
        } = crate::xml::typing_site(content, cursor)?
        else {
            return None;
        };
        let tag = tag_at(content, cursor)?;
        let module = tag.attribute(&["module"])?.value.trim().to_string();
        let area = Area::from_folder(tag.attribute(&["area"])?.value.trim())?;
        let typed = content.get(start..cursor)?;
        let dirs = email_dirs(&self.magento_components(), area, &module);
        let items = entry_items("", typed, folder_entries(&dirs, typed, FileFilter::Any));
        path_response(items, content, start, position)
    }
}

#[cfg(test)]
#[path = "view_files_tests.rs"]
mod tests;
