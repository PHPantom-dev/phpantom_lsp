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
//! A block's `<arguments>` become its data, each typed by its `xsi:type`,
//! so a template's `$block->getData('view_model')` is what the layouts
//! give the blocks that render it under that name.
//!
//! The layouts and the blocks' PHP are read on first use and kept, file by
//! file, until a file changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use parking_lot::{Mutex, RwLock};

use super::di::{DiConfig, di_name};
use super::{Area, MagentoComponents, TEMPLATE_EXTENSION, Theme};
use crate::Backend;
use crate::atom::atom;
use crate::lazy_index::LazyIndex;
use crate::php_type::PhpType;
use crate::xml::{XmlEvent, read};

/// The class a `<block>` that names none is made of.
pub(crate) const TEMPLATE_BLOCK: &str = "Magento\\Framework\\View\\Element\\Template";

/// The most block classes `$block` is a union of.  A template more blocks
/// render is one of core's generic ones, for which a union of some of them
/// would be wrong and one of all of them no help, so it stays a
/// [`TEMPLATE_BLOCK`].
pub(super) const MAX_BLOCK_CLASSES: usize = 4;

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
    /// Each `<argument>` of its `<arguments>`, which become the block's
    /// data.
    pub(crate) arguments: Vec<LayoutArgument>,
}

/// One `<argument>` a layout gives a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutArgument {
    pub(crate) name: String,
    pub(crate) value: ArgumentValue,
}

/// What an argument's `xsi:type` makes of it, as the layout argument
/// interpreters `app/etc/di.xml` lists evaluate it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ArgumentValue {
    /// The class the object manager is asked for, as written without a
    /// leading `\`; empty until its text is read.
    Object(String),
    /// A `string`, and a `url`, which the URL builder makes a string of.
    String,
    Boolean,
    /// A `number`, which `Number::evaluate()` checks and returns as written.
    Number,
    Null,
    /// An `array`, and an `options` source's options.
    Array,
    /// A `helper` method's result or a type no interpreter takes.
    Other,
}

impl ArgumentValue {
    fn from_xsi_type(xsi_type: &str) -> Self {
        match xsi_type {
            "object" => Self::Object(String::new()),
            "string" | "url" => Self::String,
            "boolean" => Self::Boolean,
            "number" => Self::Number,
            "null" => Self::Null,
            "array" | "options" => Self::Array,
            _ => Self::Other,
        }
    }

    /// The type of the value, an object of the class `real` gives the one
    /// written.
    fn php_type(&self, real: impl Fn(&str) -> String) -> PhpType {
        match self {
            Self::Object(class) if !class.is_empty() => PhpType::named(atom(&real(class))),
            Self::String => PhpType::string(),
            Self::Boolean => PhpType::bool(),
            Self::Number => PhpType::numeric_string(),
            Self::Null => PhpType::null(),
            Self::Array => PhpType::array(),
            Self::Object(_) | Self::Other => PhpType::mixed(),
        }
    }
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
    /// The block names, aliases, and handles it writes (see
    /// [`super::layout_names`]).
    pub(crate) names: Vec<super::layout_names::LayoutName>,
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
    /// A block's `<argument>`, by the indexes of the block and of the
    /// argument, and whether its text is a template of the block.
    Argument {
        block: usize,
        argument: usize,
        template: bool,
    },
    Other,
}

