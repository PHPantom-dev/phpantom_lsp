//! Configuration paths: the `section/group/field` a store's configuration
//! value is kept under.
//!
//! ```xml
//! <!-- etc/adminhtml/system.xml -->
//! <section id="acme_shop">
//!     <group id="checkout">
//!         <field id="limit"><label>Limit</label></field>
//!     </group>
//! </section>
//!
//! <!-- etc/config.xml -->
//! <default><acme_shop><checkout><limit>10</limit></checkout></acme_shop></default>
//! ```
//!
//! ```php
//! $this->scopeConfig->getValue('acme_shop/checkout/limit');
//! const XML_PATH_LIMIT = 'acme_shop/checkout/limit';
//! ```
//!
//! A path is a [`StringKeyKind::MagentoConfigPath`] key.  An admin field
//! declares one (groups nest, so a path can be longer than three parts,
//! and a field's `<config_path>` stores it under another), and so does each
//! value under `<default>` in a module's `config.xml`.  A field's
//! `<include>` of another file puts that file's groups where the include
//! is written.  The scope configuration's `getValue()` and `isSetFlag()`
//! read a path, and so does a class constant named the way Magento names
//! the ones that hold one (`XML_PATH_…`, `CONFIG_PATH_…`).  A path may be
//! read with neither a field nor a default, so nothing reports an unknown
//! one.  The files of the modules in `vendor/` are read here for every
//! module the component map lists, on first use, and kept until one of
//! them or the module order changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{CompletionResponse, Position};

use super::di::{load_order, module_config_paths};
use super::{Area, MagentoComponents};
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolMap, SymbolSpan};
use crate::xml::{XmlEvent, read};

/// The file name of a module's admin configuration fields.
const SYSTEM_FILE: &str = "system.xml";

/// The file name of a module's configuration defaults.
const CONFIG_FILE: &str = "config.xml";

/// Whether `uri` names a module's `etc/adminhtml/system.xml`.
pub(crate) fn is_system_uri(uri: &str) -> bool {
    uri.ends_with("/etc/adminhtml/system.xml")
}

/// Whether `uri` names a file a `system.xml` can include, which Magento
/// keeps in the module's `etc/adminhtml/system/` folder.
pub(crate) fn is_system_include_uri(uri: &str) -> bool {
    uri.ends_with(".xml")
        && uri
            .rsplit_once('/')
            .is_some_and(|(dir, _)| dir.ends_with("/etc/adminhtml/system"))
}

/// Whether `uri` names a module's `etc/config.xml`.
pub(crate) fn is_config_uri(uri: &str) -> bool {
    uri.ends_with("/etc/config.xml")
}

/// Whether a configuration file at `uri` declares configuration paths.
pub(crate) fn declares_config_paths(uri: &str) -> bool {
    is_system_uri(uri) || is_system_include_uri(uri) || is_config_uri(uri)
}

/// Whether `name`, a class constant's, is one Magento names the constants
/// that hold a configuration path by.
pub(crate) fn is_config_path_constant(name: &str) -> bool {
    name.starts_with("XML_PATH") || name.contains("CONFIG_PATH")
}

/// Whether `value` reads as a configuration path: at least a section, a
/// group, and a field, each of letters, digits, and underscores.
pub(crate) fn looks_like_config_path(value: &str) -> bool {
    value.split('/').count() >= 3
        && value.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

/// A section or group a field sits in: its ID, and its label.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) id: String,
    pub(crate) label: Option<String>,
}

/// What declares a configuration path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Declared {
    /// An admin field, with the IDs and labels of its section, its groups,
    /// and itself, outermost first.
    Field { scopes: Vec<Scope> },
    /// A default value, as written.
    Default { value: String },
}

/// One declaration of a configuration path, and where the path is written:
/// a field's ID (or its `<config_path>`), or a default's element name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Declaration {
    pub(crate) path: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) declared: Declared,
}

/// A file a `system.xml` includes, as `Vendor_Module::system/file.xml`,
/// and the sections and groups it is included in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Include {
    pub(crate) module: String,
    pub(crate) file: String,
    pub(crate) scopes: Vec<Scope>,
}

