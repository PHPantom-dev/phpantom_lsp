//! URL paths: the `route/controller/action` a store's URLs are built from.
//!
//! ```xml
//! <!-- etc/frontend/routes.xml -->
//! <router id="standard">
//!     <route id="acme" frontName="acme"><module name="Acme_Shop"/></route>
//! </router>
//! ```
//!
//! ```php
//! $this->getUrl('acme/cart/add', ['id' => $id]);   // Acme\Shop\Controller\Cart\Add
//! $resultRedirect->setPath('acme/cart');           // Acme\Shop\Controller\Cart\Index
//! ```
//!
//! A path is a [`StringKeyKind::MagentoUrlPath`] key, read by a URL
//! builder's or a block's `getUrl()`, a redirect's `setPath()`, and an
//! action's `_redirect()`.  Its first part is a route's ID (or, when no
//! route has that ID, its front name, which the router matches), and the
//! modules a `routes.xml` lists for the route hold the action the rest
//! names, as `Magento\Framework\App\Router\ActionList` finds it: the class
//! `Vendor\Module\Controller\[Adminhtml\]Controller\Action`, where a missing
//! part is `index`, an underscore is a namespace separator, the match
//! ignores case, and an action named for a PHP keyword takes an `Action`
//! suffix (`new` is `NewAction`).  A `*` stands for the current request's
//! part, which names nothing here, and the parts after the action are
//! parameters.  The key is the path with its parts filled in and its
//! controller and action lowercased, so every spelling of one path shares
//! it.  Routers that match without `routes.xml` (CMS pages, URL rewrites)
//! mean a path nothing handles is not reported.
//!
//! An admin menu item's `action`, and the `path` of a layout's or a UI
//! component's argument or item of `xsi:type="url"`, are paths too, built by
//! the URL builder of the file's area: the admin's for a menu, the layout's
//! own otherwise.  Their keys are limited to that area by its folder and a
//! `:` in front (`adminhtml:acme/cart/index`), so that they reach only its
//! actions, where PHP, which runs in any area, reaches every area's.
//!
//! The actions are the classes each module's `Controller` folder holds,
//! found as Magento finds them, by walking the folder, leaving out the
//! abstract ones the router cannot dispatch to.  Both are read for every
//! module the component map lists on first use, and kept until a
//! `routes.xml`, a file under a `Controller` folder, or the modules change.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{CompletionResponse, Location, Position};

use super::Area;
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::xml::{TypingSite, XmlEvent, read};

/// The file name of a module's routes.
const ROUTES_FILE: &str = "routes.xml";

/// The folder of a module that holds its actions.
const CONTROLLER_DIR: &str = "Controller";

/// The areas with a router that reads `routes.xml`, and the folder under
/// `Controller` that holds each one's actions.
const ROUTED_AREAS: [(Area, Option<&str>); 2] =
    [(Area::Frontend, None), (Area::Adminhtml, Some("adminhtml"))];

/// What an action's namespace may not hold: an admin action is reached
/// through the admin router only (`ActionList::NOT_ALLOWED_IN_NAMESPACE_PATH`).
const NOT_ALLOWED_IN_NAMESPACE: &str = "adminhtml";

/// The action names `ActionList` gives an `action` suffix, which are PHP's
/// reserved words: no class can be named for one.
const RESERVED_WORDS: &[&str] = &[
    "abstract",
    "and",
    "array",
    "as",
    "break",
    "callable",
    "case",
    "catch",
    "class",
    "clone",
    "const",
    "continue",
    "declare",
    "default",
    "die",
    "do",
    "echo",
    "else",
    "elseif",
    "empty",
    "enddeclare",
    "endfor",
    "endforeach",
    "endif",
    "endswitch",
    "endwhile",
    "eval",
    "exit",
    "extends",
    "final",
    "finally",
    "fn",
    "for",
    "foreach",
    "function",
    "global",
    "goto",
    "if",
    "implements",
    "include",
    "instanceof",
    "insteadof",
    "interface",
    "isset",
    "list",
    "match",
    "namespace",
    "new",
    "or",
    "print",
    "private",
    "protected",
    "public",
    "require",
    "return",
    "static",
    "switch",
    "throw",
    "trait",
    "try",
    "unset",
    "use",
    "var",
    "void",
    "while",
    "xor",
    "yield",
];

