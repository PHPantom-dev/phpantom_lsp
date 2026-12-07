//! Magento's dependency injection configuration: the preferences and
//! virtual types the `di.xml` files declare.
//!
//! `app/etc/di.xml` is read first, then each module's `etc/di.xml` in the
//! order Magento loads the modules, which is what makes the global
//! configuration.  Each area (`etc/adminhtml/di.xml`, …) is merged over the
//! global configuration in the same module order.  Among the declarations
//! of one name, the area's own last one wins, else the global last one.
//!
//! What the files declare is read on first use and kept, file by file, until
//! a file changes; a change to a module's `module.xml`, which orders the
//! modules, or to the modules themselves reads everything again.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{Location, Range};

use super::{Area, MagentoComponents, Module};
use crate::Backend;
use crate::xml::{XmlEvent, read};

/// The file name of the dependency injection configuration.
pub(crate) const DI_FILE: &str = "di.xml";

/// One name a `di.xml` declares: a preference's `for` or a virtual type's
/// `name`, the `type` it gives it, and where the name is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiEntry {
    pub(crate) name: String,
    pub(crate) target: String,
    pub(crate) range: Range,
}

/// One `<plugin>` of a type: the type it intercepts, its name, which
/// declarations of the same type merge by, and what this declaration sets.
/// A later declaration may only disable a plugin, so its class is optional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PluginEntry {
    pub(crate) subject: String,
    pub(crate) name: String,
    pub(crate) class: Option<String>,
    pub(crate) disabled: Option<bool>,
    /// Where its `type` is written, else its `name`.
    pub(crate) range: Range,
    /// Where its `name` is written, as a range and as byte offsets.
    pub(crate) name_range: Range,
    pub(crate) name_start: usize,
    pub(crate) name_end: usize,
}

/// What one `di.xml` declares.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct DiFile {
    pub(crate) preferences: Vec<DiEntry>,
    pub(crate) virtual_types: Vec<DiEntry>,
    pub(crate) plugins: Vec<PluginEntry>,
}

/// A class name as `di.xml` writes it, without a leading `\`.
pub(crate) fn di_name(name: &str) -> &str {
    name.trim().trim_start_matches('\\')
}

/// Read the preferences, virtual types, and plugins `content`, a `di.xml`,
/// declares.
pub(crate) fn read_di_file(content: &str) -> DiFile {
    let mut file = DiFile::default();
    // The type or virtual type whose children are being read.
    let mut owner: Option<String> = None;
    for event in read(content) {
        let element = match event {
            XmlEvent::Start(element) => element,
            XmlEvent::End("type" | "virtualType") => {
                owner = None;
                continue;
            }
            _ => continue,
        };
        if element.name() == "plugin" {
            if let Some(subject) = &owner
                && let Some(entry) = read_plugin(&element, subject, content)
            {
                file.plugins.push(entry);
            }
            continue;
        }
        if matches!(element.name(), "type" | "virtualType") && !element.is_empty {
            owner = element
                .attribute(&["name"])
                .map(|name| di_name(&name.value).to_string())
                .filter(|name| !name.is_empty());
        }
        let (name_attribute, list) = match element.name() {
            "preference" => ("for", &mut file.preferences),
            "virtualType" => ("name", &mut file.virtual_types),
            _ => continue,
        };
        let (Some(name), Some(target)) = (
            element.attribute(&[name_attribute]),
            element.attribute(&["type"]),
        ) else {
            continue;
        };
        let (written, target) = (di_name(&name.value), di_name(&target.value));
        if written.is_empty() || target.is_empty() {
            continue;
        }
        list.push(DiEntry {
            name: written.to_string(),
            target: target.to_string(),
            range: crate::text_position::byte_range_to_lsp_range(content, name.start, name.end),
        });
    }
    file
}

/// A `<plugin>` of `subject`, as `Mapper\Dom` reads it.
fn read_plugin(
    element: &crate::xml::Element<'_>,
    subject: &str,
    content: &str,
) -> Option<PluginEntry> {
    let name = element.attribute(&["name"])?;
    let class = element.attribute(&["type"]);
    let at = class.as_ref().unwrap_or(&name);
    let range = crate::text_position::byte_range_to_lsp_range(content, at.start, at.end);
    let (name_start, name_end) = name
        .clone()
        .trimmed(content)
        .map_or((name.start, name.end), |trimmed| {
            (trimmed.start, trimmed.end)
        });
    let name_range = crate::text_position::byte_range_to_lsp_range(content, name_start, name_end);
    Some(PluginEntry {
        subject: subject.to_string(),
        name: name.value.trim().to_string(),
        class: class
            .map(|class| di_name(&class.value).to_string())
            .filter(|class| !class.is_empty()),
        // `BooleanUtils::toBoolean()`, which takes `true` and `1` as true.
        disabled: element
            .attribute(&["disabled"])
            .map(|value| matches!(value.value.trim(), "true" | "1")),
        range,
        name_range,
        name_start,
        name_end,
    })
}

