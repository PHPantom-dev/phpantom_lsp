//! The block classes that render a template, as the layouts and the blocks'
//! own code name them.
//!
//! A layout file (a module's `view/<area>/layout/*.xml`, a theme's
//! `Vendor_Module/layout/*.xml`) declares blocks with `<block>`, each with
//! a class (`Template` when it names none) and a template, and changes a
//! block another file declares with `<referenceBlock>`, whose `class` and
//! `template` replace the block's.  A template is also set by an
//! `<action method="setTemplate">`, by a `template` argument, which
//! `Template`'s constructor passes to `setTemplate()`, and in PHP by a
//! block's `$_template` default or its own `$this->setTemplate()` call.
//!
//! A template name is `Vendor_Module::path`, or the path alone, which
//! `Template::getTemplateFile()` looks for in the module of the block's
//! class (`AbstractBlock::extractModuleName()`: its namespace up to
//! `\Block\`).  Magento finds the file in the rendering area through the
//! theme chain, then in the module's area folder, then in `view/base`, so a
//! template file is rendered by the blocks the layouts of the areas it
//! serves give its name.
//!
//! The layouts and the blocks' PHP are read on first use and kept, file by
//! file, until a file changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};

use super::di::{DiConfig, di_name};
use super::{Area, MagentoComponents};
use crate::Backend;
use crate::xml::{XmlEvent, read};

/// The class a `<block>` that names none is made of.
pub(crate) const TEMPLATE_BLOCK: &str = "Magento\\Framework\\View\\Element\\Template";

/// The most block classes `$block` is a union of.  A template more blocks
/// render is one of core's generic ones, for which a union of some of them
/// would be wrong and one of all of them no help, so it stays a
/// [`TEMPLATE_BLOCK`].
const MAX_BLOCK_CLASSES: usize = 4;

/// One `<block>` or `<referenceBlock>` of a layout file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LayoutBlock {
    /// `None` for a block declared without a name.
    pub(crate) name: Option<String>,
    /// As written, without a leading `\`.
    pub(crate) class: Option<String>,
    /// Every template the element sets: its attribute, its `template`
    /// argument, and its `setTemplate` actions.
    pub(crate) templates: Vec<LayoutTemplate>,
    /// Whether it is a `<referenceBlock>`.
    pub(crate) reference: bool,
}

/// A template a layout sets, as written, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutTemplate {
    pub(crate) name: String,
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl LayoutTemplate {
    fn read(value: crate::xml::XmlValue<'_>, content: &str) -> Option<Self> {
        let value = value.trimmed(content)?;
        Some(Self {
            name: value.value.into_owned(),
            start: value.start as u32,
            end: value.end as u32,
        })
    }
}

/// What one layout file declares.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct LayoutFile {
    pub(crate) blocks: Vec<LayoutBlock>,
}

/// What an open element of a layout file is, as far as reading blocks
/// needs to know.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    /// A `<block>` or `<referenceBlock>`, by its index in the file.
    Block(usize),
    /// A block's `<arguments>`.
    Arguments(usize),
    /// A block's `<action method="setTemplate">`.
    SetTemplate(usize),
    /// An `<argument>` whose text is a template of the block.
    Template(usize),
    Other,
}

/// Read the blocks `content`, a layout file, declares and refers to.
pub(crate) fn read_layout_file(content: &str) -> LayoutFile {
    let mut file = LayoutFile::default();
    let mut open: Vec<Open> = Vec::new();
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let parent = open.last().copied().unwrap_or(Open::Other);
                let opened = match (element.name(), parent) {
                    (name @ ("block" | "referenceBlock"), _) => {
                        let attribute = |name: &str| {
                            element
                                .attribute(&[name])
                                .map(|value| di_name(&value.value).to_string())
                                .filter(|value| !value.is_empty())
                        };
                        file.blocks.push(LayoutBlock {
                            name: attribute("name"),
                            class: attribute("class"),
                            templates: element
                                .attribute(&["template"])
                                .and_then(|value| LayoutTemplate::read(value, content))
                                .into_iter()
                                .collect(),
                            reference: name == "referenceBlock",
                        });
                        Open::Block(file.blocks.len() - 1)
                    }
                    ("arguments", Open::Block(at)) => Open::Arguments(at),
                    ("action", Open::Block(at))
                        if element
                            .attribute(&["method"])
                            .is_some_and(|method| method.value.trim() == "setTemplate") =>
                    {
                        Open::SetTemplate(at)
                    }
                    ("argument", Open::Arguments(at))
                        if element
                            .attribute(&["name"])
                            .is_some_and(|name| name.value.trim() == "template") =>
                    {
                        Open::Template(at)
                    }
                    ("argument", Open::SetTemplate(at)) => Open::Template(at),
                    _ => Open::Other,
                };
                if !element.is_empty {
                    open.push(opened);
                }
            }
            XmlEvent::Text(text) => {
                if let Some(Open::Template(at)) = open.last()
                    && let Some(template) = LayoutTemplate::read(text, content)
                {
                    file.blocks[*at].templates.push(template);
                }
            }
            XmlEvent::End(_) => {
                open.pop();
            }
        }
    }
    file
}