/// Whether the file at `uri` may hold URL paths: a `menu.xml`, a layout,
/// or a UI component's configuration.
pub(crate) fn names_url_paths(uri: &str) -> bool {
    super::acl::is_menu_uri(uri)
        || matches!(
            super::xml_names::xml_kind(uri),
            Some(super::xml_names::XmlKind::Layout | super::xml_names::XmlKind::UiComponent)
        )
}

/// Whether `uri` names a module's `routes.xml`.
pub(crate) fn is_routes_uri(uri: &str) -> bool {
    uri.ends_with("/routes.xml")
}

/// Whether `part`, a route's ID or front name, can be one.
fn is_route_name(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Whether `part`, a controller or an action, can name a class: empty, for
/// `index`, or letters, digits, and underscores.
fn is_class_part(part: &str) -> bool {
    part.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// The key the URL path `written` is read under: `route/controller/action`,
/// a missing or empty controller or action filled in as `index`, both
/// lowercased, and the parameters after them left out.  `None` for a path
/// with a `*` among those parts, which names the current request's, and
/// for a string that is no path.
pub(crate) fn url_path_key(written: &str) -> Option<String> {
    let mut parts = written.split('/');
    let route = parts.next()?;
    let controller = parts.next().unwrap_or("");
    let action = parts.next().unwrap_or("");
    if !is_route_name(route) || !is_class_part(controller) || !is_class_part(action) {
        return None;
    }
    let filled = |part: &str| {
        if part.is_empty() {
            "index".to_string()
        } else {
            part.to_ascii_lowercase()
        }
    };
    Some(format!("{route}/{}/{}", filled(controller), filled(action)))
}

/// The key the URL path `written` is read under where the URL is built in
/// `area`: the [`url_path_key`], after the area's folder and a `:` when the
/// area has a router, so that the path reaches only that area's actions.
pub(crate) fn area_url_path_key(written: &str, area: Option<Area>) -> Option<String> {
    let key = url_path_key(written)?;
    Some(match area.filter(|area| is_routed(*area)) {
        Some(area) => format!("{}:{key}", area.folder()),
        None => key,
    })
}

/// Whether `area` has a router that reads `routes.xml`.
fn is_routed(area: Area) -> bool {
    ROUTED_AREAS.iter().any(|(routed, _)| *routed == area)
}

/// The area `key` is limited to, and the path after it.
pub(crate) fn split_area(key: &str) -> (Option<Area>, &str) {
    match key.split_once(':') {
        Some((area, path)) => match Area::from_folder(area) {
            Some(area) => (Some(area), path),
            None => (None, key),
        },
        None => (None, key),
    }
}

/// The route ID, controller, and action of `path`, an [`url_path_key`]
/// without its area.
fn split_key(path: &str) -> Option<(&str, &str, &str)> {
    let mut parts = path.splitn(3, '/');
    Some((parts.next()?, parts.next()?, parts.next()?))
}

/// The spans of the URL paths `content`, a `menu.xml` or a layout of `area`
/// (or a UI component's configuration), names: a menu item's `action`, and
/// the `path` of an argument or an item of `xsi:type="url"`, which the URL
/// builder of the area turns into a URL.
pub(crate) fn url_path_spans(content: &str, area: Option<Area>, menu: bool) -> Vec<SymbolSpan> {
    let mut spans = Vec::new();
    for event in read(content) {
        let XmlEvent::Start(element) = event else {
            continue;
        };
        let written = if menu {
            matches!(element.name(), "add" | "update")
                .then(|| element.attribute(&["action"]))
                .flatten()
        } else {
            element
                .attribute(&["xsi:type"])
                .is_some_and(|kind| kind.value == "url")
                .then(|| element.attribute(&["path"]))
                .flatten()
        };
        let Some(path) = written.and_then(|path| path.trimmed(content)) else {
            continue;
        };
        // A path spelled with entities is not where its text is.
        if content.get(path.start..path.end) != Some(&*path.value) {
            continue;
        }
        if let Some(key) = area_url_path_key(&path.value, area) {
            spans.push(SymbolSpan {
                start: path.start as u32,
                end: path.end as u32,
                kind: SymbolKind::StringKey {
                    kind: StringKeyKind::MagentoUrlPath,
                    key,
                    is_write: false,
                    is_optional: false,
                },
            });
        }
    }
    spans
}

/// A route a `routes.xml` declares: its area, its ID, its front name, and
/// the modules it lists, in the order they are written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Route {
    pub(crate) area: Area,
    pub(crate) id: String,
    pub(crate) front_name: String,
    pub(crate) modules: Vec<String>,
}

/// Read the routes `content`, a `routes.xml` of `area`, declares: each
/// `<route>` of a `<router>`, with the `<module>`s in it.  A route without
/// a front name is matched by its ID, as `Route\Config` reads it.
pub(crate) fn read_routes(content: &str, area: Area) -> Vec<Route> {
    let mut routes: Vec<Route> = Vec::new();
    let mut elements: Vec<&str> = Vec::new();
    let mut open: Option<Route> = None;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                let parent = elements.last().copied();
                match (name, parent) {
                    ("route", Some("router")) => {
                        if let Some(id) = element.attribute(&["id"])
                            && !id.value.is_empty()
                        {
                            let front_name = element
                                .attribute(&["frontName"])
                                .map(|front| front.value.into_owned())
                                .filter(|front| !front.is_empty())
                                .unwrap_or_else(|| id.value.to_string());
                            let route = Route {
                                area,
                                id: id.value.into_owned(),
                                front_name,
                                modules: Vec::new(),
                            };
                            if element.is_empty {
                                routes.push(route);
                            } else {
                                open = Some(route);
                            }
                        }
                    }
                    ("module", Some("route")) => {
                        if let Some(route) = open.as_mut()
                            && let Some(module) = element.attribute(&["name"])
                            && !module.value.is_empty()
                        {
                            route.modules.push(module.value.into_owned());
                        }
                    }
                    _ => {}
                }
                if !element.is_empty {
                    elements.push(name);
                }
            }
            XmlEvent::End(_) => {
                if elements.pop() == Some("route")
                    && let Some(route) = open.take()
                {
                    routes.push(route);
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    routes
}

/// The namespace of the actions of `module` (`Vendor_Module`) in `area`,
/// lowercased, with a trailing separator: `vendor\module\controller\` and
/// `adminhtml\` after it for the admin.
fn action_namespace(module: &str, admin_folder: Option<&str>) -> String {
    let mut namespace = module.replace('_', "\\").to_ascii_lowercase();
    namespace.push_str("\\controller\\");
    if let Some(folder) = admin_folder {
        namespace.push_str(folder);
        namespace.push('\\');
    }
    namespace
}

/// The folder under `Controller` that holds the actions of `area`.
fn area_folder(area: Area) -> Option<&'static str> {
    ROUTED_AREAS
        .iter()
        .find(|(routed, _)| *routed == area)
        .and_then(|(_, folder)| *folder)
}

/// The action name `ActionList` looks `action` up by.
fn action_class_name(action: &str) -> std::borrow::Cow<'_, str> {
    if RESERVED_WORDS.contains(&action) {
        format!("{action}action").into()
    } else {
        action.into()
    }
}

