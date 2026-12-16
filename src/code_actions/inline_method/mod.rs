//! **Inline call** and **Inline all calls** (`refactor.inline`).
//!
//! On a call of a function or method whose body is a list of statements
//! ending in at most one `return`, "Inline call to `name()`" replaces the
//! call with the body: parameters become the arguments, or a local
//! assigned first when an argument could change or run code; `$this`
//! becomes the receiver; the body's variables are renamed where the caller
//! already uses the name; and a name the body writes is qualified where the
//! caller's file reads it differently.  A body with statements before its
//! value can only replace a call that is a statement of its own, the value
//! of a plain assignment, or returned.
//!
//! "Inline all calls to `name()` and remove it" is offered on the
//! declaration and on a call.  It inlines every call the references index
//! finds and deletes the declaration with its docblock, and is refused
//! when any reference is not a call it can inline (a callable string, a
//! first-class callable, a call in a file Composer installed).
//!
//! Neither is offered for a recursive function or method, a generator,
//! one that reads its arguments by position, or one that uses `static::`.
//! A method a subclass overrides is refused when the action is resolved,
//! since finding the subclasses waits for the workspace index.

mod call_site;
mod callee;
mod plan;

use std::collections::{HashMap, HashSet};

use mago_span::HasSpan;
use mago_syntax::cst::{Node, Program, Statement};
use tower_lsp_server::gen_lsp_types::*;

use self::plan::{ByteEdit, CallSite, Callee, Checks, NameKind, NameRef, Receiver};
use super::cursor_context::{FunctionLike, innermost_at};
use super::{CodeActionData, make_code_action_data};
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::diagnostics::undefined_variables::ByRefSite;
use crate::scope_collector::{ByRefCallKind, ByRefResolver};
use crate::text_position::{byte_range_to_lsp_range, offset_to_position, position_to_byte_offset};
use crate::types::{SymbolImports, Visibility};

/// The action kind of inlining the call under the cursor.
pub(super) const CALL_KIND: &str = "refactor.inlineCall";
/// The action kind of inlining every call and removing the declaration.
pub(super) const ALL_KIND: &str = "refactor.inlineAllCalls";

/// How names read at one place in a file: its namespace and imports.
struct NameScope {
    namespace: Option<String>,
    use_map: HashMap<String, String>,
    imports: SymbolImports,
    /// Where the namespace block starts, to tell a file's blocks apart.
    block: usize,
}

impl NameScope {
    fn at(program: &Program<'_>, offset: usize) -> Self {
        let block = program
            .statements
            .iter()
            .find_map(|statement| match statement {
                Statement::Namespace(namespace) => {
                    let span = namespace.span();
                    (span.start.offset as usize <= offset && offset <= span.end.offset as usize)
                        .then_some(namespace)
                }
                _ => None,
            });
        let mut use_map = HashMap::new();
        let mut imports = SymbolImports::default();
        match block {
            Some(namespace) => Backend::extract_use_statements_from_statements(
                namespace.statements().iter(),
                &mut use_map,
                Some(&mut imports),
            ),
            None => Backend::extract_use_statements_from_statements(
                program.statements.iter(),
                &mut use_map,
                Some(&mut imports),
            ),
        }
        Self {
            namespace: block
                .and_then(|n| n.name.as_ref())
                .map(|name| crate::atom::bytes_to_str(name.value()).to_string())
                .filter(|name| !name.is_empty()),
            use_map,
            imports,
            block: block.map_or(0, |n| n.span().start.offset as usize),
        }
    }
}

/// What the cursor is on.
enum Site {
    /// A call: the span of the name it calls.
    Call(usize, usize),
    /// The name of a function or method declaration.
    Declaration(usize),
}

fn site_at(program: &Program<'_>, offset: u32) -> Option<Site> {
    if let Some((start, end)) = call_site::call_name_at(program, offset) {
        return Some(Site::Call(start, end));
    }
    innermost_at(program, offset, |node| {
        let name = match FunctionLike::of(node)? {
            FunctionLike::Function(f) => f.name.span,
            FunctionLike::Method(m) => m.name.span,
            _ => return None,
        };
        (name.start.offset <= offset && offset <= name.end.offset)
            .then_some(Site::Declaration(name.start.offset as usize))
    })
}

/// A declaration, read and analysed.
struct Target {
    uri: String,
    content: String,
    callee: Callee,
}