/// The templates `content`, the PHP of a block, names for its own class:
/// each `$_template` it assigns and each `$this->setTemplate()` it calls
/// with a string literal, with the class the file declares.
pub(crate) fn block_templates(content: &str) -> Vec<(String, String)> {
    let bytes = content.as_bytes();
    let mut templates: Vec<String> = Vec::new();
    for at in memchr::memmem::find_iter(bytes, b"_template") {
        let before = &content[..at];
        if !(before.ends_with('$') || before.ends_with("->")) {
            continue;
        }
        let after = content[at + "_template".len()..].trim_start();
        let Some(value) = after
            .strip_prefix('=')
            .filter(|rest| !rest.starts_with('='))
        else {
            continue;
        };
        templates.extend(string_literal(value));
    }
    for at in memchr::memmem::find_iter(bytes, b"$this->setTemplate(") {
        templates.extend(string_literal(&content[at + "$this->setTemplate(".len()..]));
    }
    if templates.is_empty() {
        return Vec::new();
    }
    let Some(class) = crate::classmap_scanner::find_classes(bytes)
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    templates
        .into_iter()
        .map(|template| (class.clone(), template))
        .collect()
}

/// The string literal `source` starts with, after whitespace, when it has
/// no escapes.
fn string_literal(source: &str) -> Option<String> {
    let source = source.trim_start();
    let quote = source.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    let (value, _) = source[1..].split_once(quote)?;
    (!value.is_empty() && !value.contains(['\\', '$'])).then(|| value.to_string())
}

/// The module whose templates a block of `class` finds a template written
/// without its module in: `AbstractBlock::extractModuleName()`, the
/// namespace before `\Block\` with `_` for `\`.  `None` for a class outside
/// a `Block` namespace.
pub(crate) fn block_module(class: &str) -> Option<String> {
    let at = class.find("\\Block\\")?;
    Some(class[..at].replace('\\', "_")).filter(|module| !module.is_empty())
}

/// A template file: the name blocks render it by and where it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateFile {
    /// `Vendor_Module`.
    pub module: String,
    /// The path below the module's `templates` folder, with `/` between
    /// folders.
    pub path: String,
    /// The area it is rendered in, `Base` for every area.
    pub area: Area,
    /// The theme it is in, when it is a theme's version of the template.
    pub theme: Option<String>,
}

impl TemplateFile {
    /// Whether `name`, a template as a block of `class` sets it, names this
    /// file.
    fn is_named_by(&self, name: &str, class: &str) -> bool {
        let (module, path) = match name.split_once("::") {
            Some((module, path)) => (module.to_string(), path),
            None => match block_module(class) {
                Some(module) => (module, name),
                None => return false,
            },
        };
        module == self.module && path.trim_start_matches('/') == self.path
    }

    /// Whether a layout of `area` is loaded where this file renders.
    fn serves(&self, area: Area) -> bool {
        self.area == Area::Base || area == Area::Base || area == self.area
    }
}

/// One layout file, with the area it is read in and the theme it is in.
pub(crate) struct LayoutSource {
    pub(crate) area: Area,
    pub(crate) theme: Option<String>,
    pub(crate) file: Arc<LayoutFile>,
}

