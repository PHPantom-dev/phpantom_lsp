//! Module names: the `Vendor_Module` a module registers itself as.
//!
//! ```php
//! ComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);
//! $this->moduleManager->isEnabled('Magento_Checkout');
//! $this->moduleDir->getDir('Acme_Shop', Dir::MODULE_VIEW_DIR);
//! $this->setTemplate('Magento_Checkout::cart.phtml');
//! return ['modules' => ['Acme_Shop' => 1]]; // app/etc/config.php
//! ```
//!
//! ```xml
//! <module name="Acme_Shop">
//!     <sequence><module name="Magento_Checkout"/></sequence>
//! </module>
//! ```
//!
//! Each is a [`StringKeyKind::MagentoModule`] key.  The `registration.php`
//! that registers a module declares it, and the component map (see
//! [`super::MagentoComponents`]) is where the modules are read from, those in
//! `vendor/` included.
//!
//! A name the project does not have is reported where Magento needs the
//! module to be there: `getDir()` throws for one, and a template of one is
//! not found.  A `module.xml`'s own module is judged against the name its
//! `registration.php` registers instead (see [`super::runtime_checks`]).
//! `isEnabled()` asks
//! whether a module is installed, and the module loader skips a module a
//! `<sequence>` names that is not, so both may name an optional module
//! (Adobe Commerce's own, in an Open Source store) and are not judged.  Nor
//! is a module of a vendor the project has no other module of, which is not
//! known to be wrong either.

use tower_lsp_server::gen_lsp_types::{CompletionResponse, Location, Position, Range};

use crate::Backend;
use crate::completion::source::code_context::CodeContext;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::xml::{XmlEvent, read};

/// Whether `uri` names a module's `etc/module.xml`.
pub(crate) fn is_module_xml_uri(uri: &str) -> bool {
    uri.ends_with("/etc/module.xml")
}

/// Whether `uri` names a `routes.xml`, whose route modules are named.
fn is_routes_uri(uri: &str) -> bool {
    super::routes::is_routes_uri(uri)
}

/// The tags and attributes of the file at `uri` that name a module, when
/// it is one that does: a `module.xml`'s modules, a `routes.xml` route's
/// modules and the ones it goes before or after, a `menu.xml` item's
/// module, and an email template's module.
fn module_attributes(uri: &str) -> &'static [(&'static str, &'static str)] {
    if is_module_xml_uri(uri) {
        &[("module", "name")]
    } else if is_routes_uri(uri) {
        &[
            ("module", "name"),
            ("module", "before"),
            ("module", "after"),
        ]
    } else if super::acl::is_menu_uri(uri) {
        &[("add", "module")]
    } else if super::view_files::is_email_templates_uri(uri) {
        &[("template", "module")]
    } else {
        &[]
    }
}

/// Whether the file at `uri` names modules in its attributes.
pub(crate) fn names_modules(uri: &str) -> bool {
    !module_attributes(uri).is_empty()
}

