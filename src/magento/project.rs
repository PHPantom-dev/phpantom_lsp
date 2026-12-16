//! Whether the workspace is a Magento project, and the modules and themes
//! it registers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::RwLock;

use crate::Backend;
use crate::composer::{self, ComposerPackage};

use super::*;

/// The packages that make a project Magento: the framework itself, and the
/// product packages a store's `composer.json` requires, both Magento's and
/// Mage-OS's.
const MAGENTO_PACKAGES: [&str; 5] = [
    "magento/framework",
    "magento/product-community-edition",
    "magento/product-enterprise-edition",
    "mage-os/framework",
    "mage-os/product-community-edition",
];

/// The extension of Magento's PHP templates, which are PHP source.
pub(crate) const TEMPLATE_EXTENSION: &str = "phtml";

/// Where `app/etc/NonComposerComponentRegistration.php` looks for the
/// modules and themes that are not Composer packages, relative to the
/// project root, one `*` per folder level.  Magento's own list also names
/// languages, libraries, and the installer, which register no module or
/// theme.
const NON_COMPOSER_REGISTRATIONS: [&str; 2] = [
    "app/code/*/*/registration.php",
    "app/design/*/*/*/registration.php",
];

/// Where Magento writes the classes it generates, relative to the project
/// root.  Its `composer.json` autoloads the folder, but what is there is a
/// copy of what [`generated`] builds that goes stale whenever the class it
/// was generated from changes, so it is left out of the class index.
const GENERATED_CODE: &str = "generated/code";

/// Drop the classes `classmap` finds in the generated code folder of the
/// Magento project at `root`.
pub(crate) fn drop_generated_code(root: &Path, classmap: &mut HashMap<String, PathBuf>) {
    let generated = root.join(GENERATED_CODE);
    let canonical = dunce::canonicalize(&generated).ok();
    classmap.retain(|_, path| {
        !path.starts_with(&generated) && canonical.as_ref().is_none_or(|dir| !path.starts_with(dir))
    });
}

/// Whether `package` requires Magento's framework or a Magento product.
pub(crate) fn is_magento_package(package: &ComposerPackage) -> bool {
    package
        .require
        .keys()
        .chain(package.require_dev.keys())
        .any(|name| {
            MAGENTO_PACKAGES
                .iter()
                .any(|magento| name.eq_ignore_ascii_case(magento))
        })
}

/// Whether the folder `root` holds Magento without `composer.json` saying
/// so: a store, with `bin/magento` beside `app/etc/di.xml` (as in a clone
/// of Magento's own repository, which replaces the packages it would
/// require), or a module opened on its own, with a `registration.php`
/// beside its `etc/module.xml`.
pub(crate) fn is_magento_root_on_disk(root: &Path) -> bool {
    (root.join("bin/magento").is_file() && root.join("app/etc/di.xml").is_file())
        || (root.join("registration.php").is_file() && root.join("etc/module.xml").is_file())
}

/// One of Magento's areas: the part of the application a configuration
/// file or a view file applies to.  A file in no area's folder is global.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    /// The storefront.
    Frontend,
    /// The admin panel.
    Adminhtml,
    /// View files shared by every area (`view/base`).
    Base,
    /// Cron jobs.
    Crontab,
    /// The REST API.
    WebapiRest,
    /// The SOAP API.
    WebapiSoap,
    /// The GraphQL API.
    Graphql,
}

impl Area {
    /// The area a folder of that name holds the files of.
    pub fn from_folder(name: &str) -> Option<Self> {
        Some(match name {
            "frontend" => Self::Frontend,
            "adminhtml" => Self::Adminhtml,
            "base" => Self::Base,
            "crontab" => Self::Crontab,
            "webapi_rest" => Self::WebapiRest,
            "webapi_soap" => Self::WebapiSoap,
            "graphql" => Self::Graphql,
            _ => return None,
        })
    }

    /// The area a module's configuration file at `uri` configures:
    /// `etc/<area>/<file>`'s, or `None` for the global configuration.
    pub(crate) fn of_config_uri(uri: &str) -> Option<Self> {
        Self::from_folder(uri.rsplit('/').nth(1)?)
    }

