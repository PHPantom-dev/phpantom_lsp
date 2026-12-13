//! "Add web API route" for Magento, and "Make public" for a method a
//! Magento XML file names that Magento cannot call.
//!
//! On a method of a service interface in one of the project's own modules,
//! write a `<route>` for it in the module's `etc/webapi.xml`, created when
//! the module has none.  A code action cannot ask for the route's URL, HTTP
//! method, or ACL resource, so they are made up for the user to edit: the
//! URL from the module's, the interface's, and the method's names
//! (`/V1/acme-shop/cart/:cartId` for `CartRepositoryInterface::get($cartId)`
//! in `Acme_Shop`), `GET` for a getter and `POST` otherwise, and the first
//! ACL resource the module declares.  The docblock Magento needs to
//! describe the method is written with it when the method has none (see
//! [`crate::magento::webapi_docblocks`]).
//!
//! A method a web API route, a cron job, or a queue handler names that is
//! not public is reported where the XML names it; the quick fix makes it
//! public in the class declaring it, when that is one of the project's own.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::hover::MemberKindForOrigin;
use crate::magento::Module;
use crate::magento::code_actions::create_hook::{indent_unit, root_insertion_in, xml_escape};
use crate::magento::code_actions::give_di_argument::position_after;
use crate::magento::code_actions::webapi_docblock::webapi_docblock_edit;
use crate::magento::xml_names::{read_xml_names, xml_kind};
use crate::symbol_map::SymbolKind;
use crate::types::{ClassInfo, ClassLikeKind, MethodInfo, Visibility};

const WEBAPI_SCHEMA: &str = "urn:magento:module:Magento_Webapi:etc/webapi.xsd";

/// The resource a route falls back to when its module declares none: the
/// root of the admin's, which every Magento has.
const FALLBACK_RESOURCE: &str = "Magento_Backend::admin";

