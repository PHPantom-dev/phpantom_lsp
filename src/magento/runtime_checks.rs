//! Configuration mistakes Magento accepts and then misbehaves on.
//!
//! ```xml
//! <!-- view/frontend/layout/default.xml -->
//! <block class="Acme\Shop\Block\MiniCart" name="acme.minicart" cacheable="false"/>
//! ```
//!
//! Each is valid XML that Magento's schemas allow:
//!
//! - A `<block>` with `cacheable="false"` makes every page that loads it
//!   uncacheable (`Layout::isCacheable()`), and a `default.xml` layout is
//!   loaded on every page, so the full page cache is off for the whole
//!   store.  The admin has no full page cache, so its layouts are left
//!   alone.
//! - A GraphQL schema's `@resolver` class must implement one of the resolver
//!   interfaces Magento's resolver factory accepts, or the query throws.
//!   An interface is judged by its preference, which is not read here, and
//!   a class whose ancestors do not all load is not judged.
//! - The module loader names a module by its `module.xml`, while its folder
//!   is found by the name its `registration.php` registers, so a module that
//!   declares itself by another name is "not correctly registered" as soon
//!   as anything asks for its folder.  A module of the project's own is also
//!   named by its folder (`app/code/Acme/Shop` is `Acme_Shop`), so either
//!   file that names it otherwise is reported.
//! - A configuration file under `etc/<folder>/` where the folder names no
//!   area is never read.

use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity};

use super::Area;
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::types::ClassLikeKind;
use crate::xml::{XmlEvent, read};

/// The diagnostic code of a non-cacheable block in a `default.xml` layout.
pub(crate) const UNCACHEABLE_DEFAULT_LAYOUT_CODE: &str = "magento_uncacheable_default_layout";

/// The diagnostic code of a GraphQL resolver Magento cannot use.
pub(crate) const INVALID_RESOLVER_CODE: &str = "invalid_magento_resolver";

/// The diagnostic code of a `module.xml` that names its module differently
/// from its `registration.php`.
pub(crate) const INVALID_MODULE_NAME_CODE: &str = "invalid_magento_module_name";

/// The diagnostic code of a module named otherwise than by its folder.
pub(crate) const INVALID_MODULE_FOLDER_CODE: &str = "invalid_magento_module_folder";

/// The diagnostic code of a configuration file in a folder that is no area.
pub(crate) const INVALID_AREA_FOLDER_CODE: &str = "invalid_magento_area_folder";

/// The configuration files Magento reads per area.
const AREA_CONFIG_FILES: [&str; 14] = [
    "di.xml",
    "events.xml",
    "routes.xml",
    "webapi.xml",
    "crontab.xml",
    "menu.xml",
    "system.xml",
    "acl.xml",
    "sections.xml",
    "page_types.xml",
    "widget.xml",
    "email_templates.xml",
    "extension_attributes.xml",
    "csp_whitelist.xml",
];

/// The folder `uri` names, when it is a per-area configuration file in
/// `etc/<folder>/` whose folder is no area `etc` has.
fn unknown_area_folder(uri: &str) -> Option<&str> {
    let mut parts = uri.rsplit('/');
    let file = parts.next()?;
    let folder = parts.next()?;
    if parts.next()? != "etc" || !AREA_CONFIG_FILES.contains(&file) {
        return None;
    }
    match super::Area::from_folder(folder) {
        Some(area) if area != super::Area::Base => None,
        _ => Some(folder),
    }
}

/// Whether `uri` may be a configuration file in a folder that is no area.
pub(crate) fn is_unknown_area_config_uri(uri: &str) -> bool {
    unknown_area_folder(uri).is_some()
}

/// The interfaces `Magento\Framework\GraphQl\Query\Resolver\Factory` accepts
/// a resolver as.
const RESOLVER_INTERFACES: [&str; 3] = [
    "Magento\\Framework\\GraphQl\\Query\\ResolverInterface",
    "Magento\\Framework\\GraphQl\\Query\\Resolver\\BatchResolverInterface",
    "Magento\\Framework\\GraphQl\\Query\\Resolver\\BatchServiceContractResolverInterface",
];

/// Whether `uri` names a `default.xml` layout, the handle every page loads.
fn is_default_layout_uri(uri: &str) -> bool {
    uri.ends_with("/layout/default.xml")
}

/// The byte range of each `cacheable="false"` value of a `<block>` in
/// `content`, a layout.  `Layout::isCacheable()` matches the attribute
/// exactly, so only `false` as written counts.
pub(crate) fn uncacheable_blocks(content: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for event in read(content) {
        if let XmlEvent::Start(element) = event
            && element.name() == "block"
            && let Some(value) = element.attribute(&["cacheable"])
            && value.value == "false"
            && let Some(value) = value.trimmed(content)
        {
            out.push((value.start, value.end));
        }
    }
    out
}

fn folder_diagnostic(
    range: tower_lsp_server::gen_lsp_types::Range,
    folder: &str,
    name: &str,
) -> Diagnostic {
    crate::diagnostics::helpers::make_diagnostic(
        range,
        DiagnosticSeverity::Warning,
        INVALID_MODULE_FOLDER_CODE,
        format!("The folder of this module names it '{folder}', not '{name}'"),
    )
}

/// The name `content`, a `module.xml`, declares its module by, and its byte
/// range: the first `<module>`'s, before any its `<sequence>` holds.
pub(crate) fn declared_module_name(content: &str) -> Option<(String, usize, usize)> {
    for event in read(content) {
        if let XmlEvent::Start(element) = event
            && element.name() == "module"
        {
            let found = element.attribute(&["name"])?.trimmed(content)?;
            return Some((found.value.into_owned(), found.start, found.end));
        }
    }
    None
}