    /// The name of the area's folder.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Frontend => "frontend",
            Self::Adminhtml => "adminhtml",
            Self::Base => "base",
            Self::Crontab => "crontab",
            Self::WebapiRest => "webapi_rest",
            Self::WebapiSoap => "webapi_soap",
            Self::Graphql => "graphql",
        }
    }
}

/// A module: `Vendor_Module` and the folder it registers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub dir: PathBuf,
}

impl Module {
    /// The name its folder gives a module of the project's own: `app/code/
    /// Acme/Shop` is `Acme_Shop`.  `None` for a module elsewhere, such as
    /// under `vendor/`, which is named by its package.
    pub fn folder_name(&self) -> Option<String> {
        let name = self.dir.file_name()?.to_str()?;
        let vendor_dir = self.dir.parent()?;
        let code = vendor_dir.parent()?;
        if code.file_name()? != "code" || code.parent()?.file_name()? != "app" {
            return None;
        }
        Some(format!("{}_{name}", vendor_dir.file_name()?.to_str()?))
    }
}

/// A theme: its name (`frontend/Vendor/name`), the area its name starts
/// with, the folder it registers, and the name of its parent theme in the
/// same form, which its `theme.xml` gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub area: Area,
    pub dir: PathBuf,
    pub parent: Option<String>,
}

/// The modules and themes a Magento project registers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MagentoComponents {
    /// Sorted by name.
    pub(super) modules: Vec<Module>,
    /// Sorted by name.
    pub(super) themes: Vec<Theme>,
}

