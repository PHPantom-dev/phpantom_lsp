//! Prepare-rename and the top-level rename dispatch.
//!
//! `prepareRename` validates that the symbol under the cursor is
//! renameable and returns its range and current name. `rename` produces
//! the `WorkspaceEdit`, delegating class and namespace renames to the
//! specialised handlers and building variable/property/member edits
//! directly.

use std::collections::HashMap;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::code_actions::multi_file_edit;
use crate::completion::builder::is_magic_method;
use crate::framework::{
    FrameworkReferenceKind, namespace_segment_range_at_offset, short_segment_range,
};
use crate::symbol_map::{SymbolKind, SymbolSpan};
use crate::text_position::{offset_to_position, position_to_byte_offset};
use crate::util::build_fqn;

use super::RenameOutcome;
use super::conflict::shown_class_name;
use super::namespace::find_namespace_segment_at_offset;
use super::validate::{is_valid_new_name, range_text, span_spells_its_name};

/// The text a single function or constant reference should be replaced
/// with, or `None` when it must be left exactly as it is.
///
/// Either is written three ways across its references and each one takes
/// a different edit:
///
/// - `use function Foo\bar;` names it qualified.  Only the last segment
///   is the symbol's name; replacing the whole span would drop the
///   namespace and leave `use function baz;`.
/// - `bar()` names it plainly and takes the new name.
/// - `quux()`, under `use function Foo\bar as quux;`, does not name the
///   symbol at all.  The alias is a local name for it and stays valid
///   once the symbol is renamed, so rewriting it to `baz()` would break
///   a file that compiles.
pub(super) fn import_aware_edit_text(
    content: Option<&str>,
    range: Range,
    old_short_name: &str,
    new_name: &str,
    case_insensitive: bool,
) -> Option<String> {
    let Some(content) = content else {
        return Some(new_name.to_string());
    };

    let start = crate::text_position::position_to_byte_offset(content, range.start);
    let end = crate::text_position::position_to_byte_offset(content, range.end);
    let Some(text) = content.get(start..end) else {
        return Some(new_name.to_string());
    };

    let names_the_symbol = |candidate: &str| {
        if case_insensitive {
            candidate.eq_ignore_ascii_case(old_short_name)
        } else {
            candidate == old_short_name
        }
    };

    match text.rsplit_once('\\') {
        Some((namespace, short)) if names_the_symbol(short) => {
            Some(format!("{}\\{}", namespace, new_name))
        }
        // A qualified name whose last segment is not the symbol is an
        // alias reached through an imported namespace; leave it alone.
        Some(_) => None,
        None if names_the_symbol(text) => Some(new_name.to_string()),
        None => None,
    }
}