impl Backend {
    /// Collect the "Inline call" and "Inline all calls" actions for the call
    /// or declaration under the cursor.
    pub(crate) fn collect_inline_method_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        let offset = position_to_byte_offset(content, params.range.start) as u32;
        let Some(site) =
            crate::parser::with_parsed_program(content, "inline_method", |p, _| site_at(p, offset))
        else {
            return;
        };

        let target = match site {
            Site::Call(start, end) => {
                let Some((decl_uri, decl_offset)) = self.call_declaration(uri, content, end) else {
                    return;
                };
                let Ok(target) = self.inline_target(&decl_uri, decl_offset) else {
                    return;
                };
                let offered = self
                    .plan_inline(&target, uri, content, start, false, &mut HashSet::new())
                    .is_ok();
                if offered {
                    out.push(inline_action(
                        format!("Inline call to `{}()`", target.callee.name),
                        CALL_KIND,
                        uri,
                        params,
                        serde_json::json!({}),
                    ));
                }
                target
            }
            Site::Declaration(name_start) => {
                if !self.is_inlinable_uri(uri) {
                    return;
                }
                let Ok(target) = self.inline_target(uri, name_start) else {
                    return;
                };
                target
            }
        };

        if self.can_remove_declaration(&target, false).is_ok() {
            let what = if target.callee.is_method() {
                "method"
            } else {
                "function"
            };
            out.push(inline_action(
                format!(
                    "Inline all calls to `{}()` and remove the {what}",
                    target.callee.name
                ),
                ALL_KIND,
                uri,
                params,
                serde_json::json!({
                    "declUri": target.uri,
                    "declOffset": target.callee.name_start,
                }),
            ));
        }
    }

    /// The declaration the call whose name ends at `name_end` calls: its
    /// file and the offset of its name, when it is in the project.
    fn call_declaration(
        &self,
        uri: &str,
        content: &str,
        name_end: usize,
    ) -> Option<(String, usize)> {
        // Definition lookup reads the last segment of a qualified name.
        let position = offset_to_position(content, name_end.saturating_sub(1));
        let locations = self.resolve_definition(uri, content, position);
        let [location] = locations.as_slice() else {
            return None;
        };
        let target_uri = location.uri.to_string();
        if !self.is_inlinable_uri(&target_uri) {
            return None;
        }
        let target_content = if target_uri == uri {
            content.to_string()
        } else {
            self.get_file_content(&target_uri)?
        };
        let offset = position_to_byte_offset(&target_content, location.range.start);
        Some((target_uri, offset))
    }

    /// Read and analyse the declaration whose name starts at `name_start`.
    fn inline_target(&self, decl_uri: &str, name_start: usize) -> Result<Target, String> {
        const STALE: &str = "the declaration changed since the action was offered";
        let content = self.get_file_content(decl_uri).ok_or(STALE)?;
        let ctx = self.file_context_at(decl_uri, name_start as u32);
        let symbol_map = self.symbol_map_for(decl_uri).unwrap_or_default();
        let site = ByRefSite {
            file_ctx: &ctx,
            at: name_start as u32,
            content: &content,
            symbol_map: &symbol_map,
        };
        let resolver: ByRefResolver<'_> =
            &|call_kind: &ByRefCallKind<'_>, enclosing: Option<&str>| {
                self.resolve_by_ref_positions(call_kind, enclosing, &site)
            };
        let callee = crate::parser::with_parsed_program(&content, "inline_method", |p, text| {
            Some(Callee::analyse(p, text, name_start, Some(resolver)))
        })
        .ok_or(STALE)??;
        Ok(Target {
            uri: decl_uri.to_string(),
            content,
            callee,
        })
    }

    /// Whether an inline may write to `uri`: a file of the project, not a
    /// template or one Composer installed.
    fn is_inlinable_uri(&self, uri: &str) -> bool {
        if crate::util::uri_to_path(uri).is_none()
            || self.is_php_template(uri)
            || self.is_resource_uri(uri)
        {
            return false;
        }
        let vendor_prefixes = self.workspace.vendor_uri_prefixes.lock();
        !self.is_installed_package_uri(uri, &vendor_prefixes)
    }

    /// Whether a subclass declares its own `method` of the class declared
    /// around `offset` in `uri`.  Waits for the workspace index, so that
    /// every subclass is seen.
    fn is_overridden(&self, uri: &str, offset: usize, method: &str) -> bool {
        let Some(class) = self.class_at_offset(uri, offset as u32) else {
            return true;
        };
        let fqn = class.fqn();
        let ctx = self.file_context(uri);
        let class_loader = self.resolved_class_loader(&ctx);
        let short = crate::util::short_name(&fqn);
        self.find_implementors(short, &fqn, &class_loader, true, false, false)
            .iter()
            .any(|sub| {
                sub.fqn() != fqn
                    && sub
                        .methods
                        .iter()
                        .any(|m| m.name.eq_ignore_ascii_case(method) && !m.is_virtual)
            })
    }

    /// Whether every member `members` names is public on the class declared
    /// around `offset` in `uri`.
    fn members_are_public(&self, uri: &str, offset: usize, members: &[String]) -> bool {
        let Some(class) = self.class_at_offset(uri, offset as u32) else {
            return false;
        };
        let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
            &class,
            &|name: Fqn<'_>| self.find_or_load_class(&name),
            Some(&self.resolved_class_cache),
        );
        members.iter().all(|member| {
            merged
                .get_method_ci(member)
                .map(|m| m.visibility == Visibility::Public)
                .or_else(|| {
                    merged
                        .get_property(member)
                        .map(|p| p.visibility == Visibility::Public)
                })
                .unwrap_or(false)
        })
    }

    /// The edits inlining the call whose name starts at `name_start` in
    /// `uri`, in that file's text.  `complete` also checks for subclasses,
    /// which needs the whole workspace and is left to the resolve: the
    /// actions are asked for on every cursor move.
    fn plan_inline(
        &self,
        target: &Target,
        uri: &str,
        content: &str,
        name_start: usize,
        complete: bool,
        introduced: &mut HashSet<String>,
    ) -> Result<Vec<ByteEdit>, String> {
        let callee = &target.callee;
        let (call, caller_scope) =
            crate::parser::with_parsed_program(content, "inline_method", |p, text| {
                CallSite::at(p, text, name_start).map(|call| (call, NameScope::at(p, name_start)))
            })
            .ok_or("the reference is not a call")?;
        if call.is_method != callee.is_method() {
            return Err("the reference is not a call".into());
        }

        if let Some(method) = &callee.method
            && !method.sealed
            && call.polymorphic
            && complete
            && self.is_overridden(&target.uri, callee.name_start, &callee.name)
        {
            return Err(format!("a subclass overrides `{}()`", callee.name));
        }

        let same_file = target.uri == uri;
        let same_class = callee.is_method()
            && match (
                self.class_at_offset(&target.uri, callee.name_start as u32),
                self.class_at_offset(uri, name_start as u32),
            ) {
                (Some(decl), Some(caller)) => decl.fqn() == caller.fqn(),
                _ => false,
            };
        let this_members_public = !matches!(call.receiver, Receiver::Variable(_))
            || same_class
            || self.members_are_public(&target.uri, callee.name_start, &callee.this_members);

        let decl_scope =
            crate::parser::with_parsed_program(&target.content, "inline_method", |p, _| {
                Some(NameScope::at(p, callee.name_start))
            })
            .ok_or("the declaration changed since the action was offered")?;
        let same_names = same_file && decl_scope.block == caller_scope.block;
        let qualify = |name: &NameRef| {
            if same_names {
                None
            } else {
                self.qualified_name(name, &decl_scope, &caller_scope)
            }
        };
        let checks = Checks {
            same_class,
            same_file,
            this_members_public,
            qualify: &qualify,
        };
        plan::plan(callee, &target.content, &call, content, &checks, introduced)
    }

    /// How `name`, written in the body under `decl`, has to be written
    /// under `caller` to mean the same: `None` when it already does.
    fn qualified_name(
        &self,
        name: &NameRef,
        decl: &NameScope,
        caller: &NameScope,
    ) -> Option<String> {
        let text = name.text.as_str();
        if text.starts_with('\\') {
            return None;
        }
        let (there, here) = match name.kind {
            NameKind::Class => {
                let resolve = |scope: &NameScope| {
                    crate::names::resolve_to_fqn(text, &scope.use_map, &scope.namespace)
                };
                let (there, here) = (resolve(decl), resolve(caller));
                if there.eq_ignore_ascii_case(&here) {
                    return None;
                }
                (there, here)
            }
            NameKind::Function => {
                let resolve = |scope: &NameScope| {
                    let (fqn, fallback) = crate::names::function_lookup_names(
                        text,
                        &scope.use_map,
                        &scope.imports.functions,
                        &scope.namespace,
                    );
                    match fallback {
                        Some(global)
                            if !self.has_indexed_function(&fqn)
                                && self.find_or_load_function(&[&fqn]).is_none() =>
                        {
                            global.to_string()
                        }
                        _ => fqn,
                    }
                };
                (resolve(decl), resolve(caller))
            }
            NameKind::Constant => {
                let resolve = |scope: &NameScope| {
                    if text.contains('\\') {
                        return crate::names::resolve_to_fqn(
                            text,
                            &scope.use_map,
                            &scope.namespace,
                        );
                    }
                    if let Some(fqn) = scope.imports.constants.get(text) {
                        return fqn.clone();
                    }
                    match &scope.namespace {
                        Some(ns) => {
                            let namespaced = format!("{ns}\\{text}");
                            if self.lookup_global_constant(&namespaced).is_some() {
                                namespaced
                            } else {
                                text.to_string()
                            }
                        }
                        None => text.to_string(),
                    }
                };
                (resolve(decl), resolve(caller))
            }
        };
        (!there.eq_ignore_ascii_case(&here)).then(|| format!("\\{there}"))
    }

    /// Whether the declaration can go once its calls are inlined: a method
    /// nothing overrides and that overrides nothing.  `complete` also checks
    /// for subclasses, as in [`plan_inline`](Self::plan_inline).
    fn can_remove_declaration(&self, target: &Target, complete: bool) -> Result<(), String> {
        let callee = &target.callee;
        let Some(method) = &callee.method else {
            return Ok(());
        };
        let name = &callee.name;
        let Some(class) = self.class_at_offset(&target.uri, callee.name_start as u32) else {
            return Err("the declaration changed since the action was offered".into());
        };
        let class_loader = |fqn: Fqn<'_>| self.find_or_load_class(&fqn);
        for (_, ancestor) in crate::inheritance::ancestors(&class, &class_loader) {
            if ancestor
                .methods
                .iter()
                .any(|m| m.name.eq_ignore_ascii_case(name) && !m.is_virtual)
            {
                return Err(format!(
                    "`{name}()` overrides `{}::{name}()`",
                    ancestor.name
                ));
            }
        }
        if complete && !method.sealed && self.is_overridden(&target.uri, callee.name_start, name) {
            return Err(format!("a subclass overrides `{name}()`"));
        }
        Ok(())
    }

    /// Resolve an "Inline call" action into its edit.
    pub(crate) fn resolve_inline_call(
        &self,
        data: &CodeActionData,
        content: &str,
    ) -> Option<WorkspaceEdit> {
        let result = (|| -> Result<WorkspaceEdit, String> {
            const STALE: &str = "the call changed since the action was offered";
            let offset = position_to_byte_offset(content, data.range.start) as u32;
            let site = crate::parser::with_parsed_program(content, "inline_method", |p, _| {
                site_at(p, offset)
            });
            let Some(Site::Call(start, end)) = site else {
                return Err(STALE.into());
            };
            let (decl_uri, decl_offset) = self
                .call_declaration(&data.uri, content, end)
                .ok_or(STALE)?;
            let target = self.inline_target(&decl_uri, decl_offset)?;
            let edits = self.plan_inline(
                &target,
                &data.uri,
                content,
                start,
                true,
                &mut HashSet::new(),
            )?;
            let url = crate::util::parse_url(&data.uri).ok_or(STALE)?;
            Ok(super::single_file_edit(url, text_edits(content, edits)))
        })();
        self.report_inline_result(result)
    }

    /// Resolve an "Inline all calls" action into its edit.
    pub(crate) fn resolve_inline_all_calls(&self, data: &CodeActionData) -> Option<WorkspaceEdit> {
        let result = self.inline_all_calls_edit(data);
        self.report_inline_result(result)
    }

    fn report_inline_result(&self, result: Result<WorkspaceEdit, String>) -> Option<WorkspaceEdit> {
        match result {
            Ok(edit) => Some(edit),
            Err(message) => {
                self.show_message_detached(MessageType::Warning, format!("Inline: {message}"));
                None
            }
        }
    }

    fn inline_all_calls_edit(&self, data: &CodeActionData) -> Result<WorkspaceEdit, String> {
        const STALE: &str = "the declaration changed since the action was offered";
        let decl_uri = data.extra["declUri"].as_str().ok_or(STALE)?;
        let decl_offset = data.extra["declOffset"].as_u64().ok_or(STALE)? as usize;
        let target = self.inline_target(decl_uri, decl_offset)?;
        self.can_remove_declaration(&target, true)?;
        let name = target.callee.name.clone();

        let at = offset_to_position(&target.content, decl_offset);
        let locations = self
            .find_references_for_rename(decl_uri, &target.content, at, false)
            .unwrap_or_default();
        let mut offsets: HashMap<String, Vec<Range>> = HashMap::new();
        for location in locations {
            offsets
                .entry(location.uri.to_string())
                .or_default()
                .push(location.range);
        }
        offsets.entry(decl_uri.to_string()).or_default();

        let mut calls = 0usize;
        let mut changes: HashMap<Uri, Vec<TextEdit>> = HashMap::new();
        for (uri, ranges) in offsets {
            let content = if uri == decl_uri {
                target.content.clone()
            } else {
                if !self.is_inlinable_uri(&uri) {
                    return Err(format!(
                        "`{name}()` is used in a file that cannot be edited"
                    ));
                }
                self.get_file_content(&uri).ok_or(STALE)?
            };
            let mut starts: Vec<usize> = ranges
                .iter()
                .map(|range| position_to_byte_offset(&content, range.start))
                .collect();
            starts.sort_unstable();
            starts.dedup();

            let mut edits: Vec<ByteEdit> = Vec::new();
            let mut introduced = HashSet::new();
            for start in starts {
                if is_import_or_comment(&content, start) {
                    continue;
                }
                let planned = self
                    .plan_inline(&target, &uri, &content, start, true, &mut introduced)
                    .map_err(|reason| {
                        let line = offset_to_position(&content, start).line + 1;
                        format!(
                            "the call at {}:{line} cannot be inlined: {reason}",
                            short_path(&uri)
                        )
                    })?;
                calls += 1;
                edits.extend(planned);
            }
            if uri == decl_uri {
                let (from, to) = plan::declaration_removal(&target.content, target.callee.whole);
                edits.push(ByteEdit {
                    start: from,
                    end: to,
                    text: String::new(),
                });
            }
            edits.sort_by_key(|edit| (edit.start, edit.end));
            if edits.windows(2).any(|w| w[1].start < w[0].end) {
                return Err(format!(
                    "two calls of `{name}()` overlap, as when one is an argument of the other"
                ));
            }
            let url = crate::util::parse_url(&uri).ok_or(STALE)?;
            changes.insert(url, text_edits(&content, edits));
        }
        if calls == 0 {
            return Err(format!("`{name}()` is never called"));
        }
        Ok(super::multi_file_edit(changes))
    }
}