/// Every layout file and the templates every block's PHP names.
#[derive(Default)]
pub(crate) struct LayoutIndex {
    /// The components it was read for.
    components: Arc<MagentoComponents>,
    pub(crate) sources: Vec<LayoutSource>,
    /// Each block class and a template it names in its PHP.
    pub(crate) php: Vec<(String, String)>,
}

/// The block classes that render `template`, as `sources` and `php`
/// declare them, a virtual type taken as the class `virtual_type` gives it
/// in an area.  Empty when nothing names the template, and `[Template]` when
/// more than [`MAX_BLOCK_CLASSES`] do.
pub(crate) fn rendering_classes(
    template: &TemplateFile,
    components: &MagentoComponents,
    sources: &[LayoutSource],
    php: &[(String, String)],
    virtual_type: impl Fn(&str, Option<Area>) -> Option<String>,
) -> Vec<String> {
    let themes = serving_themes(template, components);
    let applicable: Vec<&LayoutSource> = sources
        .iter()
        .filter(|source| {
            template.serves(source.area)
                && source
                    .theme
                    .as_deref()
                    .is_none_or(|theme| themes.iter().any(|known| known == theme))
        })
        .collect();

    // What the layouts say of each block name's class (see `Named::classes`).
    let mut named: HashMap<&str, Named<'_>> = HashMap::new();
    for block in applicable.iter().flat_map(|source| &source.file.blocks) {
        let Some(name) = block.name.as_deref() else {
            continue;
        };
        let known = named.entry(name).or_default();
        match block.class.as_deref() {
            Some(class) => {
                if !known.classes.contains(&class) {
                    known.classes.push(class);
                }
                known.declared_with_class |= !block.reference;
            }
            None => known.declared_without_class |= !block.reference,
        }
    }

    let area = (template.area != Area::Base).then_some(template.area);
    let real = |class: &str| virtual_type(class, area).unwrap_or_else(|| class.to_string());
    let mut out: Vec<String> = Vec::new();
    let add = |class: String, out: &mut Vec<String>| {
        if !out.contains(&class) {
            out.push(class);
        }
    };
    for block in applicable.iter().flat_map(|source| &source.file.blocks) {
        if block.templates.is_empty() {
            continue;
        }
        let classes: Vec<&str> = match block.name.as_deref().and_then(|name| named.get(name)) {
            Some(known) => known.classes(),
            None => vec![block.class.as_deref().unwrap_or(TEMPLATE_BLOCK)],
        };
        for class in classes {
            let class = real(class);
            if block
                .templates
                .iter()
                .any(|named| template.is_named_by(&named.name, &class))
            {
                add(class, &mut out);
            }
        }
    }
    for (class, name) in php {
        if template.is_named_by(name, class) {
            add(class.clone(), &mut out);
        }
    }
    if out.len() > MAX_BLOCK_CLASSES {
        return vec![TEMPLATE_BLOCK.to_string()];
    }
    out
}

/// What the layouts say of the class of one block name.
#[derive(Default)]
struct Named<'a> {
    /// Each class its declarations and references name.
    classes: Vec<&'a str>,
    declared_with_class: bool,
    declared_without_class: bool,
}

impl<'a> Named<'a> {
    /// The classes the block may be: those named, and `Template` where a
    /// declaration names none and no other declaration names one, since a
    /// declaration of a name another declared keeps the class it has.  A
    /// name only references give is a block nothing declares, which is
    /// never made, so renders nothing.
    fn classes(&self) -> Vec<&'a str> {
        if !self.declared_with_class && !self.declared_without_class {
            return Vec::new();
        }
        let mut classes = self.classes.clone();
        if self.declared_without_class && !self.declared_with_class {
            classes.push(TEMPLATE_BLOCK);
        }
        classes
    }
}

/// The themes whose layouts are loaded where `template` renders: for a
/// theme's version, the themes that inherit it and their ancestors, and
/// for a module's, every theme of the areas it serves.
fn serving_themes(template: &TemplateFile, components: &MagentoComponents) -> Vec<String> {
    let Some(own) = template.theme.as_deref() else {
        return components
            .themes()
            .iter()
            .filter(|theme| template.serves(theme.area))
            .map(|theme| theme.name.clone())
            .collect();
    };
    let mut out: Vec<String> = Vec::new();
    for theme in components.themes() {
        let chain = components.theme_chain(&theme.name);
        if chain.iter().any(|known| known.name == own) {
            for known in chain {
                if !out.contains(&known.name) {
                    out.push(known.name.clone());
                }
            }
        }
    }
    out
}