/// The `<plugin>`s of `file`, the `di.xml` at `uri`, which configures
/// `area`.
pub(crate) fn plugin_declarations<'a>(
    uri: &'a str,
    area: Option<Area>,
    file: &'a DiFile,
) -> impl Iterator<Item = super::declaration_names::NameDeclaration<'a>> {
    file.plugins
        .iter()
        .map(move |plugin| super::declaration_names::NameDeclaration {
            uri,
            area,
            owner: &plugin.subject,
            name: &plugin.name,
            class: plugin.class.as_deref(),
            disabled: plugin.disabled == Some(true),
            range: plugin.name_range,
        })
}

/// The order Magento loads `modules` in, as `ModuleList\Loader` sorts them:
/// by name, Magento's own first, then each moved after the modules its
/// `module.xml` sequence names, directly or through theirs.  `sequence`
/// gives a module's own sequence.
pub(crate) fn load_order(
    modules: &[Module],
    sequence: impl Fn(&Module) -> Vec<String>,
) -> Vec<&Module> {
    let mut sorted: Vec<&Module> = modules.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    // `strpos($name, 'Magento_') !== false`, which is any name that holds it.
    let (magento, others): (Vec<&Module>, Vec<&Module>) = sorted
        .into_iter()
        .partition(|module| module.name.contains("Magento_"));
    let ordered: Vec<&Module> = magento.into_iter().chain(others).collect();

    let own: HashMap<&str, Vec<String>> = ordered
        .iter()
        .map(|module| (module.name.as_str(), sequence(module)))
        .collect();
    let mut expanded_cache: HashMap<String, HashSet<String>> = HashMap::new();
    let mut expanded: Vec<(&Module, HashSet<String>)> = ordered
        .iter()
        .map(|module| {
            let set = expand_sequence(&module.name, &own, &mut expanded_cache, &mut Vec::new());
            (*module, set)
        })
        .collect();

    // Magento swaps every pair whose first names the second in its expanded
    // sequence, comparing each module with every one after it, and its
    // order is what this reproduces.
    let total = expanded.len();
    for i in 0..total.saturating_sub(1) {
        for j in i..total {
            if expanded[i].1.contains(&expanded[j].0.name) {
                expanded.swap(i, j);
            }
        }
    }
    expanded.into_iter().map(|(module, _)| module).collect()
}

/// Every module `name` must load after: its sequence and theirs.  A cycle,
/// which Magento refuses, stops where it closes.
fn expand_sequence(
    name: &str,
    own: &HashMap<&str, Vec<String>>,
    cache: &mut HashMap<String, HashSet<String>>,
    visiting: &mut Vec<String>,
) -> HashSet<String> {
    if let Some(known) = cache.get(name) {
        return known.clone();
    }
    if visiting.iter().any(|seen| seen == name) {
        return HashSet::new();
    }
    visiting.push(name.to_string());
    let mut all = HashSet::new();
    for related in own.get(name).map(Vec::as_slice).unwrap_or_default() {
        all.extend(expand_sequence(related, own, cache, visiting));
        all.insert(related.clone());
    }
    visiting.pop();
    cache.insert(name.to_string(), all.clone());
    all
}

/// The modules `content`, a `module.xml`, says its module loads after.
pub(crate) fn module_sequence(content: &str) -> Vec<String> {
    let mut depth_in_sequence = 0usize;
    let mut out = Vec::new();
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                if name == "sequence" && !element.is_empty {
                    depth_in_sequence += 1;
                } else if name == "module"
                    && depth_in_sequence > 0
                    && let Some(module) = element.attribute(&["name"])
                {
                    let module = module.value.trim();
                    if !module.is_empty() {
                        out.push(module.to_string());
                    }
                }
            }
            XmlEvent::End("sequence") => depth_in_sequence = depth_in_sequence.saturating_sub(1),
            _ => {}
        }
    }
    out
}

