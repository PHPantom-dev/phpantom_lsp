//! Diagnostics on the classes and methods Magento's XML files name (see
//! [`super::xml_names`]): the ones that are not there, and the ones Magento
//! cannot call.

use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity};

use super::xml_names::{MethodSite, XmlKind, read_xml_names, xml_kind};
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::types::Visibility;

impl Backend {
    /// Report each class a Magento file names that is not there; see the
    /// [`super::xml_names`].
    pub(crate) fn collect_magento_xml_name_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let Some(kind) = xml_kind(uri) else {
            return;
        };
        let names = read_xml_names(kind, content);
        if names.classes.is_empty() && names.methods.is_empty() {
            return;
        }
        self.collect_magento_xml_method_diagnostics(kind, uri, content, &names.methods, out);
        self.collect_magento_xml_method_diagnostics(
            XmlKind::Other,
            uri,
            content,
            &names.helpers,
            out,
        );
        if kind == XmlKind::Webapi {
            self.collect_magento_webapi_route_diagnostics(uri, content, &names.methods, out);
        }
        let components = self.magento_components();
        for class in &names.classes {
            let mut parts = class.name.split('\\');
            let (Some(vendor), Some(module), Some(_)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if components.module(&format!("{vendor}_{module}")).is_none()
                || self.find_or_load_class(&class.name).is_some()
                || self.is_magento_virtual_type(&class.name)
                // A file whose format is not read may name a namespace.
                || (kind == XmlKind::Other && self.is_likely_namespace_not_class(&class.name))
            {
                continue;
            }
            let Some(range) = self.offset_range_to_lsp_range(uri, content, class.start, class.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                crate::diagnostics::unknown_classes::UNKNOWN_CLASS_CODE,
                format!("Class {} not found", class.name),
            ));
        }
    }

    /// Report each method named beside its class that Magento cannot call:
    /// one the class, or the virtual type's class, does not have, or has
    /// but not public.  A class that does not load is left alone; its name
    /// is judged on its own.  Cron jobs and queue handlers are called as
    /// callables, so a class with `__call` takes any name there, while a
    /// web API route's method is read by reflection and must be declared.
    /// A layout's action is called the same way, on a block whose `__call`
    /// answers the data accessors (see [`super::data_object`]), and is
    /// reported only when no class the block may be has it.  A layout's
    /// helper methods come as [`XmlKind::Other`], since `method_exists()`
    /// must find them.
    fn collect_magento_xml_method_diagnostics(
        &self,
        kind: XmlKind,
        uri: &str,
        content: &str,
        methods: &[MethodSite],
        out: &mut Vec<Diagnostic>,
    ) {
        if methods.is_empty() {
            return;
        }
        'methods: for method in methods {
            let mut message = None;
            for class in self.magento_subject_classes(&method.class) {
                let Some(class) = self.find_or_load_class(&class) else {
                    continue 'methods;
                };
                let Some(problem) = self.magento_xml_method_problem(kind, &class, &method.name)
                else {
                    continue 'methods;
                };
                message.get_or_insert(problem);
            }
            let Some(message) = message else {
                continue;
            };
            let Some(range) =
                self.offset_range_to_lsp_range(uri, content, method.start, method.end)
            else {
                continue;
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                crate::diagnostics::unknown_members::UNKNOWN_MEMBER_CODE,
                message,
            ));
        }
    }

    /// Why Magento cannot call `method` on `class` from a file of `kind`
    /// (see [`Self::collect_magento_xml_method_diagnostics`]), or `None`
    /// when it can.
    fn magento_xml_method_problem(
        &self,
        kind: XmlKind,
        class: &crate::types::ClassInfo,
        method: &str,
    ) -> Option<String> {
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let merged = crate::virtual_members::resolve_class_fully_cached(
            class,
            &class_loader,
            &self.resolved_class_cache,
        );
        let found = merged
            .methods
            .iter()
            .find(|candidate| candidate.name.eq_ignore_ascii_case(method));
        if kind == XmlKind::Layout
            && found.is_none_or(|found| found.visibility != Visibility::Public)
            && merged
                .methods
                .iter()
                .any(|candidate| candidate.name.eq_ignore_ascii_case("__call"))
            && !crate::magento::data_object::rejects_magic_call(class, method, &class_loader)
        {
            return None;
        }
        match found {
            Some(found) if found.visibility == Visibility::Public => None,
            Some(found) => Some(format!(
                "Method {}::{}() is {}, so Magento cannot call it",
                class.fqn(),
                found.name,
                match found.visibility {
                    Visibility::Private => "private",
                    _ => "protected",
                }
            )),
            None if matches!(
                kind,
                XmlKind::Crontab | XmlKind::Communication | XmlKind::Queue
            ) && merged
                .methods
                .iter()
                .any(|candidate| candidate.name.eq_ignore_ascii_case("__call")) =>
            {
                None
            }
            None => Some(format!("Method {}::{}() not found", class.fqn(), method)),
        }
    }

    /// Report each web API route whose service method, or a data interface
    /// it takes or returns, Magento cannot describe; see
    /// [`super::webapi_docblocks`].
    fn collect_magento_webapi_route_diagnostics(
        &self,
        uri: &str,
        content: &str,
        methods: &[MethodSite],
        out: &mut Vec<Diagnostic>,
    ) {
        let mut nodes = std::collections::HashMap::new();
        for method in methods {
            let problems = self.webapi_route_problems(&method.class, &method.name, &mut nodes);
            let Some(first) = problems.first() else {
                continue;
            };
            let Some(range) =
                self.offset_range_to_lsp_range(uri, content, method.start, method.end)
            else {
                continue;
            };
            let message = match problems.len() {
                1 => format!("Magento cannot serve this route: {first}"),
                2 => format!("Magento cannot serve this route: {first} (and 1 more method)"),
                more => format!(
                    "Magento cannot serve this route: {first} (and {} more methods)",
                    more - 1
                ),
            };
            out.push(crate::diagnostics::helpers::make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                super::webapi_docblocks::WEBAPI_DOCBLOCK_CODE,
                message,
            ));
        }
    }
}