/// The routes and actions of the project's modules.
#[derive(Default)]
pub(crate) struct Routes {
    /// Every route, the ones of one area and ID merged into one.
    routes: Vec<Route>,
    /// Every action class, by its lowercased name.
    actions: HashMap<String, String>,
    /// The lowercased names of each module's actions, by the module's name.
    module_actions: HashMap<String, Vec<String>>,
}

impl Routes {
    /// The routes of `area` a path starting with `name` is handled by:
    /// the one with that ID, or else the ones with that front name.
    fn routes_named<'a>(&'a self, area: Area, name: &'a str) -> impl Iterator<Item = &'a Route> {
        let by_id = self
            .routes
            .iter()
            .any(|route| route.area == area && route.id == name);
        self.routes.iter().filter(move |route| {
            route.area == area
                && if by_id {
                    route.id == name
                } else {
                    route.front_name == name
                }
        })
    }

    /// The action classes the path `key` reaches, in the area it is limited
    /// to or else in each area.
    pub(crate) fn actions_for(&self, key: &str) -> Vec<&str> {
        let (only, path) = split_area(key);
        let Some((route_name, controller, action)) = split_key(path) else {
            return Vec::new();
        };
        let action = action_class_name(action);
        let mut found: Vec<&str> = Vec::new();
        for (area, folder) in ROUTED_AREAS {
            if only.is_some_and(|only| only != area)
                || (folder.is_none() && controller.contains(NOT_ALLOWED_IN_NAMESPACE))
            {
                continue;
            }
            for route in self.routes_named(area, route_name) {
                for module in &route.modules {
                    let mut name = action_namespace(module, folder);
                    name.push_str(&controller.replace('_', "\\"));
                    name.push('\\');
                    name.push_str(&action.replace('_', "\\"));
                    if let Some(fqn) = self.actions.get(&name)
                        && !found.contains(&fqn.as_str())
                    {
                        found.push(fqn);
                    }
                }
            }
        }
        found
    }