/// One `di.xml` in load order: its URI, the area it configures (`None` for
/// the global configuration), and what it declares.
struct DiSource {
    uri: String,
    area: Option<Area>,
    file: Arc<DiFile>,
}

/// A declaration and the file that makes it.
#[derive(Clone, Copy)]
pub(crate) struct Declared<'a> {
    pub(crate) entry: &'a DiEntry,
    pub(crate) area: Option<Area>,
    uri: &'a str,
}

impl Declared<'_> {
    /// The URI of the file that makes the declaration.
    pub(crate) fn uri(&self) -> &str {
        self.uri
    }

    pub(crate) fn location(&self) -> Option<Location> {
        Some(Location {
            uri: crate::util::parse_url(self.uri)?,
            range: self.entry.range,
        })
    }
}

/// A plugin that runs in the global configuration or in some area: the type
/// it is registered on, its name, its class as `di.xml` writes it (which
/// may be a virtual type), and where the declaration that gives the class
/// is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plugin {
    pub(crate) subject: String,
    pub(crate) name: String,
    pub(crate) class: String,
    at: (u32, u32),
}

/// The plugins that run in some configuration.  Magento merges the
/// declarations of one type's plugin of one name, a later one overriding
/// what an earlier one sets, and merges each area's over the global ones;
/// a plugin runs where the merged declaration has a class and is not
/// disabled.
fn active_plugins(sources: &[DiSource]) -> Vec<Plugin> {
    let mut global: Merged<'_> = HashMap::new();
    let mut areas: Vec<Area> = Vec::new();
    for (at, source) in sources.iter().enumerate() {
        match source.area {
            None => {
                for (index, entry) in source.file.plugins.iter().enumerate() {
                    merge_plugin(&mut global, entry, (at as u32, index as u32));
                }
            }
            Some(area) if !areas.contains(&area) => areas.push(area),
            Some(_) => {}
        }
    }
    let mut scopes = vec![global.clone()];
    for area in areas {
        let mut merged = global.clone();
        for (at, source) in sources.iter().enumerate() {
            if source.area == Some(area) {
                for (index, entry) in source.file.plugins.iter().enumerate() {
                    merge_plugin(&mut merged, entry, (at as u32, index as u32));
                }
            }
        }
        scopes.push(merged);
    }
    let mut out: Vec<Plugin> = Vec::new();
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    for scope in scopes {
        for ((subject, name), (class_at, disabled)) in scope {
            let Some(at) = class_at.filter(|_| !disabled) else {
                continue;
            };
            if !seen.insert(at) {
                continue;
            }
            let entry = &sources[at.0 as usize].file.plugins[at.1 as usize];
            out.push(Plugin {
                subject: subject.to_string(),
                name: name.to_string(),
                class: entry.class.clone().unwrap_or_default(),
                at,
            });
        }
    }
    out.sort_by_key(|plugin| plugin.at);
    out
}

/// Each plugin by its type and name: where the declaration that gives its
/// class is, and whether it is disabled.
type Merged<'a> = HashMap<(&'a str, &'a str), (Option<(u32, u32)>, bool)>;

/// Merge `entry`, at `at`, over what `merged` holds for its plugin.
fn merge_plugin<'a>(merged: &mut Merged<'a>, entry: &'a PluginEntry, at: (u32, u32)) {
    let state = merged
        .entry((entry.subject.as_str(), entry.name.as_str()))
        .or_default();
    if entry.class.is_some() {
        state.0 = Some(at);
    }
    if let Some(disabled) = entry.disabled {
        state.1 = disabled;
    }
}

/// The preferences, virtual types, and plugins of every `di.xml` a project
/// loads.
#[derive(Default)]
pub(crate) struct DiConfig {
    sources: Vec<DiSource>,
    /// Each name's preferences, as (source, entry) indices in load order.
    preferences: HashMap<String, Vec<(u32, u32)>>,
    /// Each name's virtual type declarations, likewise.
    virtual_types: HashMap<String, Vec<(u32, u32)>>,
    /// The plugins that run somewhere, in load order.
    plugins: Vec<Plugin>,
    /// The plugins by the class they are of, a virtual type's being its
    /// class, as indices into `plugins`.
    plugins_by_class: HashMap<String, Vec<u32>>,
    /// The plugins by the type they are registered on, likewise.
    plugins_by_subject: HashMap<String, Vec<u32>>,
}

