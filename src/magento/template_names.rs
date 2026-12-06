//! Template names: the `Vendor_Module::path` a block renders.
//!
//! ```php
//! $this->setTemplate('Acme_Shop::cart/summary.phtml');
//! protected $_template = 'cart/summary.phtml';
//! ```
//!
//! ```xml
//! <block class="Acme\Shop\Block\Cart" name="acme.cart" template="cart.phtml"/>
//! ```
//!
//! A name without its module belongs to the module of the block's class,
//! as `AbstractBlock::extractModuleName()` reads it (see
//! [`block_module`]): the class a `$this->setTemplate()` or a `$_template`
//! is written in, or the `class` a layout gives the block.  Each name is a
//! [`StringKeyKind::MagentoTemplate`] key, always with its module, so
//! that every spelling of one template shares a key, over the path alone
//! when the name is written with its module, whose part is a module name
//! (see [`super::module_names`]).  The files are its
//! declarations: the module's version in each area folder, and each
//! theme's, which Magento picks from by the area and the theme chain it
//! renders in.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::RwLock;
use tower_lsp_server::gen_lsp_types::{CompletionResponse, Location, Position};

use super::layout::{LayoutBlock, block_module, read_layout_file};
use super::{Area, MagentoComponents, TEMPLATE_EXTENSION, Theme};
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};

/// The key of the template `name` names, a template written without its
/// module being `module`'s: `Vendor_Module::path`, with no `/` before the
/// path.  `None` for a name that is no template, and for one without its
/// module when `module` is unknown.
pub(crate) fn template_key(name: &str, module: Option<&str>) -> Option<String> {
    let name = name.trim();
    if !name.ends_with(".phtml") {
        return None;
    }
    let (module, path) = match name.split_once("::") {
        Some((module, path)) => (module, path),
        None => (module?, name),
    };
    let path = path.trim_start_matches('/');
    let is_module = module.split_once('_').is_some_and(|(vendor, name)| {
        !vendor.is_empty()
            && !name.is_empty()
            && module
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    });
    (is_module && path.len() > ".phtml".len() && !path.contains("::"))
        .then(|| format!("{module}::{path}"))
}

/// The module and the path of a template key.
pub(crate) fn split_template_key(key: &str) -> Option<(&str, &str)> {
    key.split_once("::")
}

/// Add the spans of the template `key`, written as `raw` at `start`, to
/// `out`: the template's, and the module's when the name is written with
/// its module, which then goes to the module rather than the template.
pub(crate) fn push_template_spans(key: String, raw: &str, start: usize, out: &mut Vec<SymbolSpan>) {
    push_module_path_spans(StringKeyKind::MagentoTemplate, key, raw, start, out);
}

/// [`push_template_spans`] for any name of `kind` written as
/// `Vendor_Module::path`, or as the path alone.
pub(crate) fn push_module_path_spans(
    kind: StringKeyKind,
    key: String,
    raw: &str,
    start: usize,
    out: &mut Vec<SymbolSpan>,
) {
    let end = start + raw.len();
    let path_start = match super::module_names::template_module_span(raw, start) {
        Some((module, path_start)) => {
            out.push(module);
            path_start
        }
        None => start,
    };
    out.push(SymbolSpan {
        start: path_start as u32,
        end: end as u32,
        kind: SymbolKind::StringKey {
            kind,
            key,
            is_write: false,
            is_optional: false,
        },
    });
}

/// The template spans of `content`, a layout file: each `template`
/// attribute of a `<block>` or `<referenceBlock>`, each `template`
/// argument, and each `setTemplate` action.  A name without its module is
/// the module's of the block's class, which `class_of` turns a virtual
/// type into, and is left out when the block has none of its own or of a
/// `<block>` of the same name in the file.
pub(crate) fn layout_template_spans(
    content: &str,
    class_of: impl Fn(&str) -> String,
) -> Vec<SymbolSpan> {
    fn declared_class<'a>(block: &'a LayoutBlock, blocks: &'a [LayoutBlock]) -> Option<&'a str> {
        block.class.as_deref().or_else(|| {
            let name = block.name.as_deref()?;
            blocks
                .iter()
                .filter(|other| !other.reference && other.name.as_deref() == Some(name))
                .find_map(|other| other.class.as_deref())
        })
    }
    let file = read_layout_file(content);
    let mut spans = Vec::new();
    for block in &file.blocks {
        let module =
            declared_class(block, &file.blocks).and_then(|class| block_module(&class_of(class)));
        for template in &block.templates {
            let Some(key) = template_key(&template.name, module.as_deref()) else {
                continue;
            };
            let raw = content
                .get(template.start as usize..template.end as usize)
                .unwrap_or_default();
            push_template_spans(key, raw, template.start as usize, &mut spans);
        }
    }
    spans
}

