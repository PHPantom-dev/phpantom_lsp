//! Module names: the `Vendor_Module` a module registers itself as.
//!
//! ```php
//! ComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);
//! $this->moduleManager->isEnabled('Magento_Checkout');
//! $this->moduleDir->getDir('Acme_Shop', Dir::MODULE_VIEW_DIR);
//! $this->setTemplate('Magento_Checkout::cart.phtml');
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
//! module to be there: `getDir()` throws for one, a template of one is not
//! found, and a `module.xml` declares its own module.  `isEnabled()` asks
//! whether a module is installed, and the module loader skips a module a
//! `<sequence>` names that is not, so both may name an optional module
//! (Adobe Commerce's own, in an Open Source store) and are not judged.  Nor
//! is a module of a vendor the project has no other module of, which is not
//! known to be wrong either.

use tower_lsp_server::gen_lsp_types::{CompletionResponse, Location, Position, Range};

use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::xml::{XmlEvent, read};

/// Whether `uri` names a module's `etc/module.xml`.
pub(crate) fn is_module_xml_uri(uri: &str) -> bool {
    uri.ends_with("/etc/module.xml")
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

/// The spans of the module names `content`, a `module.xml`, writes: the
/// module it declares and each one its `<sequence>` loads it after, every
/// `<module>`'s `name`.  Those of the sequence are optional, as the module
/// loader skips one that is not installed.
pub(crate) fn module_xml_spans(content: &str) -> Vec<SymbolSpan> {
    let mut spans = Vec::new();
    let mut in_sequence = 0usize;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                if name == "sequence" && !element.is_empty {
                    in_sequence += 1;
                } else if name == "module"
                    && let Some(found) = element
                        .attribute(&["name"])
                        .and_then(|value| value.trimmed(content))
                    && is_module_name(&found.value)
                {
                    spans.push(module_span(
                        &found.value,
                        found.start,
                        found.end,
                        in_sequence > 0,
                    ));
                }
            }
            XmlEvent::End("sequence") => in_sequence = in_sequence.saturating_sub(1),
            _ => {}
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

/// Where the module name being typed at `cursor` in a `module.xml` starts:
/// inside the `name` of a `<module>`.
fn module_name_start(content: &str, cursor: usize) -> Option<usize> {
    let before = content.get(..cursor)?;
    let tag = before.rfind('<')?;
    let inside = &before[tag + 1..];
    if inside.contains('>') || inside.split_whitespace().next() != Some("module") {
        return None;
    }
    // The attribute whose value the cursor is in: the one before the last
    // quote that opens a value.
    let mut open: Option<(char, usize)> = None;
    for (at, c) in inside.char_indices() {
        match open {
            Some((quote, _)) if c == quote => open = None,
            None if c == '"' || c == '\'' => open = Some((c, at)),
            _ => {}
        }
    }
    let (_, quote_at) = open?;
    let attribute = inside[..quote_at].trim_end().strip_suffix('=')?.trim_end();
    let attribute = attribute.rsplit(char::is_whitespace).next()?;
    (attribute == "name").then(|| tag + 1 + quote_at + 1)
}

impl Backend {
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

    /// Complete a module name in a `module.xml`, in the `name` of a
    /// `<module>`.
    pub(crate) fn magento_module_xml_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() || !is_module_xml_uri(uri) {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = module_name_start(content, cursor)?;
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
