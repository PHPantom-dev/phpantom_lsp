//! What Magento's object manager builds: a class, or a virtual type a
//! `di.xml` declares (see [`super::di`]).
//!
//! ```php
//! $logger = $objectManager->get('acmeAuditLogger');
//! $cart = $objectManager->create(\Acme\Shop\Model\Cart::class);
//! ```
//!
//! A virtual type is named where a class is: by the `di.xml` files, by PHP's
//! `::class` when its name has a namespace, and by the string the object
//! manager's `get()` and `create()` are given, which is a
//! [`StringKeyKind::MagentoObjectType`] key.  Find References on any of them
//! lists all of them, and so it does for a class.
//!
//! A virtual type is renamed as a class is, by the part of its name after
//! the last `\`, and only where the project's own files declare it: a
//! module in `vendor/` that declares it would be left behind.

use std::collections::HashMap;

use tower_lsp_server::gen_lsp_types::{Location, Position, Range, TextEdit, Uri, WorkspaceEdit};

use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::text_position::{byte_range_to_lsp_range, position_to_byte_offset};

/// A virtual type under the cursor: its name, and where the part of it a
/// rename replaces is written.
pub(crate) struct VirtualTypeSite {
    pub(crate) name: String,
    pub(crate) range: Range,
}

/// Whether `name` can be what is after the last `\` of a virtual type's
/// name.
fn is_valid_short_name(name: &str) -> bool {
    crate::magento::xml_names::is_identifier(name)
}

/// The byte range of the last segment of `text`, written from `start`, when
/// it is `short` (in any case, as PHP and Magento's XML may spell it).
fn short_name_range(text: &str, start: usize, short: &str) -> Option<(usize, usize)> {
    let tail_start = text.len().checked_sub(short.len())?;
    let tail = text.get(tail_start..)?;
    let before = &text[..tail_start];
    (tail.eq_ignore_ascii_case(short) && (before.is_empty() || before.ends_with('\\')))
        .then_some((start + tail_start, start + text.len()))
}

impl Backend {
    /// Where the class or virtual type `name` is declared: the class's
    /// declaration, else each `di.xml` declaration of the virtual type.
    pub(crate) fn magento_object_type_locations(&self, name: &str) -> Vec<Location> {
        match self.class_declaration_location(name) {
            Some(location) => vec![location],
            None => self.magento_virtual_type_locations(name),
        }
    }

    /// The strings the object manager is given that name `name`.
    pub(crate) fn magento_object_type_strings(&self, name: &str) -> Vec<Location> {
        let kind = StringKeyKind::MagentoObjectType;
        let reference_key = crate::reference_index::string_key_reference_key(kind, name);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        crate::virtual_members::laravel::find_string_key_usages(&kind, name, self, &snapshot, true)
    }

    /// Every place that names the class or virtual type `name`: its class
    /// references, the strings the object manager is given, and, with
    /// `include_declaration`, its declarations, those of the modules in
    /// `vendor/` included.
    pub(crate) fn magento_object_type_references(
        &self,
        name: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let mut locations = self.find_class_references(name, include_declaration);
        self.link_magento_object_type_references(name, include_declaration, &mut locations);
        crate::references::sort_locations_for_references(&mut locations);
        locations
    }

    /// Add to the class references of `name` the strings the object manager
    /// is given that name it, and, with `include_declaration`, where a
    /// virtual type of that name is declared, which for a module in
    /// `vendor/` is a file no workspace walk reads.
    pub(crate) fn link_magento_object_type_references(
        &self,
        name: &str,
        include_declaration: bool,
        locations: &mut Vec<Location>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        locations.extend(self.magento_object_type_strings(name));
        if include_declaration {
            // A declaration the class references already found may be
            // spelled differently: theirs as the client wrote an open
            // file's URI, these from the project's canonical path.
            for declaration in self.magento_virtual_type_locations(name) {
                let known = locations.iter().any(|location| {
                    location.range == declaration.range
                        && (location.uri == declaration.uri
                            || crate::util::canonical_uri(location.uri.as_str())
                                == crate::util::canonical_uri(declaration.uri.as_str()))
                });
                if !known {
                    locations.push(declaration);
                }
            }
        }
    }