impl MagentoComponents {
    /// Read the components of the Magento project at `root`, whose
    /// Composer packages are installed in `vendor_dir`.
    ///
    /// Reads what Magento itself loads: the `registration.php` files among
    /// Composer's autoload files (the installed packages' and the root
    /// package's own, as `package` lists them before `composer install`),
    /// the ones `app/code` and `app/design` hold, and the root's own when
    /// it is a module.
    pub(crate) fn discover(
        root: &Path,
        vendor_dir: &str,
        package: Option<&ComposerPackage>,
    ) -> Self {
        let mut files: Vec<PathBuf> = composer::parse_autoload_files(root, vendor_dir);
        if let Some(autoload) = package.and_then(|package| package.autoload.as_ref()) {
            files.extend(autoload.files.iter().map(|file| root.join(file)));
        }
        for pattern in NON_COMPOSER_REGISTRATIONS {
            glob_folders(root, pattern, &mut files);
        }
        files.push(root.join("registration.php"));

        let mut seen = HashSet::new();
        let mut components = Self::default();
        for file in files {
            if file
                .file_name()
                .is_none_or(|name| name != "registration.php")
            {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(&file) else {
                continue;
            };
            let Some(dir) = file.parent() else {
                continue;
            };
            let dir = dunce::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
            if !seen.insert(dir.clone()) {
                continue;
            }
            for (kind, name) in registrations(&content) {
                components.add(kind, name, &dir);
            }
        }
        components.sort();
        components
    }

    fn add(&mut self, kind: ComponentKind, name: String, dir: &Path) {
        match kind {
            ComponentKind::Module => self.modules.push(Module {
                name,
                dir: dir.to_path_buf(),
            }),
            ComponentKind::Theme => {
                let Some(area) = name
                    .split_once('/')
                    .and_then(|(area, _)| Area::from_folder(area))
                else {
                    return;
                };
                let parent = std::fs::read_to_string(dir.join("theme.xml"))
                    .ok()
                    .and_then(|xml| theme_parent(&xml))
                    .map(|parent| format!("{}/{parent}", name.split('/').next().unwrap_or("")));
                self.themes.push(Theme {
                    name,
                    area,
                    dir: dir.to_path_buf(),
                    parent,
                });
            }
        }
    }

    fn sort(&mut self) {
        self.modules.sort_by(|a, b| a.name.cmp(&b.name));
        self.modules.dedup_by(|a, b| a.name == b.name);
        self.themes.sort_by(|a, b| a.name.cmp(&b.name));
        self.themes.dedup_by(|a, b| a.name == b.name);
    }

    /// Add the components of `other` that this map lacks, as a workspace of
    /// several Magento projects holds them all.
    fn merge(&mut self, other: Self) {
        self.modules.extend(other.modules);
        self.themes.extend(other.themes);
        self.sort();
    }

    /// Every module, sorted by name.
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// Every theme, sorted by name.
    pub fn themes(&self) -> &[Theme] {
        &self.themes
    }

    /// The module named `name` (`Vendor_Module`).
    pub fn module(&self, name: &str) -> Option<&Module> {
        self.modules
            .binary_search_by(|module| module.name.as_str().cmp(name))
            .ok()
            .map(|at| &self.modules[at])
    }

    /// The theme named `name` (`frontend/Vendor/name`).
    pub fn theme(&self, name: &str) -> Option<&Theme> {
        self.themes
            .binary_search_by(|theme| theme.name.as_str().cmp(name))
            .ok()
            .map(|at| &self.themes[at])
    }

    /// The theme named `name` and then each of its ancestors, nearest
    /// first: the order Magento looks for a theme's files in.  Stops at a
    /// parent the project does not have, and at a cycle.
    pub fn theme_chain(&self, name: &str) -> Vec<&Theme> {
        let mut chain: Vec<&Theme> = Vec::new();
        let mut next = self.theme(name);
        while let Some(theme) = next {
            if chain.iter().any(|known| known.name == theme.name) {
                break;
            }
            chain.push(theme);
            next = theme
                .parent
                .as_deref()
                .and_then(|parent| self.theme(parent));
        }
        chain
    }

    /// The module whose folder holds `path`.  A module nested in another's
    /// folder (as in a package holding several) owns its own files.
    pub fn module_at(&self, path: &Path) -> Option<&Module> {
        self.module_holding(&crate::util::canonical_path_for_comparison(path))
    }

    /// The theme whose folder holds `path`.
    pub fn theme_at(&self, path: &Path) -> Option<&Theme> {
        self.theme_holding(&crate::util::canonical_path_for_comparison(path))
    }

    /// [`Self::module_at`] for a path already spelled the way the
    /// components' folders are stored: canonically.
    pub(crate) fn module_holding(&self, path: &Path) -> Option<&Module> {
        self.modules
            .iter()
            .filter(|module| path.starts_with(&module.dir))
            .max_by_key(|module| module.dir.as_os_str().len())
    }

    /// [`Self::theme_at`] for a canonically spelled path.
    pub(crate) fn theme_holding(&self, path: &Path) -> Option<&Theme> {
        self.themes
            .iter()
            .filter(|theme| path.starts_with(&theme.dir))
            .max_by_key(|theme| theme.dir.as_os_str().len())
    }

    /// The area the file at `path` belongs to: the one its folder in a
    /// module names (`etc/frontend/di.xml`, `view/adminhtml/layout/…`), or
    /// the area of the theme holding it.  `None` for a global file, and for
    /// one in no module or theme.
    pub fn area_of(&self, path: &Path) -> Option<Area> {
        let path = crate::util::canonical_path_for_comparison(path);
        if let Some(theme) = self.theme_holding(&path) {
            return Some(theme.area);
        }
        let module = self.module_holding(&path)?;
        let mut parts = path
            .strip_prefix(&module.dir)
            .ok()?
            .components()
            .map(|part| part.as_os_str().to_str());
        match (parts.next()?, parts.next()?, parts.next()) {
            // The folder must hold the file, not be it: `etc/adminhtml`
            // with nothing after it names no file.
            (Some("etc" | "view"), Some(area), Some(_)) => Area::from_folder(area),
            _ => None,
        }
    }
}

/// The kinds of component a `registration.php` registers that this map
/// keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ComponentKind {
    Module,
    Theme,
}

/// The modules and themes `content`, a `registration.php`, registers: each
/// `ComponentRegistrar::register(ComponentRegistrar::MODULE, 'Name',
/// __DIR__)` call's kind and name.  The folder is always taken to be the
/// file's own, which is what `__DIR__` gives and what every registration
/// Magento's tools generate passes.
pub(super) fn registrations(content: &str) -> Vec<(ComponentKind, String)> {
    registration_sites(content)
        .into_iter()
        .map(|(kind, name, _, _)| (kind, name.to_string()))
        .collect()
}

