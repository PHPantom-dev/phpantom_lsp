//! ACL resources: the `Vendor_Module::name` an admin user is allowed to
//! use.
//!
//! ```xml
//! <!-- etc/acl.xml -->
//! <acl><resources>
//!     <resource id="Magento_Backend::admin">
//!         <resource id="Acme_Shop::carts" title="Carts"/>
//!     </resource>
//! </resources></acl>
//! ```
//!
//! ```php
//! const ADMIN_RESOURCE = 'Acme_Shop::carts';
//! $this->authorization->isAllowed('Acme_Shop::carts');
//! ```
//!
//! A resource is a [`StringKeyKind::MagentoAclResource`] key.  Magento
//! merges every module's `acl.xml` into one tree, so a module that nests
//! its resources under another module's writes that one's resource again,
//! without a title: the `<resource>` that gives a title declares it, and
//! one without reads it, unless no `acl.xml` gives it a title.  The
//! authorization's `isAllowed()` reads a resource, and so do an
//! `ADMIN_RESOURCE` constant, a `system.xml` section's `<resource>`, a
//! `menu.xml` item's `resource`, and a `webapi.xml` route's
//! `<resource ref>` (other than `self` and `anonymous`).  The module part
//! of a resource is a module name (see [`super::module_names`]), not
//! judged here: a resource of a module that has no `acl.xml` is not known
//! to be wrong.  One a module's `acl.xml` lacks is reported where some
//! `acl.xml` declares a resource of that module.
//!
//! The `acl.xml` of every module the component map lists is read on first
//! use, those in `vendor/` included, and kept until one of them or a
//! module changes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{
    CompletionResponse, Diagnostic, DiagnosticSeverity, Location, Position,
};

use super::webapi::is_webapi_uri;
use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::xml::{TypingSite, XmlEvent, read};

/// The diagnostic code of an `acl.xml` resource that cannot be shown or
/// granted.
pub(crate) const INVALID_ACL_RESOURCE_DECLARATION_CODE: &str = "invalid_magento_acl_declaration";

/// The class constant a backend action names the resource it needs by.
pub(crate) const ADMIN_RESOURCE_CONSTANT: &str = "ADMIN_RESOURCE";

/// Whether `uri` names a module's `etc/acl.xml`.
pub(crate) fn is_acl_uri(uri: &str) -> bool {
    uri.ends_with("/etc/acl.xml")
}

/// Whether `uri` names a module's `etc/adminhtml/menu.xml`.
pub(crate) fn is_menu_uri(uri: &str) -> bool {
    uri.ends_with("/etc/adminhtml/menu.xml")
}

/// Whether `uri` names a module's `etc/adminhtml/system.xml`.
fn is_system_uri(uri: &str) -> bool {
    super::config_paths::is_system_uri(uri)
}

/// Whether the file at `uri` names ACL resources.
pub(crate) fn names_acl_resources(uri: &str) -> bool {
    is_acl_uri(uri) || is_menu_uri(uri) || is_system_uri(uri) || is_webapi_uri(uri)
}