    /// Each way of spelling the controller and action of `rest`, the
    /// lowercased parts of an action's name after its module's
    /// `Controller` namespace, with the canonical one first: the last part
    /// the action, the ones before it the controller.  Underscores join
    /// the parts, so a split anywhere names the same class.
    fn spellings(rest: &[&str], admin: bool) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for split in (1..rest.len()).rev() {
            let controller = rest[..split].join("_");
            if !admin && controller.contains(NOT_ALLOWED_IN_NAMESPACE) {
                continue;
            }
            let action = rest[split..].join("_");
            // `new` names `NewAction`, and so does `newaction`.
            if let Some(base) = action.strip_suffix("action")
                && RESERVED_WORDS.contains(&base)
            {
                out.push((controller.clone(), base.to_string()));
            }
            if !RESERVED_WORDS.contains(&action.as_str()) {
                out.push((controller, action));
            }
        }
        out
    }

    /// Every path key that reaches the action `fqn`, the canonical
    /// spelling of each route first.
    #[cfg(test)]
    pub(crate) fn keys_for(&self, fqn: &str) -> Vec<String> {
        self.spelled_keys_for(fqn)
            .into_iter()
            .map(|(_, key)| key)
            .collect()
    }

    /// [`Self::keys_for`], each followed by the key limited to the area
    /// of the route that spells it, which a path written where the URL is
    /// built in that area is read under.
    pub(crate) fn keys_with_areas_for(&self, fqn: &str) -> Vec<String> {
        let mut keys = Vec::new();
        for (area, key) in self.spelled_keys_for(fqn) {
            let limited = format!("{}:{key}", area.folder());
            keys.push(key);
            keys.push(limited);
        }
        keys
    }

    /// [`Self::keys_for`], with the area of the route that spells each.
    fn spelled_keys_for(&self, fqn: &str) -> Vec<(Area, String)> {
        let lower = fqn.trim_start_matches('\\').to_ascii_lowercase();
        if !self.actions.contains_key(&lower) {
            return Vec::new();
        }
        let mut keys: Vec<(Area, String)> = Vec::new();
        for route in &self.routes {
            let folder = area_folder(route.area);
            // A front name is read as one only when no route of the area
            // has it as its ID.
            let front_name = (route.front_name != route.id
                && !self
                    .routes
                    .iter()
                    .any(|other| other.area == route.area && other.id == route.front_name))
            .then_some(route.front_name.as_str());
            for module in &route.modules {
                let Some(rest) = lower.strip_prefix(&action_namespace(module, folder)) else {
                    continue;
                };
                let rest: Vec<&str> = rest.split('\\').collect();
                for (controller, action) in Self::spellings(&rest, folder.is_some()) {
                    for name in std::iter::once(route.id.as_str()).chain(front_name) {
                        let key = format!("{name}/{controller}/{action}");
                        if !keys.iter().any(|(_, known)| *known == key) {
                            keys.push((route.area, key));
                        }
                    }
                }
            }
        }
        keys
    }

    /// Every path the routes reach an action by, those of `area` only when
    /// it is given, as completion offers them: each route's ID, then the
    /// action's canonical controller and action.  Sorted.
    pub(crate) fn paths(&self, area: Option<Area>) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for route in &self.routes {
            if area.is_some_and(|area| area != route.area) {
                continue;
            }
            let folder = area_folder(route.area);
            for module in &route.modules {
                let namespace = action_namespace(module, folder);
                for lower in self.module_actions.get(module).into_iter().flatten() {
                    let Some(rest) = lower.strip_prefix(&namespace) else {
                        continue;
                    };
                    let rest: Vec<&str> = rest.split('\\').collect();
                    if let Some((controller, action)) =
                        Self::spellings(&rest, folder.is_some()).into_iter().next()
                    {
                        paths.push(format!("{}/{controller}/{action}", route.id));
                    }
                }
            }
        }
        paths.sort_unstable();
        paths.dedup();
        paths
    }
}