impl DiConfig {
    fn new(sources: Vec<DiSource>) -> Self {
        let mut preferences: HashMap<String, Vec<(u32, u32)>> = HashMap::new();
        let mut virtual_types: HashMap<String, Vec<(u32, u32)>> = HashMap::new();
        for (at, source) in sources.iter().enumerate() {
            for (index, entry) in source.file.preferences.iter().enumerate() {
                preferences
                    .entry(entry.name.clone())
                    .or_default()
                    .push((at as u32, index as u32));
            }
            for (index, entry) in source.file.virtual_types.iter().enumerate() {
                virtual_types
                    .entry(entry.name.clone())
                    .or_default()
                    .push((at as u32, index as u32));
            }
        }
        let plugins = active_plugins(&sources);
        let mut config = Self {
            sources,
            preferences,
            virtual_types,
            plugins,
            plugins_by_class: HashMap::new(),
            plugins_by_subject: HashMap::new(),
        };
        let mut by_class: HashMap<String, Vec<u32>> = HashMap::new();
        let mut by_subject: HashMap<String, Vec<u32>> = HashMap::new();
        for (index, plugin) in config.plugins.iter().enumerate() {
            let class = config
                .virtual_type_class(&plugin.class, None)
                .unwrap_or_else(|| plugin.class.clone());
            by_class.entry(class).or_default().push(index as u32);
            by_subject
                .entry(plugin.subject.clone())
                .or_default()
                .push(index as u32);
        }
        config.plugins_by_class = by_class;
        config.plugins_by_subject = by_subject;
        config
    }

    /// Every plugin that runs somewhere, in load order.
    pub(crate) fn plugins(&self) -> &[Plugin] {
        &self.plugins
    }