/// Whether `id` is spelled like an ACL resource: a module name, `::`, and
/// a name of letters, digits, and `_`.
pub(crate) fn is_resource_id(id: &str) -> bool {
    id.split_once("::").is_some_and(|(module, name)| {
        super::module_names::is_module_name(module)
            && !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

/// The module part of a resource.
pub(crate) fn resource_module(id: &str) -> &str {
    id.split_once("::").map_or(id, |(module, _)| module)
}

/// Add the spans of the resource `id`, written at `start`, to `out`: its
/// module part's, which goes to the module, and the rest's.  The module is
/// not judged (see the module documentation).
pub(crate) fn push_resource_spans(
    id: &str,
    start: usize,
    is_write: bool,
    out: &mut Vec<SymbolSpan>,
) {
    push_module_name_spans(StringKeyKind::MagentoAclResource, id, start, is_write, out);
}

/// Add the spans of `id`, a `Vendor_Module::name` of `kind` written at
/// `start`, to `out`: its module part's, which goes to the module and is
/// not judged, and the rest's.
pub(crate) fn push_module_name_spans(
    kind: StringKeyKind,
    id: &str,
    start: usize,
    is_write: bool,
    out: &mut Vec<SymbolSpan>,
) {
    let module = resource_module(id);
    out.push(SymbolSpan {
        start: start as u32,
        end: (start + module.len()) as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::MagentoModule,
            key: module.to_string(),
            is_write: false,
            is_optional: true,
        },
    });
    out.push(SymbolSpan {
        start: (start + module.len() + "::".len()) as u32,
        end: (start + id.len()) as u32,
        kind: SymbolKind::StringKey {
            kind,
            key: id.to_string(),
            is_write,
            is_optional: false,
        },
    });
}

/// A `<resource>` an `acl.xml` writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resource {
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    /// Where the ID is written.
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// The index of the `<resource>` it is nested in.
    pub(crate) parent: Option<usize>,
}

/// Read the resources `content`, an `acl.xml`, writes, in source order.
pub(crate) fn read_acl(content: &str) -> Vec<Resource> {
    let mut resources: Vec<Resource> = Vec::new();
    // Each open element, and the resource it is when it is one.
    let mut open: Vec<Option<usize>> = Vec::new();
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let mut index = None;
                if element.name() == "resource"
                    && let Some(id) = element
                        .attribute(&["id"])
                        .and_then(|id| id.trimmed(content))
                    && is_resource_id(&id.value)
                {
                    index = Some(resources.len());
                    resources.push(Resource {
                        id: id.value.into_owned(),
                        title: element
                            .attribute(&["title"])
                            .and_then(|title| title.trimmed(content))
                            .map(|title| title.value.into_owned()),
                        start: id.start,
                        end: id.end,
                        parent: open.iter().rev().find_map(|resource| *resource),
                    });
                }
                if !element.is_empty {
                    open.push(index);
                }
            }
            XmlEvent::End(_) => {
                open.pop();
            }
            XmlEvent::Text(_) => {}
        }
    }
    resources
}

/// The byte range of the name of each `<resource>` in `content`, an
/// `acl.xml`, that has no `id`: Magento cannot grant such a resource.
fn resources_without_id(content: &str) -> Vec<(usize, usize)> {
    read(content)
        .filter_map(|event| match event {
            XmlEvent::Start(element) if element.name() == "resource" => {
                let has_id = element
                    .attribute(&["id"])
                    .and_then(|id| id.trimmed(content))
                    .is_some();
                (!has_id).then(|| element.name_range())
            }
            _ => None,
        })
        .collect()
}

/// The spans of the resources `content`, a file at `uri`, names: each ID an
/// `acl.xml` writes, the declaration when it gives a title, a `system.xml`
/// section's `<resource>`, a `menu.xml` item's `resource`, and a
/// `webapi.xml` route's `<resource ref>`.
pub(crate) fn acl_resource_spans(uri: &str, content: &str) -> Vec<SymbolSpan> {
    let mut spans = Vec::new();
    if is_acl_uri(uri) {
        for resource in read_acl(content) {
            push_resource_spans(
                &resource.id,
                resource.start,
                resource.title.is_some(),
                &mut spans,
            );
        }
        return spans;
    }
    let system = is_system_uri(uri);
    let menu = is_menu_uri(uri);
    let webapi = is_webapi_uri(uri);
    if !(system || menu || webapi) {
        return spans;
    }
    let mut in_resource = false;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                in_resource = false;
                let written = if menu {
                    element.attribute(&["resource"])
                } else if webapi && element.name() == "resource" {
                    element.attribute(&["ref"])
                } else {
                    in_resource = system && element.name() == "resource" && !element.is_empty;
                    None
                };
                if let Some(id) = written.and_then(|id| id.trimmed(content))
                    && is_resource_id(&id.value)
                {
                    push_resource_spans(&id.value, id.start, false, &mut spans);
                }
            }
            XmlEvent::Text(text) => {
                if in_resource
                    && let Some(id) = text.trimmed(content)
                    && is_resource_id(&id.value)
                    && content.get(id.start..id.end) == Some(&*id.value)
                {
                    push_resource_spans(&id.value, id.start, false, &mut spans);
                }
            }
            XmlEvent::End(_) => in_resource = false,
        }
    }
    spans
}

/// One `<resource>` of some module's `acl.xml`.
struct Written {
    id: String,
    title: Option<String>,
    /// The index of the declaration it is nested in.
    parent: Option<usize>,
    location: Location,
}