/// Where the template name being typed at `cursor` in a layout file
/// starts: inside the `template` attribute of a `<block>` or
/// `<referenceBlock>`, or in the text of an `<argument name="template">`.
fn layout_template_start(content: &str, cursor: usize) -> Option<usize> {
    match crate::xml::typing_site(content, cursor)? {
        // In the text of an `<argument>` named `template`.
        crate::xml::TypingSite::Text {
            element: "argument",
            tag,
            start,
        } => tag
            .split_whitespace()
            .any(|attribute| attribute == "name=\"template\"" || attribute == "name='template'")
            .then_some(start),
        crate::xml::TypingSite::Attribute {
            element: "block" | "referenceBlock",
            attribute: "template",
            start,
        } => Some(start),
        _ => None,
    }
}

/// The path of each template file below `dir`, relative to it with `/`
/// between folders.
fn template_paths(dir: &Path, out: &mut Vec<String>) {
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == TEMPLATE_EXTENSION)
                && let Ok(relative) = path.strip_prefix(dir)
                && let Some(relative) = relative.to_str()
            {
                out.push(relative.replace('\\', "/"));
            }
        }
    }
}

/// The folders of `module`'s templates in each area, its own `view/<area>`
/// folders.
fn module_template_dirs(module_dir: &Path) -> Vec<PathBuf> {
    module_view_dirs(module_dir, "templates")
}

/// The `folder` of each of a module's `view/<area>` folders, sorted.
pub(crate) fn module_view_dirs(module_dir: &Path, folder: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(module_dir.join("view")) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| Area::from_folder(name).is_some())
        })
        .map(|entry| entry.path().join(folder))
        .collect();
    dirs.sort();
    dirs
}

/// Every template name of `components`, sorted: each module's templates and
/// the ones a theme adds for a module.
fn all_template_names(components: &MagentoComponents) -> Vec<String> {
    let mut names: HashSet<String> = HashSet::new();
    let mut paths = Vec::new();
    for module in components.modules() {
        for dir in module_template_dirs(&module.dir) {
            template_paths(&dir, &mut paths);
        }
        names.extend(
            paths
                .drain(..)
                .map(|path| format!("{}::{path}", module.name)),
        );
    }
    for theme in components.themes() {
        let Ok(entries) = std::fs::read_dir(&theme.dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Some(module) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if !module.contains('_') {
                continue;
            }
            template_paths(&entry.path().join("templates"), &mut paths);
            names.extend(paths.drain(..).map(|path| format!("{module}::{path}")));
        }
    }
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort();
    names
}

/// The file of `module`'s template `path` in `theme`.
fn theme_template_file(theme: &Theme, module: &str, path: &str) -> PathBuf {
    theme.dir.join(module).join("templates").join(path)
}

/// A theme a template can be overridden in: the theme's name, the file its
/// version would be, and the file the theme renders for the template now,
/// which the override starts as a copy of.
pub(crate) struct TemplateOverride {
    pub(crate) theme: String,
    pub(crate) target: PathBuf,
    pub(crate) source: PathBuf,
}

/// The components template names were read for, and the names.
type ReadNames = (Arc<MagentoComponents>, Arc<[String]>);

/// Every template name, as last read for the components it was read for.
#[derive(Default)]
pub(crate) struct TemplateNamesState {
    names: RwLock<Option<ReadNames>>,
}

impl TemplateNamesState {
    /// Forget the names, for a template that was added or removed.
    pub(crate) fn clear(&self) {
        *self.names.write() = None;
    }
}

impl Backend {
    /// Every template name of the workspace's Magento projects.
    fn magento_template_names(&self) -> Arc<[String]> {
        let components = self.magento_components();
        let state = &self.magento.template_names;
        if let Some((known, names)) = state.names.read().as_ref()
            && Arc::ptr_eq(known, &components)
        {
            return Arc::clone(names);
        }
        let names: Arc<[String]> = all_template_names(&components).into();
        *state.names.write() = Some((components, Arc::clone(&names)));
        names
    }

    /// Forget the template names when the file at `uri` is a template, which
    /// may have been added or removed.
    pub(crate) fn note_magento_template_change(&self, uri: &str) {
        if uri.ends_with(TEMPLATE_EXTENSION) {
            self.magento.template_names.clear();
        }
    }

    /// The files of the template `key` names: the module's version in each
    /// area, then each theme's.  Empty for a module the project lacks.
    pub(crate) fn magento_template_files(&self, key: &str) -> Vec<PathBuf> {
        let Some((module_name, path)) = split_template_key(key) else {
            return Vec::new();
        };
        let components = self.magento_components();
        let mut files: Vec<PathBuf> = components
            .module(module_name)
            .map(|module| module_template_dirs(&module.dir))
            .unwrap_or_default()
            .into_iter()
            .map(|dir| dir.join(path))
            .collect();
        files.extend(
            components
                .themes()
                .iter()
                .map(|theme| theme_template_file(theme, module_name, path)),
        );
        files.retain(|file| file.is_file());
        files
    }

    /// Whether the template `key` names has a file in its module or a
    /// theme.  `None` for a template of a module the project lacks, which
    /// is not known to be missing.
    pub(crate) fn magento_template_exists(&self, key: &str) -> Option<bool> {
        let (module, _) = split_template_key(key)?;
        self.magento_components().module(module)?;
        Some(!self.magento_template_files(key).is_empty())
    }