    /// The plugins whose class is `class`, directly or as the class of the
    /// virtual type they name.
    pub(crate) fn plugins_of_class<'a>(&'a self, class: &str) -> impl Iterator<Item = &'a Plugin> {
        self.indexed_plugins(&self.plugins_by_class, class)
    }

    /// The plugins registered on `subject`.
    pub(crate) fn plugins_on<'a>(&'a self, subject: &str) -> impl Iterator<Item = &'a Plugin> {
        self.indexed_plugins(&self.plugins_by_subject, subject)
    }

    fn indexed_plugins<'a>(
        &'a self,
        index: &'a HashMap<String, Vec<u32>>,
        key: &str,
    ) -> impl Iterator<Item = &'a Plugin> {
        index
            .get(di_name(key))
            .into_iter()
            .flatten()
            .map(|at| &self.plugins[*at as usize])
    }

    fn declared<'a>(&'a self, (source, entry): (u32, u32), virtual_type: bool) -> Declared<'a> {
        let source = &self.sources[source as usize];
        let list = if virtual_type {
            &source.file.virtual_types
        } else {
            &source.file.preferences
        };
        Declared {
            entry: &list[entry as usize],
            area: source.area,
            uri: &source.uri,
        }
    }

    fn all<'a>(
        &'a self,
        map: &'a HashMap<String, Vec<(u32, u32)>>,
        name: &str,
        virtual_type: bool,
    ) -> impl Iterator<Item = Declared<'a>> + 'a {
        map.get(di_name(name))
            .into_iter()
            .flatten()
            .map(move |at| self.declared(*at, virtual_type))
    }

    /// The declaration that is in effect in `area`: the area's own last
    /// one, else the global last one.  `None` for `area` asks for the
    /// global one.
    fn effective<'a>(
        declarations: impl Iterator<Item = Declared<'a>>,
        area: Option<Area>,
    ) -> Option<Declared<'a>> {
        let mut own = None;
        let mut global = None;
        for declared in declarations {
            if declared.area.is_none() {
                global = Some(declared);
            } else if area.is_some() && declared.area == area {
                own = Some(declared);
            }
        }
        own.or(global)
    }

    /// Every preference declared for `name`, in load order.
    pub(crate) fn preferences<'a>(&'a self, name: &str) -> impl Iterator<Item = Declared<'a>> + 'a {
        self.all(&self.preferences, name, false)
    }

    /// Every declaration of the virtual type `name`, in load order.
    pub(crate) fn virtual_type_declarations<'a>(
        &'a self,
        name: &str,
    ) -> impl Iterator<Item = Declared<'a>> + 'a {
        self.all(&self.virtual_types, name, true)
    }

    /// The preferences in effect for `name`: the global one first, then
    /// each area's own where it differs from the global one.
    pub(crate) fn effective_preferences(&self, name: &str) -> Vec<Declared<'_>> {
        let global = Self::effective(self.preferences(name), None);
        let mut out: Vec<Declared<'_>> = global.into_iter().collect();
        let areas: Vec<Area> = self
            .preferences(name)
            .filter_map(|declared| declared.area)
            .collect();
        let mut seen = HashSet::new();
        for area in areas {
            if !seen.insert(area) {
                continue;
            }
            if let Some(own) = Self::effective(self.preferences(name), Some(area))
                && own.area.is_some()
                && global.is_none_or(|global| global.entry.target != own.entry.target)
            {
                out.push(own);
            }
        }
        out
    }

    /// Whether some `di.xml` declares a virtual type `name`.
    pub(crate) fn is_virtual_type(&self, name: &str) -> bool {
        self.virtual_types.contains_key(di_name(name))
    }

    /// The `type` the virtual type `name` has in `area`, or, where it is
    /// declared only for other areas, its last declaration's.
    fn virtual_type_target(&self, name: &str, area: Option<Area>) -> Option<&str> {
        Self::effective(self.virtual_type_declarations(name), area)
            .or_else(|| self.virtual_type_declarations(name).last())
            .map(|declared| declared.entry.target.as_str())
    }

    /// The class the virtual type `name` is of in `area`, through the
    /// virtual types it is of in turn.  `None` when `name` is no virtual
    /// type, and for a chain that comes back to a name it has passed.
    pub(crate) fn virtual_type_class(&self, name: &str, area: Option<Area>) -> Option<String> {
        let mut current = self.virtual_type_target(name, area)?;
        let mut seen: Vec<&str> = vec![di_name(name)];
        while let Some(next) = self.virtual_type_target(current, area) {
            if seen.contains(&current) {
                return None;
            }
            seen.push(current);
            current = next;
        }
        Some(current.to_string())
    }

    /// Whether some `di.xml` registers a plugin named `name` with a class
    /// on one of `subjects` where a declaration for `area` reaches it: an
    /// area's own and the global ones for an area, and every one for the
    /// global configuration, which each area's is merged over.
    pub(crate) fn declares_plugin(
        &self,
        subjects: &[String],
        name: &str,
        area: Option<Area>,
    ) -> bool {
        self.sources
            .iter()
            .filter(|source| area.is_none() || source.area.is_none() || source.area == area)
            .flat_map(|source| &source.file.plugins)
            .any(|plugin| {
                plugin.class.is_some()
                    && plugin.name == name
                    && subjects
                        .iter()
                        .any(|subject| subject.eq_ignore_ascii_case(&plugin.subject))
            })
    }

    /// Every virtual type name, in no particular order.
    pub(crate) fn virtual_type_names(&self) -> impl Iterator<Item = &str> {
        self.virtual_types.keys().map(String::as_str)
    }

    /// Every `<plugin>` of every `di.xml`, in load order.
    pub(crate) fn plugin_declarations(
        &self,
    ) -> impl Iterator<Item = super::declaration_names::NameDeclaration<'_>> {
        self.sources
            .iter()
            .flat_map(|source| plugin_declarations(&source.uri, source.area, &source.file))
    }
}

/// The `di.xml` files of a Magento project in the order Magento loads
/// them, each with the area it configures: `app/etc/di.xml`, each module's
/// global one, then each module's area ones.
fn di_paths(
    roots: &[PathBuf],
    components: &MagentoComponents,
    sequence: impl Fn(&Module) -> Vec<String>,
) -> Vec<(PathBuf, Option<Area>)> {
    let mut paths: Vec<(PathBuf, Option<Area>)> = roots
        .iter()
        .map(|root| (root.join("app/etc").join(DI_FILE), None))
        .filter(|(path, _)| path.is_file())
        .collect();
    paths.extend(module_config_paths(components, sequence, DI_FILE));
    paths
}

