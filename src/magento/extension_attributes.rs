//! Extension attributes: the attributes each module's
//! `etc/extension_attributes.xml` adds to a data interface.
//!
//! ```xml
//! <extension_attributes for="Magento\Catalog\Api\Data\ProductInterface">
//!     <attribute code="stock_item" type="Magento\CatalogInventory\Api\Data\StockItemInterface"/>
//! </extension_attributes>
//! ```
//!
//! Magento merges the files of every module, in module order, by the
//! interface and the attribute's code, and generates a getter and a setter
//! for each attribute on the interface's `ProductExtensionInterface` and
//! `ProductExtension` (see [`super::generated`]).  The files of every module
//! the component map lists are read on first use, those in `vendor/`
//! included, and kept until one of them or a module changes.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{Location, Position};

use super::di::module_config_paths;
use super::generated::{Generated, generated_kind};
use crate::Backend;
use crate::xml::{XmlEvent, read};

/// The file name of the extension attribute configuration.
const EXTENSION_ATTRIBUTES_FILE: &str = "extension_attributes.xml";

/// Whether `uri` names a module's `etc/extension_attributes.xml`.
pub(crate) fn is_extension_attributes_uri(uri: &str) -> bool {
    uri.ends_with("/etc/extension_attributes.xml")
}

/// One `<attribute>` of an `<extension_attributes>`: the data interface it
/// extends, its code and where the code is written, and its type as
/// written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AttributeEntry {
    pub(crate) for_class: String,
    pub(crate) code: String,
    pub(crate) ty: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// Read the attributes `content`, an `extension_attributes.xml`, declares,
/// as `ExtensionAttribute\Config\Converter` reads them: every `<attribute>`
/// with a code inside an `<extension_attributes>` with a `for`.
pub(crate) fn read_attributes(content: &str) -> Vec<AttributeEntry> {
    let mut attributes = Vec::new();
    let mut open: Option<String> = None;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) if element.name() == "extension_attributes" => {
                open = element
                    .attribute(&["for"])
                    .map(|value| value.value.trim().trim_start_matches('\\').to_string())
                    .filter(|name| !name.is_empty() && !element.is_empty);
            }
            XmlEvent::Start(element) if element.name() == "attribute" => {
                let (Some(for_class), Some(code)) = (&open, element.attribute(&["code"])) else {
                    continue;
                };
                if code.value.is_empty() {
                    continue;
                }
                attributes.push(AttributeEntry {
                    for_class: for_class.clone(),
                    code: code.value.into_owned(),
                    ty: element
                        .attribute(&["type"])
                        .map(|ty| ty.value.trim().to_string())
                        .unwrap_or_default(),
                    start: code.start,
                    end: code.end,
                });
            }
            XmlEvent::End("extension_attributes") => open = None,
            _ => {}
        }
    }
    attributes
}