/// Every layout file of `components`, with its area and theme: each
/// module's `view/<area>/layout`, and each theme's `Vendor_Module/layout`,
/// with the folders below them (a theme's `override`).
fn layout_paths(components: &MagentoComponents) -> Vec<(PathBuf, Area, Option<String>)> {
    let mut out = Vec::new();
    for module in components.modules() {
        let Ok(entries) = std::fs::read_dir(module.dir.join("view")) else {
            continue;
        };
        let mut areas: Vec<(PathBuf, Area)> = entries
            .flatten()
            .filter_map(|entry| {
                let area = Area::from_folder(entry.file_name().to_str()?)?;
                Some((entry.path().join("layout"), area))
            })
            .collect();
        areas.sort_by(|a, b| a.0.cmp(&b.0));
        for (dir, area) in areas {
            for path in xml_files(&dir) {
                out.push((path, area, None));
            }
        }
    }
    for theme in components.themes() {
        let Ok(entries) = std::fs::read_dir(&theme.dir) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.contains('_'))
            })
            .map(|entry| entry.path().join("layout"))
            .collect();
        dirs.sort();
        for dir in dirs {
            for path in xml_files(&dir) {
                out.push((path, theme.area, Some(theme.name.clone())));
            }
        }
    }
    out
}

/// The `.xml` files in `dir` and the folders below it, sorted.
fn xml_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "xml") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// The PHP files of each module's `Block` folder, where Magento keeps its
/// blocks (a template written without its module is only found for a
/// class in a `Block` namespace).
fn block_paths(components: &MagentoComponents) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for module in components.modules() {
        let mut pending = vec![module.dir.join("Block")];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    pending.push(path);
                } else if path.extension().is_some_and(|extension| extension == "php") {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out
}

/// Whether `uri` names a file the layout index reads: a layout file or the
/// PHP of a block.
fn is_layout_input(uri: &str) -> bool {
    (uri.ends_with(".xml") && uri.contains("/layout/"))
        || (uri.ends_with(".php") && uri.contains("/Block/"))
}

/// Each block class one file declares and a template it names for itself.
type BlockTemplates = Arc<[(String, String)]>;

/// The classes that render one template, and what they were worked out
/// from.
struct Rendering {
    index: Arc<LayoutIndex>,
    di: Arc<DiConfig>,
    classes: Option<Arc<[String]>>,
}

/// What the layouts and blocks declare, kept between requests.
#[derive(Default)]
pub(crate) struct LayoutState {
    /// The assembled index, until a file changes.
    index: RwLock<Option<Arc<LayoutIndex>>>,
    /// Held while the index is assembled, so that it is read once.
    building: Mutex<()>,
    /// Each layout file as last read.
    layouts: RwLock<HashMap<PathBuf, Arc<LayoutFile>>>,
    /// The templates each block file names, as last read.
    blocks: RwLock<HashMap<PathBuf, BlockTemplates>>,
    /// The classes each template file is rendered by.
    renderings: Mutex<HashMap<PathBuf, Rendering>>,
}

impl LayoutState {
    /// Forget everything, for a change to the modules.
    pub(crate) fn clear(&self) {
        *self.index.write() = None;
        self.layouts.write().clear();
        self.blocks.write().clear();
        self.renderings.lock().clear();
    }

    /// Forget what the file at `path` declares.
    fn forget_file(&self, path: &Path) {
        self.layouts.write().remove(path);
        self.blocks.write().remove(path);
        *self.index.write() = None;
    }
}