/// Read the blocks `content`, a layout file, declares and refers to.
pub(crate) fn read_layout_file(content: &str) -> LayoutFile {
    let mut file = LayoutFile::default();
    let mut open: Vec<Open> = Vec::new();
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                super::layout_names::read_element_names(&element, content, &mut file.names);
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
                            arguments: Vec::new(),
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
                    ("argument", Open::Arguments(at)) => {
                        let name = element
                            .attribute(&["name"])
                            .map(|name| name.value.trim().to_string())
                            .unwrap_or_default();
                        if name.is_empty() {
                            Open::Other
                        } else {
                            let value = element
                                .attribute(&["xsi:type"])
                                .map_or(ArgumentValue::Other, |xsi_type| {
                                    ArgumentValue::from_xsi_type(xsi_type.value.trim())
                                });
                            let arguments = &mut file.blocks[at].arguments;
                            let template = name == "template";
                            arguments.push(LayoutArgument { name, value });
                            Open::Argument {
                                block: at,
                                argument: arguments.len() - 1,
                                template,
                            }
                        }
                    }
                    ("argument", Open::SetTemplate(at)) => Open::Template(at),
                    _ => Open::Other,
                };
                if !element.is_empty {
                    open.push(opened);
                }
            }
            XmlEvent::Text(text) => match open.last() {
                Some(Open::Template(at)) => {
                    if let Some(template) = LayoutTemplate::read(text, content) {
                        file.blocks[*at].templates.push(template);
                    }
                }
                Some(Open::Argument {
                    block,
                    argument,
                    template,
                }) => {
                    let block = &mut file.blocks[*block];
                    if let ArgumentValue::Object(class) = &mut block.arguments[*argument].value
                        && class.is_empty()
                    {
                        *class = di_name(&text.value).to_string();
                    }
                    if *template && let Some(template) = LayoutTemplate::read(text, content) {
                        block.templates.push(template);
                    }
                }
                _ => {}
            },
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
    pub(crate) uri: String,
    /// The handle the file is, its name without `.xml`.  `None` for a page
    /// layout, which a page selects by its `layout` rather than by handle.
    pub(crate) handle: Option<String>,
    /// The themes with an override of the file, which replaces it in them
    /// and in the themes that inherit from them.
    pub(crate) replaced_in: Vec<String>,
}

/// Every layout file and the templates every block's PHP names.
#[derive(Default)]
pub(crate) struct LayoutIndex {
    /// The components it was read for.
    pub(crate) components: Arc<MagentoComponents>,
    pub(crate) sources: Vec<LayoutSource>,
    /// Each block class and a template it names in its PHP.
    pub(crate) php: Vec<(String, String)>,
}

/// What the layouts give the blocks that render a template.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct TemplateRendering {
    /// The classes of the blocks: empty when nothing names the template,
    /// and `[Template]` when more than [`MAX_BLOCK_CLASSES`] do.
    pub(crate) classes: Vec<String>,
    /// Each argument the layouts give those blocks, in the order first
    /// given, with the type of its value: a union when they give it
    /// different types, with `null` when some block is given none.
    pub(crate) arguments: Vec<(String, PhpType)>,
}

/// The block classes that render `template` (see [`rendering`]).
#[cfg(test)]
pub(crate) fn rendering_classes(
    template: &TemplateFile,
    components: &MagentoComponents,
    sources: &[LayoutSource],
    php: &[(String, String)],
    virtual_type: impl Fn(&str, Option<Area>) -> Option<String>,
) -> Vec<String> {
    rendering(template, components, sources, php, virtual_type).classes
}