/// The part of an attribute's accessor names after `get` and `set`, as
/// `SimpleDataObjectConverter::snakeCaseToCamelCase()` and the generator's
/// `ucfirst()` make it: `stock_item` is `StockItem`.
pub(crate) fn accessor_suffix(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut upper = true;
    for c in code.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.push(c.to_ascii_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The data interface the class `fqn` holds the extension attributes of,
/// when Magento generates `fqn` for that: `ProductInterface` for
/// `ProductExtensionInterface` and `ProductExtension`.
fn extended_interface(fqn: &str) -> Option<String> {
    match generated_kind(fqn)? {
        (Generated::ExtensionInterface | Generated::Extension, source) => Some(source),
        _ => None,
    }
}

/// One attribute of a data interface, merged across the modules.
#[derive(Clone, Debug)]
pub(crate) struct ExtensionAttribute {
    pub(crate) code: String,
    /// The part of its accessor names after `get` and `set`.
    pub(crate) suffix: String,
    /// The type the last module to declare it gives it, as written.
    pub(crate) ty: String,
    /// Every place a module declares it, in module order.
    pub(crate) declarations: Vec<Location>,
}

impl ExtensionAttribute {
    /// Whether `method` is the attribute's getter or setter.
    fn has_accessor(&self, method: &str) -> bool {
        method
            .get(3..)
            .is_some_and(|rest| rest.eq_ignore_ascii_case(&self.suffix))
            && method.get(..3).is_some_and(|prefix| {
                prefix.eq_ignore_ascii_case("get") || prefix.eq_ignore_ascii_case("set")
            })
    }
}

/// The attributes of every data interface the modules extend.
#[derive(Default)]
pub(crate) struct ExtensionAttributes {
    /// By the interface's lowercased name, each list in the order the
    /// attributes are first declared.
    by_interface: HashMap<String, Vec<ExtensionAttribute>>,
}

impl ExtensionAttributes {
    /// The attributes of the data interface `fqn`.
    pub(crate) fn of(&self, fqn: &str) -> &[ExtensionAttribute] {
        self.by_interface
            .get(&fqn.trim_start_matches('\\').to_ascii_lowercase())
            .map_or(&[], Vec::as_slice)
    }
}

/// What the modules' `extension_attributes.xml` files declare, kept between
/// requests.
#[derive(Default)]
pub(crate) struct ExtensionAttributesState {
    attributes: RwLock<Option<Arc<ExtensionAttributes>>>,
    /// Held while the files are read, so that they are read once.
    building: Mutex<()>,
}

impl ExtensionAttributesState {
    /// Forget everything.  Whether anything was known, which the classes
    /// generated from it may have read.
    pub(crate) fn clear(&self) -> bool {
        self.attributes.write().take().is_some()
    }
}

impl Backend {
    /// What the `extension_attributes.xml` files of the workspace's Magento
    /// projects declare.  Empty outside a Magento project.
    pub(crate) fn magento_extension_attributes(&self) -> Arc<ExtensionAttributes> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.extension_attributes;
        if let Some(attributes) = state.attributes.read().as_ref() {
            return Arc::clone(attributes);
        }
        let _building = state.building.lock();
        if let Some(attributes) = state.attributes.read().as_ref() {
            return Arc::clone(attributes);
        }
        let attributes = Arc::new(self.read_extension_attributes());
        *state.attributes.write() = Some(Arc::clone(&attributes));
        attributes
    }

    fn read_extension_attributes(&self) -> ExtensionAttributes {
        let components = self.magento_components();
        let sequences = self.module_sequences(&components);
        let open = self.open_files.read().clone();
        let mut out = ExtensionAttributes::default();
        // Magento reads only the global configuration of these.
        let paths = module_config_paths(
            &components,
            |module| sequences.get(&module.name).cloned().unwrap_or_default(),
            EXTENSION_ATTRIBUTES_FILE,
        );
        for (path, _) in paths.into_iter().filter(|(_, area)| area.is_none()) {
            let Some(uri) = crate::util::path_to_url(&path) else {
                continue;
            };
            let content = match open.get(uri.as_str()) {
                Some(content) => Arc::clone(content),
                None => match crate::util::read_file_to_string(&path) {
                    Ok(content) => Arc::new(content),
                    Err(_) => continue,
                },
            };
            for entry in read_attributes(&content) {
                let location = Location {
                    uri: uri.clone(),
                    range: crate::text_position::byte_range_to_lsp_range(
                        &content,
                        entry.start,
                        entry.end,
                    ),
                };
                let known = out
                    .by_interface
                    .entry(entry.for_class.to_ascii_lowercase())
                    .or_default();
                match known.iter_mut().find(|known| known.code == entry.code) {
                    Some(attribute) => {
                        attribute.ty = entry.ty;
                        attribute.declarations.push(location);
                    }
                    None => known.push(ExtensionAttribute {
                        suffix: accessor_suffix(&entry.code),
                        code: entry.code,
                        ty: entry.ty,
                        declarations: vec![location],
                    }),
                }
            }
        }
        out
    }

    /// Forget what a changed `extension_attributes.xml` or `module.xml`
    /// declared, and the classes generated from it.
    pub(crate) fn note_magento_extension_attributes_change(&self, uri: &str) {
        if is_extension_attributes_uri(uri) || uri.ends_with("/module.xml") {
            self.forget_magento_extension_attributes();
        }
    }

    /// Forget the extension attributes, and when they were read, the
    /// classes generated with them and every class resolved from those.
    pub(crate) fn forget_magento_extension_attributes(&self) {
        if self.magento.extension_attributes.clear() {
            self.magento.generated.clear();
            self.clear_resolved_class_cache();
            self.member_completion_cache.lock().clear();
        }
    }

    /// The extension attribute whose getter or setter `method` is on the
    /// class `fqn`, when Magento generates `fqn` with it, and the interface
    /// and the class that have its accessors.
    pub(crate) fn magento_extension_attribute(
        &self,
        fqn: &str,
        method: &str,
    ) -> Option<(ExtensionAttribute, [String; 2])> {
        if !self.is_magento_project() || method.len() <= 3 {
            return None;
        }
        let source = extended_interface(fqn)?;
        let attribute = self
            .magento_extension_attributes()
            .of(&source)
            .iter()
            .find(|attribute| attribute.has_accessor(method))?
            .clone();
        let stem = source.strip_suffix("Interface")?;
        Some((
            attribute,
            [
                format!("{stem}ExtensionInterface"),
                format!("{stem}Extension"),
            ],
        ))
    }

    /// Where the modules declare the extension attribute whose accessor
    /// `method` is on the class `fqn`.  Empty when it is none.
    pub(crate) fn magento_extension_attribute_locations(
        &self,
        fqn: &str,
        method: &str,
    ) -> Vec<Location> {
        self.magento_extension_attribute(fqn, method)
            .map(|(attribute, _)| attribute.declarations)
            .unwrap_or_default()
    }

    /// The extension attribute whose code the cursor at `position` is on in
    /// `content`, an `extension_attributes.xml`: the data interface it
    /// extends and its code.
    pub(crate) fn magento_extension_attribute_at(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<AttributeEntry> {
        if !self.is_magento_project() || !is_extension_attributes_uri(uri) {
            return None;
        }
        let offset = crate::text_position::position_to_offset(content, position) as usize;
        read_attributes(content)
            .into_iter()
            .find(|entry| entry.start <= offset && offset <= entry.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_are_read_with_their_interface() {
        let xml = r#"<config>
    <extension_attributes for="Magento\Catalog\Api\Data\ProductInterface">
        <attribute code="stock_item" type="Magento\CatalogInventory\Api\Data\StockItemInterface">
            <resources><resource ref="Magento_CatalogInventory::cataloginventory"/></resources>
        </attribute>
        <attribute code="website_ids" type="int[]"/>
        <attribute code="" type="string"/>
        <attribute code="note"/>
    </extension_attributes>
    <extension_attributes for="">
        <attribute code="lost" type="string"/>
    </extension_attributes>
    <attribute code="outside" type="string"/>
</config>"#;
        let read: Vec<(String, String, String)> = read_attributes(xml)
            .into_iter()
            .map(|entry| (entry.for_class, entry.code, entry.ty))
            .collect();
        let product = "Magento\\Catalog\\Api\\Data\\ProductInterface".to_string();
        assert_eq!(
            read,
            vec![
                (
                    product.clone(),
                    "stock_item".to_string(),
                    "Magento\\CatalogInventory\\Api\\Data\\StockItemInterface".to_string()
                ),
                (
                    product.clone(),
                    "website_ids".to_string(),
                    "int[]".to_string()
                ),
                (product, "note".to_string(), String::new()),
            ]
        );
        let entry = &read_attributes(xml)[0];
        let start = xml.find("stock_item").unwrap();
        assert_eq!(
            (entry.start, entry.end),
            (start, start + "stock_item".len())
        );
    }

    #[test]
    fn accessor_names_follow_magentos_camel_case() {
        assert_eq!(accessor_suffix("stock_item"), "StockItem");
        assert_eq!(accessor_suffix("note"), "Note");
        assert_eq!(accessor_suffix("_leading"), "Leading");
        assert_eq!(
            accessor_suffix("shipping_assignments"),
            "ShippingAssignments"
        );
        assert_eq!(accessor_suffix("giftCard_id"), "GiftCardId");
    }
}