/// The resources every module's `acl.xml` writes.
#[derive(Default)]
pub(crate) struct AclResources {
    written: Vec<Written>,
    /// The index of each `<resource>` of each ID.
    by_id: HashMap<String, Vec<usize>>,
    /// The modules some `acl.xml` declares a resource of.
    modules: HashSet<String>,
}

impl AclResources {
    /// The title some `acl.xml` gives the resource `id`.
    fn title(&self, id: &str) -> Option<&str> {
        self.by_id
            .get(id)?
            .iter()
            .find_map(|&at| self.written[at].title.as_deref())
    }
}

/// What the modules' `acl.xml` files write, kept between requests.
#[derive(Default)]
pub(crate) struct AclState {
    resources: RwLock<Option<Arc<AclResources>>>,
    /// Held while the resources are read, so that they are read once.
    building: Mutex<()>,
}

impl AclState {
    /// Forget everything, for a change to an `acl.xml` or to the modules.
    pub(crate) fn clear(&self) {
        *self.resources.write() = None;
    }
}

impl Backend {
    /// What the `acl.xml` files of the workspace's Magento projects write.
    /// Empty outside a Magento project.
    fn magento_acl_resources(&self) -> Arc<AclResources> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.acl;
        if let Some(resources) = state.resources.read().as_ref() {
            return Arc::clone(resources);
        }
        let _building = state.building.lock();
        if let Some(resources) = state.resources.read().as_ref() {
            return Arc::clone(resources);
        }
        let resources = Arc::new(self.read_acl_resources());
        *state.resources.write() = Some(Arc::clone(&resources));
        resources
    }

    fn read_acl_resources(&self) -> AclResources {
        let components = self.magento_components();
        let mut acl = AclResources::default();
        for module in components.modules() {
            let path = module.dir.join("etc").join("acl.xml");
            let Some(uri) = crate::util::path_to_url(&path) else {
                continue;
            };
            let Some(content) = self.content_at_path(&path) else {
                continue;
            };
            let first = acl.written.len();
            for resource in read_acl(&content) {
                let at = acl.written.len();
                acl.by_id.entry(resource.id.clone()).or_default().push(at);
                acl.modules
                    .insert(resource_module(&resource.id).to_string());
                acl.written.push(Written {
                    location: Location {
                        uri: uri.clone(),
                        range: crate::text_position::byte_range_to_lsp_range(
                            &content,
                            resource.start,
                            resource.end,
                        ),
                    },
                    id: resource.id,
                    title: resource.title,
                    parent: resource.parent.map(|parent| first + parent),
                });
            }
        }
        acl
    }

    /// Report the resources of the `acl.xml` at `uri` that cannot work: one
    /// with no `id`, and one no `acl.xml` gives a title, which the role
    /// editor shows as a blank line.  A resource that only nests others under
    /// one another module titles has its title there.
    pub(crate) fn collect_acl_declaration_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let acl = self.magento_acl_resources();
        let mut report = |start: usize, end: usize, message: &str| {
            if let Some(range) = self.offset_range_to_lsp_range(uri, content, start, end) {
                out.push(crate::diagnostics::helpers::make_diagnostic(
                    range,
                    DiagnosticSeverity::Warning,
                    INVALID_ACL_RESOURCE_DECLARATION_CODE,
                    message.to_string(),
                ));
            }
        };
        for (start, end) in resources_without_id(content) {
            report(
                start,
                end,
                "An ACL resource without an id cannot be granted",
            );
        }
        let resources = read_acl(content);
        for (at, resource) in resources.iter().enumerate() {
            // A resource that only holds others is how a module attaches its
            // own under one another module declares, which may not be
            // among the modules the project has.
            let nests = resources.iter().any(|other| other.parent == Some(at));
            let titled = resource.title.is_some() || acl.title(&resource.id).is_some();
            if !titled && !nests {
                report(
                    resource.start,
                    resource.end,
                    "No acl.xml gives this ACL resource a title, so the role editor shows it as a blank line",
                );
            }
        }
    }

    /// Forget what a changed `acl.xml` or `module.xml` wrote, so that the
    /// resources are read again on next use.
    pub(crate) fn note_magento_acl_change(&self, uri: &str) {
        if is_acl_uri(uri) || uri.ends_with("/module.xml") {
            self.magento.acl.clear();
        }
    }

    /// Every resource some `acl.xml` writes, sorted.
    pub(crate) fn magento_acl_resource_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.magento_acl_resources().by_id.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    /// Whether some `acl.xml` writes the resource `id`.  `None` when that
    /// is not known to be a mistake: no `acl.xml` declares a resource of its
    /// module.
    pub(crate) fn magento_acl_resource_exists(&self, id: &str) -> Option<bool> {
        if !is_resource_id(id) {
            return None;
        }
        let acl = self.magento_acl_resources();
        if acl.by_id.contains_key(id) {
            return Some(true);
        }
        acl.modules.contains(resource_module(id)).then_some(false)
    }

    /// Where the resource `id` is declared: each `<resource>` that gives it
    /// a title, or each one that writes it when none does.
    pub(crate) fn magento_acl_resource_locations(&self, id: &str) -> Vec<Location> {
        let acl = self.magento_acl_resources();
        let Some(written) = acl.by_id.get(id) else {
            return Vec::new();
        };
        let titled: Vec<Location> = written
            .iter()
            .map(|&at| &acl.written[at])
            .filter(|resource| resource.title.is_some())
            .map(|resource| resource.location.clone())
            .collect();
        if !titled.is_empty() {
            return titled;
        }
        written
            .iter()
            .map(|&at| acl.written[at].location.clone())
            .collect()
    }

    /// The `acl.xml` files that write the resource `id`, those in `vendor/`
    /// included.
    pub(crate) fn magento_acl_resource_uris(&self, id: &str) -> Vec<String> {
        let acl = self.magento_acl_resources();
        let mut uris: Vec<String> = acl
            .by_id
            .get(id)
            .into_iter()
            .flatten()
            .map(|&at| acl.written[at].location.uri.to_string())
            .collect();
        uris.dedup();
        uris
    }

    /// The places in the workspace that name the resource `id`, and its
    /// declarations when `include_declaration` holds, which for a module in
    /// `vendor/` are in a file no workspace walk reads.
    pub(crate) fn magento_acl_resource_references(
        &self,
        id: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let kind = StringKeyKind::MagentoAclResource;
        let reference_key = crate::reference_index::string_key_reference_key(kind, id);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        let mut locations = crate::virtual_members::laravel::find_string_key_usages(
            &kind,
            id,
            self,
            &snapshot,
            include_declaration,
        );
        if include_declaration {
            for location in self.magento_acl_resource_locations(id) {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The hover text of the resource `id`: its title, after those of the
    /// resources it is nested in.
    pub(crate) fn magento_acl_resource_detail(&self, id: &str) -> String {
        let acl = self.magento_acl_resources();
        let Some(written) = acl.by_id.get(id) else {
            return "No `acl.xml` declares it".to_string();
        };
        let declared = written
            .iter()
            .copied()
            .find(|&at| acl.written[at].title.is_some())
            .unwrap_or(written[0]);
        let mut titles = Vec::new();
        let mut at = Some(declared);
        while let Some(index) = at {
            let resource = &acl.written[index];
            titles.push(acl.title(&resource.id).unwrap_or(&resource.id));
            at = resource.parent;
        }
        titles.reverse();
        format!("Title: {}", titles.join(" › "))
    }

    /// Complete a resource in a Magento file that names one: an `acl.xml`'s
    /// `<resource id>`, a `menu.xml` item's `resource`, a `webapi.xml`
    /// route's `<resource ref>`, and a `system.xml` section's `<resource>`.
    pub(crate) fn magento_acl_xml_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() || !names_acl_resources(uri) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = match crate::xml::typing_site(content, cursor)? {
            TypingSite::Attribute {
                element,
                attribute,
                start,
            } => {
                let names = (is_acl_uri(uri) && element == "resource" && attribute == "id")
                    || (is_menu_uri(uri) && attribute == "resource")
                    || (is_webapi_uri(uri) && element == "resource" && attribute == "ref");
                names.then_some(start)?
            }
            TypingSite::Text { element, start, .. } => {
                (is_system_uri(uri) && element == "resource").then_some(start)?
            }
        };
        self.symfony_names_response(
            StringKeyKind::MagentoAclResource,
            self.magento_acl_resource_names(),
            content,
            start,
            cursor,
            position,
        )
    }
}

#[cfg(test)]
#[path = "acl_tests.rs"]
mod tests;