/// The blocks that render `template`, as `sources` and `php` declare them,
/// a virtual type taken as the class `virtual_type` gives it in an area.
///
/// A block is every element of one name, or one element without a name.
/// It renders the template when a template its elements set names it for
/// one of its classes, or, when they set none, the PHP of one of its
/// classes names it; its arguments are those of all its elements.
pub(crate) fn rendering(
    template: &TemplateFile,
    components: &MagentoComponents,
    sources: &[LayoutSource],
    php: &[(String, String)],
    virtual_type: impl Fn(&str, Option<Area>) -> Option<String>,
) -> TemplateRendering {
    let chains = rendering_chains(template, components);
    let applicable: Vec<&LayoutSource> = sources
        .iter()
        .filter(|source| template.serves(source.area) && is_loaded(source, &chains))
        .collect();

    // What the layouts say of each block name's class (see `Named::classes`).
    let mut named: HashMap<&str, Named<'_>> = HashMap::new();
    for block in applicable.iter().flat_map(|source| &source.file.blocks) {
        let Some(name) = block.name.as_deref() else {
            continue;
        };
        named.entry(name).or_default().add(block);
    }

    let area = (template.area != Area::Base).then_some(template.area);
    let real = |class: &str| virtual_type(class, area).unwrap_or_else(|| class.to_string());
    let mut out: Vec<String> = Vec::new();
    let add = |class: String, out: &mut Vec<String>| {
        if !out.contains(&class) {
            out.push(class);
        }
    };
    let mut rendering_blocks: Vec<Vec<&LayoutBlock>> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for block in applicable.iter().flat_map(|source| &source.file.blocks) {
        let (elements, classes): (Vec<&LayoutBlock>, Vec<&str>) = match block.name.as_deref() {
            Some(name) => {
                if !seen.insert(name) {
                    continue;
                }
                let known = &named[name];
                (known.elements.clone(), known.classes())
            }
            None => (
                vec![block],
                vec![block.class.as_deref().unwrap_or(TEMPLATE_BLOCK)],
            ),
        };
        let sets_template = elements.iter().any(|element| !element.templates.is_empty());
        let mut renders = false;
        for class in classes {
            let class = real(class);
            let names_it = if sets_template {
                elements
                    .iter()
                    .flat_map(|element| &element.templates)
                    .any(|named| template.is_named_by(&named.name, &class))
            } else {
                php.iter()
                    .any(|(own, name)| *own == class && template.is_named_by(name, own))
            };
            if names_it {
                renders = true;
                add(class, &mut out);
            }
        }
        if renders {
            rendering_blocks.push(elements);
        }
    }
    for (class, name) in php {
        if template.is_named_by(name, class) {
            add(class.clone(), &mut out);
        }
    }
    if out.len() > MAX_BLOCK_CLASSES {
        return TemplateRendering {
            classes: vec![TEMPLATE_BLOCK.to_string()],
            arguments: Vec::new(),
        };
    }

    // Each argument with the types it is given, and how many blocks give it.
    let mut given: Vec<(&str, Vec<PhpType>, usize)> = Vec::new();
    for elements in &rendering_blocks {
        let mut own: Vec<&str> = Vec::new();
        for argument in elements.iter().flat_map(|element| &element.arguments) {
            let ty = argument.value.php_type(real);
            let at = match given.iter().position(|(name, ..)| *name == argument.name) {
                Some(at) => at,
                None => {
                    given.push((&argument.name, Vec::new(), 0));
                    given.len() - 1
                }
            };
            let (_, types, blocks) = &mut given[at];
            if !types.contains(&ty) {
                types.push(ty);
            }
            if !own.contains(&argument.name.as_str()) {
                own.push(&argument.name);
                *blocks += 1;
            }
        }
    }
    let arguments = given
        .into_iter()
        .map(|(name, mut types, blocks)| {
            if blocks < rendering_blocks.len() && !types.contains(&PhpType::null()) {
                types.push(PhpType::null());
            }
            let ty = if types.iter().any(PhpType::is_mixed) {
                PhpType::mixed()
            } else if types.len() == 1 {
                types.remove(0)
            } else {
                PhpType::union(types)
            };
            (name.to_string(), ty)
        })
        .collect();
    TemplateRendering {
        classes: out,
        arguments,
    }
}

/// What the layouts say of the class of one block name.
#[derive(Default)]
pub(super) struct Named<'a> {
    /// Its declarations and references.
    elements: Vec<&'a LayoutBlock>,
    /// Each class its declarations and references name.
    classes: Vec<&'a str>,
    declared_with_class: bool,
    declared_without_class: bool,
}

impl<'a> Named<'a> {
    /// Take in a declaration or reference of the name.
    pub(super) fn add(&mut self, block: &'a LayoutBlock) {
        self.elements.push(block);
        match block.class.as_deref() {
            Some(class) => {
                if !self.classes.contains(&class) {
                    self.classes.push(class);
                }
                self.declared_with_class |= !block.reference;
            }
            None => self.declared_without_class |= !block.reference,
        }
    }

    /// The classes the block may be: those named, and `Template` where a
    /// declaration names none and no other declaration names one, since a
    /// declaration of a name another declared keeps the class it has.  A
    /// name only references give is a block nothing declares, which is
    /// never made, so renders nothing.
    pub(super) fn classes(&self) -> Vec<&'a str> {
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

/// One theme `template` renders in: its area and the names of the theme and
/// its ancestors, whose layouts are loaded there.
pub(super) type ThemeChain<'a> = (Area, Vec<&'a str>);

/// The themes `template` renders in: for a theme's version, the themes that
/// inherit it, and for a module's, every theme of the areas it serves.
fn rendering_chains<'a>(
    template: &TemplateFile,
    components: &'a MagentoComponents,
) -> Vec<ThemeChain<'a>> {
    let mut chains = theme_chains(components);
    chains.retain(|(area, chain)| match template.theme.as_deref() {
        Some(own) => chain.contains(&own),
        None => template.serves(*area),
    });
    chains
}