    /// The project's own themes the template `key` names can be overridden
    /// in: those of `area` (of every area for `None` and for
    /// [`Area::Base`]) that have no version of it yet and render one,
    /// which is the nearest ancestor theme's or else the module's own, in
    /// the theme's area or in `view/base`, as Magento falls back.
    pub(crate) fn magento_template_overrides(
        &self,
        key: &str,
        area: Option<Area>,
    ) -> Vec<TemplateOverride> {
        let Some((module_name, path)) = split_template_key(key) else {
            return Vec::new();
        };
        if !crate::util::is_contained_relative_path(Path::new(path)) {
            return Vec::new();
        }
        let components = self.magento_components();
        let Some(module) = components.module(module_name) else {
            return Vec::new();
        };
        let mut overrides = Vec::new();
        for theme in components.themes() {
            if area.is_some_and(|area| area != Area::Base && area != theme.area) {
                continue;
            }
            let target = theme_template_file(theme, module_name, path);
            if target.exists()
                || self.package_info_for_path(&theme.dir).0 != crate::ClassCompletionOrigin::Project
            {
                continue;
            }
            let inherited = components
                .theme_chain(&theme.name)
                .into_iter()
                .skip(1)
                .map(|ancestor| theme_template_file(ancestor, module_name, path));
            let own = [theme.area, Area::Base].into_iter().map(|area| {
                module
                    .dir
                    .join("view")
                    .join(area.folder())
                    .join("templates")
                    .join(path)
            });
            if let Some(source) = inherited.chain(own).find(|file| file.is_file()) {
                overrides.push(TemplateOverride {
                    theme: theme.name.clone(),
                    target,
                    source,
                });
            }
        }
        overrides
    }

    /// The start of every file of the template `key` names.
    pub(crate) fn magento_template_locations(&self, key: &str) -> Vec<Location> {
        self.magento_template_files(key)
            .iter()
            .filter_map(|file| crate::util::path_to_url(file))
            .map(|uri| crate::definition::point_location(uri, Position::new(0, 0)))
            .collect()
    }

    /// The hover text of the template `key` names: its files.
    pub(crate) fn magento_template_detail(&self, key: &str) -> String {
        let files = self.magento_template_files(key);
        if files.is_empty() {
            return "No template file is there".to_string();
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

    /// The template names to complete where a block of `module` names one:
    /// those of its own module without the module first, then all of them.
    fn magento_template_candidates(&self, module: Option<&str>) -> Vec<String> {
        let names = self.magento_template_names();
        let mut out: Vec<String> = Vec::with_capacity(names.len());
        if let Some(module) = module {
            let own = format!("{module}::");
            out.extend(
                names
                    .iter()
                    .filter_map(|name| name.strip_prefix(&own))
                    .map(str::to_string),
            );
        }
        out.extend(names.iter().cloned());
        out
    }

    /// Complete a template name in a PHP string a block names one in: the
    /// argument of `setTemplate()` and the value of `$_template`, short
    /// names in the module of the class the cursor is in.
    pub(crate) fn try_magento_template_completion(
        &self,
        content: &str,
        position: Position,
        code: &crate::completion::source::code_context::CodeContext<'_>,
        ctx: &crate::types::FileContext,
    ) -> Option<CompletionResponse> {
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let (quote, _) = code.open_string?;
        let literal_start = quote + 1;
        let names_template =
            crate::completion::eloquent_string::detect_string_call_context(content, cursor, code)
                .is_some_and(|call| {
                    call.arg_index == 0
                        && !call.is_static
                        && call.method_name.eq_ignore_ascii_case("setTemplate")
                })
                || code
                    .code_before
                    .strip_suffix('=')
                    .is_some_and(|before| before.trim_end().ends_with("$_template"));
        if !names_template {
            return None;
        }
        let offset = cursor as u32;
        let module = ctx
            .classes
            .iter()
            .filter(|class| class.start_offset <= offset && offset < class.end_offset)
            .min_by_key(|class| class.end_offset - class.start_offset)
            .and_then(|class| block_module(&class.fqn()));
        self.symfony_names_response(
            StringKeyKind::MagentoTemplate,
            self.magento_template_candidates(module.as_deref()),
            content,
            literal_start,
            cursor,
            position,
        )
    }

    /// Complete a template name in a layout file, in the `template` of a
    /// block or the text of a `template` argument.
    pub(crate) fn magento_layout_template_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project()
            || crate::magento::xml_names::xml_kind(uri)
                != Some(crate::magento::xml_names::XmlKind::Layout)
        {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = layout_template_start(content, cursor)?;
        self.symfony_names_response(
            StringKeyKind::MagentoTemplate,
            self.magento_template_candidates(None),
            content,
            start,
            cursor,
            position,
        )
    }
}

#[cfg(test)]
#[path = "template_names_tests.rs"]
mod tests;
