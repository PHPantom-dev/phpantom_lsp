//! Remove parameter: drop a parameter of a function or method, and its
//! argument from every call.
//!
//! Offered on a parameter, or on the argument a call passes it, when the
//! body does not read the parameter.  It is the quick fix of the
//! `unused_parameter` diagnostic, and a refactoring everywhere else.  The
//! edit is resolved lazily, since it needs a workspace-wide reference
//! search.
//!
//! The declarations and calls to rewrite are the ones the references index
//! finds for the declaration and for every declaration of the method in
//! its ancestors (a search finds the overrides below a declaration, not the
//! ones above it): every override and implementation in the hierarchy, and
//! every call through any of them; for a constructor, `new` and
//! `parent::__construct()`.  The parameter's `@param` tag goes with it.  A
//! call whose argument cannot be found (one that unpacks its arguments
//! before it) is left alone and counted, and so is a reference the edit
//! cannot follow (a callable string, a first-class callable); the user is
//! told how many.
//!
//! When a call passes the parameter an argument that could have a side
//! effect (a call, an assignment, `new`), the edit is sent with a change
//! annotation that asks the editor to show it for review first, and is
//! refused by a client that cannot.

mod declaration;
mod rewrite;
mod sites;

use std::collections::HashMap;

use tower_lsp_server::gen_lsp_types::*;

use self::declaration::{Declaration, declaration_at};
use self::rewrite::{ByteEdit, param_tag_lines, remove_items, removed_arguments};
use self::sites::{ArgumentAt, CallSite, CursorSite, Found, classify_all, cursor_site};
use super::{CodeActionData, make_code_action_data};
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::diagnostics::unused_parameters::UNUSED_PARAMETER_CODE;
use crate::text_position::{byte_range_to_lsp_range, offset_to_position, position_to_byte_offset};
use crate::types::ClassInfo;

/// The action kind used for the deferred resolve dispatch.
pub(super) const ACTION_KIND: &str = "refactor.removeParameter";

/// The id of the change annotation an edit that needs review carries.
const ANNOTATION_ID: &str = "phpantom.removeParameter";

/// A file the edit reads and rewrites.
struct FileWork {
    content: String,
    declarations: Vec<Declaration>,
    calls: Vec<CallSite>,
}

impl Backend {
    /// Collect the "Remove parameter" action for the parameter, or the
    /// argument, under the cursor.
    pub(crate) fn collect_remove_parameter_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        let offset = position_to_byte_offset(content, params.range.start) as u32;
        let Some(site) = cursor_site(content, offset) else {
            return;
        };

        let (decl_uri, decl_content, name_start, param) = match site {
            CursorSite::Declaration { name_start, param } => {
                (uri.to_string(), None, name_start, Some(param))
            }
            CursorSite::Call {
                callee,
                constructs,
                argument,
            } => {
                let Some((decl_uri, name_start)) =
                    self.call_target(uri, content, callee, constructs)
                else {
                    return;
                };
                let Some(decl_content) = self.get_file_content(&decl_uri) else {
                    return;
                };
                let Some(decl) = declaration_at(&decl_content, name_start) else {
                    return;
                };
                let param = match argument {
                    ArgumentAt::Position(i) => match decl.params.last() {
                        Some(last) if last.variadic => Some(i.min(decl.params.len() - 1)),
                        _ => (i < decl.params.len()).then_some(i),
                    },
                    ArgumentAt::Name(name) => decl.params.iter().position(|p| p.name == name),
                };
                (decl_uri, Some(decl_content), name_start, param)
            }
        };
        let Some(index) = param else {
            return;
        };
        if !self.is_editable_uri(&decl_uri) {
            return;
        }
        let decl_content = decl_content.as_deref().unwrap_or(content);
        let Some(decl) = declaration_at(decl_content, name_start) else {
            return;
        };
        // PHP fixes the signature of every magic method but the constructor.
        if decl.name.starts_with("__") && !decl.is_constructor()
            || decl.refusal(decl_content, index).is_some()
        {
            return;
        }