/// Whether the reference at `offset` is in a `use` import or a comment,
/// which inlining leaves alone.
fn is_import_or_comment(content: &str, offset: usize) -> bool {
    crate::parser::with_parsed_program(content, "inline_method", |program, _| {
        let at = offset as u32;
        let in_comment = program.trivia.iter().any(|trivia| {
            trivia.kind.is_comment()
                && trivia.span.start.offset <= at
                && at < trivia.span.end.offset
        });
        in_comment
            || innermost_at(program, at, |node| {
                matches!(node, Node::Use(_)).then_some(())
            })
            .is_some()
    })
}

/// The file name of `uri`, for a message.
fn short_path(uri: &str) -> &str {
    uri.rsplit('/').next().unwrap_or(uri)
}

fn text_edits(content: &str, edits: Vec<ByteEdit>) -> Vec<TextEdit> {
    edits
        .into_iter()
        .map(|edit| TextEdit {
            range: byte_range_to_lsp_range(content, edit.start, edit.end),
            new_text: edit.text,
        })
        .collect()
}

fn inline_action(
    title: String,
    kind: &str,
    uri: &str,
    params: &CodeActionParams,
    extra: serde_json::Value,
) -> CodeActionResponse {
    CodeActionResponse::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::RefactorInline),
        diagnostics: None,
        edit: None,
        command: None,
        is_preferred: None,
        disabled: None,
        data: Some(make_code_action_data(kind, uri, &params.range, extra)),
        tags: None,
    })
}