impl Backend {
    /// Report the configuration mistakes of the Magento file at `uri`; see
    /// the module documentation.
    pub(crate) fn collect_magento_runtime_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        if is_default_layout_uri(uri) {
            self.collect_uncacheable_default_layout(uri, content, out);
        } else if super::module_names::is_module_xml_uri(uri) {
            self.collect_module_name_mismatch(uri, content, out);
        } else if super::acl::is_acl_uri(uri) {
            self.collect_acl_declaration_diagnostics(uri, content, out);
        } else if super::xml_names::xml_kind(uri) == Some(super::xml_names::XmlKind::GraphQl) {
            self.collect_invalid_resolvers(uri, content, out);
        }
        if unknown_area_folder(uri).is_some() {
            self.collect_unknown_area_folder(uri, content, out);
        }
    }

    /// Report a `registration.php` that registers its module by another
    /// name than its folder gives it.
    pub(crate) fn collect_magento_registration_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !uri.ends_with("/registration.php") || !self.is_magento_project() {
            return;
        }
        let Some(path) = crate::util::uri_to_path(uri) else {
            return;
        };
        let components = self.magento_components();
        let Some(module) = components.module_at(&path).filter(|module| {
            crate::util::canonical_path_for_comparison(&path) == module.dir.join("registration.php")
        }) else {
            return;
        };
        let Some(folder) = module.folder_name() else {
            return;
        };
        for (name, start, end) in super::registered_module_names(content) {
            if name == folder {
                continue;
            }
            let Some(range) = self.offset_range_to_lsp_range(uri, content, start, end) else {
                continue;
            };
            out.push(folder_diagnostic(range, &folder, name));
        }
    }

    fn collect_unknown_area_folder(&self, uri: &str, content: &str, out: &mut Vec<Diagnostic>) {
        let (Some(folder), Some(path)) = (unknown_area_folder(uri), crate::util::uri_to_path(uri))
        else {
            return;
        };
        let components = self.magento_components();
        let Some(module) = components.module_at(&path) else {
            return;
        };
        let canonical = crate::util::canonical_path_for_comparison(&path);
        let Ok(relative) = canonical.strip_prefix(&module.dir) else {
            return;
        };
        if relative.components().count() != 3 {
            return;
        }
        let Some((start, end)) = read(content).find_map(|event| match event {
            XmlEvent::Start(element) => Some(element.name_range()),
            _ => None,
        }) else {
            return;
        };
        let Some(range) = self.offset_range_to_lsp_range(uri, content, start, end) else {
            return;
        };
        out.push(crate::diagnostics::helpers::make_diagnostic(
            range,
            DiagnosticSeverity::Warning,
            INVALID_AREA_FOLDER_CODE,
            format!(
                "'{folder}' is not an area, so Magento never reads this file; the areas are adminhtml, frontend, crontab, webapi_rest, webapi_soap, and graphql"
            ),
        ));
    }

    fn collect_uncacheable_default_layout(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let area =
            crate::util::uri_to_path(uri).and_then(|path| self.magento_components().area_of(&path));
        if area == Some(Area::Adminhtml) {
            return;
        }
        for (start, end) in uncacheable_blocks(content) {
            let Some(range) = self.offset_range_to_lsp_range(uri, content, start, end) else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                UNCACHEABLE_DEFAULT_LAYOUT_CODE,
                "A non-cacheable block in default.xml turns the full page cache off for every page"
                    .to_string(),
            ));
        }
    }

    fn collect_module_name_mismatch(&self, uri: &str, content: &str, out: &mut Vec<Diagnostic>) {
        let Some(path) = crate::util::uri_to_path(uri) else {
            return;
        };
        let components = self.magento_components();
        // Only the `module.xml` of the module's own folder is read.
        let Some(module) = components.module_at(&path).filter(|module| {
            crate::util::canonical_path_for_comparison(&path)
                == module.dir.join("etc").join("module.xml")
        }) else {
            return;
        };
        let Some((name, start, end)) = declared_module_name(content) else {
            return;
        };
        let Some(range) = self.offset_range_to_lsp_range(uri, content, start, end) else {
            return;
        };
        if let Some(folder) = module.folder_name()
            && name != folder
        {
            out.push(folder_diagnostic(range, &folder, &name));
        }
        if name == module.name {
            return;
        }
        out.push(crate::diagnostics::helpers::make_diagnostic(
            range,
            DiagnosticSeverity::Warning,
            INVALID_MODULE_NAME_CODE,
            format!(
                "The module is registered as '{}' in registration.php, so Magento cannot find the folder of '{name}'",
                module.name
            ),
        ));
    }

    fn collect_invalid_resolvers(&self, uri: &str, content: &str, out: &mut Vec<Diagnostic>) {
        let loader = self.resolved_class_loader_with(&[]);
        for site in super::xml_names::graphql_resolver_classes(content) {
            let class_name = self.magento_named_class(&site.name);
            let Some(class) = loader(Fqn::new(&class_name)) else {
                continue;
            };
            if class.kind == ClassLikeKind::Interface
                || RESOLVER_INTERFACES
                    .iter()
                    .any(|interface| crate::class_lookup::is_subtype_of(&class, interface, &loader))
                || crate::diagnostics::member_lookup::has_unloadable_ancestor(&class, &loader)
            {
                continue;
            }
            let Some(range) = self.offset_range_to_lsp_range(uri, content, site.start, site.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                INVALID_RESOLVER_CODE,
                format!(
                    "{} cannot function as a GraphQL resolver: it implements no resolver interface",
                    class.fqn()
                ),
            ));
        }
    }
}

#[cfg(test)]
#[path = "runtime_checks_tests.rs"]
mod tests;