/// [`registrations`] with the byte range each name is written at.
fn registration_sites(content: &str) -> Vec<(ComponentKind, &str, usize, usize)> {
    const CALL: &str = "ComponentRegistrar::register";
    let mut out = Vec::new();
    let mut rest = content;
    while let Some(at) = rest.find(CALL) {
        rest = &rest[at + CALL.len()..];
        let Some(args) = rest.trim_start().strip_prefix('(') else {
            continue;
        };
        let Some((kind, after_kind)) = args.split_once(',') else {
            continue;
        };
        let kind = match kind.trim().rsplit("::").next() {
            Some("MODULE") => ComponentKind::Module,
            Some("THEME") => ComponentKind::Theme,
            _ => continue,
        };
        let after_kind = after_kind.trim_start();
        let Some(quote) = after_kind
            .chars()
            .next()
            .filter(|c| *c == '\'' || *c == '"')
        else {
            continue;
        };
        let Some((name, _)) = after_kind[1..].split_once(quote) else {
            continue;
        };
        if !name.is_empty() {
            let start = name.as_ptr() as usize - content.as_ptr() as usize;
            out.push((kind, name, start, start + name.len()));
        }
    }
    out
}

/// The names `content`, a `registration.php`, registers modules by, and the
/// byte range each is written at.
pub(crate) fn registered_module_names(content: &str) -> Vec<(&str, usize, usize)> {
    registration_sites(content)
        .into_iter()
        .filter(|(kind, ..)| *kind == ComponentKind::Module)
        .map(|(_, name, start, end)| (name, start, end))
        .collect()
}

/// The parent a `theme.xml` names (`Magento/luma`), without its area.
fn theme_parent(xml: &str) -> Option<String> {
    let mut in_parent = false;
    for event in crate::xml::read(xml) {
        match event {
            crate::xml::XmlEvent::Start(element) => in_parent = element.name() == "parent",
            crate::xml::XmlEvent::Text(text) if in_parent => {
                return text.trimmed(xml).map(|parent| parent.value.into_owned());
            }
            _ => in_parent = false,
        }
    }
    None
}

/// Add the files `pattern` matches under `root` to `out`: `pattern` is a
/// relative path whose `*` segments each stand for any one folder.
fn glob_folders(root: &Path, pattern: &str, out: &mut Vec<PathBuf>) {
    let mut dirs = vec![root.to_path_buf()];
    let segments: Vec<&str> = pattern.split('/').collect();
    let (file, folders) = segments.split_last().expect("a pattern names a file");
    for segment in folders {
        let mut next = Vec::new();
        for dir in dirs {
            if *segment == "*" {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                next.extend(
                    entries
                        .flatten()
                        .filter(|entry| entry.path().is_dir())
                        .map(|entry| entry.path()),
                );
            } else {
                let child = dir.join(segment);
                if child.is_dir() {
                    next.push(child);
                }
            }
        }
        dirs = next;
    }
    out.extend(
        dirs.into_iter()
            .map(|dir| dir.join(file))
            .filter(|path| path.is_file()),
    );
}

/// The Magento components the workspace's projects register, and where
/// each project was, so a change to a registration can read them again.
#[derive(Default)]
pub(crate) struct MagentoState {
    pub(crate) components: RwLock<Arc<MagentoComponents>>,
    /// Each Magento project's root, vendor folder, and `composer.json`.
    pub(crate) projects: RwLock<Vec<(PathBuf, String, Option<ComposerPackage>)>>,
    /// The classes Magento generates, as built so far.
    pub(crate) generated: generated::GeneratedClasses,
    /// What the `extension_attributes.xml` files declare, once read.
    pub(crate) extension_attributes: extension_attributes::ExtensionAttributesState,
    /// What the `di.xml` files declare, as read so far.
    pub(crate) di: di::DiState,
    /// What the layouts and blocks declare, as read so far.
    pub(crate) layout: layout::LayoutState,
    /// What the `events.xml` files declare, once read.
    pub(crate) events: events::EventsState,
    /// Every template name, once read.
    pub(crate) template_names: template_names::TemplateNamesState,
    /// What the `system.xml` and `config.xml` files declare, once read.
    pub(crate) config_paths: config_paths::ConfigPathsState,
    /// The routes the `routes.xml` files declare and the actions the
    /// modules hold, once read.
    pub(crate) routes: routes::RoutesState,
    /// What the `acl.xml` files write, once read.
    pub(crate) acl: acl::AclState,
    /// What the `menu.xml` files add, once read.
    pub(crate) menu: menu::MenuState,
    /// What the `db_schema.xml` files declare, once read.
    pub(crate) db_schema: db_schema::DbSchemaState,
    /// The files of every UI component, once listed.
    pub(crate) ui_components: ui_components::UiComponentsState,
    /// The routes the `webapi.xml` files declare, once read.
    pub(crate) webapi: webapi::WebapiState,
}