    /// The virtual type the symbol at `position` names, when no class has
    /// its name: a class reference in a Magento file or in PHP, or a string
    /// the object manager is given.  `None` where what is written there is
    /// not its name, as an import's alias is not.
    pub(crate) fn magento_virtual_type_at(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<VirtualTypeSite> {
        if !self.is_magento_project() {
            return None;
        }
        let span = self.lookup_symbol_at_position(uri, content, position)?;
        let name = self.magento_object_type_named(uri, &span)?;
        if !self.is_magento_virtual_type(&name) || self.find_or_load_class(&name).is_some() {
            return None;
        }
        let text = content.get(span.start as usize..span.end as usize)?;
        let short = crate::util::short_name(&name);
        let (start, end) = short_name_range(text, span.start as usize, short)?;
        Some(VirtualTypeSite {
            range: byte_range_to_lsp_range(content, start, end),
            name,
        })
    }

    /// The class or virtual type a span names, without a leading `\`.
    pub(crate) fn magento_object_type_named(&self, uri: &str, span: &SymbolSpan) -> Option<String> {
        let name = match &span.kind {
            SymbolKind::ClassDeclaration { name } => crate::util::build_fqn(
                name,
                self.file_context(uri).namespace_at(span.start).as_deref(),
            ),
            SymbolKind::ClassReference { name, is_fqn, .. } => {
                if *is_fqn {
                    name.to_string()
                } else {
                    self.file_context(uri).resolve_name_at(name, span.start)
                }
            }
            SymbolKind::StringKey {
                kind: StringKeyKind::MagentoObjectType,
                key,
                ..
            } => key.clone(),
            _ => return None,
        };
        Some(crate::util::strip_fqn_prefix(&name).to_string())
    }

    /// Whether the virtual type `name` can be renamed: the project's own
    /// files declare it, and no installed package does.
    pub(crate) fn magento_virtual_type_renameable(&self, name: &str) -> bool {
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        let declarations = self.magento_virtual_type_locations(name);
        !declarations.is_empty()
            && declarations.iter().all(|location| {
                !self.is_installed_package_uri(location.uri.as_str(), &vendor_prefixes)
            })
    }

    /// The edit that renames the virtual type `name` to have `new_name`
    /// after its last `\`, everywhere it is named.  `Err` says why it
    /// cannot be.
    pub(crate) fn magento_virtual_type_rename_edit(
        &self,
        name: &str,
        new_name: &str,
    ) -> Result<Option<WorkspaceEdit>, String> {
        if !self.magento_virtual_type_renameable(name) {
            return Err(format!(
                "`{name}` is declared by an installed package, so it cannot be renamed."
            ));
        }
        if !is_valid_short_name(new_name) {
            return Err(format!("`{new_name}` is not a valid virtual type name"));
        }
        let short = crate::util::short_name(name);
        if short == new_name {
            return Ok(None);
        }
        let new_fqn = match name.rfind('\\') {
            Some(at) => format!("{}\\{new_name}", &name[..at]),
            None => new_name.to_string(),
        };
        if self.find_or_load_class(&new_fqn).is_some() || self.is_magento_virtual_type(&new_fqn) {
            return Err(format!(
                "Cannot rename to `{new_name}`: `{new_fqn}` is already a class or a virtual type."
            ));
        }

        // A class reference in PHP is renamed as a class's is, with its
        // imports, and the Magento files whose names are indexed with it.
        let (resources, php): (Vec<Location>, Vec<Location>) = self
            .find_class_references(name, true)
            .into_iter()
            .partition(|location| self.is_resource_uri(location.uri.as_str()));
        let mut changes = self.class_rename_changes(name, new_name, &php);

        // The rest of the Magento files name it as it is written: the part
        // after its last `\` is replaced.  The object manager's strings were
        // edited with the class references.
        let mut by_file: HashMap<Uri, Vec<Range>> = HashMap::new();
        for location in resources {
            by_file
                .entry(location.uri)
                .or_default()
                .push(location.range);
        }
        for (uri, ranges) in by_file {
            let Some(content) = self.reference_file_content_arc(uri.as_str()) else {
                continue;
            };
            let mut edits: Vec<TextEdit> = Vec::new();
            for range in ranges {
                let start = position_to_byte_offset(&content, range.start);
                let end = position_to_byte_offset(&content, range.end);
                let Some((start, end)) = content
                    .get(start..end)
                    .and_then(|text| short_name_range(text, start, short))
                else {
                    continue;
                };
                edits.push(TextEdit {
                    range: byte_range_to_lsp_range(&content, start, end),
                    new_text: new_name.to_string(),
                });
            }
            self.translate_template_edits(uri.as_str(), &mut edits);
            let existing = changes.entry(uri).or_default();
            for edit in edits {
                if !existing
                    .iter()
                    .any(|known| overlaps(known.range, edit.range))
                {
                    existing.push(edit);
                }
            }
        }
        changes.retain(|_, edits| !edits.is_empty());
        if changes.is_empty() {
            return Ok(None);
        }
        Ok(Some(crate::code_actions::multi_file_edit(changes)))
    }

    /// Edits that make the strings the object manager is given that name
    /// the class or virtual type `old_fqn` name `new_fqn` instead.
    ///
    /// A rename that keeps the namespace replaces the part after the last
    /// `\`, leaving the rest as it is written; a move writes the whole new
    /// name, with the leading backslash and the doubled backslashes the
    /// string had.  A string the index no longer matches is left alone.
    pub(crate) fn collect_magento_object_type_string_edits(
        &self,
        old_fqn: &str,
        new_fqn: &str,
        changes: &mut HashMap<Uri, Vec<TextEdit>>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let old_fqn = crate::util::strip_fqn_prefix(old_fqn);
        let new_fqn = crate::util::strip_fqn_prefix(new_fqn);
        let (old_ns, old_short) = old_fqn.rsplit_once('\\').unwrap_or(("", old_fqn));
        let (new_ns, new_short) = new_fqn.rsplit_once('\\').unwrap_or(("", new_fqn));
        let same_namespace = old_ns.eq_ignore_ascii_case(new_ns);

        let mut by_file: HashMap<Uri, Vec<Range>> = HashMap::new();
        for location in self.magento_object_type_strings(old_fqn) {
            by_file
                .entry(location.uri)
                .or_default()
                .push(location.range);
        }
        for (uri, ranges) in by_file {
            let Some(content) = self.reference_file_content_arc(uri.as_str()) else {
                continue;
            };
            let mut edits: Vec<TextEdit> = Vec::new();
            for range in ranges {
                let start = position_to_byte_offset(&content, range.start);
                let end = position_to_byte_offset(&content, range.end);
                let Some(text) = content.get(start..end) else {
                    continue;
                };
                if !crate::framework::normalize_framework_fqn(text).eq_ignore_ascii_case(old_fqn) {
                    continue;
                }
                let edit = if same_namespace {
                    short_name_range(text, start, old_short)
                        .map(|(start, end)| (start, end, new_short.to_string()))
                } else {
                    Some((
                        start,
                        end,
                        crate::framework::rewrite_framework_fqn_literal(text, new_fqn),
                    ))
                };
                if let Some((start, end, new_text)) = edit {
                    edits.push(TextEdit {
                        range: byte_range_to_lsp_range(&content, start, end),
                        new_text,
                    });
                }
            }
            self.translate_template_edits(uri.as_str(), &mut edits);
            let existing = changes.entry(uri).or_default();
            for edit in edits {
                if !existing
                    .iter()
                    .any(|known| overlaps(known.range, edit.range))
                {
                    existing.push(edit);
                }
            }
        }
        changes.retain(|_, edits| !edits.is_empty());
    }
}

/// Whether two ranges share a character.
fn overlaps(a: Range, b: Range) -> bool {
    let before = |x: Position, y: Position| (x.line, x.character) < (y.line, y.character);
    before(a.start, b.end) && before(b.start, a.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_short_name_is_the_last_segment() {
        assert_eq!(
            short_name_range("Acme\\Shop\\Logger", 10, "Logger"),
            Some((20, 26))
        );
        assert_eq!(
            short_name_range("Acme\\\\Shop\\\\Logger", 0, "Logger"),
            Some((12, 18))
        );
        assert_eq!(
            short_name_range("acmeLogger", 0, "acmeLogger"),
            Some((0, 10))
        );
        assert_eq!(short_name_range("AuditLogger", 0, "Logger"), None);
        assert_eq!(short_name_range("L", 0, "Logger"), None);
    }
}