        // The quick fix of an `unused_parameter` diagnostic on it.
        let diagnostic = (decl_uri == uri)
            .then(|| {
                let (start, end) = decl.params[index].span;
                let span = byte_range_to_lsp_range(content, start, end);
                params.context.diagnostics.iter().find(|diagnostic| {
                    matches!(&diagnostic.code, Some(Code::String(code)) if code == UNUSED_PARAMETER_CODE)
                        && diagnostic.range.start >= span.start
                        && diagnostic.range.end <= span.end
                })
            })
            .flatten();

        let extra = serde_json::json!({
            "declUri": decl_uri,
            "declOffset": decl.name_start,
            "index": index,
        });
        out.push(CodeActionResponse::CodeAction(CodeAction {
            title: format!("Remove parameter `${}`", decl.params[index].name),
            kind: Some(if diagnostic.is_some() {
                CodeActionKind::QuickFix
            } else {
                CodeActionKind::RefactorRewrite
            }),
            diagnostics: diagnostic.map(|d| vec![d.clone()]),
            edit: None,
            command: None,
            is_preferred: diagnostic.map(|_| true),
            disabled: None,
            data: Some(make_code_action_data(
                ACTION_KIND,
                uri,
                &params.range,
                extra,
            )),
            tags: None,
        }));
    }

    /// The declaration a call at `callee` calls: its file and the offset of
    /// its name.  A `new` calls the constructor of the class it names, or
    /// of the nearest ancestor that declares one.
    fn call_target(
        &self,
        uri: &str,
        content: &str,
        callee: usize,
        constructs: bool,
    ) -> Option<(String, usize)> {
        let position = offset_to_position(content, callee);
        let locations = self.resolve_definition(uri, content, position);
        let [location] = locations.as_slice() else {
            return None;
        };
        let target_uri = location.uri.to_string();
        if !self.is_editable_uri(&target_uri) {
            return None;
        }
        let target_content = self.get_file_content(&target_uri)?;
        let offset = position_to_byte_offset(&target_content, location.range.start);
        if !constructs {
            return Some((target_uri, offset));
        }
        let class = self.class_at_offset(&target_uri, offset as u32)?;
        self.constructor_declaration(&class, &target_uri)
    }

    fn constructor_declaration(&self, class: &ClassInfo, uri: &str) -> Option<(String, usize)> {
        let own = |class: &ClassInfo| {
            class
                .methods
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case("__construct") && m.name_offset != 0)
                .map(|m| m.name_offset as usize)
        };
        if let Some(offset) = own(class) {
            return Some((uri.to_string(), offset));
        }
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        for (fqn, ancestor) in crate::inheritance::ancestors(class, &class_loader) {
            if let Some(offset) = own(&ancestor) {
                return Some((self.find_class_file_uri(&fqn, uri)?, offset));
            }
        }
        None
    }

    /// Whether the edit may write to `uri`: a file of the project, not one
    /// Composer installed.
    pub(crate) fn is_editable_uri(&self, uri: &str) -> bool {
        if crate::util::uri_to_path(uri).is_none()
            || self.is_php_template(uri)
            || self.is_resource_uri(uri)
        {
            return false;
        }
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock();
        !self.is_installed_package_uri(uri, &vendor_prefixes)
    }

    /// Resolve a "Remove parameter" action into its workspace edit.  A
    /// removal that cannot be made is explained to the user instead.
    pub(crate) fn resolve_remove_parameter(&self, data: &CodeActionData) -> Option<WorkspaceEdit> {
        match self.remove_parameter_edit(data) {
            Ok(edit) => Some(edit),
            Err(message) => {
                self.show_message_detached(
                    MessageType::Warning,
                    format!("Remove parameter: {message}"),
                );
                None
            }
        }
    }

    fn remove_parameter_edit(&self, data: &CodeActionData) -> Result<WorkspaceEdit, String> {
        const STALE: &str = "the declaration changed since the action was offered";
        let decl_uri = data.extra["declUri"].as_str().ok_or(STALE)?;
        let decl_offset = data.extra["declOffset"].as_u64().ok_or(STALE)? as usize;
        let index = data.extra["index"].as_u64().ok_or(STALE)? as usize;
        let decl_content = self.get_file_content(decl_uri).ok_or(STALE)?;
        let base = declaration_at(&decl_content, decl_offset).ok_or(STALE)?;
        if index >= base.params.len() {
            return Err(STALE.to_string());
        }

        // Every declaration and call the references index ties to this one.
        // A search from a declaration finds the overrides below it, so an
        // override is searched from the declarations above it as well.
        let mut origins = vec![(decl_uri.to_string(), decl_offset)];
        if base.is_method && !base.is_constructor() {
            origins.extend(self.ancestor_declarations(decl_uri, decl_offset, &base.name)?);
        }
        let mut ranges: HashMap<String, Vec<Range>> = HashMap::new();
        for (uri, offset) in &origins {
            let content = if uri == decl_uri {
                decl_content.clone()
            } else {
                self.get_file_content(uri).ok_or(STALE)?
            };
            let at = offset_to_position(&content, *offset);
            ranges
                .entry(uri.clone())
                .or_default()
                .push(Range::new(at, at));
            let locations = self
                .find_references_for_rename(uri, &content, at, true)
                .unwrap_or_default();
            for location in locations {
                ranges
                    .entry(location.uri.to_string())
                    .or_default()
                    .push(location.range);
            }
        }

        let mut skipped = 0usize;
        let mut files: Vec<(String, FileWork)> = Vec::new();
        for (uri, ranges) in ranges {
            // A template, a configuration file, or a file Composer installed
            // is not rewritten; what it calls stays as it is.
            if !self.is_editable_uri(&uri) {
                skipped += ranges.len();
                continue;
            }
            let content = if uri == decl_uri {
                decl_content.clone()
            } else {
                match self.get_file_content(&uri) {
                    Some(content) => content,
                    None => {
                        skipped += ranges.len();
                        continue;
                    }
                }
            };
            let mut offsets: Vec<usize> = ranges
                .iter()
                .map(|range| position_to_byte_offset(&content, range.start))
                .collect();
            offsets.sort_unstable();
            offsets.dedup();
            let mut work = FileWork {
                content: String::new(),
                declarations: Vec::new(),
                calls: Vec::new(),
            };
            for found in classify_all(&content, &offsets) {
                match found {
                    Found::Declaration(decl) => {
                        if !work
                            .declarations
                            .iter()
                            .any(|d| d.name_start == decl.name_start)
                        {
                            work.declarations.push(decl);
                        }
                    }
                    Found::Call(call) => {
                        if !work.calls.iter().any(|c| c.interior == call.interior) {
                            work.calls.push(call);
                        }
                    }
                    Found::Ignored => {}
                    Found::Unhandled => skipped += 1,
                }
            }
            work.content = content;
            files.push((uri, work));
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));

        for (_, work) in &files {
            for decl in &work.declarations {
                if let Some(refusal) = decl.refusal(&work.content, index) {
                    return Err(refusal);
                }
            }
        }

        let mut risky = false;
        let mut changes: Vec<(Uri, Vec<TextEdit>)> = Vec::new();
        for (uri, work) in &files {
            let content = work.content.as_str();
            let mut edits: Vec<TextEdit> = Vec::new();
            let text_edit = |edit: ByteEdit| TextEdit {
                range: byte_range_to_lsp_range(content, edit.start, edit.end),
                new_text: edit.text,
            };
            for decl in &work.declarations {
                let spans: Vec<(usize, usize)> = decl.params.iter().map(|p| p.span).collect();
                edits.extend(
                    remove_items(&spans, &[index], decl.interior)
                        .into_iter()
                        .map(text_edit),
                );
                if let Some(docblock) = &decl.docblock {
                    let lines = param_tag_lines(&docblock.text, &decl.params[index].name);
                    if !lines.is_empty() {
                        edits.push(docblock.remove_lines_edit(content, &lines));
                    }
                }
            }
            for call in &work.calls {
                let Ok(removed) = removed_arguments(&call.args, &base.params, index) else {
                    skipped += 1;
                    continue;
                };
                risky |= removed.iter().any(|&i| call.args[i].has_side_effects);
                let spans: Vec<(usize, usize)> = call.args.iter().map(|arg| arg.span).collect();
                edits.extend(
                    remove_items(&spans, &removed, call.interior)
                        .into_iter()
                        .map(text_edit),
                );
            }
            if edits.is_empty() {
                continue;
            }
            super::sort_edits_by_position(&mut edits);
            if let Some(url) = crate::util::parse_url(uri) {
                changes.push((url, edits));
            }
        }

        let annotations = self.caps().change_annotations;
        if risky && !annotations {
            return Err(format!(
                "a call passes `${}` an argument that may have side effects, and this editor cannot show the edit for review first",
                base.params[index].name
            ));
        }
        if skipped > 0 {
            self.show_message_detached(
                MessageType::Info,
                format!(
                    "Remove parameter: {skipped} {} could not be updated (dynamic calls, callable strings, or unpacked arguments).",
                    if skipped == 1 { "call site" } else { "call sites" }
                ),
            );
        }

        if (risky || skipped > 0) && annotations {
            let mut description = Vec::new();
            if risky {
                description.push("an argument that is dropped may have side effects".to_string());
            }
            if skipped > 0 {
                description.push(format!("{skipped} call sites were left unchanged"));
            }
            return Ok(annotated_edit(changes, description.join("; ")));
        }
        Ok(super::multi_file_edit(changes.into_iter().collect()))
    }

    /// The declarations of the method `method` in the ancestors of the class
    /// declared around `decl_offset`, as file and name offset.  A method
    /// that overrides one outside the project has to keep its signature, so
    /// that refuses the removal.
    fn ancestor_declarations(
        &self,
        decl_uri: &str,
        decl_offset: usize,
        method: &str,
    ) -> Result<Vec<(String, usize)>, String> {
        let Some(class) = self.class_at_offset(decl_uri, decl_offset as u32) else {
            return Ok(Vec::new());
        };
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let parents = |class: &ClassInfo| -> Vec<crate::atom::Atom> {
            class
                .parent_class
                .iter()
                .chain(&class.interfaces)
                .chain(&class.used_traits)
                .copied()
                .collect()
        };
        let mut pending = parents(&class);
        let mut seen = std::collections::HashSet::new();
        let mut found = Vec::new();
        while let Some(fqn) = pending.pop() {
            if !seen.insert(fqn) {
                continue;
            }
            let Some(ancestor) = class_loader(Fqn::new(&fqn)) else {
                continue;
            };
            pending.extend(parents(&ancestor));
            let Some(declared) = ancestor
                .methods
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(method) && !m.is_virtual)
            else {
                continue;
            };
            match self
                .find_class_file_uri(&fqn, decl_uri)
                .filter(|uri| self.is_editable_uri(uri) && declared.name_offset != 0)
            {
                Some(uri) => found.push((uri, declared.name_offset as usize)),
                None => {
                    return Err(format!(
                        "`{method}()` overrides `{}::{method}()`, which is not part of the project",
                        ancestor.name
                    ));
                }
            }
        }
        Ok(found)
    }
}

/// The edit with every text edit carrying a change annotation that asks the
/// editor to show it for review before applying it.
fn annotated_edit(changes: Vec<(Uri, Vec<TextEdit>)>, description: String) -> WorkspaceEdit {
    let id: ChangeAnnotationIdentifier = ANNOTATION_ID.to_string();
    let operations = changes
        .into_iter()
        .map(|(uri, edits)| {
            DocumentChange::TextDocumentEdit(TextDocumentEdit {
                text_document: OptionalVersionedTextDocumentIdentifier {
                    text_document_identifier: TextDocumentIdentifier { uri },
                    version: None,
                },
                edits: edits
                    .into_iter()
                    .map(|text_edit| {
                        Edit::AnnotatedTextEdit(AnnotatedTextEdit {
                            text_edit,
                            annotation_id: id.clone(),
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    let mut annotations = HashMap::new();
    annotations.insert(
        id,
        ChangeAnnotation {
            label: "Remove parameter".to_string(),
            needs_confirmation: Some(true),
            description: Some(description),
        },
    );
    WorkspaceEdit {
        changes: None,
        document_changes: Some(operations),
        change_annotations: Some(annotations),
    }
}