/// What a `system.xml`, or a file it includes, declares.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct SystemFile {
    pub(crate) fields: Vec<Declaration>,
    pub(crate) includes: Vec<Include>,
}

/// A field being read: its ID or `<config_path>`, and its label.
struct OpenField {
    id: (String, usize, usize),
    config_path: Option<(String, usize, usize)>,
    label: Option<String>,
    /// How many elements are open around the field's own.
    depth: usize,
}

/// Read the fields `content`, a `system.xml` or a file one includes,
/// declares, as `Config\Model\Config\Structure\Converter` reads them:
/// each `<field>` directly in a `<section>` or `<group>`, under the IDs of
/// the ones around it after `scopes`, the ones an include is written in.
pub(crate) fn read_system(content: &str, scopes: &[Scope]) -> SystemFile {
    let mut file = SystemFile::default();
    // Each open element's name, and whether it is a section or group that
    // pushed a scope.
    let mut elements: Vec<(&str, bool)> = Vec::new();
    let mut scopes: Vec<Scope> = scopes.to_vec();
    let mut field: Option<OpenField> = None;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                let parent = elements.last().map(|(name, _)| *name);
                let in_scope = matches!(parent, Some("section" | "group"));
                let mut pushed = false;
                match name {
                    "section" | "group" if field.is_none() => {
                        if let Some(id) = element.attribute(&["id"])
                            && !id.value.is_empty()
                        {
                            if !element.is_empty {
                                scopes.push(Scope {
                                    id: id.value.into_owned(),
                                    label: None,
                                });
                                pushed = true;
                            }
                        } else if !element.is_empty {
                            // A section or group without an ID holds no
                            // path; its fields are left out.
                            scopes.push(Scope::default());
                            pushed = true;
                        }
                    }
                    "field" if in_scope && field.is_none() => {
                        if let Some(id) = element.attribute(&["id"])
                            && !id.value.is_empty()
                        {
                            let open = OpenField {
                                id: (id.value.into_owned(), id.start, id.end),
                                config_path: None,
                                label: None,
                                depth: elements.len(),
                            };
                            if element.is_empty {
                                push_field(&mut file, &scopes, open);
                            } else {
                                field = Some(open);
                            }
                        }
                    }
                    "include" if field.is_none() => {
                        if let Some(path) = element.attribute(&["path"])
                            && let Some((module, file_path)) = path.value.split_once("::")
                            && !module.is_empty()
                            && !file_path.is_empty()
                        {
                            file.includes.push(Include {
                                module: module.to_string(),
                                file: file_path.to_string(),
                                scopes: scopes.clone(),
                            });
                        }
                    }
                    _ => {}
                }
                if !element.is_empty {
                    elements.push((name, pushed));
                }
            }
            XmlEvent::Text(text) => {
                let Some((name, _)) = elements.last() else {
                    continue;
                };
                let parent = elements
                    .len()
                    .checked_sub(2)
                    .map(|at| elements[at].0)
                    .unwrap_or("");
                match (*name, parent) {
                    ("label", "field") => {
                        if let Some(open) = field.as_mut()
                            && open.depth + 2 == elements.len()
                        {
                            open.label = text.trimmed(content).map(|t| t.value.into_owned());
                        }
                    }
                    ("config_path", "field") => {
                        if let Some(open) = field.as_mut()
                            && open.depth + 2 == elements.len()
                            && let Some(path) = text.trimmed(content)
                        {
                            open.config_path =
                                Some((path.value.into_owned(), path.start, path.end));
                        }
                    }
                    ("label", "section" | "group") if field.is_none() => {
                        let owner = elements[elements.len() - 2].1;
                        if owner && let Some(scope) = scopes.last_mut() {
                            scope.label = text.trimmed(content).map(|t| t.value.into_owned());
                        }
                    }
                    _ => {}
                }
            }
            XmlEvent::End(_) => {
                let Some((_, pushed)) = elements.pop() else {
                    continue;
                };
                if field
                    .as_ref()
                    .is_some_and(|open| open.depth == elements.len())
                {
                    if let Some(open) = field.take() {
                        push_field(&mut file, &scopes, open);
                    }
                } else if pushed {
                    scopes.pop();
                }
            }
        }
    }
    file
}