/// Whether `content`, a PHP file in a `Controller` folder, declares an
/// action the router can dispatch to: a class that is not abstract.  Read
/// from the line that declares the class, so that a docblock's prose is no
/// declaration.
fn declares_action(content: &str) -> bool {
    for line in content.lines() {
        let mut is_abstract = false;
        for word in line.split_whitespace() {
            let is = |keyword: &str| word.eq_ignore_ascii_case(keyword);
            if is("abstract") {
                is_abstract = true;
            } else if is("class") {
                return !is_abstract;
            } else if is("interface") || is("trait") || is("enum") {
                return false;
            } else if !(is("final") || is("readonly")) {
                break;
            }
        }
    }
    false
}

/// Add the actions the `Controller` folder `dir` of `module` holds to
/// `routes`, by their lowercased names, as `Dir\Reader::getActionFiles()`
/// lists them.
fn collect_actions(module: &str, dir: &Path, routes: &mut Routes) {
    let namespace = format!("{}\\{CONTROLLER_DIR}", module.replace('_', "\\"));
    let mut pending: Vec<(std::path::PathBuf, String)> = vec![(dir.to_path_buf(), namespace)];
    while let Some((dir, namespace)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() || (kind.is_symlink() && path.is_dir()) {
                pending.push((path, format!("{namespace}\\{name}")));
                continue;
            }
            let Some(class) = name.strip_suffix(".php") else {
                continue;
            };
            if crate::util::read_file_to_string(&path)
                .is_ok_and(|content| declares_action(&content))
            {
                let fqn = format!("{namespace}\\{class}");
                let lower = fqn.to_ascii_lowercase();
                routes
                    .module_actions
                    .entry(module.to_string())
                    .or_default()
                    .push(lower.clone());
                routes.actions.insert(lower, fqn);
            }
        }
    }
}

/// The project's routes and actions, kept between requests.
#[derive(Default)]
pub(crate) struct RoutesState {
    routes: RwLock<Option<Arc<Routes>>>,
    /// Held while the routes are assembled, so that they are read once.
    building: Mutex<()>,
}

impl RoutesState {
    /// Forget everything, for a change to a `routes.xml`, an action, or the
    /// modules.
    pub(crate) fn clear(&self) {
        *self.routes.write() = None;
    }
}