impl Backend {
    /// Offer to add a web API route for the method of a service interface
    /// declared at the cursor.
    pub(crate) fn collect_add_magento_webapi_route_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() || !uri.ends_with(".php") {
            return;
        }
        let Some((class, method)) = self.interface_method_at(uri, content, params) else {
            return;
        };
        let Some(module) = self.project_module_at(uri) else {
            return;
        };
        let Some(action) = self.webapi_route_action(uri, content, &module, &class, &method) else {
            return;
        };
        out.push(action);
    }

    /// The public method of an interface declared at the cursor.
    fn interface_method_at(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
    ) -> Option<(Arc<ClassInfo>, Arc<MethodInfo>)> {
        let offset = crate::text_position::position_to_offset(content, params.range.start);
        let span = self.lookup_symbol_map(uri, offset)?;
        if !matches!(
            span.kind,
            SymbolKind::MemberDeclaration {
                is_method: true,
                is_static: false,
                ..
            }
        ) {
            return None;
        }
        let file = self.file_context(uri);
        let class = file
            .classes
            .iter()
            .find(|class| class.start_offset <= span.start && span.start <= class.end_offset)?;
        if class.kind != ClassLikeKind::Interface {
            return None;
        }
        let method = class.methods.iter().find(|method| {
            method.name_offset == span.start
                && !method.is_virtual
                && method.visibility == Visibility::Public
        })?;
        Some((Arc::clone(class), Arc::clone(method)))
    }

    /// The action adding a route for `method` of `class` to `module`'s
    /// `webapi.xml`, with the docblock the method needs.
    fn webapi_route_action(
        &self,
        uri: &str,
        content: &str,
        module: &Module,
        class: &ClassInfo,
        method: &MethodInfo,
    ) -> Option<CodeActionResponse> {
        let class_fqn = class.fqn().to_string();
        let parameters: Vec<&str> = method
            .parameters
            .iter()
            .map(|parameter| parameter.name.trim_start_matches('$'))
            .collect();
        let url = route_url(
            &module.name,
            crate::util::short_name(&class_fqn),
            &method.name,
            &parameters,
        );
        let http_method = if is_getter(&method.name) {
            "GET"
        } else {
            "POST"
        };
        let resource = self
            .xml_at_path(&module.dir.join("etc").join("acl.xml"))
            .and_then(|acl| {
                let prefix = format!("{}::", module.name);
                crate::magento::acl::read_acl(&acl)
                    .into_iter()
                    .find(|resource| resource.id.starts_with(&prefix))
                    .map(|resource| resource.id)
            })
            .unwrap_or_else(|| FALLBACK_RESOURCE.to_string());

        let xml_path = module.dir.join("etc").join("webapi.xml");
        let xml_uri = crate::util::path_to_url(&xml_path)?;
        let existing = self.xml_at_path(&xml_path);
        let unit = existing.as_deref().map_or("    ", indent_unit);
        let block = format!(
            "{unit}<route url=\"{}\" method=\"{http_method}\">\n\
             {unit}{unit}<service class=\"{}\" method=\"{}\"/>\n\
             {unit}{unit}<resources>\n\
             {unit}{unit}{unit}<resource ref=\"{}\"/>\n\
             {unit}{unit}</resources>\n\
             {unit}</route>\n",
            xml_escape(&url),
            xml_escape(&class_fqn),
            xml_escape(&method.name),
            xml_escape(&resource),
        );
        let url_in_block = block.find("url=\"")? + "url=\"".len();

        let mut ops = Vec::new();
        let mut edits: Vec<(Uri, Vec<TextEdit>)> = Vec::new();
        let open_at = match existing {
            Some(xml) => {
                let edit = root_insertion_in(&xml, "routes", block)?;
                let at = edit.new_text.find("url=\"")? + "url=\"".len();
                let position = position_after(edit.range.start, &edit.new_text[..at]);
                edits.push((xml_uri.clone(), vec![edit]));
                position
            }
            None => {
                if !self.caps().file_create {
                    return None;
                }
                let head = format!(
                    "<?xml version=\"1.0\"?>\n<routes xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"{WEBAPI_SCHEMA}\">\n"
                );
                let position = position_after(
                    position_after(Position::new(0, 0), &head),
                    &block[..url_in_block],
                );
                ops.push(DocumentChange::CreateFile(CreateFile {
                    uri: xml_uri.clone(),
                    options: Some(CreateFileOptions {
                        overwrite: Some(false),
                        ignore_if_exists: Some(true),
                    }),
                    annotation_id: None,
                }));
                edits.push((
                    xml_uri.clone(),
                    vec![TextEdit {
                        range: Range::default(),
                        new_text: format!("{head}{block}</routes>\n"),
                    }],
                ));
                position
            }
        };

        if let Some((_, edit)) = webapi_docblock_edit(content, class, method)
            && let Ok(doc_uri) = uri.parse::<Uri>()
        {
            edits.push((doc_uri, vec![edit]));
        }

        Some(CodeActionResponse::CodeAction(CodeAction {
            title: format!(
                "Add web API route for {}::{}()",
                crate::util::short_name(&class_fqn),
                method.name
            ),
            kind: Some(CodeActionKind::Refactor),
            diagnostics: None,
            edit: Some(crate::code_actions::document_changes_edit(ops, edits)),
            command: Some(self.build_code_lens_command(
                "Open the new route".to_string(),
                xml_uri,
                open_at,
            )),
            is_preferred: None,
            disabled: None,
            data: None,
            tags: None,
        }))
    }

    /// Offer to make public the method named at the cursor in a Magento XML
    /// file, when Magento has to call it from outside its class.
    pub(crate) fn collect_make_magento_xml_method_public_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let Some(kind) = xml_kind(uri) else {
            return;
        };
        let start = crate::text_position::position_to_byte_offset(content, params.range.start);
        let end = crate::text_position::position_to_byte_offset(content, params.range.end);
        let names = read_xml_names(kind, content);
        let Some(site) = names
            .methods
            .iter()
            .chain(&names.helpers)
            .find(|site| site.start <= end && start <= site.end)
        else {
            return;
        };
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let mut offered: Vec<String> = Vec::new();
        for subject in self.magento_subject_classes(&site.class) {
            let Some(class) = self.find_or_load_class(&subject) else {
                continue;
            };
            let merged = crate::virtual_members::resolve_class_fully_cached(
                &class,
                &class_loader,
                &self.resolved_class_cache,
            );
            let Some(found) = merged
                .methods
                .iter()
                .find(|candidate| candidate.name.eq_ignore_ascii_case(&site.name))
            else {
                continue;
            };
            if found.visibility == Visibility::Public || found.is_virtual {
                continue;
            }
            let declaring = crate::hover::find_declaring_class(
                &class,
                &found.name,
                &MemberKindForOrigin::Method,
                &class_loader,
            );
            let declaring_fqn = declaring.fqn().to_string();
            if offered.contains(&declaring_fqn) {
                continue;
            }
            let Some(action) = self.make_public_action(&declaring, found, params) else {
                continue;
            };
            offered.push(declaring_fqn);
            out.push(action);
        }
    }

    /// The quick fix making `method`, declared in `declaring`, public, when
    /// the file declaring it is one of the project's own.
    fn make_public_action(
        &self,
        declaring: &ClassInfo,
        method: &MethodInfo,
        params: &CodeActionParams,
    ) -> Option<CodeActionResponse> {
        let class_uri = self.class_declaration_uri(&declaring.fqn())?;
        let path = crate::util::uri_to_path(&class_uri)?;
        if self.package_info_for_path(&path).0 != crate::ClassCompletionOrigin::Project {
            return None;
        }
        let source = self.get_file_content_arc(&class_uri)?;
        let (start, end) = visibility_keyword_before(&source, method.name_offset as usize)?;
        let diagnostics: Vec<Diagnostic> = params
            .context
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                crate::text_position::ranges_overlap(&diagnostic.range, &params.range)
                    && crate::util::message_text(&diagnostic.message)
                        .ends_with("so Magento cannot call it")
            })
            .cloned()
            .collect();
        let range = crate::text_position::byte_range_to_lsp_range(&source, start, end);
        Some(CodeActionResponse::CodeAction(CodeAction {
            title: format!(
                "Make {}::{}() public",
                crate::util::short_name(&declaring.fqn()),
                method.name
            ),
            kind: Some(CodeActionKind::QuickFix),
            diagnostics: (!diagnostics.is_empty()).then_some(diagnostics),
            edit: Some(crate::code_actions::single_edit(
                class_uri.parse().ok()?,
                range,
                "public".to_string(),
            )),
            command: None,
            is_preferred: Some(true),
            disabled: None,
            data: None,
            tags: None,
        }))
    }
}