impl Backend {
    /// Handle `textDocument/prepareRename`.
    ///
    /// Validates that the symbol under the cursor is renameable and
    /// returns its range and current name.  `Ok(None)` when the symbol
    /// cannot be renamed, and `Err(message)` when it could but the rename
    /// would break the code, so the editor says why before asking for a
    /// new name.
    pub(crate) fn handle_prepare_rename(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Result<Option<PrepareRenameResult>, String> {
        // A YAML/XML occurrence is a rename site only through the Symfony
        // and Doctrine resource index, which edits a single segment of the
        // name.  Anything else there may be the escaped `App\\Handler` form
        // the document's quoting requires rather than the PHP spelling, so
        // nothing here can plan the edit that replaces it, and the PHP
        // occurrences are reached from the declaration instead.  A Magento
        // name is the exception: it is spelled the same in the XML as in
        // PHP, so it is renamed as a string key.
        // A Magento virtual type is named alike in its XML, its strings,
        // and PHP's `::class`, and renamed by the part after its last `\`.
        if let Some(site) = self.magento_virtual_type_at(uri, content, position) {
            if !self.magento_virtual_type_renameable(&site.name) {
                return Ok(None);
            }
            return Ok(Some(PrepareRenameResult::PrepareRenamePlaceholder(
                PrepareRenamePlaceholder {
                    range: site.range,
                    placeholder: crate::util::short_name(&site.name).to_string(),
                },
            )));
        }
        if self.is_resource_uri(uri) && !self.is_magento_key_at(uri, content, position) {
            return Ok(self.handle_framework_prepare_rename(uri, content, position));
        }
        if let Some(alias) = self.alias_rename_at(uri, content, position) {
            return Ok(Some(alias.prepare(content)));
        }
        let Some((span, response)) = self.prepare_rename_response(uri, content, position) else {
            return Ok(None);
        };
        if let Some(refusal) = self
            .resolve_class_rename_fqn(&span.kind, uri, span.start)
            .and_then(|fqn| self.class_alias_rename_refusal(&fqn))
        {
            return Err(refusal);
        }
        if let Some(refusal) = self.contract_rename_refusal(uri, content, &span) {
            return Err(refusal);
        }
        Ok(Some(response))
    }

    /// The symbol under the cursor and the range and placeholder
    /// `prepareRename` answers with, `None` when it cannot be renamed.
    fn prepare_rename_response(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<(SymbolSpan, PrepareRenameResult)> {
        let span = self.lookup_symbol_at_position(uri, content, position)?;

        // The range below is built from this span's byte offsets, and the
        // editor shows it as the text about to be replaced.  A map that
        // predates the buffer would put it over unrelated code.
        if !self.rename_map_matches(uri, content)
            || !span_spells_its_name(content, &span)
            || self.is_callback_naming_no_function(&span.kind)
        {
            return None;
        }

        // self, static, parent, and $this are never renameable.
        if let SymbolKind::SelfStaticParent(_) = &span.kind {
            return None;
        }

        // A label whose parameter the engine reads but cannot show — one at a
        // built-in an embedded stub describes — has no declaration for the
        // rename to start from, so offering it would enter rename mode only to
        // produce no edits, as references from such a label are empty.
        if let SymbolKind::NamedArgument { .. } = &span.kind
            && !self
                .named_argument_location(uri, content, &span)
                .is_some_and(|declaration| declaration.name_token.is_some())
        {
            return None;
        }

        // Namespace rename: offer the full namespace so the user can edit
        // multiple segments at once.
        if let SymbolKind::NamespaceDeclaration { ref name } = span.kind {
            let range = Range {
                start: offset_to_position(content, span.start as usize),
                end: offset_to_position(content, span.end as usize),
            };
            let placeholder = name.to_string();
            return Some((
                span,
                PrepareRenameResult::PrepareRenamePlaceholder(PrepareRenamePlaceholder {
                    range,
                    placeholder,
                }),
            ));
        }

        // Extract the symbol name and validate it's something we can rename.
        let (name, range) =
            self.renameable_symbol_info(uri, content, &span.kind, span.start, span.end)?;

        if self.is_magic_property_access(uri, content, &span) {
            return None;
        }

        // Reject symbols of an installed package. The next Composer
        // install would overwrite the edit.
        if self.is_vendor_symbol(uri, content, position) {
            return None;
        }

        // For class declarations, show the FQN as placeholder so the
        // user can change the namespace to move the class.
        let placeholder = if let SymbolKind::ClassDeclaration { ref name } = span.kind {
            let ctx = self.file_context(uri);
            build_fqn(name, ctx.namespace_at(span.start).as_deref())
        } else {
            name
        };

        Some((
            span,
            PrepareRenameResult::PrepareRenamePlaceholder(PrepareRenamePlaceholder {
                range,
                placeholder,
            }),
        ))
    }

    /// Why renaming the method `span` names would break the code, when it
    /// would: a class the rename reaches would no longer implement a method
    /// an interface or abstract declaration outside the rename requires.
    fn contract_rename_refusal(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
    ) -> Option<String> {
        let conflict =
            self.method_rename_contract_conflict(uri, content, &span.kind, span.start)?;
        let class = shown_class_name(&conflict.class);
        let contract = &conflict.contract;
        Some(if conflict.contract_renameable {
            format!(
                "Renaming this method would leave `{class}` without `{contract}`, \
                 which it has to implement. Rename `{contract}` instead."
            )
        } else {
            format!(
                "Renaming this method would leave `{class}` without `{contract}`, \
                 which it has to implement. `{contract}` is declared outside the project, \
                 so it cannot be renamed."
            )
        })
    }

    /// Why a class cannot be renamed through `fqn`, when that is a name
    /// `class_alias()` or a framework gives it: the string that declares the
    /// alias would keep the old name, and the uses would name no class.
    fn class_alias_rename_refusal(&self, fqn: &str) -> Option<String> {
        let class = self.find_or_load_class(fqn)?.fqn();
        (!class.eq_ignore_ascii_case(fqn)).then(|| {
            format!(
                "`{fqn}` is an alias of `{class}`, so it cannot be renamed here. \
                 Rename `{class}` instead."
            )
        })
    }

    /// Whether this rename can reach a file that is not open.
    ///
    /// A variable and `$this` are scoped to the current file, so the
    /// refresh that discovers a file created without a watcher event has
    /// nothing to find for them. A property declaration is stored as a
    /// variable span, and that one does cross files.
    pub(crate) fn rename_needs_workspace_refresh(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> bool {
        let Some(span) = self.lookup_symbol_at_position(uri, content, position) else {
            return false;
        };
        match &span.kind {
            SymbolKind::Variable { name } | SymbolKind::CompactVariable { name } => {
                matches!(
                    self.lookup_var_def_kind_at(uri, name, span.start),
                    Some(crate::symbol_map::VarDefKind::Property)
                ) || self.is_promoted_property_param(uri, span.start)
            }
            SymbolKind::SelfStaticParent(crate::symbol_map::SelfStaticParentKind::This) => false,
            _ => true,
        }
    }

    /// Handle `textDocument/rename`.
    ///
    /// Produces a `WorkspaceEdit` that renames every occurrence of the
    /// symbol under the cursor to `new_name`.
    ///
    /// `Ok(None)` is the "nothing to rename here" answer the editor
    /// reports in its own words.  `Err(message)` is a refusal the user
    /// needs to read: a move whose destination is already taken would
    /// either clobber a file or leave two classes claiming one name, and
    /// saying so beats emitting an edit the editor half-applies.
    pub(crate) fn handle_rename(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        new_name: &str,
    ) -> RenameOutcome {
        // A YAML/XML occurrence is a rename site only through the Symfony
        // and Doctrine resource index, which edits a single segment of the
        // name.  Anything else there may be the escaped `App\\Handler` form
        // the document's quoting requires rather than the PHP spelling, so
        // nothing here can plan the edit that replaces it, and the PHP
        // occurrences are reached from the declaration instead.  A Magento
        // name is renamed as a string key, as above.
        if let Some(site) = self.magento_virtual_type_at(uri, content, position) {
            return self.magento_virtual_type_rename_edit(&site.name, new_name);
        }
        if self.is_resource_uri(uri) && !self.is_magento_key_at(uri, content, position) {
            return self.handle_framework_rename(uri, content, position, new_name);
        }
        if let Some(alias) = self.alias_rename_at(uri, content, position) {
            return alias.rename(uri, new_name);
        }

        let Some(span) = self.lookup_symbol_at_position(uri, content, position) else {
            return Ok(None);
        };

        // Every edit below is derived, directly or through find-references,
        // from this span.  If the map it came from predates the buffer the
        // whole response is nonsense, so drop it rather than rename the
        // wrong symbol.
        if !self.rename_map_matches(uri, content)
            || !span_spells_its_name(content, &span)
            || self.is_callback_naming_no_function(&span.kind)
        {
            return Ok(None);
        }

        // Reject what prepare_rename rejects: an editor that skips it (or
        // lets the user type a name anyway) must not get an edit for a
        // symbol that cannot be renamed as a whole.
        if !matches!(span.kind, SymbolKind::NamespaceDeclaration { .. })
            && self
                .renameable_symbol_info(uri, content, &span.kind, span.start, span.end)
                .is_none()
        {
            return Ok(None);
        }

        if self.is_vendor_symbol(uri, content, position) {
            return Ok(None);
        }

        if self.is_magic_property_access(uri, content, &span) {
            return Ok(None);
        }

        if let SymbolKind::StringKey {
            kind: crate::symbol_map::StringKeyKind::WordPressHook,
            key,
            ..
        } = &span.kind
            && self.wordpress_hook_is_external(key)
        {
            return Ok(None);
        }

        if !is_valid_new_name(&span.kind, new_name) {
            return Err(match span.kind {
                SymbolKind::StringKey { kind, .. }
                    if crate::magento::rename::is_renamed_as_key(kind) =>
                {
                    format!(
                        "`{new_name}` is not a valid {}",
                        crate::magento::rename::name_noun(kind)
                    )
                }
                SymbolKind::StringKey { .. } => format!("`{new_name}` is not a valid hook name"),
                _ => format!("`{new_name}` is not a valid PHP name"),
            });
        }

        if let SymbolKind::NamespaceDeclaration { ref name } = span.kind {
            if new_name.contains('\\') {
                return self.build_namespace_prefix_rename_edit(name, new_name);
            }
            let cursor_byte = crate::text_position::position_to_byte_offset(content, position);
            let Some((segment, _seg_start, _seg_end)) =
                find_namespace_segment_at_offset(name, span.start, cursor_byte as u32)
            else {
                return Ok(None);
            };
            let Some(segment_idx) = name.split('\\').position(|s| s == segment) else {
                return Ok(None);
            };
            return self.build_namespace_rename_edit(name, segment_idx, new_name);
        }

        let magento_key = match &span.kind {
            SymbolKind::StringKey { kind, key, .. }
                if crate::magento::rename::is_renamed_as_key(*kind) =>
            {
                Some((*kind, key.as_str()))
            }
            _ => None,
        };
        if let Some((kind, key)) = magento_key
            && let Some(refusal) = self.magento_rename_refusal(kind, key, new_name)
        {
            return Err(refusal);
        }

        let class_rename_fqn = self.resolve_class_rename_fqn(&span.kind, uri, span.start);
        if let Some(refusal) = class_rename_fqn
            .as_deref()
            .and_then(|fqn| self.class_alias_rename_refusal(fqn))
        {
            return Err(refusal);
        }

        // Direct resource APIs spell only the child name while generic config
        // calls spell its full dotted key. Until Laravel string-key rename is
        // implemented, applying one replacement to their shared reference set
        // would corrupt one representation.
        if is_config_resource_identity(&span.kind) {
            return Ok(None);
        }

        if let Some(refusal) = self.contract_rename_refusal(uri, content, &span) {
            return Err(refusal);
        }

        if let Some(refusal) =
            self.declared_name_conflict(uri, content, &span, class_rename_fqn.as_deref(), new_name)
        {
            return Err(refusal);
        }

        // Find all references (including the declaration).
        let Some(locations) = self.find_references_for_rename(uri, content, position, true) else {
            return Ok(None);
        };

        if locations.is_empty() {
            return Ok(None);
        }

        // A scope or an accessor is also used under a name the model derives
        // from the method's (`active` for `scopeActive`), and those uses
        // have to follow the rename.
        let magic_rename = match &span.kind {
            SymbolKind::MemberDeclaration { name, .. } => self
                .eloquent_magic_member_at(uri, span.start, name)
                .map(|magic| match magic.use_name_after_rename(new_name) {
                    Some(new_use) => Ok((magic.use_name(), new_use)),
                    None => Err(format!(
                        "`{new_name}` does not follow the naming convention that makes \
                         `{name}` usable as `{}`, so its uses could not be renamed",
                        magic.use_name()
                    )),
                })
                .transpose()?,
            _ => None,
        };

        // The reference finders read one symbol map per file, so each
        // location has to be checked against *that* file's text, not the
        // buffer this request arrived on.
        let magic_use = magic_rename.as_ref().map(|(old_use, _)| old_use.as_str());
        let (resource_locations, mut locations): (Vec<Location>, Vec<Location>) = locations
            .into_iter()
            .partition(|location| self.is_resource_uri(location.uri.as_str()));
        // A shared binding must keep configuring the other parameter as well.
        for location in &resource_locations {
            let uri = location.uri.as_str();
            if let Some(content) = self.reference_file_content_arc(uri)
                && let Some(SymbolSpan {
                    kind:
                        SymbolKind::ServiceArgument {
                            name,
                            targets,
                            native_type,
                        },
                    ..
                }) = self.lookup_symbol_at_position(uri, &content, location.range.start)
                && self
                    .service_argument_declarations(uri, &name, &targets, native_type)
                    .len()
                    > 1
            {
                return Err(format!(
                    "The service binding `${name}` configures several parameters. Split the binding before renaming this parameter."
                ));
            }
        }
        if !self.rename_locations_verified(&span.kind, magic_use, &locations) {
            return Ok(None);
        }
        // A YAML/XML occurrence rides along with the PHP rename, so one the
        // resource index no longer matches is left out on its own rather
        // than cancelling every PHP edit with it.
        locations.extend(resource_locations.into_iter().filter(|location| {
            self.rename_locations_verified(&span.kind, None, std::slice::from_ref(location))
        }));

        // A function is named three different ways across its references,
        // and only one of them is the plain new name.  The old short name
        // comes from the resolved FQN rather than from the text under the
        // cursor, which is the alias itself when the rename is started
        // from an aliased call.
        // PHP matches function names case-insensitively and constant
        // names case-sensitively, so `BAR()` is a reference to `bar` but
        // `bar` is not a use of `BAR`.
        let import_aware_target = match &span.kind {
            SymbolKind::FunctionCall { name, .. } => {
                Some((self.function_fqn_at(uri, span.start, name), true))
            }
            SymbolKind::ConstantReference { name, .. } => {
                Some((self.constant_fqn_at(uri, span.start, name), false))
            }
            _ => None,
        };
        if let Some((ref fqn, is_function)) = import_aware_target
            && let Some(refusal) =
                self.captured_name_conflict(uri, content, &locations, fqn, new_name, is_function)
        {
            return Err(refusal);
        }
        let import_aware_target = import_aware_target
            .map(|(fqn, is_function)| (crate::util::short_name(&fqn).to_string(), is_function));

        // Determine whether this is a property rename.  Properties are
        // special because the `$` prefix is part of the declaration but
        // usage sites via `->` or `?->` don't include it.  A label is in the
        // same case: it names a parameter, or the property a parameter
        // promotes, without the `$` the declaration carries, so it goes
        // through the per-site spelling below rather than being called a
        // property rename it is not.
        let is_property = self.is_property_rename(&span.kind, uri, &span);
        let is_variable = matches!(
            &span.kind,
            SymbolKind::Variable { .. }
                | SymbolKind::CompactVariable { .. }
                | SymbolKind::NamedArgument { .. }
        ) && !is_property;

        if is_variable || is_property {
            let refusal = self
                .variable_name_conflict(&locations, new_name)
                .or_else(|| {
                    matches!(span.kind, SymbolKind::NamedArgument { .. })
                        .then(|| self.promoted_property_conflict(&locations, new_name))
                        .flatten()
                });
            if let Some(refusal) = refusal {
                return Err(refusal);
            }
        }

        // For class renames, delegate to the specialised handler that
        // understands `use` statements, aliases, and collisions.
        if let Some(ref fqn) = class_rename_fqn {
            if new_name.contains('\\') {
                return self.build_class_move_edit(fqn, new_name, &locations);
            }
            return Ok(self.build_class_rename_edit(fqn, new_name, &locations));
        }

        // Build the workspace edit.  Group text edits by document URI.
        let mut changes: HashMap<Uri, Vec<TextEdit>> = HashMap::new();

        for location in &locations {
            let loc_uri_str = location.uri.to_string();

            // For each reference location, we need the file content to
            // inspect what text is at that range.  A template's locations
            // index the virtual PHP it lowers to, which is what the
            // request's own buffer already holds for it.
            let loc_content = if loc_uri_str == uri {
                Some(content.to_string())
            } else {
                self.reference_file_content(&loc_uri_str)
            };

            // An import names the function qualified (`use function
            // Foo\bar;`) and an aliased call does not name it at all, so
            // neither can take the new name as written.  A location that
            // yields no text is one an alias keeps naming under its own
            // name, and editing it would break a file that compiles.
            if let Some((ref old_short, case_insensitive)) = import_aware_target {
                if let Some(text) = import_aware_edit_text(
                    loc_content.as_deref(),
                    location.range,
                    old_short,
                    new_name,
                    case_insensitive,
                ) {
                    changes
                        .entry(location.uri.clone())
                        .or_default()
                        .push(TextEdit {
                            range: location.range,
                            new_text: text,
                        });
                }
                continue;
            }

            let edit_text = if is_variable {
                let bare_name = new_name.strip_prefix('$').unwrap_or(new_name);
                let loc_symbol = loc_content.as_deref().and_then(|c| {
                    self.lookup_symbol_at_position(&loc_uri_str, c, location.range.start)
                });
                match loc_symbol {
                    Some(crate::symbol_map::SymbolSpan {
                        kind: SymbolKind::CompactVariable { .. },
                        ..
                    }) => bare_name.to_string(),
                    // A parameter named at a call site is written without the
                    // `$` its declaration carries.
                    Some(crate::symbol_map::SymbolSpan {
                        kind: SymbolKind::NamedArgument { .. },
                        ..
                    }) => bare_name.to_string(),
                    // A rename started at a label reaches a promoted property's
                    // accesses too, and those spell the name bare.
                    Some(crate::symbol_map::SymbolSpan {
                        kind: SymbolKind::MemberAccess { .. },
                        ..
                    }) => bare_name.to_string(),
                    _ if loc_content.as_deref().is_some_and(|content| {
                        range_text(content, location.range)
                            .is_some_and(|text| !text.starts_with('$'))
                    }) =>
                    {
                        bare_name.to_string()
                    }
                    _ => {
                        if new_name.starts_with('$') {
                            new_name.to_string()
                        } else {
                            format!("${}", new_name)
                        }
                    }
                }
            } else if is_property {
                // Properties: the reference may or may not include `$`.
                // Check the actual source text at the location to decide.
                let has_dollar = loc_content.as_ref().is_some_and(|c| {
                    let start_off =
                        crate::text_position::position_to_byte_offset(c, location.range.start);
                    c.as_bytes().get(start_off) == Some(&b'$')
                });
                let bare_name = new_name.strip_prefix('$').unwrap_or(new_name);
                if has_dollar {
                    format!("${}", bare_name)
                } else {
                    bare_name.to_string()
                }
            } else if let Some((old_use, new_use)) = &magic_rename
                && loc_content
                    .as_deref()
                    .and_then(|c| range_text(c, location.range))
                    .is_some_and(|text| text == old_use.as_str())
            {
                new_use.clone()
            } else {
                new_name.to_string()
            };

            let text_edit = TextEdit {
                range: location.range,
                new_text: edit_text,
            };

            changes
                .entry(location.uri.clone())
                .or_default()
                .push(text_edit);
        }

        // A template's references were found in the virtual PHP it lowers
        // to, so its edits still have to come back to the template's own
        // coordinates.
        for (loc_uri, edits) in &mut changes {
            self.translate_template_edits(loc_uri.as_str(), edits);
        }
        changes.retain(|_, edits| !edits.is_empty());

        // A template's files move with it.
        if let Some((crate::symbol_map::StringKeyKind::MagentoTemplate, key)) = magento_key {
            return self
                .magento_template_rename_edit(key, new_name, changes)
                .map(Some);
        }

        Ok(Some(multi_file_edit(changes)))
    }

    /// Whether the symbol at `position` is a Magento name renamed as a
    /// string key, in the XML as in the PHP.
    fn is_magento_key_at(&self, uri: &str, content: &str, position: Position) -> bool {
        matches!(
            self.lookup_symbol_at_position(uri, content, position),
            Some(SymbolSpan {
                kind: SymbolKind::StringKey { kind, .. },
                ..
            }) if crate::magento::rename::is_renamed_as_key(kind)
        )
    }

    fn handle_framework_prepare_rename(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<PrepareRenameResult> {
        let Some(reference) = self.framework_reference_at_position(uri, content, position) else {
            return self.resource_member_prepare_rename(uri, content, position);
        };
        let (start, end, placeholder) = match reference.kind {
            FrameworkReferenceKind::Class { fqn } => {
                let source = content.get(reference.start as usize..reference.end as usize)?;
                let (start, end) = short_segment_range(source, reference.start);
                (start, end, crate::util::short_name(&fqn).to_string())
            }
            FrameworkReferenceKind::Method { member_name, .. } => {
                (reference.start, reference.end, member_name)
            }
            FrameworkReferenceKind::Namespace { prefix } => {
                let source = content.get(reference.start as usize..reference.end as usize)?;
                let cursor = position_to_byte_offset(content, position) as u32;
                let (segment_idx, start, end) =
                    namespace_segment_range_at_offset(source, reference.start, cursor)?;
                let placeholder = prefix
                    .split('\\')
                    .nth(segment_idx)
                    .unwrap_or(prefix.as_str())
                    .to_string();
                (start, end, placeholder)
            }
            FrameworkReferenceKind::Path { .. } => return None,
        };

        Some(PrepareRenameResult::PrepareRenamePlaceholder(
            PrepareRenamePlaceholder {
                range: Range {
                    start: offset_to_position(content, start as usize),
                    end: offset_to_position(content, end as usize),
                },
                placeholder,
            },
        ))
    }

    /// Rename the PHP symbol a Symfony or Doctrine resource names.
    ///
    /// A class or controller action is renamed from its PHP declaration, the
    /// one go-to-definition lands on, so starting the rename in the resource
    /// or in the PHP file produces the same edits: the PHP ones, and the
    /// resource ones the framework index rewrites in each document's own
    /// spelling.  A namespace-prefix service key renames the namespace
    /// segment under the cursor.
    fn handle_framework_rename(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        new_name: &str,
    ) -> RenameOutcome {
        let Some(reference) = self.framework_reference_at_position(uri, content, position) else {
            if self
                .resource_member_prepare_rename(uri, content, position)
                .is_none()
            {
                return Ok(None);
            }
            let Some((target_uri, target_content, target_position)) =
                self.framework_rename_target(uri, content, position)
            else {
                return Ok(None);
            };
            return self.handle_rename(&target_uri, &target_content, target_position, new_name);
        };

        match reference.kind {
            FrameworkReferenceKind::Class { .. } | FrameworkReferenceKind::Method { .. } => {
                let Some((target_uri, target_content, target_position)) =
                    self.framework_rename_target(uri, content, position)
                else {
                    return Ok(None);
                };
                self.handle_rename(&target_uri, &target_content, target_position, new_name)
            }
            FrameworkReferenceKind::Namespace { prefix } => {
                let cursor = position_to_byte_offset(content, position) as u32;
                let Some((segment_idx, _start, _end)) = content
                    .get(reference.start as usize..reference.end as usize)
                    .and_then(|source| {
                        namespace_segment_range_at_offset(source, reference.start, cursor)
                    })
                else {
                    return Ok(None);
                };
                self.build_namespace_rename_edit(&prefix, segment_idx, new_name)
            }
            FrameworkReferenceKind::Path { .. } => Ok(None),
        }
    }

    /// The range and name of the property a resource's symbol map records
    /// under the cursor, which a validation mapping names by its bare name,
    /// or of the method a Magento file names beside its class, so the PHP
    /// rename's edit is written over it as it stands.
    fn resource_member_prepare_rename(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<PrepareRenameResult> {
        let span = self.lookup_symbol_at_position(uri, content, position)?;
        let SymbolKind::MemberAccess {
            subject_text: crate::symbol_map::SubjectText::Owned { .. },
            member_name,
            is_method_call,
            ..
        } = &span.kind
        else {
            return None;
        };
        // A method is one only where a Magento file names it beside its
        // class, which writes it bare.
        if *is_method_call && !self.reads_magento_xml_names(uri) {
            return None;
        }
        if content.get(span.start as usize..span.end as usize) != Some(member_name.as_str()) {
            return None;
        }
        Some(PrepareRenameResult::PrepareRenamePlaceholder(
            PrepareRenamePlaceholder {
                range: Range {
                    start: offset_to_position(content, span.start as usize),
                    end: offset_to_position(content, span.end as usize),
                },
                placeholder: member_name.to_string(),
            },
        ))
    }

    /// The PHP declaration a resource occurrence names, resolved the way
    /// go-to-definition resolves it, as the file, its text, and the position
    /// of the declared name.
    fn framework_rename_target(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<(String, String, Position)> {
        let target = self
            .resolve_resource_symbol_definition(content, position)
            .or_else(|| {
                let mut definitions = self.resolve_resource_definition(uri, content, position);
                (definitions.len() == 1).then(|| definitions.remove(0))
            })
            .or_else(|| {
                let mut definitions = self.resolve_definition(uri, content, position);
                (definitions.len() == 1).then(|| definitions.remove(0))
            })?;
        let target_uri = target.uri.to_string();
        if self.is_resource_uri(&target_uri) {
            return None;
        }
        let target_content = self.get_file_content(&target_uri)?;

        // A class's definition sits on its `class` keyword; the rename has
        // to start on the name that follows it.
        let offset = position_to_byte_offset(&target_content, target.range.start) as u32;
        let symbol_map = self.symbol_map_for(&target_uri)?;
        let name_start = symbol_map
            .spans
            .iter()
            .find(|span| span.start <= offset && offset < span.end)
            .or_else(|| {
                symbol_map.spans.iter().find(|span| {
                    span.start >= offset && matches!(span.kind, SymbolKind::ClassDeclaration { .. })
                })
            })?
            .start;
        let target_position = offset_to_position(&target_content, name_start as usize);
        Some((target_uri, target_content, target_position))
    }

    /// Whether the property access `span` of the file at `uri` reads a
    /// property that exists only through a framework's magic: an Eloquent
    /// column or cast, a Drupal field or field item property.  It is also
    /// named where it is declared (a migration, `$casts`, a field storage
    /// file) and by string keys (`where('title', …)`, `get('body')`), none
    /// of which a property rename edits.
    fn is_magic_property_access(&self, uri: &str, content: &str, span: &SymbolSpan) -> bool {
        let SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static: false,
            is_method_call: false,
            ..
        } = &span.kind
        else {
            return false;
        };
        let Some(source) = self.symbol_map_source(uri, content) else {
            return false;
        };
        let subject = subject_text.as_str(source);
        let ctx = self.file_context_at(uri, span.start);
        let loaders = self.file_loaders(&ctx);
        let class_loader = loaders.resolved_class_loader();
        crate::type_engine::resolver::resolve_target_classes(
            subject,
            crate::AccessKind::Arrow,
            &loaders.resolution_ctx_at(content, span.start),
        )
        .into_iter()
        .filter_map(|resolved| resolved.class_info)
        .any(|class| {
            let is_magic = |class: &crate::types::ClassInfo| {
                class.properties.iter().any(|property| {
                    property.name == member_name.as_str() && property.is_declared_outside_php()
                })
            };
            // A Drupal field's item list comes resolved for its type
            // arguments, a model without its virtual members.
            is_magic(&class)
                || is_magic(&crate::virtual_members::resolve_class_fully_cached(
                    &class,
                    class_loader,
                    &self.resolved_class_cache,
                ))
        })
    }

    /// Whether `kind` is a callback string that names no function: a
    /// Drupal callback naming an invokable class or service, or a name
    /// nothing declares.
    fn is_callback_naming_no_function(&self, kind: &SymbolKind) -> bool {
        matches!(
            kind,
            SymbolKind::FunctionCall {
                name,
                callback: Some(_),
                ..
            } if !self.callback_names_function(name)
        )
    }

    /// Extract the renameable symbol name and its source range.
    ///
    /// Returns `None` for symbols that cannot be renamed.
    fn renameable_symbol_info(
        &self,
        _uri: &str,
        content: &str,
        kind: &SymbolKind,
        start: u32,
        end: u32,
    ) -> Option<(String, Range)> {
        let range = Range {
            start: offset_to_position(content, start as usize),
            end: offset_to_position(content, end as usize),
        };

        match kind {
            SymbolKind::Variable { name } => {
                // Include the `$` prefix in the range — the span already does.
                Some((format!("${}", name), range))
            }
            SymbolKind::CompactVariable { name } => Some((name.to_string(), range)),
            SymbolKind::ClassReference { name, .. } => Some((name.to_string(), range)),
            SymbolKind::ClassDeclaration { name } => Some((name.to_string(), range)),
            // PHP calls its magic methods by name, so `__construct` renamed
            // is no longer a constructor.
            SymbolKind::MemberAccess {
                member_name,
                is_method_call,
                ..
            } => (!(*is_method_call && is_magic_method(member_name)))
                .then(|| (member_name.to_string(), range)),
            SymbolKind::NamedArgument { name, .. } => Some((name.to_string(), range)),
            SymbolKind::MemberDeclaration {
                name, is_method, ..
            } => (!(*is_method && is_magic_method(name))).then(|| (name.to_string(), range)),
            // A callback string's function name, or a constant named in a
            // `defined()` string, keeps the leading `\` that makes it
            // global; the name to edit goes without it.
            SymbolKind::FunctionCall { name, .. } | SymbolKind::ConstantReference { name, .. } => {
                Some((crate::util::strip_fqn_prefix(name).to_string(), range))
            }
            SymbolKind::NamespaceDeclaration { name } => Some((name.to_string(), range)),
            SymbolKind::LaravelMacroString { name } => Some((name.clone(), range)),
            // A pattern does not spell the hooks it matches, and a hook core
            // or a plugin fires keeps the name they fire it under.
            SymbolKind::StringKey {
                kind: crate::symbol_map::StringKeyKind::WordPressHook,
                key,
                ..
            } if !crate::wordpress::is_hook_pattern(key)
                && !self.wordpress_hook_is_external(key) =>
            {
                Some((key.clone(), range))
            }
            // A Magento name is spelled the same wherever it is written, in
            // the XML and in PHP, and renamed where the project declares it.
            SymbolKind::StringKey { kind, key, .. }
                if crate::magento::rename::is_renamed_as_key(*kind)
                    && self.magento_key_renameable(*kind, key) =>
            {
                Some((
                    crate::magento::rename::renamed_part(*kind, key).to_string(),
                    range,
                ))
            }
            SymbolKind::SelfStaticParent { .. } => None,
            SymbolKind::StringKey { .. }
            | SymbolKind::CommandOwnParam { .. }
            | SymbolKind::Keyword
            | SymbolKind::CastType
            | SymbolKind::ServiceArgument { .. }
            | SymbolKind::Comment => None,
        }
    }

    /// Check whether the symbol under the cursor is defined in an
    /// installed package: a vendor file that `[indexing] include` does not
    /// name, or Drupal core or a contributed extension, which Composer
    /// installs into the web root instead.
    ///
    /// We check this by resolving the definition location.  If
    /// [`Self::is_installed_package_uri`] holds for it, the rename is
    /// rejected.
    ///
    /// An accessor Magento generates for an extension attribute is
    /// rejected too: its definition is the attribute's code, which names
    /// the getter and the setter both and is no method name to rewrite.
    fn is_vendor_symbol(&self, uri: &str, content: &str, position: Position) -> bool {
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock().clone();
        let is_magento = self.is_magento_project();

        if vendor_prefixes.is_empty() && !self.is_drupal_project() && !is_magento {
            return false;
        }

        self.resolve_definition(uri, content, position)
            .iter()
            .any(|loc| {
                self.is_installed_package_uri(loc.uri.as_str(), &vendor_prefixes)
                    || (is_magento
                        && crate::magento::extension_attributes::is_extension_attributes_uri(
                            loc.uri.as_str(),
                        ))
            })
    }

    /// Determine whether this rename targets a property (as opposed to
    /// a local variable or other symbol kind).
    fn is_property_rename(
        &self,
        kind: &SymbolKind,
        uri: &str,
        span: &crate::symbol_map::SymbolSpan,
    ) -> bool {
        match kind {
            SymbolKind::MemberAccess { is_method_call, .. } => !is_method_call,
            SymbolKind::MemberDeclaration { .. } => {
                // A MemberDeclaration is a property if it is NOT a method
                // and NOT a class constant.  We check the uri_classes_index to see
                // whether the offset matches a method or constant name.
                let is_method = self
                    .shared_classes_for_uri(uri)
                    .iter()
                    .flat_map(|classes| classes.iter())
                    .flat_map(|c| c.methods.iter())
                    .any(|m| m.name_offset != 0 && m.name_offset == span.start);
                let is_constant = self
                    .shared_classes_for_uri(uri)
                    .iter()
                    .flat_map(|classes| classes.iter())
                    .flat_map(|c| c.constants.iter())
                    .any(|con| con.name_offset != 0 && con.name_offset == span.start);
                !is_method && !is_constant
            }
            SymbolKind::Variable { name } => {
                // Variable spans can represent property declarations,
                // including constructor-promoted properties (tagged
                // VarDefKind::Parameter since the token is also a real
                // parameter, but still declares a class property).
                self.lookup_var_def_kind_at(uri, name, span.start)
                    .is_some_and(|k| k == crate::symbol_map::VarDefKind::Property)
                    || self.is_promoted_property_param(uri, span.start)
            }
            SymbolKind::CompactVariable { .. } => false,
            _ => false,
        }
    }
}

fn is_config_resource_identity(kind: &SymbolKind) -> bool {
    let SymbolKind::StringKey { kind, key, .. } = kind else {
        return false;
    };
    match kind {
        crate::symbol_map::StringKeyKind::ConfigResource(_) => true,
        crate::symbol_map::StringKeyKind::Config => {
            crate::laravel::resource_from_config_key(key).is_some()
        }
        _ => false,
    }
}

#[cfg(all(test, feature = "laravel"))]
mod config_resource_identity_tests {
    use super::*;
    use crate::symbol_map::LaravelConfigResource;
    use crate::symbol_map::StringKeyKind;

    fn string_kind(kind: StringKeyKind, key: &str) -> SymbolKind {
        SymbolKind::StringKey {
            kind,
            key: key.to_string(),
            is_write: false,
            is_optional: false,
        }
    }

    #[test]
    fn only_config_resource_identities_are_held_for_laravel_string_rename() {
        assert!(is_config_resource_identity(&string_kind(
            StringKeyKind::ConfigResource(LaravelConfigResource::CacheStore),
            "redis",
        )));
        assert!(is_config_resource_identity(&string_kind(
            StringKeyKind::Config,
            "cache.stores.redis",
        )));
        assert!(!is_config_resource_identity(&string_kind(
            StringKeyKind::Config,
            "app.name",
        )));
        assert!(!is_config_resource_identity(&string_kind(
            StringKeyKind::View,
            "dashboard",
        )));
        assert!(!is_config_resource_identity(&SymbolKind::Keyword));
    }
}