impl Backend {
    /// Whether `uri` is a Magento XML file whose names are judged: one
    /// that writes class or module names, `di.xml`, or `events.xml`.
    pub(crate) fn magento_judges_xml(&self, uri: &str) -> bool {
        self.reads_magento_xml_names(uri)
            || (self.is_magento_project() && (di::is_di_uri(uri) || events::is_events_uri(uri)))
    }

    /// Whether `uri` is a Magento file whose string keys alone are judged:
    /// `module.xml`, a file naming ACL resources, or a configuration file
    /// of an unknown area.
    pub(crate) fn magento_judges_string_keys(&self, uri: &str) -> bool {
        self.is_magento_project()
            && (module_names::is_module_xml_uri(uri)
                || acl::names_acl_resources(uri)
                || runtime_checks::is_unknown_area_config_uri(uri))
    }

    /// Collect the diagnostics of a Magento XML file
    /// [`Self::magento_judges_xml`] accepts.
    pub(crate) fn collect_magento_xml_diagnostics(
        &self,
        uri_str: &str,
        content: &str,
        out: &mut Vec<tower_lsp_server::gen_lsp_types::Diagnostic>,
    ) {
        if di::is_di_uri(uri_str) {
            self.collect_magento_di_diagnostics(uri_str, content, out);
        } else if events::is_events_uri(uri_str) {
            self.collect_magento_events_diagnostics(uri_str, content, out);
        }
        self.collect_magento_xml_name_diagnostics(uri_str, content, out);
        self.collect_magento_runtime_diagnostics(uri_str, content, out);
        // A layout's template names and static files are string keys,
        // and so are the ACL resources `system.xml` and `webapi.xml`
        // name and the files and modules of the email templates.
        if xml_names::xml_kind(uri_str) == Some(xml_names::XmlKind::Layout)
            || acl::names_acl_resources(uri_str)
            || view_files::is_email_templates_uri(uri_str)
        {
            let ctx = crate::diagnostics::helpers::FileDiagnosticContext::gather(self, uri_str);
            if ctx.symbol_map.matches_source(content) {
                self.collect_invalid_string_key_diagnostics(&ctx, uri_str, content, out);
            }
        }
    }

    /// The spans of a Magento file that declares one kind of name on its
    /// own (`di.xml`, `events.xml`, `module.xml`, a configuration file), or
    /// `None` for any other file.
    pub(crate) fn magento_declaration_spans(
        &self,
        uri: &str,
        content: &str,
    ) -> Option<Vec<crate::symbol_map::SymbolSpan>> {
        if !self.is_magento_project() {
            return None;
        }
        if di::is_di_uri(uri) {
            Some(di_document::di_spans(content))
        } else if events::is_events_uri(uri) {
            Some(events::event_spans(content))
        } else if module_names::names_modules(uri) {
            Some(module_names::module_name_spans(uri, content))
        } else if config_paths::declares_config_paths(uri) {
            Some(self.magento_config_path_spans(uri, content))
        } else {
            None
        }
    }