impl Backend {
    /// The routes and actions of the workspace's Magento projects.  Empty
    /// outside a Magento project.
    pub(crate) fn magento_routes(&self) -> Arc<Routes> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.routes;
        if let Some(routes) = state.routes.read().as_ref() {
            return Arc::clone(routes);
        }
        let _building = state.building.lock();
        if let Some(routes) = state.routes.read().as_ref() {
            return Arc::clone(routes);
        }
        let routes = Arc::new(self.assemble_routes());
        *state.routes.write() = Some(Arc::clone(&routes));
        routes
    }

    fn assemble_routes(&self) -> Routes {
        let components = self.magento_components();
        let open = self.open_files.read().clone();
        let mut routes = Routes::default();
        for module in components.modules() {
            for (area, _) in ROUTED_AREAS {
                let path = module.dir.join("etc").join(area.folder()).join(ROUTES_FILE);
                let uri = crate::util::path_to_uri(&path);
                let content = match open.get(&uri) {
                    Some(content) => Arc::clone(content),
                    None => match crate::util::read_file_to_string(&path) {
                        Ok(content) => Arc::new(content),
                        Err(_) => continue,
                    },
                };
                for route in read_routes(&content, area) {
                    match routes
                        .routes
                        .iter_mut()
                        .find(|known| known.area == route.area && known.id == route.id)
                    {
                        Some(known) => {
                            for module in route.modules {
                                if !known.modules.contains(&module) {
                                    known.modules.push(module);
                                }
                            }
                        }
                        None => routes.routes.push(route),
                    }
                }
            }
            collect_actions(&module.name, &module.dir.join(CONTROLLER_DIR), &mut routes);
        }
        routes
    }

    /// Forget the routes and actions when `uri` is a `routes.xml` or a PHP
    /// file under a `Controller` folder, so that they are read again on
    /// next use.
    pub(crate) fn note_magento_route_change(&self, uri: &str) {
        if is_routes_uri(uri)
            || (uri.ends_with(".php") && uri.contains(&format!("/{CONTROLLER_DIR}/")))
        {
            self.magento.routes.clear();
        }
    }

    /// Where each action class the URL path `key` reaches is declared.
    pub(crate) fn magento_url_path_locations(&self, key: &str) -> Vec<Location> {
        let routes = self.magento_routes();
        routes
            .actions_for(key)
            .into_iter()
            .filter_map(|fqn| self.class_declaration_location(fqn))
            .collect()
    }

    /// Every URL path the routes reach an action by, sorted.
    pub(crate) fn magento_url_paths(&self) -> Vec<String> {
        self.magento_routes().paths(None)
    }

    /// The area whose URL builder builds the URLs of the file at `uri`, a
    /// `menu.xml` or a layout: the admin's for a menu, and the file's own
    /// area for a layout, unless it is `view/base`.
    fn magento_url_area(&self, uri: &str, menu: bool) -> Option<Area> {
        if menu {
            return Some(Area::Adminhtml);
        }
        let path = crate::util::uri_to_path(uri)?;
        self.magento_components()
            .area_of(&path)
            .filter(|area| is_routed(*area))
    }

    /// The spans of the URL paths the `menu.xml`, layout, or UI component
    /// configuration `content` at `uri` names.
    pub(crate) fn magento_url_path_spans(&self, uri: &str, content: &str) -> Vec<SymbolSpan> {
        let menu = super::acl::is_menu_uri(uri);
        url_path_spans(content, self.magento_url_area(uri, menu), menu)
    }

    /// Complete a URL path in a `menu.xml` item's `action`, and in the
    /// `path` of a layout's or a UI component's `xsi:type="url"` argument
    /// or item, with the paths of the file's area.
    pub(crate) fn magento_url_path_xml_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let menu = super::acl::is_menu_uri(uri);
        if !self.is_magento_project() || !(menu || names_url_paths(uri)) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let TypingSite::Attribute {
            element,
            attribute,
            start,
        } = crate::xml::typing_site(content, cursor)?
        else {
            return None;
        };
        let names = if menu {
            matches!(element, "add" | "update") && attribute == "action"
        } else {
            attribute == "path"
                && super::xml_names::tag_attribute(content, start, cursor, "xsi:type")
                    == Some("url")
        };
        if !names {
            return None;
        }
        let area = self.magento_url_area(uri, menu);
        self.symfony_names_response(
            StringKeyKind::MagentoUrlPath,
            self.magento_routes().paths(area),
            content,
            start,
            cursor,
            position,
        )
    }

    /// The places in the workspace that name a URL path reaching the
    /// action class `fqn`.
    pub(crate) fn magento_url_path_references(&self, fqn: &str) -> Vec<Location> {
        // Only a class under a module's `Controller` namespace can be an
        // action, so no other class reads the routes.
        if !self.is_magento_project() || !fqn.contains("\\Controller\\") {
            return Vec::new();
        }
        self.magento_url_path_usages(self.magento_routes().keys_with_areas_for(fqn))
    }

    /// The places that name the URL path `key`, or another spelling of a
    /// path reaching the same actions, and those actions' declarations when
    /// `include_declaration` holds.
    pub(crate) fn magento_url_path_key_references(
        &self,
        key: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let routes = self.magento_routes();
        let actions = routes.actions_for(key);
        let mut keys = vec![key.to_string()];
        for fqn in &actions {
            for spelling in routes.keys_with_areas_for(fqn) {
                if !keys.contains(&spelling) {
                    keys.push(spelling);
                }
            }
        }
        let mut locations = self.magento_url_path_usages(keys);
        if include_declaration {
            for location in actions
                .into_iter()
                .filter_map(|fqn| self.class_declaration_location(fqn))
            {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The places in the workspace that name one of the URL paths `keys`.
    fn magento_url_path_usages(&self, keys: Vec<String>) -> Vec<Location> {
        let kind = StringKeyKind::MagentoUrlPath;
        let mut locations: Vec<Location> = Vec::new();
        for key in keys {
            let reference_key = crate::reference_index::string_key_reference_key(kind, &key);
            let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
            for location in crate::virtual_members::laravel::find_string_key_usages(
                &kind, &key, self, &snapshot, false,
            ) {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The hover text of the URL path `key`: the action classes it reaches.
    pub(crate) fn magento_url_path_detail(&self, key: &str) -> String {
        let routes = self.magento_routes();
        let actions = routes.actions_for(key);
        if actions.is_empty() {
            return "No route in a `routes.xml` reaches an action by it".to_string();
        }
        actions
            .iter()
            .map(|fqn| format!("Action: `{fqn}`"))
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
