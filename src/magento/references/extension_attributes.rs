//! Find References on a Magento extension attribute: the
//! `extension_attributes.xml` files that declare it and the calls of its
//! getter and its setter, from either accessor or from the attribute's code.

use tower_lsp_server::gen_lsp_types::{Location, Position};

use crate::Backend;

use crate::magento::extension_attributes::{ExtensionAttribute, accessor_suffix};
use crate::symbol_map::{SymbolKind, SymbolSpan};

use crate::references::member_scope::MemberScope;
use crate::references::members::MemberRefKind;

impl Backend {
    /// Add the declarations of the extension attribute whose accessor `sym`
    /// calls, and the calls of its other accessor, to `locations`.
    pub(crate) fn link_magento_extension_attribute_references(
        &self,
        sym: &SymbolSpan,
        uri: &str,
        content: &str,
        include_declaration: bool,
        locations: &mut Vec<Location>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static: false,
            is_method_call: true,
            ..
        } = &sym.kind
        else {
            return;
        };
        let (Some(source), Some(file_content)) = (
            self.symbol_map_source(uri, content),
            self.reference_file_content(uri),
        ) else {
            return;
        };
        let classes = self.resolve_subject_to_fqns(
            subject_text.as_str(source),
            false,
            &self.file_context(uri),
            sym.start,
            &file_content,
        );
        let Some((attribute, accessor_classes)) = classes
            .iter()
            .find_map(|class| self.magento_extension_attribute(class, member_name))
        else {
            return;
        };
        for location in self.magento_extension_attribute_references(
            &attribute,
            accessor_classes,
            include_declaration,
        ) {
            if !locations.contains(&location) {
                locations.push(location);
            }
        }
    }

    /// Find References on the code of an attribute in an
    /// `extension_attributes.xml`.
    pub(crate) fn magento_extension_attribute_code_references(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        include_declaration: bool,
    ) -> Option<Vec<Location>> {
        let entry = self.magento_extension_attribute_at(uri, content, position)?;
        let stem = entry.for_class.strip_suffix("Interface")?;
        let accessor_classes = [
            format!("{stem}ExtensionInterface"),
            format!("{stem}Extension"),
        ];
        let suffix = accessor_suffix(&entry.code);
        // A file of no module the project has declares nothing Magento
        // reads, but its attribute's accessors are still the ones searched.
        let (attribute, accessor_classes) = self
            .magento_extension_attribute(&accessor_classes[0], &format!("get{suffix}"))
            .unwrap_or_else(|| {
                (
                    ExtensionAttribute {
                        suffix,
                        code: entry.code,
                        ty: entry.ty,
                        declarations: Vec::new(),
                    },
                    accessor_classes,
                )
            });
        let mut locations = self.magento_extension_attribute_references(
            &attribute,
            accessor_classes,
            include_declaration,
        );
        if include_declaration
            && let Some(here) = crate::util::parse_url(uri).map(|uri| Location {
                uri,
                range: crate::text_position::byte_range_to_lsp_range(
                    content,
                    entry.start,
                    entry.end,
                ),
            })
            && !locations.iter().any(|location| {
                location.range == here.range
                    && (location.uri == here.uri
                        || crate::util::canonical_uri(location.uri.as_str())
                            == crate::util::canonical_uri(here.uri.as_str()))
            })
        {
            locations.push(here);
        }
        Some(locations)
    }

    /// The declarations of `attribute`, when `include_declaration`, and the
    /// calls of its getter and its setter on `accessor_classes`.
    fn magento_extension_attribute_references(
        &self,
        attribute: &ExtensionAttribute,
        accessor_classes: [String; 2],
        include_declaration: bool,
    ) -> Vec<Location> {
        let mut locations = if include_declaration {
            attribute.declarations.clone()
        } else {
            Vec::new()
        };
        let scope = MemberScope::exact(accessor_classes.into_iter().collect());
        for prefix in ["get", "set"] {
            let method = format!("{prefix}{}", attribute.suffix);
            for location in self.find_member_references(
                &method,
                false,
                MemberRefKind::Method,
                false,
                Some(&scope),
                None,
            ) {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }
}