    /// Add the spans of the names a Magento file writes beside whatever
    /// else it declares: ACL resources, menu items, URL paths, email
    /// templates, database names, and the names its layout XML writes.
    pub(crate) fn extend_magento_resource_spans(
        &self,
        uri: &str,
        content: &str,
        spans: &mut Vec<crate::symbol_map::SymbolSpan>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        if acl::names_acl_resources(uri) {
            spans.extend(acl::acl_resource_spans(uri, content));
            if acl::is_menu_uri(uri) {
                spans.extend(menu::menu_item_spans(content));
            }
        }
        if routes::names_url_paths(uri) {
            spans.extend(self.magento_url_path_spans(uri, content));
        }
        if view_files::is_email_templates_uri(uri) {
            spans.extend(view_files::email_template_spans(content));
        }
        if db_schema::is_db_schema_uri(uri) {
            spans.extend(db_schema::db_schema_spans(content));
        }
        if let Some(kind) = xml_names::xml_kind(uri) {
            spans.extend(xml_names::xml_name_spans(kind, content));
            if kind == xml_names::XmlKind::Layout {
                spans.extend(template_names::layout_template_spans(content, |class| {
                    self.magento_named_class(class)
                }));
                spans.extend(layout_names::layout_name_spans(content));
                spans.extend(view_files::asset_spans(content));
            }
        }
    }

    /// Whether the workspace holds a Magento project; see
    /// [`Backend::mark_magento_project`].
    pub(crate) fn is_magento_project(&self) -> bool {
        self.workspace
            .is_magento
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Record that a project of the workspace is Magento, so every
    /// workspace walk reads its `.phtml` templates as PHP.
    ///
    /// Only ever turned on, as for Drupal: a workspace whose subprojects
    /// include one Magento project reads templates as PHP throughout.
    pub(crate) fn mark_magento_project(&self) {
        if !self
            .workspace
            .is_magento
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            *self.workspace.index_filters.write() = None;
        }
    }

    /// [`is_declaring_uri`](Self::is_declaring_uri) for `uri`, a URI built
    /// from a component's canonical folder, with `spellings` what
    /// [`declaring_uri_spellings`](Self::declaring_uri_spellings) gives.
    ///
    /// The index spells a project's files below its root as the client
    /// spelled the root, which can be an alias of the canonical path (a
    /// symlink, or a Windows 8.3 short name).
    pub(crate) fn is_declaring_component_uri(
        &self,
        uri: &str,
        spellings: &[(String, String)],
    ) -> bool {
        self.is_declaring_uri(uri)
            || spellings.iter().any(|(canonical, client)| {
                uri.strip_prefix(canonical.as_str())
                    .filter(|rest| rest.starts_with('/'))
                    .is_some_and(|rest| self.is_declaring_uri(&format!("{client}{rest}")))
            })
    }

    /// The URI of each Magento project's root spelled canonically, with
    /// the URI of the root as the index spells it, for each root whose two
    /// spellings differ.
    pub(crate) fn declaring_uri_spellings(&self) -> Vec<(String, String)> {
        self.magento
            .projects
            .read()
            .iter()
            .filter_map(|(root, ..)| {
                let canonical = dunce::canonicalize(root).ok()?;
                (canonical != *root).then(|| {
                    (
                        crate::util::path_to_uri(&canonical),
                        crate::util::path_to_uri(root),
                    )
                })
            })
            .collect()
    }

    /// The modules and themes the workspace's Magento projects register.
    pub fn magento_components(&self) -> Arc<MagentoComponents> {
        Arc::clone(&self.magento.components.read())
    }

    /// Whether Magento's own modules are installed, so that the modules'
    /// configuration holds what a project's own declarations override.
    pub(crate) fn magento_core_installed(&self) -> bool {
        self.magento
            .components
            .read()
            .modules()
            .iter()
            .any(|module| module.name.starts_with("Magento_"))
    }

    /// Forget the Magento projects, before the workspace's Composer
    /// projects are read again.
    pub(crate) fn clear_magento_projects(&self) {
        self.magento.projects.write().clear();
        *self.magento.components.write() = Arc::default();
        // First, for the module order the others are read in.
        self.magento.di.clear();
        self.magento.extension_attributes.clear();
        self.magento.generated.clear();
        self.magento.layout.clear();
        self.magento.events.clear();
        self.magento.template_names.clear();
        self.magento.config_paths.clear();
        self.magento.routes.clear();
        self.magento.acl.clear();
        self.magento.menu.clear();
        self.magento.db_schema.clear();
        self.magento.ui_components.clear();
        self.magento.webapi.clear();
    }

