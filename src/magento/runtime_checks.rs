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
//!   as anything asks for its folder.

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
        } else if super::xml_names::xml_kind(uri) == Some(super::xml_names::XmlKind::GraphQl) {
            self.collect_invalid_resolvers(uri, content, out);
        }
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
        if name == module.name {
            return;
        }
        let Some(range) = self.offset_range_to_lsp_range(uri, content, start, end) else {
            return;
        };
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