/// The URL of a route serving the method `name` of the interface
/// `interface` in `module`, which takes `parameters`: the module, the
/// interface without its `Interface`, `Repository`, or `Management` suffix,
/// the method unless it is one the HTTP method stands for, and each ID among
/// the parameters.
fn route_url(module: &str, interface: &str, name: &str, parameters: &[&str]) -> String {
    let mut service = interface
        .strip_suffix("Interface")
        .filter(|rest| !rest.is_empty())
        .unwrap_or(interface);
    for suffix in ["Repository", "Management"] {
        if let Some(rest) = service.strip_suffix(suffix).filter(|rest| !rest.is_empty()) {
            service = rest;
            break;
        }
    }
    let mut url = format!("/V1/{}/{}", url_segment(module), url_segment(service));
    let crud = ["get", "getById", "save", "delete", "deleteById"];
    if !crud.iter().any(|verb| verb.eq_ignore_ascii_case(name)) {
        url.push('/');
        url.push_str(&url_segment(name));
    }
    for &parameter in parameters {
        if parameter == "id" || parameter.ends_with("Id") {
            url.push_str("/:");
            url.push_str(parameter);
        }
    }
    url
}

/// `name` as a URL segment: lower case, with a `-` between words, so that
/// `Acme_Shop` is `acme-shop` and `CartItem` is `cart-item`.
fn url_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let mut previous_lower = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            if previous_lower {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
            previous_lower = false;
        } else if c.is_ascii_alphanumeric() {
            out.push(c);
            previous_lower = true;
        } else {
            if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
            previous_lower = false;
        }
    }
    out
}

/// Whether `name` is a getter's: `get`, or `get`, `is`, or `has` before a
/// capital.
fn is_getter(name: &str) -> bool {
    name == "get"
        || ["get", "is", "has"].iter().any(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))
        })
}

/// The byte range of the `private` or `protected` among the modifiers of
/// the method whose name starts at `name_offset` in `source`.
fn visibility_keyword_before(source: &str, name_offset: usize) -> Option<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut end = name_offset.min(bytes.len());
    loop {
        while end > 0 && (bytes[end - 1].is_ascii_whitespace() || bytes[end - 1] == b'&') {
            end -= 1;
        }
        let mut start = end;
        while start > 0 && (bytes[start - 1].is_ascii_alphabetic() || bytes[start - 1] == b'_') {
            start -= 1;
        }
        match source[start..end].to_ascii_lowercase().as_str() {
            "private" | "protected" => return Some((start, end)),
            "function" | "static" | "final" | "abstract" => end = start,
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_comes_from_the_module_the_interface_and_the_method() {
        assert_eq!(
            route_url("Acme_Shop", "CartRepositoryInterface", "get", &["cartId"]),
            "/V1/acme-shop/cart/:cartId"
        );
        assert_eq!(
            route_url(
                "Acme_Shop",
                "GuestCartManagementInterface",
                "assignCustomer",
                &["cartId", "customerId", "storeId"]
            ),
            "/V1/acme-shop/guest-cart/assign-customer/:cartId/:customerId/:storeId"
        );
        assert_eq!(
            route_url("Acme_Shop", "Interface", "save", &["cart"]),
            "/V1/acme-shop/interface"
        );
    }

    #[test]
    fn getters_are_read_with_get() {
        assert!(is_getter("get"));
        assert!(is_getter("getList"));
        assert!(is_getter("isActive"));
        assert!(is_getter("hasItems"));
        assert!(!is_getter("getaway"));
        assert!(!is_getter("save"));
    }

    #[test]
    fn the_visibility_is_found_among_the_modifiers() {
        let source = "<?php class A { final protected static function &load() {} }";
        let (start, end) = visibility_keyword_before(source, source.find("load").unwrap()).unwrap();
        assert_eq!(&source[start..end], "protected");
        let source = "<?php class A { function load() {} }";
        assert_eq!(
            visibility_keyword_before(source, source.find("load").unwrap()),
            None
        );
    }
}