    /// Mark the project at `root` as Magento when it is one, and read the
    /// modules and themes it registers.  Whether it is one.
    pub(crate) fn detect_magento_project(
        &self,
        root: &Path,
        vendor_dir: &str,
        package: Option<&ComposerPackage>,
    ) -> bool {
        if !package.is_some_and(is_magento_package) && !is_magento_root_on_disk(root) {
            return false;
        }
        self.mark_magento_project();
        let found = MagentoComponents::discover(root, vendor_dir, package);
        self.magento.projects.write().push((
            root.to_path_buf(),
            vendor_dir.to_string(),
            package.cloned(),
        ));
        let mut components = MagentoComponents::clone(&self.magento.components.read());
        components.merge(found);
        *self.magento.components.write() = Arc::new(components);
        // First, for the module order the others are read in.
        self.magento.di.clear();
        self.forget_magento_extension_attributes();
        self.magento.events.clear();
        self.magento.config_paths.clear();
        self.magento.routes.clear();
        self.magento.acl.clear();
        self.magento.menu.clear();
        self.magento.db_schema.clear();
        self.magento.webapi.clear();
        true
    }

    /// Read the Magento projects' components again when `paths` holds a
    /// registration or a theme's declaration, which name the components
    /// and a theme's parent, and forget what a changed `di.xml`,
    /// `events.xml`, `system.xml`, `config.xml`, `routes.xml`, `acl.xml`, `menu.xml`,
    /// `db_schema.xml`, `webapi.xml`, `extension_attributes.xml`,
    /// `module.xml`, layout, block, or action declared, and the UI
    /// components when one of their files was added or removed.
    pub(crate) fn note_magento_component_changes<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a str>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let mut rediscover = false;
        for path in paths {
            rediscover |= path.ends_with("/registration.php") || path.ends_with("/theme.xml");
            self.note_magento_file_change(path);
        }
        if rediscover {
            self.rediscover_magento_components();
        }
    }

    /// Forget what the file at `uri` declared, when it is a file the
    /// Magento configuration is read from.
    pub(crate) fn note_magento_file_change(&self, uri: &str) {
        if !self.is_magento_project() {
            return;
        }
        self.note_magento_di_change(uri);
        self.note_magento_layout_change(uri);
        self.note_magento_events_change(uri);
        self.note_magento_template_change(uri);
        self.note_magento_config_path_change(uri);
        self.note_magento_route_change(uri);
        self.note_magento_acl_change(uri);
        self.note_magento_menu_change(uri);
        self.note_magento_db_schema_change(uri);
        self.note_magento_ui_component_change(uri);
        self.note_magento_webapi_change(uri);
        self.note_magento_extension_attributes_change(uri);
    }

    /// Read the modules and themes of every Magento project again.
    pub(crate) fn rediscover_magento_components(&self) {
        let mut components = MagentoComponents::default();
        for (root, vendor_dir, package) in self.magento.projects.read().iter() {
            components.merge(MagentoComponents::discover(
                root,
                vendor_dir,
                package.as_ref(),
            ));
        }
        *self.magento.components.write() = Arc::new(components);
        // First, for the module order the others are read in.
        self.magento.di.clear();
        self.forget_magento_extension_attributes();
        self.magento.events.clear();
        self.magento.config_paths.clear();
        self.magento.routes.clear();
        self.magento.acl.clear();
        self.magento.menu.clear();
        self.magento.db_schema.clear();
        self.magento.webapi.clear();
    }
}

impl Backend {
    /// The names of the virtual types the `di.xml` files declare, sorted.
    pub(crate) fn magento_virtual_type_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .magento_di()
            .virtual_type_names()
            .map(str::to_string)
            .collect();
        names.sort_unstable();
        names
    }

    /// How many modules and how many themes the project registers.
    pub(crate) fn magento_component_counts(&self) -> (usize, usize) {
        let components = self.magento_components();
        (components.modules().len(), components.themes().len())
    }

    /// Where the classes the `di.xml` preferences for `fqn` name are
    /// declared, those in effect in the area of the file at `uri` first.
    pub(crate) fn magento_preferred_locations(
        &self,
        uri: &str,
        fqn: &str,
    ) -> Vec<tower_lsp_server::gen_lsp_types::Location> {
        let area = crate::util::uri_to_path(uri).and_then(|path| self.magento_area_of(&path));
        self.magento_preference_locations(fqn, area)
    }
}