/// Record a field read in `scopes`, unless one of them has no ID.
fn push_field(file: &mut SystemFile, scopes: &[Scope], field: OpenField) {
    let field_scopes = || {
        let mut all = scopes.to_vec();
        all.push(Scope {
            id: field.id.0.clone(),
            label: field.label.clone(),
        });
        all
    };
    let (path, start, end) = match &field.config_path {
        Some(written) => written.clone(),
        None => {
            if scopes.is_empty() || scopes.iter().any(|scope| scope.id.is_empty()) {
                return;
            }
            let mut path = String::new();
            for scope in scopes {
                path.push_str(&scope.id);
                path.push('/');
            }
            path.push_str(&field.id.0);
            (path, field.id.1, field.id.2)
        }
    };
    file.fields.push(Declaration {
        path,
        start,
        end,
        declared: Declared::Field {
            scopes: field_scopes(),
        },
    });
}

/// Read the defaults `content`, a `config.xml`, declares: each element
/// under `<config><default>` that holds no element, by the names of the
/// elements down to it.
pub(crate) fn read_defaults(content: &str) -> Vec<Declaration> {
    // Each open element below `<default>`: its name, where it is written,
    // its text, and whether it holds an element.
    struct Open<'a> {
        name: &'a str,
        start: usize,
        end: usize,
        value: String,
        has_children: bool,
    }
    let mut out = Vec::new();
    let mut outer: Vec<&str> = Vec::new();
    let mut open: Vec<Open<'_>> = Vec::new();
    let path_of = |open: &[Open<'_>], leaf: &str| {
        let mut path = String::new();
        for element in open {
            path.push_str(element.name);
            path.push('/');
        }
        path.push_str(leaf);
        path
    };
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let in_default = outer.len() == 2 && outer[0] == "config" && outer[1] == "default";
                if !in_default {
                    if !element.is_empty {
                        outer.push(element.name());
                    }
                    continue;
                }
                if let Some(parent) = open.last_mut() {
                    parent.has_children = true;
                }
                let (start, end) = element.name_range();
                if element.is_empty {
                    out.push(Declaration {
                        path: path_of(&open, element.name()),
                        start,
                        end,
                        declared: Declared::Default {
                            value: String::new(),
                        },
                    });
                } else {
                    open.push(Open {
                        name: element.name(),
                        start,
                        end,
                        value: String::new(),
                        has_children: false,
                    });
                }
            }
            XmlEvent::Text(text) => {
                if let Some(element) = open.last_mut() {
                    element.value.push_str(&text.value);
                }
            }
            XmlEvent::End(_) => match open.pop() {
                Some(element) => {
                    if !element.has_children {
                        out.push(Declaration {
                            path: path_of(&open, element.name),
                            start: element.start,
                            end: element.end,
                            declared: Declared::Default {
                                value: element.value.trim().to_string(),
                            },
                        });
                    }
                }
                None => {
                    outer.pop();
                }
            },
        }
    }
    out
}

fn declaration_spans(declarations: &[Declaration]) -> Vec<SymbolSpan> {
    declarations
        .iter()
        .map(|declaration| SymbolSpan {
            start: declaration.start as u32,
            end: declaration.end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::MagentoConfigPath,
                key: declaration.path.clone(),
                is_write: true,
                is_optional: false,
            },
        })
        .collect()
}

/// One file that declares configuration paths, in load order: its URI,
/// what it declares, and its spans.
struct ConfigSource {
    uri: String,
    declarations: Vec<Declaration>,
    map: Arc<SymbolMap>,
}

/// The configuration paths every `system.xml` and `config.xml` a project
/// loads declares.
#[derive(Default)]
pub(crate) struct ConfigPaths {
    /// The `config.xml` files in module load order, then the `system.xml`
    /// files, each followed by the files it includes.
    sources: Vec<ConfigSource>,
    /// The sections and groups each included file is included in, by its
    /// URI, once for each include.
    include_scopes: HashMap<String, Vec<Vec<Scope>>>,
}