impl Backend {
    /// Every layout file and block of the workspace's Magento projects.
    fn magento_layout_index(&self) -> Arc<LayoutIndex> {
        let components = self.magento_components();
        let state = &self.magento.layout;
        let current = |index: &Option<Arc<LayoutIndex>>| {
            index
                .as_ref()
                .filter(|index| Arc::ptr_eq(&index.components, &components))
                .map(Arc::clone)
        };
        if let Some(index) = current(&state.index.read()) {
            return index;
        }
        let _building = state.building.lock();
        if let Some(index) = current(&state.index.read()) {
            return index;
        }
        let sources = layout_paths(&components)
            .into_iter()
            .filter_map(|(path, area, theme)| {
                let file = self.magento_view_file(&state.layouts, &path, |content| {
                    Arc::new(read_layout_file(content))
                })?;
                Some(LayoutSource { area, theme, file })
            })
            .collect();
        let php = block_paths(&components)
            .iter()
            .filter_map(|path| {
                self.magento_view_file(&state.blocks, path, |content| {
                    block_templates(content).into()
                })
            })
            .flat_map(|named| named.to_vec())
            .collect();
        let index = Arc::new(LayoutIndex {
            components,
            sources,
            php,
        });
        *state.index.write() = Some(Arc::clone(&index));
        index
    }

    /// What `read` makes of the file at `path`, read from its open buffer
    /// when it has one, and kept in `cache`.
    fn magento_view_file<T: ?Sized>(
        &self,
        cache: &RwLock<HashMap<PathBuf, Arc<T>>>,
        path: &Path,
        read: impl Fn(&str) -> Arc<T>,
    ) -> Option<Arc<T>> {
        if let Some(file) = cache.read().get(path) {
            return Some(Arc::clone(file));
        }
        let uri = crate::util::path_to_uri(path);
        let open = self.open_files.read().get(&uri).cloned();
        let content = match open {
            Some(content) => content,
            None => Arc::new(crate::util::read_file_to_string(path).ok()?),
        };
        let file = read(&content);
        cache.write().insert(path.to_path_buf(), Arc::clone(&file));
        Some(file)
    }

    /// The block classes that render the template at `path`, as the layouts
    /// and the blocks' own code name them.  `None` when nothing names it,
    /// and for a file that is no template.
    pub(crate) fn magento_template_block_classes(&self, path: &Path) -> Option<Arc<[String]>> {
        let components = self.magento_components();
        let template = components.template_file(path)?;
        let index = self.magento_layout_index();
        let di = self.magento_di();
        if let Some(known) = self.magento.layout.renderings.lock().get(path)
            && Arc::ptr_eq(&known.index, &index)
            && Arc::ptr_eq(&known.di, &di)
        {
            return known.classes.clone();
        }
        let classes = rendering_classes(
            &template,
            &components,
            &index.sources,
            &index.php,
            |name, area| di.virtual_type_class(name, area),
        );
        let classes: Option<Arc<[String]>> = (!classes.is_empty()).then(|| classes.into());
        self.magento.layout.renderings.lock().insert(
            path.to_path_buf(),
            Rendering {
                index,
                di,
                classes: classes.clone(),
            },
        );
        classes
    }

    /// Keep what the block at `uri`, now `content`, names, and forget the
    /// index when that changed.  An edit that leaves its templates alone
    /// keeps the index.
    pub(crate) fn note_magento_block_source(&self, uri: &str, content: &str) {
        if !uri.ends_with(".php") || !uri.contains("/Block/") || !self.is_magento_project() {
            return;
        }
        let Some(path) = crate::util::uri_to_path(uri) else {
            return;
        };
        // Keyed as the index reads it: under the module's canonical folder.
        let path = dunce::canonicalize(&path).unwrap_or(path);
        let named: BlockTemplates = block_templates(content).into();
        let state = &self.magento.layout;
        let unchanged = match state.blocks.read().get(&path) {
            Some(known) => **known == *named,
            None => named.is_empty(),
        };
        if unchanged {
            return;
        }
        state.blocks.write().insert(path, named);
        *state.index.write() = None;
    }

    /// Forget what a changed layout file or block declared, so that the
    /// layouts are read again on next use.
    pub(crate) fn note_magento_layout_change(&self, uri: &str) {
        if !is_layout_input(uri) {
            return;
        }
        let Some(path) = crate::util::uri_to_path(uri) else {
            return;
        };
        let state = &self.magento.layout;
        state.forget_file(&path);
        if let Ok(canonical) = dunce::canonicalize(&path)
            && canonical != path
        {
            state.forget_file(&canonical);
        }
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