/// Every theme of `components`, as a [`ThemeChain`].
pub(super) fn theme_chains(components: &MagentoComponents) -> Vec<ThemeChain<'_>> {
    components
        .themes()
        .iter()
        .map(|theme| {
            let chain = components
                .theme_chain(&theme.name)
                .into_iter()
                .map(|known| known.name.as_str())
                .collect();
            (theme.area, chain)
        })
        .collect()
}

/// Whether one of `chains` loads `source`: a theme's file in the theme and
/// those inheriting from it, and a module's in every theme of its area,
/// unless an override in the theme or an ancestor replaces it.  A module's
/// file is loaded too when none of `chains` is of its area, since it is
/// loaded whichever theme is in use.
pub(super) fn is_loaded(source: &LayoutSource, chains: &[ThemeChain<'_>]) -> bool {
    let mut relevant = chains
        .iter()
        .filter(|(area, chain)| match source.theme.as_deref() {
            Some(theme) => chain.contains(&theme),
            None => source.area == Area::Base || source.area == *area,
        })
        .peekable();
    if source.theme.is_none() && relevant.peek().is_none() {
        return true;
    }
    relevant.any(|(_, chain)| {
        !source
            .replaced_in
            .iter()
            .any(|theme| chain.contains(&theme.as_str()))
    })
}

/// The folders of a module's area or a theme's module that hold layout
/// files: its handles, and its page layouts, whether the file is a page
/// layout being the second.
const LAYOUT_DIRS: [(&str, bool); 2] = [("layout", false), ("page_layout", true)];

/// One layout file: where it is, its area, its theme, whether it is a page
/// layout, and, for an override, the file it replaces.
struct LayoutPath {
    path: PathBuf,
    area: Area,
    theme: Option<String>,
    page_layout: bool,
    replaces: Option<PathBuf>,
}

/// The folder below a theme's `Vendor_Module/<layout folder>` that holds
/// its overrides of the module's own files.
const OVERRIDE_BASE: [&str; 2] = ["override", "base"];

/// The folder below a theme's `Vendor_Module/<layout folder>` that holds
/// its overrides of an ancestor theme's files, in `<Vendor>/<theme>/`.
const OVERRIDE_THEME: [&str; 2] = ["override", "theme"];

/// Every layout file of `components`, as Magento's layout file collectors
/// find them: each module's `view/<area>/layout` and `page_layout`, and
/// each theme's `Vendor_Module/layout` and `page_layout`, with the theme's
/// overrides in `override/base` (of the module's file for the theme's
/// area) and in `override/theme/<Vendor>/<ancestor>` (of the ancestor's).
fn layout_paths(components: &MagentoComponents) -> Vec<LayoutPath> {
    let mut out = Vec::new();
    for module in components.modules() {
        let Ok(entries) = std::fs::read_dir(module.dir.join("view")) else {
            continue;
        };
        let mut areas: Vec<(PathBuf, Area)> = entries
            .flatten()
            .filter_map(|entry| {
                let area = Area::from_folder(entry.file_name().to_str()?)?;
                Some((entry.path(), area))
            })
            .collect();
        areas.sort_by(|a, b| a.0.cmp(&b.0));
        for (dir, area) in areas {
            for (folder, page_layout) in LAYOUT_DIRS {
                for path in xml_files(&dir.join(folder)) {
                    out.push(LayoutPath {
                        path,
                        area,
                        theme: None,
                        page_layout,
                        replaces: None,
                    });
                }
            }
        }
    }
    for theme in components.themes() {
        let ancestors = components.theme_chain(&theme.name);
        for (module, dir) in sorted_dirs(&theme.dir) {
            if !module.contains('_') {
                continue;
            }
            for (folder, page_layout) in LAYOUT_DIRS {
                let folder_dir = dir.join(folder);
                let mut push = |path: PathBuf, replaces: Option<PathBuf>| {
                    out.push(LayoutPath {
                        path,
                        area: theme.area,
                        theme: Some(theme.name.clone()),
                        page_layout,
                        replaces,
                    });
                };
                for path in xml_files(&folder_dir) {
                    push(path, None);
                }
                let replaced_module = components.module(&module).map(|module| {
                    module
                        .dir
                        .join("view")
                        .join(theme.area.folder())
                        .join(folder)
                });
                for path in xml_files(&joined(&folder_dir, OVERRIDE_BASE)) {
                    let replaces = replaced_module
                        .as_ref()
                        .zip(path.file_name())
                        .map(|(dir, name)| dir.join(name));
                    push(path, replaces);
                }
                let overrides = joined(&folder_dir, OVERRIDE_THEME);
                for (vendor, vendor_dir) in sorted_dirs(&overrides) {
                    for (name, ancestor_dir) in sorted_dirs(&vendor_dir) {
                        let ancestor = format!("{}/{vendor}/{name}", theme.area.folder());
                        let replaced = ancestors
                            .iter()
                            .skip(1)
                            .find(|known| known.name == ancestor)
                            .map(|known| known.dir.join(&module).join(folder));
                        for path in xml_files(&ancestor_dir) {
                            let replaces = replaced
                                .as_ref()
                                .zip(path.file_name())
                                .map(|(dir, name)| dir.join(name));
                            push(path, replaces);
                        }
                    }
                }
            }
        }
    }
    out
}

/// The folders in `dir`, by name, sorted.
fn sorted_dirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| Some((entry.file_name().to_str()?.to_string(), entry.path())))
        .collect();
    out.sort();
    out
}