/// The modules' configuration files named `file` in the order Magento
/// loads them, each with the area it configures: each module's global one
/// (`etc/<file>`), then each module's area ones (`etc/<area>/<file>`).
pub(crate) fn module_config_paths(
    components: &MagentoComponents,
    sequence: impl Fn(&Module) -> Vec<String>,
    file: &str,
) -> Vec<(PathBuf, Option<Area>)> {
    let mut global: Vec<(PathBuf, Option<Area>)> = Vec::new();
    let mut by_area: Vec<(PathBuf, Option<Area>)> = Vec::new();
    for module in load_order(components.modules(), sequence) {
        let etc = module.dir.join("etc");
        let path = etc.join(file);
        if path.is_file() {
            global.push((path, None));
        }
        let Ok(entries) = std::fs::read_dir(&etc) else {
            continue;
        };
        let mut areas: Vec<(PathBuf, Area)> = entries
            .flatten()
            .filter_map(|entry| {
                let area = Area::from_folder(entry.file_name().to_str()?)?;
                let path = entry.path().join(file);
                path.is_file().then_some((path, area))
            })
            .collect();
        areas.sort_by(|a, b| a.0.cmp(&b.0));
        by_area.extend(areas.into_iter().map(|(path, area)| (path, Some(area))));
    }
    global.extend(by_area);
    global
}

/// Each module's `module.xml` sequence, by module name.
pub(crate) type Sequences = HashMap<String, Vec<String>>;

/// What the project's `di.xml` files declare, kept between requests.
#[derive(Default)]
pub(crate) struct DiState {
    /// The assembled configuration, until a file changes.
    config: RwLock<Option<Arc<DiConfig>>>,
    /// Held while the configuration is assembled, so that it is read once.
    building: Mutex<()>,
    /// Each file as last read.
    files: RwLock<HashMap<PathBuf, Arc<DiFile>>>,
    /// Each module's `module.xml` sequence, by module name.
    sequences: RwLock<Option<Arc<Sequences>>>,
}

impl DiState {
    /// Forget everything, for a change to the modules or their order.
    pub(crate) fn clear(&self) {
        *self.config.write() = None;
        self.files.write().clear();
        *self.sequences.write() = None;
    }

    /// Forget what the file at `path` declares.
    fn forget_file(&self, path: &Path) {
        self.files.write().remove(path);
        *self.config.write() = None;
    }

    /// Forget the module order.
    fn forget_order(&self) {
        *self.sequences.write() = None;
        *self.config.write() = None;
    }
}

/// Whether `uri` names a `di.xml`.
pub(crate) fn is_di_uri(uri: &str) -> bool {
    uri.ends_with("/di.xml")
}