/// What the project's configuration files declare, kept between requests.
#[derive(Default)]
pub(crate) struct ConfigPathsState {
    config: RwLock<Option<Arc<ConfigPaths>>>,
    /// Held while the configuration is assembled, so that it is read once.
    building: Mutex<()>,
}

impl ConfigPathsState {
    /// Forget everything, for a change to a configuration file, to the
    /// modules, or to their order.
    pub(crate) fn clear(&self) {
        *self.config.write() = None;
    }
}

/// The file `include` names: the module's `etc/adminhtml/` folder holds it.
fn include_path(components: &MagentoComponents, include: &Include) -> Option<PathBuf> {
    let module = components.module(&include.module)?;
    let path = module.dir.join("etc").join("adminhtml").join(&include.file);
    path.is_file().then_some(path)
}

/// The label another field's declaration gives the section or group
/// `scopes` ends with, the IDs of it and the ones around it.
fn merged_label<'a>(config: &'a ConfigPaths, scopes: &[Scope]) -> Option<&'a str> {
    config
        .sources
        .iter()
        .flat_map(|source| &source.declarations)
        .find_map(|declaration| {
            let Declared::Field { scopes: theirs } = &declaration.declared else {
                return None;
            };
            let theirs = theirs.get(..scopes.len())?;
            let same = theirs
                .iter()
                .zip(scopes)
                .all(|(theirs, ours)| theirs.id == ours.id);
            same.then(|| theirs.last()?.label.as_deref()).flatten()
        })
}

/// Hover text for a value: its first line, cut short when long.
fn shown_value(value: &str) -> String {
    const LIMIT: usize = 80;
    let line = value.lines().next().unwrap_or("");
    let cut = line
        .char_indices()
        .nth(LIMIT)
        .map_or(line, |(at, _)| &line[..at]);
    if cut.len() < value.len() {
        format!("{cut}…")
    } else {
        cut.to_string()
    }
}