/// The `.xml` files in `dir`, sorted.  Magento reads no folder below a
/// layout folder but a theme's overrides.
fn xml_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "xml"))
        .collect();
    out.sort();
    out
}

/// A theme a layout file can be extended or overridden in: the theme's
/// name and the file each would be.  `overridden` is `None` for a
/// module's `view/base` file, which no theme can override.
pub(crate) struct LayoutOverride {
    pub(crate) theme: String,
    pub(crate) extended: PathBuf,
    pub(crate) overridden: Option<PathBuf>,
}

/// The project's own themes the layout file at `path`, a module's or a
/// theme's, can be extended or overridden in: for a module's file, those
/// of its area (of every area for `view/base`), and for a theme's, those
/// that inherit from the theme.  A theme that already extends or
/// overrides it is left out.  `is_own` tells whether a theme's folder is
/// the project's own.
pub(crate) fn layout_overrides(
    path: &Path,
    components: &MagentoComponents,
    is_own: impl Fn(&Path) -> bool,
) -> Vec<LayoutOverride> {
    if path.extension().is_none_or(|extension| extension != "xml") {
        return Vec::new();
    }
    let path = crate::util::canonical_path_for_comparison(path);
    let is_layout_folder = |folder: &str| LAYOUT_DIRS.iter().any(|(known, _)| *known == folder);
    let mut out = Vec::new();
    let mut offer = |theme: &Theme, extended: PathBuf, overridden: Option<PathBuf>| {
        if is_own(&theme.dir)
            && !extended.exists()
            && !overridden.as_deref().is_some_and(Path::exists)
        {
            out.push(LayoutOverride {
                theme: theme.name.clone(),
                extended,
                overridden,
            });
        }
    };
    if let Some(owner) = components.theme_at(&path) {
        let Some(&[module, folder, name]) = relative_parts(&path, &owner.dir).as_deref() else {
            return Vec::new();
        };
        let Some((_, code)) = owner.name.split_once('/') else {
            return Vec::new();
        };
        if !module.contains('_') || !is_layout_folder(folder) {
            return Vec::new();
        }
        for theme in components.themes() {
            if theme.name == owner.name
                || !components
                    .theme_chain(&theme.name)
                    .iter()
                    .any(|known| known.name == owner.name)
            {
                continue;
            }
            let dir = theme.dir.join(module).join(folder);
            let overridden = joined(&joined(&dir, OVERRIDE_THEME), code.split('/')).join(name);
            offer(theme, dir.join(name), Some(overridden));
        }
    } else if let Some(owner) = components.module_at(&path) {
        let Some(&["view", area, folder, name]) = relative_parts(&path, &owner.dir).as_deref()
        else {
            return Vec::new();
        };
        let Some(area) = Area::from_folder(area) else {
            return Vec::new();
        };
        if !is_layout_folder(folder) {
            return Vec::new();
        }
        for theme in components.themes() {
            if area != Area::Base && area != theme.area {
                continue;
            }
            let dir = theme.dir.join(&owner.name).join(folder);
            // Magento replaces only a module's file of the theme's own
            // area with an override, so a `view/base` file is extended.
            let overridden = (area != Area::Base).then(|| joined(&dir, OVERRIDE_BASE).join(name));
            offer(theme, dir.join(name), overridden);
        }
    }
    out
}