impl Backend {
    /// What the `di.xml` files of the workspace's Magento projects declare.
    /// Empty outside a Magento project.
    pub(crate) fn magento_di(&self) -> Arc<DiConfig> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.di;
        if let Some(config) = state.config.read().as_ref() {
            return Arc::clone(config);
        }
        let _building = state.building.lock();
        if let Some(config) = state.config.read().as_ref() {
            return Arc::clone(config);
        }
        let config = Arc::new(self.assemble_di_config());
        *state.config.write() = Some(Arc::clone(&config));
        config
    }

    fn assemble_di_config(&self) -> DiConfig {
        let components = self.magento_components();
        let sequences = self.module_sequences(&components);
        let roots: Vec<PathBuf> = self
            .magento
            .projects
            .read()
            .iter()
            .map(|(root, ..)| root.clone())
            .collect();
        let paths = di_paths(&roots, &components, |module| {
            sequences.get(&module.name).cloned().unwrap_or_default()
        });
        let sources = paths
            .into_iter()
            .filter_map(|(path, area)| {
                let uri = crate::util::path_to_uri(&path);
                let file = self.di_file(&path)?;
                Some(DiSource { uri, area, file })
            })
            .collect();
        DiConfig::new(sources)
    }

    /// What the `di.xml` at `path` declares, read from its open buffer when
    /// it has one.
    fn di_file(&self, path: &Path) -> Option<Arc<DiFile>> {
        let files = &self.magento.di.files;
        if let Some(file) = files.read().get(path) {
            return Some(Arc::clone(file));
        }
        let file = Arc::new(read_di_file(&self.content_at_path(path)?));
        files.write().insert(path.to_path_buf(), Arc::clone(&file));
        Some(file)
    }

    /// Each module's `module.xml` sequence, by module name.
    pub(crate) fn module_sequences(&self, components: &MagentoComponents) -> Arc<Sequences> {
        let state = &self.magento.di.sequences;
        if let Some(sequences) = state.read().as_ref() {
            return Arc::clone(sequences);
        }
        let sequences: Sequences = components
            .modules()
            .iter()
            .map(|module| {
                let sequence = crate::util::read_file_to_string(module.dir.join("etc/module.xml"))
                    .map(|content| module_sequence(&content))
                    .unwrap_or_default();
                (module.name.clone(), sequence)
            })
            .collect();
        let sequences = Arc::new(sequences);
        *state.write() = Some(Arc::clone(&sequences));
        sequences
    }

    /// Forget what a changed `di.xml` or `module.xml` declared, so that the
    /// configuration is read again on next use.
    pub(crate) fn note_magento_di_change(&self, uri: &str) {
        if !self.is_magento_project() {
            return;
        }
        if is_di_uri(uri) {
            if let Some(path) = crate::util::uri_to_path(uri) {
                self.magento.di.forget_file(&path);
                if let Ok(canonical) = dunce::canonicalize(&path)
                    && canonical != path
                {
                    self.magento.di.forget_file(&canonical);
                }
            }
        } else if uri.ends_with("/module.xml") {
            self.magento.di.forget_order();
        }
    }

    /// Whether `name` is a virtual type some `di.xml` declares.
    pub(crate) fn is_magento_virtual_type(&self, name: &str) -> bool {
        self.is_magento_project() && self.magento_di().is_virtual_type(name)
    }

    /// The class the virtual type `name` is of, in the global configuration
    /// or, for one only an area declares, that area's.  `None` for a name
    /// that is no virtual type.
    pub(crate) fn magento_virtual_type_class(&self, name: &str) -> Option<String> {
        if !self.is_magento_project() {
            return None;
        }
        self.magento_di().virtual_type_class(name, None)
    }

    /// Where the virtual type `name` is declared, in load order.
    pub(crate) fn magento_virtual_type_locations(&self, name: &str) -> Vec<Location> {
        if !self.is_magento_project() {
            return Vec::new();
        }
        self.magento_di()
            .virtual_type_declarations(name)
            .filter_map(|declared| declared.location())
            .collect()
    }

    /// The area the file at `path` runs in, when its place in a module says
    /// so: a configuration or view file's area folder, or for PHP, a folder
    /// called `Adminhtml`, which is where Magento keeps the admin area's
    /// controllers and blocks.
    pub(crate) fn magento_area_of(&self, path: &Path) -> Option<Area> {
        let components = self.magento_components();
        if let Some(area) = components.area_of(path) {
            return Some(area);
        }
        // Spelled as the module's folder is, to take the folder off it.
        let path = crate::util::canonical_path_for_comparison(path);
        let module = components.module_holding(&path)?;
        path.strip_prefix(&module.dir)
            .ok()?
            .parent()?
            .components()
            .any(|part| part.as_os_str() == "Adminhtml")
            .then_some(Area::Adminhtml)
    }

    /// The classes the preferences for `name` name, as locations of their
    /// declarations: the preference in effect in `area` first, then the
    /// global one, then the other areas' own.
    pub(crate) fn magento_preference_locations(
        &self,
        name: &str,
        area: Option<Area>,
    ) -> Vec<Location> {
        if !self.is_magento_project() {
            return Vec::new();
        }
        let config = self.magento_di();
        let mut targets: Vec<String> = Vec::new();
        if let Some(area) = area
            && let Some(own) = DiConfig::effective(config.preferences(name), Some(area))
        {
            targets.push(own.entry.target.clone());
        }
        for declared in config.effective_preferences(name) {
            if !targets.contains(&declared.entry.target) {
                targets.push(declared.entry.target.clone());
            }
        }
        drop(config);
        // A preference may name a virtual type.
        targets
            .iter()
            .flat_map(|target| match self.class_declaration_location(target) {
                Some(location) => vec![location],
                None => self.magento_virtual_type_locations(target),
            })
            .collect()
    }

    /// The hover lines that say which class Magento runs for `name`, by the
    /// preferences `di.xml` declares for it.
    pub(crate) fn magento_preference_hover_lines(&self, name: &str) -> Vec<String> {
        if !self.is_magento_project() {
            return Vec::new();
        }
        self.magento_di()
            .effective_preferences(name)
            .iter()
            .map(|declared| {
                let target = &declared.entry.target;
                match declared.area {
                    None => format!("Magento runs `\\{target}` for it (a `di.xml` preference)."),
                    Some(area) => format!(
                        "In the `{}` area, Magento runs `\\{target}`.",
                        area.folder()
                    ),
                }
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "di_tests.rs"]
mod tests;