/// Whether `text` could be the start of an ID or an element name of a
/// configuration path.
fn is_path_part_prefix(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Where the `id` of a `<section>`, `<group>`, or `<field>` the cursor at
/// `cursor` in `content`, a `system.xml` or a file one includes, is typing
/// starts, the IDs of the sections and groups around it, outermost first,
/// and the element.
fn system_typing_site(content: &str, cursor: usize) -> Option<(usize, Vec<String>, &str)> {
    let crate::xml::TypingSite::Attribute {
        element,
        attribute: "id",
        start,
    } = crate::xml::typing_site(content, cursor)?
    else {
        return None;
    };
    if !matches!(element, "section" | "group" | "field")
        || !is_path_part_prefix(content.get(start..cursor)?)
    {
        return None;
    }
    let tag_at = content[..start].rfind('<')?;
    // Each open element, with the ID it adds when it is a section or group.
    let mut open: Vec<Option<String>> = Vec::new();
    for event in read(&content[..tag_at]) {
        match event {
            XmlEvent::Start(element) if !element.is_empty => {
                let id = matches!(element.name(), "section" | "group")
                    .then(|| element.attribute(&["id"]))
                    .flatten()
                    .map(|id| id.value.trim().to_string());
                open.push(id);
            }
            XmlEvent::End(_) => {
                open.pop();
            }
            _ => {}
        }
    }
    Some((start, open.into_iter().flatten().collect(), element))
}

/// Where the name of the element the cursor at `cursor` in `content`, a
/// `config.xml`, is typing under `<config><default>` starts, and the names
/// of the elements between `<default>` and it.
fn default_typing_site(content: &str, cursor: usize) -> Option<(usize, Vec<String>)> {
    let before = content.get(..cursor)?;
    let tag_at = before.rfind('<')?;
    if !is_path_part_prefix(&before[tag_at + 1..]) {
        return None;
    }
    let mut open: Vec<&str> = Vec::new();
    for event in read(&content[..tag_at]) {
        match event {
            XmlEvent::Start(element) if !element.is_empty => open.push(element.name()),
            XmlEvent::End(_) => {
                open.pop();
            }
            _ => {}
        }
    }
    match open.as_slice() {
        ["config", "default", outer @ ..] => Some((
            tag_at + 1,
            outer.iter().map(|name| (*name).to_string()).collect(),
        )),
        _ => None,
    }
}

impl Backend {
    /// What the configuration files of the workspace's Magento projects
    /// declare.  Empty outside a Magento project.
    fn magento_config_paths(&self) -> Arc<ConfigPaths> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.config_paths;
        if let Some(config) = state.config.read().as_ref() {
            return Arc::clone(config);
        }
        let _building = state.building.lock();
        if let Some(config) = state.config.read().as_ref() {
            return Arc::clone(config);
        }
        let config = Arc::new(self.assemble_config_paths());
        *state.config.write() = Some(Arc::clone(&config));
        config
    }

    fn assemble_config_paths(&self) -> ConfigPaths {
        let components = self.magento_components();
        let sequences = self.module_sequences(&components);
        let sequence =
            |module: &super::Module| sequences.get(&module.name).cloned().unwrap_or_default();
        let read_file = |path: &Path| -> Option<(String, Arc<String>)> {
            let content = self.content_at_path(path)?;
            Some((crate::util::path_to_uri(path), content))
        };
        let source = |uri: String, content: &str, declarations: Vec<Declaration>| {
            let mut map = SymbolMap {
                spans: declaration_spans(&declarations),
                source_len: u32::try_from(content.len()).unwrap_or(u32::MAX),
                ..SymbolMap::default()
            };
            map.rebuild_span_indices();
            ConfigSource {
                uri,
                declarations,
                map: Arc::new(map),
            }
        };
        let mut config = ConfigPaths::default();
        for module in load_order(components.modules(), sequence) {
            let path = module.dir.join("etc").join(CONFIG_FILE);
            if let Some((uri, content)) = read_file(&path) {
                let declarations = read_defaults(&content);
                config.sources.push(source(uri, &content, declarations));
            }
        }
        // Each file still to read, with the scopes it is included in.  An
        // include that would read a file again in the same scopes is a
        // cycle, and left alone.
        let mut seen: HashSet<(PathBuf, Vec<String>)> = HashSet::new();
        let system_files = module_config_paths(&components, sequence, SYSTEM_FILE);
        for (path, area) in system_files {
            if area != Some(Area::Adminhtml) {
                continue;
            }
            let mut pending: Vec<(PathBuf, Vec<Scope>)> = vec![(path, Vec::new())];
            while let Some((path, scopes)) = pending.pop() {
                let ids: Vec<String> = scopes.iter().map(|scope| scope.id.clone()).collect();
                if !seen.insert((path.clone(), ids)) {
                    continue;
                }
                let Some((uri, content)) = read_file(&path) else {
                    continue;
                };
                let file = read_system(&content, &scopes);
                if !scopes.is_empty() {
                    config
                        .include_scopes
                        .entry(uri.clone())
                        .or_default()
                        .push(scopes);
                }
                // Read in the order they are written.
                for include in file.includes.iter().rev() {
                    if let Some(included) = include_path(&components, include) {
                        pending.push((included, include.scopes.clone()));
                    }
                }
                config.sources.push(source(uri, &content, file.fields));
            }
        }
        config
    }

    /// Forget what a changed configuration file or `module.xml` declared,
    /// so that the configuration is read again on next use.
    pub(crate) fn note_magento_config_path_change(&self, uri: &str) {
        if declares_config_paths(uri) || uri.ends_with("/module.xml") {
            self.magento.config_paths.clear();
        }
    }

    /// The configuration path spans of `content`, a `system.xml`, a file
    /// one includes, or a `config.xml`.  An included file's fields are read
    /// in each place a `system.xml` includes it.
    pub(crate) fn magento_config_path_spans(&self, uri: &str, content: &str) -> Vec<SymbolSpan> {
        if is_config_uri(uri) {
            return declaration_spans(&read_defaults(content));
        }
        if is_system_uri(uri) {
            return declaration_spans(&read_system(content, &[]).fields);
        }
        if !is_system_include_uri(uri) {
            return Vec::new();
        }
        let config = self.magento_config_paths();
        // Keyed by the module folder's canonical spelling, which the
        // client's need not be.
        let included = config
            .include_scopes
            .get(uri)
            .or_else(|| config.include_scopes.get(&crate::util::canonical_uri(uri)));
        let mut spans = Vec::new();
        for scopes in included.into_iter().flatten() {
            spans.extend(declaration_spans(&read_system(content, scopes).fields));
        }
        spans
    }

    /// Visit every declaration of a configuration path the configuration
    /// files make that no file of the workspace index holds, as
    /// [`Self::visit_symfony_declarations`] visits them: the modules in
    /// `vendor/`, and the project's own before the index has them.
    pub(crate) fn visit_magento_config_path_declarations(
        &self,
        kind: StringKeyKind,
        mut visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        if kind != StringKeyKind::MagentoConfigPath || !self.is_magento_project() {
            return;
        }
        let config = self.magento_config_paths();
        let spellings = self.declaring_uri_spellings();
        for source in &config.sources {
            if self.is_declaring_component_uri(&source.uri, &spellings) {
                continue;
            }
            for declaration in &source.declarations {
                visit(
                    &source.uri,
                    &source.map,
                    declaration.start as u32,
                    declaration.end as u32,
                    &declaration.path,
                );
            }
        }
    }

    /// The hover text of the configuration path `path`: the admin field
    /// that sets it, by its labels, and its default, the one the last
    /// module in load order gives.
    pub(crate) fn magento_config_path_detail(&self, path: &str) -> String {
        let config = self.magento_config_paths();
        let mut field: Option<&[Scope]> = None;
        let mut default: Option<&str> = None;
        for source in &config.sources {
            for declaration in &source.declarations {
                if declaration.path != path {
                    continue;
                }
                match &declaration.declared {
                    Declared::Field { scopes } if field.is_none() => field = Some(scopes),
                    Declared::Default { value } => default = Some(value),
                    Declared::Field { .. } => {}
                }
            }
        }
        // Magento merges the sections and groups of every module's
        // `system.xml`, so one that adds a field to another module's section
        // leaves out the label the other gives it.
        let field = field.map(|scopes| {
            let shown: Vec<&str> = scopes
                .iter()
                .enumerate()
                .map(|(at, scope)| {
                    scope
                        .label
                        .as_deref()
                        .or_else(|| merged_label(&config, &scopes[..=at]))
                        .unwrap_or(&scope.id)
                })
                .collect();
            shown.join(" › ")
        });
        let mut lines = Vec::new();
        if let Some(field) = field {
            lines.push(format!("Admin field: {field}"));
        }
        match default {
            Some("") => lines.push("Default: empty".to_string()),
            Some(value) => lines.push(format!("Default: `{}`", shown_value(value))),
            None => {}
        }
        if lines.is_empty() {
            return "No admin field or default declares it".to_string();
        }
        lines.join("\n\n")
    }

    /// Complete the sections, groups, and fields the `system.xml` files
    /// declare at the depth being written: in a `system.xml`, or a file one
    /// includes, the `id` of a `<section>`, `<group>`, or `<field>`, and in
    /// a `config.xml` the name of an element under `<default>`, whose
    /// elements spell the path a field stores its value under.
    pub(crate) fn magento_config_structure_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !declares_config_paths(uri) || !self.is_magento_project() {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let config = self.magento_config_paths();
        let canonical = crate::util::canonical_uri(uri);
        // The IDs written around the one being typed, each list one place
        // the file is read in, and whether a field is typed.
        let (start, prefixes, is_field) = if is_config_uri(uri) {
            let (start, outer) = default_typing_site(content, cursor)?;
            (start, vec![outer], None)
        } else {
            let (start, outer, element) = system_typing_site(content, cursor)?;
            let included = if is_system_include_uri(uri) {
                config
                    .include_scopes
                    .get(uri)
                    .or_else(|| config.include_scopes.get(&canonical))
                    .cloned()
                    .unwrap_or_default()
            } else {
                vec![Vec::new()]
            };
            let prefixes = included
                .into_iter()
                .map(|scopes| {
                    let mut ids: Vec<String> = scopes.into_iter().map(|scope| scope.id).collect();
                    ids.extend(outer.iter().cloned());
                    ids
                })
                .collect();
            (start, prefixes, Some(element == "field"))
        };
        let typed = content.get(start..cursor)?.as_bytes();
        // Each name, with the label of the first declaration giving one.
        let mut found: Vec<(String, Option<&str>)> = Vec::new();
        // The declaration being typed is no name to offer.
        let is_typed = |source: &ConfigSource, declaration: &Declaration| {
            declaration.start == start && (source.uri == uri || source.uri == canonical)
        };
        let declarations = config.sources.iter().flat_map(|source| {
            source
                .declarations
                .iter()
                .filter(move |declaration| !is_typed(source, declaration))
        });
        for declaration in declarations {
            let Declared::Field { scopes } = &declaration.declared else {
                continue;
            };
            // A `config.xml` spells the path the value is stored under, a
            // `system.xml` the IDs of the sections and groups.
            let ids: Vec<&str> = match is_field {
                None => declaration.path.split('/').collect(),
                Some(_) => scopes.iter().map(|scope| scope.id.as_str()).collect(),
            };
            let by_ids = ids.len() == scopes.len()
                && ids.iter().zip(scopes).all(|(id, scope)| *id == scope.id);
            for prefix in &prefixes {
                let depth = prefix.len();
                let fits = match is_field {
                    Some(true) => ids.len() == depth + 1,
                    Some(false) => ids.len() > depth + 1,
                    None => ids.len() > depth,
                };
                if !fits || ids.iter().zip(prefix).any(|(id, outer)| id != outer) {
                    continue;
                }
                let name = ids[depth];
                if !name
                    .as_bytes()
                    .get(..typed.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(typed))
                {
                    continue;
                }
                let label = by_ids
                    .then(|| {
                        scopes[depth]
                            .label
                            .as_deref()
                            .or_else(|| merged_label(&config, &scopes[..=depth]))
                    })
                    .flatten();
                match found.iter_mut().find(|(known, _)| known == name) {
                    Some((_, known_label)) => {
                        if known_label.is_none() {
                            *known_label = label;
                        }
                    }
                    None => found.push((name.to_string(), label)),
                }
            }
        }
        found.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let labels: Vec<Option<String>> = found
            .iter()
            .map(|(_, label)| label.map(str::to_string))
            .collect();
        let names = found.into_iter().map(|(name, _)| name).collect();
        let mut response = crate::completion::laravel_string_keys::string_key_response(
            names,
            tower_lsp_server::gen_lsp_types::CompletionItemKind::Field,
            content,
            start,
            position,
        )?;
        if let CompletionResponse::CompletionItemList(items) = &mut response {
            for (item, label) in items.iter_mut().zip(labels) {
                item.detail = label;
            }
        }
        Some(response)
    }

    /// Complete a configuration path in the value of a class constant
    /// named the way Magento names the ones that hold one, and an ACL
    /// resource in the value of an `ADMIN_RESOURCE` constant.
    pub(crate) fn try_magento_constant_completion(
        &self,
        content: &str,
        position: Position,
        code: &crate::completion::source::code_context::CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        let (quote, _) = code.open_string?;
        let before = code.code_before.strip_suffix('=')?.trim_end();
        let name_start = before
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |at| at + 1);
        let name = &before[name_start..];
        let declares_constant = before[..name_start]
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .rev()
            .filter(|word| !word.is_empty())
            .take(2)
            .any(|word| word.eq_ignore_ascii_case("const"));
        if !declares_constant {
            return None;
        }
        let kind = if is_config_path_constant(name) {
            StringKeyKind::MagentoConfigPath
        } else if name == super::acl::ADMIN_RESOURCE_CONSTANT {
            StringKeyKind::MagentoAclResource
        } else {
            return None;
        };
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        self.symfony_names_response(
            kind,
            self.symfony_declared_names(kind),
            content,
            quote + 1,
            cursor,
            position,
        )
    }
}

#[cfg(test)]
#[path = "config_paths_tests.rs"]
mod tests;