/// The names of the parts of `path` below `dir`.
fn relative_parts<'a>(path: &'a Path, dir: &Path) -> Option<Vec<&'a str>> {
    path.strip_prefix(dir)
        .ok()?
        .components()
        .map(|part| part.as_os_str().to_str())
        .collect()
}

/// `dir` with each of `parts` below it.
fn joined<'a>(dir: &Path, parts: impl IntoIterator<Item = &'a str>) -> PathBuf {
    let mut out = dir.to_path_buf();
    for part in parts {
        out.push(part);
    }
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
    (uri.ends_with(".xml") && (uri.contains("/layout/") || uri.contains("/page_layout/")))
        || (uri.ends_with(".php") && uri.contains("/Block/"))
}

/// Each block class one file declares and a template it names for itself.
type BlockTemplates = Arc<[(String, String)]>;

/// The blocks that render one template, and what they were worked out
/// from.  The index and configuration are held weakly, so that an entry
/// does not keep a superseded generation of either alive; while the
/// handle lives, its allocation cannot be reused for a newer one.
struct Rendering {
    index: Weak<LayoutIndex>,
    di: Weak<DiConfig>,
    blocks: Arc<RenderingBlocks>,
}

/// The classes of the blocks that render a template and the arguments the
/// layouts give them (see [`TemplateRendering`]).
#[derive(Default)]
pub(crate) struct RenderingBlocks {
    /// `None` when nothing names the template.
    pub(crate) classes: Option<Arc<[String]>>,
    pub(crate) arguments: Vec<(String, PhpType)>,
}

/// What the layouts and blocks declare, kept between requests.
#[derive(Default)]
pub(crate) struct LayoutState {
    /// The assembled index, until a file changes.
    index: LazyIndex<LayoutIndex>,
    /// Each layout file as last read.  This and `blocks` are locked while a
    /// change clears `index`, so that a file read before the change is not
    /// kept after it.
    layouts: RwLock<HashMap<PathBuf, Arc<LayoutFile>>>,
    /// The templates each block file names, as last read.
    blocks: RwLock<HashMap<PathBuf, BlockTemplates>>,
    /// The classes each template file is rendered by.
    renderings: Mutex<HashMap<PathBuf, Rendering>>,
    /// The names the layouts declare, as last read from the index.
    pub(super) names: Mutex<Option<Arc<super::layout_names::LayoutNames>>>,
}

impl LayoutState {
    /// Forget everything, for a change to the modules.
    pub(crate) fn clear(&self) {
        {
            let mut layouts = self.layouts.write();
            let mut blocks = self.blocks.write();
            layouts.clear();
            blocks.clear();
            self.index.clear();
        }
        self.renderings.lock().clear();
        *self.names.lock() = None;
    }

    /// Forget what the file at `path` declares, or, for a template, the
    /// blocks it was found to be rendered by.
    fn forget_file(&self, path: &Path) {
        self.renderings.lock().remove(path);
        if path
            .extension()
            .is_some_and(|extension| extension == TEMPLATE_EXTENSION)
        {
            return;
        }
        let mut layouts = self.layouts.write();
        let mut blocks = self.blocks.write();
        layouts.remove(path);
        blocks.remove(path);
        self.index.clear();
    }
}

impl Backend {
    /// Every layout file and block of the workspace's Magento projects.
    pub(crate) fn magento_layout_index(&self) -> Arc<LayoutIndex> {
        let components = self.magento_components();
        self.magento.layout.index.get_current_or_build(
            |index| Arc::ptr_eq(&index.components, &components),
            || self.read_layout_index(&components),
        )
    }