/// Whether `name` is spelled like a module name: a vendor and a module
/// joined by `_`, of letters, digits, and `_`.
pub(crate) fn is_module_name(name: &str) -> bool {
    name.split_once('_').is_some_and(|(vendor, module)| {
        !vendor.is_empty()
            && !module.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

/// The vendor part of a module name.
fn vendor(name: &str) -> &str {
    name.split_once('_').map_or(name, |(vendor, _)| vendor)
}

fn module_span(name: &str, start: usize, end: usize, is_optional: bool) -> SymbolSpan {
    SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::MagentoModule,
            key: name.to_string(),
            is_write: false,
            is_optional,
        },
    }
}

/// The spans of the module names `content`, the file at `uri` that
/// [`names_modules`], writes: a `module.xml`'s own module and each one its
/// `<sequence>` loads it after.  Only an email template's module is judged,
/// whose folder Magento reads the template's file from: the module loader
/// skips one of the sequence that is not installed, the module's own is
/// judged against its `registration.php`, and a route or menu item of a
/// module that is not installed is skipped too.
pub(crate) fn module_name_spans(uri: &str, content: &str) -> Vec<SymbolSpan> {
    let attributes = module_attributes(uri);
    let is_optional = !super::view_files::is_email_templates_uri(uri);
    let mut spans = Vec::new();
    for event in read(content) {
        let XmlEvent::Start(element) = event else {
            continue;
        };
        for (tag, attribute) in attributes {
            if element.name() == *tag
                && let Some(found) = element
                    .attribute(&[attribute])
                    .and_then(|value| value.trimmed(content))
                && is_module_name(&found.value)
            {
                spans.push(module_span(
                    &found.value,
                    found.start,
                    found.end,
                    is_optional,
                ));
            }
        }
    }
    spans
}

/// The span of the module part of a template name written as `raw` at
/// `start`, `Vendor_Module` in `Vendor_Module::path`, and where the path
/// after the `::` starts.  `None` for a name written without its module.
pub(crate) fn template_module_span(raw: &str, start: usize) -> Option<(SymbolSpan, usize)> {
    let (module, _) = raw.split_once("::")?;
    is_module_name(module).then(|| {
        (
            module_span(module, start, start + module.len(), false),
            start + module.len() + "::".len(),
        )
    })
}

/// The byte range of the name `name` in `content`, a `registration.php`:
/// inside the first quotes that hold only it.
fn registration_name_range(content: &str, name: &str) -> Option<(usize, usize)> {
    ['\'', '"'].iter().find_map(|quote| {
        let at = content.find(&format!("{quote}{name}{quote}"))?;
        Some((at + 1, at + 1 + name.len()))
    })
}

/// Where the module name being typed at `cursor` in the file at `uri`
/// starts: inside an attribute that names a module.
fn module_name_start(uri: &str, content: &str, cursor: usize) -> Option<usize> {
    match crate::xml::typing_site(content, cursor)? {
        crate::xml::TypingSite::Attribute {
            element,
            attribute,
            start,
        } if module_attributes(uri).contains(&(element, attribute)) => Some(start),
        _ => None,
    }
}

/// Whether `uri` names `app/etc/config.php`, whose `modules` entry lists
/// the installed modules.
fn is_app_config_uri(uri: &str) -> bool {
    uri.ends_with("/app/etc/config.php")
}

/// Whether the string literal `code` sits in is written where a key of the
/// `modules` entry goes: first in that array, or after one of its commas.
fn is_modules_entry_key(content: &str, code: &CodeContext<'_>) -> bool {
    if !code.code_before.ends_with(['[', '(', ',']) {
        return false;
    }
    let Some(open) = code.open_brackets.last() else {
        return false;
    };
    let mut before = &content[..open.code_before];
    match open.byte {
        b'[' => {}
        // The legacy `array(...)` spelling.
        b'(' if open.callee_operator.is_none() => {
            let bytes = before.as_bytes();
            let Some(keyword) = bytes.len().checked_sub("array".len()) else {
                return false;
            };
            if !bytes[keyword..].eq_ignore_ascii_case(b"array")
                || keyword
                    .checked_sub(1)
                    .is_some_and(|at| bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_')
            {
                return false;
            }
            before = before[..keyword].trim_end();
        }
        _ => return false,
    }
    let Some(key) = before.strip_suffix("=>").map(str::trim_end) else {
        return false;
    };
    key.ends_with("'modules'") || key.ends_with("\"modules\"")
}

impl Backend {
    /// Complete a module name typed as a key of the `modules` entry of
    /// `app/etc/config.php`.
    pub(crate) fn try_magento_app_config_module_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        if !is_app_config_uri(uri) || !is_modules_entry_key(content, code) {
            return None;
        }
        let (quote, _) = code.open_string?;
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        self.symfony_names_response(
            StringKeyKind::MagentoModule,
            self.magento_module_names(),
            content,
            quote + 1,
            cursor,
            position,
        )
    }

    /// Every module the workspace's Magento projects register, sorted.
    pub(crate) fn magento_module_names(&self) -> Vec<String> {
        self.magento_components()
            .modules()
            .iter()
            .map(|module| module.name.clone())
            .collect()
    }

    /// Whether the project has the module `name`.  `None` when that is not
    /// known to be a mistake: a name that is no module name, and one of a
    /// vendor the project has no module of.
    pub(crate) fn magento_module_exists(&self, name: &str) -> Option<bool> {
        if !is_module_name(name) {
            return None;
        }
        let components = self.magento_components();
        if components.module(name).is_some() {
            return Some(true);
        }
        let vendor = vendor(name);
        components
            .modules()
            .iter()
            .any(|module| self::vendor(&module.name) == vendor)
            .then_some(false)
    }

    /// Where the `registration.php` of the module `name` registers it.
    pub(crate) fn magento_module_locations(&self, name: &str) -> Vec<Location> {
        let components = self.magento_components();
        let Some(module) = components.module(name) else {
            return Vec::new();
        };
        let file = module.dir.join("registration.php");
        let Some(uri) = crate::util::path_to_url(&file) else {
            return Vec::new();
        };
        let range = self
            .get_file_content_arc(uri.as_str())
            .and_then(|content| {
                let (start, end) = registration_name_range(&content, name)?;
                Some(crate::text_position::byte_range_to_lsp_range(
                    &content, start, end,
                ))
            })
            .unwrap_or_else(|| Range::new(Position::new(0, 0), Position::new(0, 0)));
        vec![Location { uri, range }]
    }

    /// The places in the workspace that name the module `name`, and its
    /// registration when `include_declaration` holds, which for a module in
    /// `vendor/` is in a file no workspace walk reads.
    pub(crate) fn magento_module_references(
        &self,
        name: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let kind = StringKeyKind::MagentoModule;
        let reference_key = crate::reference_index::string_key_reference_key(kind, name);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        let mut locations = crate::virtual_members::laravel::find_string_key_usages(
            &kind,
            name,
            self,
            &snapshot,
            include_declaration,
        );
        if include_declaration {
            for location in self.magento_module_locations(name) {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The hover text of the module `name`: its folder.
    pub(crate) fn magento_module_detail(&self, name: &str) -> String {
        let components = self.magento_components();
        let Some(module) = components.module(name) else {
            return "No module of this name is registered".to_string();
        };
        let uri = crate::util::path_to_uri(&module.dir);
        let shown = self
            .workspace_relative_path(&uri)
            .unwrap_or_else(|| module.dir.to_string_lossy().into_owned());
        format!("Folder: `{shown}`")
    }

    /// Complete a module name in an attribute that names one.
    pub(crate) fn magento_module_xml_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() || !names_modules(uri) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = module_name_start(uri, content, cursor)?;
        self.symfony_names_response(
            StringKeyKind::MagentoModule,
            self.magento_module_names(),
            content,
            start,
            cursor,
            position,
        )
    }
}

#[cfg(test)]
#[path = "module_names_tests.rs"]
mod tests;