    fn read_layout_index(&self, components: &Arc<MagentoComponents>) -> LayoutIndex {
        let state = &self.magento.layout;
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut replacements: Vec<(PathBuf, String)> = Vec::new();
        let mut sources: Vec<LayoutSource> = layout_paths(components)
            .into_iter()
            .filter_map(|layout| {
                let path = layout.path;
                let file = self.magento_view_file(&state.layouts, &path, |content| {
                    let mut file = read_layout_file(content);
                    // Only the declarations are read from the index; the
                    // rest are found in the workspace's symbol maps.
                    file.names.retain(|name| name.declares);
                    Arc::new(file)
                })?;
                let handle = (!layout.page_layout)
                    .then(|| path.file_stem()?.to_str().map(str::to_string))
                    .flatten();
                if let (Some(replaced), Some(theme)) = (layout.replaces, &layout.theme) {
                    replacements.push((replaced, theme.clone()));
                }
                let uri = crate::util::path_to_uri(&path);
                paths.push(path);
                Some(LayoutSource {
                    area: layout.area,
                    theme: layout.theme,
                    file,
                    uri,
                    handle,
                    replaced_in: Vec::new(),
                })
            })
            .collect();
        for (replaced, theme) in replacements {
            if let Some(at) = paths.iter().position(|path| *path == replaced) {
                sources[at].replaced_in.push(theme);
            }
        }
        let php = block_paths(components)
            .iter()
            .filter_map(|path| {
                self.magento_view_file(&state.blocks, path, |content| {
                    block_templates(content).into()
                })
            })
            .flat_map(|named| named.to_vec())
            .collect();
        LayoutIndex {
            components: Arc::clone(components),
            sources,
            php,
        }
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
        let index = &self.magento.layout.index;
        let clears = index.clears();
        let file = read(&self.content_at_path(path)?);
        let mut cache = cache.write();
        // Kept by an edit to the block while this read it.
        if let Some(file) = cache.get(path) {
            return Some(Arc::clone(file));
        }
        if index.clears() == clears {
            cache.insert(path.to_path_buf(), Arc::clone(&file));
        }
        Some(file)
    }

    /// The block classes that render the template at `path`, as the layouts
    /// and the blocks' own code name them.  `None` when nothing names it,
    /// and for a file that is no template.
    pub(crate) fn magento_template_block_classes(&self, path: &Path) -> Option<Arc<[String]>> {
        self.magento_template_rendering(path)?.classes.clone()
    }

    /// The blocks that render the template at `path` (see
    /// [`RenderingBlocks`]).  `None` for a file that is no template.
    pub(crate) fn magento_template_rendering(&self, path: &Path) -> Option<Arc<RenderingBlocks>> {
        let components = self.magento_components();
        let template = components.template_file(path)?;
        let index = self.magento_layout_index();
        let di = self.magento_di();
        if let Some(known) = self.magento.layout.renderings.lock().get(path)
            && Weak::as_ptr(&known.index) == Arc::as_ptr(&index)
            && Weak::as_ptr(&known.di) == Arc::as_ptr(&di)
        {
            return Some(Arc::clone(&known.blocks));
        }
        let rendering = rendering(
            &template,
            &components,
            &index.sources,
            &index.php,
            |name, area| di.virtual_type_class(name, area),
        );
        let blocks = Arc::new(RenderingBlocks {
            classes: (!rendering.classes.is_empty()).then(|| rendering.classes.into()),
            arguments: rendering.arguments,
        });
        self.magento.layout.renderings.lock().insert(
            path.to_path_buf(),
            Rendering {
                index: Arc::downgrade(&index),
                di: Arc::downgrade(&di),
                blocks: Arc::clone(&blocks),
            },
        );
        Some(blocks)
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
        let mut blocks = state.blocks.write();
        let unchanged = match blocks.get(&path) {
            Some(known) if **known == *named => return,
            Some(_) => false,
            None => named.is_empty(),
        };
        // Kept even when it names nothing, for an index being built that has
        // read the block as it was.
        blocks.insert(path, named);
        if !unchanged {
            state.index.clear();
        }
    }

    /// Forget what a changed layout file or block declared, so that the
    /// layouts are read again on next use, and what a changed template
    /// was rendered by.
    pub(crate) fn note_magento_layout_change(&self, uri: &str) {
        if !is_layout_input(uri) && !uri.ends_with(TEMPLATE_EXTENSION) {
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
