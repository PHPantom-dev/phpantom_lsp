//! **Pull method up** (`refactor.move`).
//!
//! On the signature of a method of a class whose parent class is in the
//! project, "Pull `name()` up to `Parent`" moves the method, docblock and
//! attributes included, to the end of the parent's body.  A class name the
//! method writes is imported in the parent's file, and written fully
//! qualified where an import would clash; a function or constant name the
//! parent's namespace reads differently is qualified.  A private method
//! becomes protected, so the class it came from can still call it.  A
//! sibling class (another subclass of the parent) that declares an
//! identical copy has its copy removed too.
//!
//! Not offered when the method uses a member of its class that is private
//! or that the parent does not have (there is no dialog to move several
//! members at once), names `parent`, names `self` other than to reach a
//! member, promotes constructor parameters, or is abstract while the
//! parent is not; nor when the parent or one of its ancestors already
//! declares a method of that name.  The checks against the parent's other
//! subclasses (a copy with weaker visibility, or one that differs in being
//! static) wait for the workspace index, so they are made when the action
//! is resolved.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::class_like::method::Method;
use mago_syntax::cst::modifier::Modifier;
use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use super::cursor_context::{CursorContext, MemberContext, find_cursor_context, innermost_at};
use super::{CodeActionData, make_code_action_data};
use crate::Backend;
use crate::atom::bytes_to_str;
use crate::class_lookup::Fqn;
use crate::completion::use_edit::{analyze_use_block_in, build_use_edit};
use crate::references::MemberRefKind;
use crate::symbol_map::{SymbolKind, SymbolMap};
use crate::text_position::{byte_range_to_lsp_range, position_to_byte_offset};
use crate::types::{ClassInfo, ClassLikeKind, SymbolImports, Visibility};

/// The action kind used for the deferred resolve dispatch.
pub(super) const ACTION_KIND: &str = "refactor.pullUpMethod";

/// A byte range `[start, end)`.
type Span = (usize, usize);

/// The method under the cursor, read from its file.
struct Moved {
    name: String,
    name_start: usize,
    /// The declaration with its docblock.
    whole: Span,
    /// The declaration without its docblock, attributes included.
    decl: Span,
    /// The `private` keyword, which becomes `protected` in the parent.
    private: Option<Span>,
    is_abstract: bool,
    is_static: bool,
    /// String literals, whose lines a change of indentation leaves alone.
    strings: Vec<Span>,
    /// Why the method's own text cannot move.
    refusal: Option<String>,
}

impl Moved {
    fn analyse(program: &Program<'_>, content: &str, method: &Method<'_>) -> Self {
        let span = method.span();
        let decl = (span.start.offset as usize, span.end.offset as usize);
        let whole_start = crate::symbol_map::docblock::get_docblock_text_with_offset(
            program.trivia.as_slice(),
            content,
            method,
        )
        .map_or(decl.0, |(_, offset)| offset as usize);

        let mut private = None;
        let mut is_abstract = false;
        let mut is_static = false;
        for modifier in method.modifiers.iter() {
            match modifier {
                Modifier::Private(keyword) => {
                    private = Some((
                        keyword.span.start.offset as usize,
                        keyword.span.end.offset as usize,
                    ));
                }
                Modifier::Abstract(_) => is_abstract = true,
                Modifier::Static(_) => is_static = true,
                _ => {}
            }
        }

        let mut refusal = None;
        if method
            .parameter_list
            .parameters
            .iter()
            .any(|p| p.is_promoted_property())
        {
            refusal = Some("it promotes constructor parameters".to_string());
        }

        let mut strings = Vec::new();
        // The `self` keywords that reach a member, which mean the same
        // wherever the method is declared as long as the member does.
        let mut member_selves: HashSet<u32> = HashSet::new();
        let mut selves: Vec<u32> = Vec::new();
        walk(Node::Method(method), &mut |node| match node {
            Node::Literal(Literal::String(string)) => strings.push(span_of(string.span())),
            Node::CompositeString(string) => strings.push(span_of(string.span())),
            Node::StaticMethodCall(call) => note_self(call.class, &mut member_selves),
            Node::StaticPropertyAccess(access) => note_self(access.class, &mut member_selves),
            Node::ClassConstantAccess(access) => {
                let is_class = matches!(
                    &access.constant,
                    ClassLikeConstantSelector::Identifier(id)
                        if bytes_to_str(id.value).eq_ignore_ascii_case("class")
                );
                if !is_class {
                    note_self(access.class, &mut member_selves);
                }
            }
            Node::Keyword(keyword) => {
                let word = bytes_to_str(keyword.value);
                if word.eq_ignore_ascii_case("parent") {
                    refusal.get_or_insert_with(|| "it names `parent`".to_string());
                } else if word.eq_ignore_ascii_case("self") {
                    selves.push(keyword.span.start.offset);
                }
            }
            _ => {}
        });
        if selves.iter().any(|at| !member_selves.contains(at)) {
            refusal.get_or_insert_with(|| "it names `self`, which would mean the parent".into());
        }

        Self {
            name: bytes_to_str(method.name.value).to_string(),
            name_start: method.name.span.start.offset as usize,
            whole: (whole_start, decl.1),
            decl,
            private,
            is_abstract,
            is_static,
            strings,
            refusal,
        }
    }

    /// The visibility the method has once it is in the parent.
    fn visibility(&self, declared: Visibility) -> Visibility {
        match declared {
            Visibility::Private => Visibility::Protected,
            other => other,
        }
    }
}

fn note_self(class: &Expression<'_>, selves: &mut HashSet<u32>) {
    if let Expression::Self_(keyword) = class {
        selves.insert(keyword.span.start.offset);
    }
}

fn span_of(span: mago_span::Span) -> Span {
    (span.start.offset as usize, span.end.offset as usize)
}

fn walk<'ast, 'arena>(node: Node<'ast, 'arena>, f: &mut impl FnMut(Node<'ast, 'arena>)) {
    f(node);
    node.visit_children(|child| walk(child, f));
}

/// The method declared around `offset` in `program`.
fn method_at<'ast, 'arena>(
    program: &'ast Program<'arena>,
    offset: u32,
) -> Option<&'ast Method<'arena>> {
    innermost_at(program, offset, |node| match node {
        Node::Method(method) => Some(method),
        _ => None,
    })
}

/// How a member of the class is used in the method: `$this->x`,
/// `self::x`, or `static::x`.
struct MemberUse {
    name: String,
    kind: MemberRefKind,
    through_self: bool,
}

/// A name the method writes that the parent's file may read differently.
struct NameUse {
    span: Span,
    text: String,
    kind: NameKind,
    /// What it means where the method is declared now.
    fqn: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NameKind {
    Class,
    Function,
    Constant,
}

/// How names read at one place in a file: its namespace and imports.
struct NameScope {
    namespace: Option<String>,
    use_map: HashMap<String, String>,
    imports: SymbolImports,
    /// The namespace block, when the file declares more than one.
    block: Option<Span>,
}

impl NameScope {
    fn at(program: &Program<'_>, offset: usize) -> Self {
        let namespaces: Vec<_> = program
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::Namespace(namespace) => Some(namespace),
                _ => None,
            })
            .collect();
        let block = namespaces.iter().copied().find(|namespace| {
            let span = namespace.span();
            span.start.offset as usize <= offset && offset <= span.end.offset as usize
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
                .map(|name| bytes_to_str(name.value()).to_string())
                .filter(|name| !name.is_empty()),
            use_map,
            imports,
            block: block
                .filter(|_| namespaces.len() > 1)
                .map(|n| span_of(n.span())),
        }
    }
}

/// Everything the action needs to know, gathered from the source file.
struct Plan {
    moved: Moved,
    source: Arc<ClassInfo>,
    parent: Arc<ClassInfo>,
    parent_uri: String,
    members: Vec<MemberUse>,
    names: Vec<NameUse>,
    declared_visibility: Visibility,
}

impl Backend {
    /// Collect the "Pull method up" action for the method whose signature
    /// the cursor is on.
    pub(crate) fn collect_pull_up_method_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        let offset = position_to_byte_offset(content, params.range.start) as u32;
        let on_signature = crate::parser::with_parsed_program(content, "pull_up_method", |p, _| {
            matches!(
                find_cursor_context(&p.statements, offset),
                CursorContext::InClassLike {
                    member: MemberContext::Method(_, false),
                    ..
                }
            )
        });
        if !on_signature {
            return;
        }
        let Ok(plan) = self.pull_up_plan(uri, content, offset) else {
            return;
        };
        let data = make_code_action_data(ACTION_KIND, uri, &params.range, serde_json::json!({}));
        out.push(CodeActionResponse::CodeAction(CodeAction {
            title: format!("Pull `{}()` up to `{}`", plan.moved.name, plan.parent.name),
            kind: Some(CodeActionKind::new("refactor.move")),
            diagnostics: None,
            edit: None,
            command: None,
            is_preferred: None,
            disabled: None,
            data: Some(data),
            tags: None,
        }));
    }

    /// Resolve a "Pull method up" action into its edit.  A move that can no
    /// longer be made is explained to the user instead.
    pub(crate) fn resolve_pull_up_method(
        &self,
        data: &CodeActionData,
        content: &str,
    ) -> Option<WorkspaceEdit> {
        let offset = position_to_byte_offset(content, data.range.start) as u32;
        let result = self
            .pull_up_plan(&data.uri, content, offset)
            .and_then(|plan| self.pull_up_edit(&data.uri, content, &plan));
        match result {
            Ok(edit) => Some(edit),
            Err(message) => {
                self.show_message_detached(MessageType::Warning, format!("Pull up: {message}"));
                None
            }
        }
    }

    /// Read the method at `offset` and check what can be checked without
    /// the workspace index.
    fn pull_up_plan(&self, uri: &str, content: &str, offset: u32) -> Result<Plan, String> {
        const STALE: &str = "the method changed since the action was offered";
        let moved = crate::parser::with_parsed_program(content, "pull_up_method", |p, text| {
            method_at(p, offset).map(|method| Moved::analyse(p, text, method))
        })
        .ok_or(STALE)?;
        if let Some(reason) = &moved.refusal {
            return Err(format!("`{}()` cannot move: {reason}", moved.name));
        }

        let source = self
            .class_at_offset(uri, moved.name_start as u32)
            .ok_or(STALE)?;
        if source.kind != ClassLikeKind::Class {
            return Err("only a class's methods can be pulled up".into());
        }
        let parent_name = source.parent_class.ok_or("the class has no parent class")?;
        let parent = self
            .find_or_load_class(&parent_name)
            .ok_or("the parent class cannot be found")?;
        if parent.kind != ClassLikeKind::Class {
            return Err("the parent is not a class".into());
        }
        let parent_uri = self
            .class_declaration_uri(&parent.fqn())
            .ok_or("the parent class cannot be found")?;
        if !self.is_editable_uri(&parent_uri) {
            return Err(format!("`{}` is not in the project", parent.name));
        }

        let declared = source
            .methods
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(&moved.name) && !m.is_virtual)
            .ok_or(STALE)?;
        let declared_visibility = declared.visibility;

        if moved.is_abstract && !parent.is_abstract {
            return Err(format!(
                "`{}()` is abstract and `{}` is not",
                moved.name, parent.name
            ));
        }

        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let declares = |class: &ClassInfo| {
            class
                .methods
                .iter()
                .any(|m| m.name.eq_ignore_ascii_case(&moved.name) && !m.is_virtual)
        };
        if declares(&parent) {
            return Err(format!(
                "`{}` already declares `{}()`",
                parent.name, moved.name
            ));
        }
        if let Some((_, ancestor)) =
            crate::inheritance::find_declaring_ancestor(&parent, &class_loader, &declares)
            && ancestor.kind != ClassLikeKind::Interface
        {
            return Err(format!(
                "`{}()` overrides `{}::{}()`",
                moved.name, ancestor.name, moved.name
            ));
        }

        let symbol_map = self.symbol_map_for(uri).ok_or(STALE)?;
        let ctx = self.file_context_at(uri, moved.name_start as u32);
        let (members, mut names) = method_uses(&symbol_map, content, &moved, &ctx);
        let scope = crate::parser::with_parsed_program(content, "pull_up_method", |p, _| {
            Some(NameScope::at(p, moved.name_start))
        })
        .ok_or(STALE)?;
        for name in names.iter_mut().filter(|name| name.kind != NameKind::Class) {
            name.fqn = self.read_name(name, &scope);
        }

        let plan = Plan {
            moved,
            source,
            parent,
            parent_uri,
            members,
            names,
            declared_visibility,
        };
        self.check_member_uses(&plan)?;
        Ok(plan)
    }

    /// Refuse a method that uses a private member of its class, a member
    /// the parent does not have, or, through `self::`, a member its class
    /// declares again.
    fn check_member_uses(&self, plan: &Plan) -> Result<(), String> {
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let resolve = |class: &ClassInfo| {
            crate::virtual_members::resolve_class_fully_maybe_cached(
                class,
                &class_loader,
                Some(&self.resolved_class_cache),
            )
        };
        let source = resolve(&plan.source);
        let parent = resolve(&plan.parent);
        let moved = &plan.moved;
        for member in &plan.members {
            if member.kind == MemberRefKind::Method && member.name.eq_ignore_ascii_case(&moved.name)
            {
                continue;
            }
            let (shown, in_source, in_parent, own) = match member.kind {
                MemberRefKind::Method => (
                    format!("{}()", member.name),
                    source.get_method_ci(&member.name).map(|m| m.visibility),
                    parent.get_method_ci(&member.name).is_some(),
                    plan.source
                        .methods
                        .iter()
                        .any(|m| m.name.eq_ignore_ascii_case(&member.name) && !m.is_virtual),
                ),
                MemberRefKind::Property => (
                    format!("${}", member.name),
                    source.get_property(&member.name).map(|p| p.visibility),
                    parent.get_property(&member.name).is_some(),
                    plan.source.properties.iter().any(|p| p.name == member.name),
                ),
                MemberRefKind::Constant => (
                    member.name.clone(),
                    source.get_constant(&member.name).map(|c| c.visibility),
                    parent.get_constant(&member.name).is_some(),
                    plan.source.constants.iter().any(|c| c.name == member.name),
                ),
                MemberRefKind::Either => continue,
            };
            if in_source == Some(Visibility::Private) {
                return Err(format!(
                    "`{}()` uses `{shown}`, which is private to `{}`",
                    moved.name, plan.source.name
                ));
            }
            if !in_parent {
                return Err(format!(
                    "`{}()` uses `{shown}`, which `{}` does not have",
                    moved.name, plan.parent.name
                ));
            }
            if member.through_self && own {
                return Err(format!(
                    "`{}()` uses `self::{shown}`, which `{}` declares again",
                    moved.name, plan.source.name
                ));
            }
        }
        Ok(())
    }

    /// The edit pulling the method up, after the checks that need the
    /// parent's other subclasses.
    fn pull_up_edit(&self, uri: &str, content: &str, plan: &Plan) -> Result<WorkspaceEdit, String> {
        const STALE: &str = "a file changed since the action was offered";
        let moved = &plan.moved;
        let parent_fqn = plan.parent.fqn();
        let source_fqn = plan.source.fqn();
        let visibility = moved.visibility(plan.declared_visibility);

        // The copies an identical method in a sibling makes redundant, and
        // the declarations the moved method would clash with.
        let file_ctx = self.file_context(uri);
        let class_loader = self.resolved_class_loader(&file_ctx);
        let descendants = self.find_implementors(
            crate::util::short_name(&parent_fqn),
            &parent_fqn,
            &class_loader,
            true,
            false,
            false,
        );
        let mut copies: Vec<(String, Span)> = Vec::new();
        for class in &descendants {
            let fqn = class.fqn();
            if fqn == source_fqn {
                continue;
            }
            let Some(method) = class
                .methods
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(&moved.name) && !m.is_virtual)
            else {
                continue;
            };
            let direct = class
                .parent_class
                .is_some_and(|p| p.as_str().trim_start_matches('\\') == parent_fqn.as_str());
            if direct
                && let Some(copy) = self.identical_copy(class, method.name_offset, content, plan)
            {
                copies.push(copy);
                continue;
            }
            if visibility_rank(method.visibility) < visibility_rank(visibility) {
                return Err(format!(
                    "`{}::{}()` is {}, which `{}` would not allow",
                    class.name,
                    moved.name,
                    visibility_word(method.visibility),
                    plan.parent.name
                ));
            }
            if method.is_static != moved.is_static {
                let what = if moved.is_static { "not " } else { "" };
                return Err(format!(
                    "`{}::{}()` is {what}static",
                    class.name, moved.name
                ));
            }
        }

        let parent_content = if plan.parent_uri == uri {
            content.to_string()
        } else {
            self.get_file_content(&plan.parent_uri).ok_or(STALE)?
        };
        let mut changes: HashMap<String, Vec<TextEdit>> = HashMap::new();
        changes
            .entry(plan.parent_uri.clone())
            .or_default()
            .extend(self.insertion_edits(content, &parent_content, plan)?);
        let (from, to) = declaration_removal(content, moved.whole);
        changes.entry(uri.to_string()).or_default().push(TextEdit {
            range: byte_range_to_lsp_range(content, from, to),
            new_text: String::new(),
        });
        for (copy_uri, span) in copies {
            let text = if copy_uri == uri {
                content.to_string()
            } else if copy_uri == plan.parent_uri {
                parent_content.clone()
            } else {
                self.get_file_content(&copy_uri).ok_or(STALE)?
            };
            let (from, to) = declaration_removal(&text, span);
            changes.entry(copy_uri).or_default().push(TextEdit {
                range: byte_range_to_lsp_range(&text, from, to),
                new_text: String::new(),
            });
        }

        let mut by_url = HashMap::new();
        for (file_uri, edits) in changes {
            let url = crate::util::parse_url(&file_uri).ok_or(STALE)?;
            by_url.insert(url, edits);
        }
        Ok(super::multi_file_edit(by_url))
    }

    /// The declaration of `class`'s method named at `name_offset`, with its
    /// docblock, when it is an identical copy of the moved method: the same
    /// text, whitespace aside, naming the same things.
    fn identical_copy(
        &self,
        class: &ClassInfo,
        name_offset: u32,
        content: &str,
        plan: &Plan,
    ) -> Option<(String, Span)> {
        let copy_uri = self.class_declaration_uri(&class.fqn())?;
        if !self.is_editable_uri(&copy_uri) {
            return None;
        }
        let copy_content = self.get_file_content(&copy_uri)?;
        let (copy, scope) =
            crate::parser::with_parsed_program(&copy_content, "pull_up_method", |p, text| {
                let method = method_at(p, name_offset)?;
                Some((
                    Moved::analyse(p, text, method),
                    NameScope::at(p, name_offset as usize),
                ))
            })?;
        let moved = &plan.moved;
        let words = |text: &str, (start, end): Span| -> Vec<String> {
            text[start..end]
                .split_whitespace()
                .map(str::to_string)
                .collect()
        };
        if words(content, moved.decl) != words(&copy_content, copy.decl) {
            return None;
        }
        let same_names = plan
            .names
            .iter()
            .all(|name| self.read_name(name, &scope).eq_ignore_ascii_case(&name.fqn));
        if !same_names {
            return None;
        }
        // A private member the copy reaches is its class's own, which the
        // parent's method would not reach.
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
            class,
            &class_loader,
            Some(&self.resolved_class_cache),
        );
        let reaches_private = plan.members.iter().any(|member| {
            let visibility = match member.kind {
                MemberRefKind::Method if member.name.eq_ignore_ascii_case(&moved.name) => None,
                MemberRefKind::Method => merged.get_method_ci(&member.name).map(|m| m.visibility),
                MemberRefKind::Property => merged.get_property(&member.name).map(|p| p.visibility),
                MemberRefKind::Constant => merged.get_constant(&member.name).map(|c| c.visibility),
                MemberRefKind::Either => None,
            };
            visibility == Some(Visibility::Private)
        });
        (!reaches_private).then_some((copy_uri, copy.whole))
    }

    /// What `name` means when written where `scope` reads it.
    fn read_name(&self, name: &NameUse, scope: &NameScope) -> String {
        let text = name.text.as_str();
        match name.kind {
            NameKind::Class => crate::names::resolve_to_fqn(text, &scope.use_map, &scope.namespace),
            NameKind::Function => {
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
            }
            NameKind::Constant => {
                if text.contains('\\') {
                    return crate::names::resolve_to_fqn(text, &scope.use_map, &scope.namespace);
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
            }
        }
    }

    /// The edits writing the method at the end of the parent's body, with
    /// the imports it needs there.
    fn insertion_edits(
        &self,
        content: &str,
        parent_content: &str,
        plan: &Plan,
    ) -> Result<Vec<TextEdit>, String> {
        const STALE: &str = "the parent class changed since the action was offered";
        let moved = &plan.moved;
        let open = plan.parent.start_offset as usize;
        let end = (plan.parent.end_offset as usize + 1).min(parent_content.len());
        let close = parent_content
            .get(..end)
            .and_then(|text| text.rfind('}'))
            .filter(|&close| close > open)
            .ok_or(STALE)?;
        if parent_content.as_bytes().get(open) != Some(&b'{') {
            return Err(STALE.into());
        }

        let (scope, declared_here) =
            crate::parser::with_parsed_program(parent_content, "pull_up_method", |p, _| {
                Some((NameScope::at(p, open), declared_short_names(p)))
            })
            .ok_or(STALE)?;

        // How each name is written in the parent, and what it imports.
        let mut rewrites: Vec<(Span, String)> = Vec::new();
        let mut imports: Vec<String> = Vec::new();
        for name in &plan.names {
            if self.read_name(name, &scope).eq_ignore_ascii_case(&name.fqn) {
                continue;
            }
            let fqn = name.fqn.trim_start_matches('\\');
            let importable = name.kind == NameKind::Class
                && !name.text.contains('\\')
                && name.text.eq_ignore_ascii_case(crate::util::short_name(fqn))
                && self.can_import(fqn, &scope, &declared_here, &imports);
            if importable {
                if !imports.iter().any(|i| i.eq_ignore_ascii_case(fqn)) {
                    imports.push(fqn.to_string());
                }
            } else {
                rewrites.push((name.span, format!("\\{fqn}")));
            }
        }
        if let Some(span) = moved.private {
            rewrites.push((span, "protected".to_string()));
        }
        rewrites.sort_by_key(|(span, _)| *span);

        let class_indent = super::indent_of_line_at(parent_content, open);
        let body = &parent_content[open + 1..close];
        let member_indent = body
            .lines()
            .find(|line| !line.trim().is_empty())
            .map(|line| line[..line.len() - line.trim_start().len()].to_string())
            .unwrap_or_else(|| format!("{class_indent}{}", super::indent_unit(parent_content)));
        let source_indent = super::indent_of_line_at(content, moved.whole.0);
        let text = render(
            content,
            moved.whole,
            &rewrites,
            &moved.strings,
            source_indent,
            &member_indent,
        );

        let brace_on_own_line = super::indent_of_line_at(parent_content, close).len()
            == close - crate::text_position::find_line_start(parent_content, close);
        let separator = if body.trim().is_empty() { "" } else { "\n" };
        let (at, new_text) = if brace_on_own_line {
            let line_start = crate::text_position::find_line_start(parent_content, close);
            (line_start, format!("{separator}{text}\n"))
        } else {
            (close, format!("\n{separator}{text}\n{class_indent}"))
        };

        let mut edits: Vec<TextEdit> = Vec::new();
        if !imports.is_empty() {
            imports.sort_by_key(|fqn| fqn.to_lowercase());
            let use_block = analyze_use_block_in(parent_content, scope.block);
            for (i, fqn) in imports.iter().enumerate() {
                if let Some(mut import) = build_use_edit(fqn, &use_block, &scope.namespace) {
                    if i > 0 {
                        use_block.drop_repeated_separator(&mut import);
                    }
                    // Imports that go to the same place are one edit, so
                    // they land in order whatever the client does with
                    // inserts that share a position.
                    for edit in import {
                        match edits.last_mut() {
                            Some(last) if last.range == edit.range => {
                                last.new_text.push_str(&edit.new_text);
                            }
                            _ => edits.push(edit),
                        }
                    }
                }
            }
        }
        edits.push(TextEdit {
            range: byte_range_to_lsp_range(parent_content, at, at),
            new_text,
        });
        Ok(edits)
    }

    /// Whether `fqn` can be imported under its short name in the parent's
    /// file: the name is free there, the file declares no class of that
    /// name, and no class of that name in the file's namespace would be
    /// shadowed for the code already there.
    fn can_import(
        &self,
        fqn: &str,
        scope: &NameScope,
        declared_here: &HashSet<String>,
        planned: &[String],
    ) -> bool {
        let short = crate::util::short_name(fqn);
        let taken = scope.use_map.iter().any(|(alias, imported)| {
            alias.eq_ignore_ascii_case(short) && !imported.eq_ignore_ascii_case(fqn)
        }) || planned.iter().any(|other| {
            !other.eq_ignore_ascii_case(fqn)
                && crate::util::short_name(other).eq_ignore_ascii_case(short)
        });
        if taken || declared_here.contains(&short.to_ascii_lowercase()) {
            return false;
        }
        let neighbour = match &scope.namespace {
            Some(ns) => format!("{ns}\\{short}"),
            None => short.to_string(),
        };
        neighbour.eq_ignore_ascii_case(fqn) || self.find_or_load_class(&neighbour).is_none()
    }
}

/// The member uses and names of the moved method, from its file's symbol
/// map.
fn method_uses(
    symbol_map: &SymbolMap,
    content: &str,
    moved: &Moved,
    ctx: &crate::types::FileContext,
) -> (Vec<MemberUse>, Vec<NameUse>) {
    let (start, end) = moved.whole;
    let mut members = Vec::new();
    let mut names = Vec::new();
    let Some(source) = symbol_map.source(content) else {
        return (members, names);
    };
    for span in &symbol_map.spans {
        let (s, e) = (span.start as usize, span.end as usize);
        if s < start || e > end {
            continue;
        }
        match &span.kind {
            SymbolKind::MemberAccess {
                subject_text,
                member_name,
                ..
            } => {
                let subject = subject_text.as_str(source);
                let through_self = subject.eq_ignore_ascii_case("self");
                if !(subject == "$this" || through_self || subject.eq_ignore_ascii_case("static")) {
                    continue;
                }
                let Some(kind) = MemberRefKind::of_access(span) else {
                    continue;
                };
                if kind == MemberRefKind::Constant && member_name.eq_ignore_ascii_case("class") {
                    continue;
                }
                members.push(MemberUse {
                    name: member_name.to_string(),
                    kind,
                    through_self,
                });
            }
            SymbolKind::ClassReference { is_fqn: false, .. } => {
                let text = &content[s..e];
                if text.starts_with('\\') {
                    continue;
                }
                names.push(NameUse {
                    span: (s, e),
                    text: text.to_string(),
                    kind: NameKind::Class,
                    fqn: ctx
                        .resolve_name_at(text, span.start)
                        .trim_start_matches('\\')
                        .to_string(),
                });
            }
            SymbolKind::FunctionCall {
                is_definition: false,
                is_docblock_reference: false,
                is_callback: false,
                ..
            } => push_name(&mut names, content, (s, e), NameKind::Function),
            SymbolKind::ConstantReference {
                is_definition: false,
                ..
            } => push_name(&mut names, content, (s, e), NameKind::Constant),
            _ => {}
        }
    }
    (members, names)
}

/// A function or constant name written as code (not in a string, not
/// after `::`).  What it means needs a lookup of the functions and
/// constants that exist, so the caller fills that in with
/// [`Backend::read_name`].
fn push_name(names: &mut Vec<NameUse>, content: &str, (s, e): Span, kind: NameKind) {
    let text = &content[s..e];
    let before = content[..s].trim_end();
    if text.starts_with('\\')
        || before.ends_with("::")
        || before.ends_with(['\'', '"'])
        || !text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '\\')
    {
        return;
    }
    names.push(NameUse {
        span: (s, e),
        text: text.to_string(),
        kind,
        fqn: String::new(),
    });
}

/// The short names, lowercased, of the class-likes `program` declares.
fn declared_short_names(program: &Program<'_>) -> HashSet<String> {
    let mut names = HashSet::new();
    walk(Node::Program(program), &mut |node| {
        let name = match node {
            Node::Class(class) => class.name.value,
            Node::Interface(interface) => interface.name.value,
            Node::Trait(r#trait) => r#trait.name.value,
            Node::Enum(r#enum) => r#enum.name.value,
            _ => return,
        };
        names.insert(bytes_to_str(name).to_ascii_lowercase());
    });
    names
}

fn visibility_rank(visibility: Visibility) -> u8 {
    match visibility {
        Visibility::Private => 0,
        Visibility::Protected => 1,
        Visibility::Public => 2,
    }
}

fn visibility_word(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Private => "private",
        Visibility::Protected => "protected",
        Visibility::Public => "public",
    }
}

/// The text of `span` in `content`, with `rewrites` applied and every line
/// that does not start inside a string moved from `from` indentation to
/// `to`.  The first line, which `span` starts partway into, gets `to`.
fn render(
    content: &str,
    (start, end): Span,
    rewrites: &[(Span, String)],
    strings: &[Span],
    from: &str,
    to: &str,
) -> String {
    let in_string = |at: usize| strings.iter().any(|&(s, e)| s < at && at < e);
    let mut lines: Vec<String> = Vec::new();
    let mut line_start = start;
    let mut rewrites = rewrites.iter().peekable();
    while line_start < end {
        let line_end = content[line_start..end]
            .find('\n')
            .map_or(end, |nl| line_start + nl + 1);
        let mut line = String::new();
        let mut at = line_start;
        while let Some(((s, e), text)) = rewrites.peek() {
            if *s >= line_end {
                break;
            }
            line.push_str(&content[at..*s]);
            line.push_str(text);
            at = *e;
            rewrites.next();
        }
        line.push_str(&content[at..line_end]);
        let line = line.trim_end_matches(['\n', '\r']);

        lines.push(if line_start == start {
            format!("{to}{line}")
        } else if in_string(line_start) {
            line.to_string()
        } else if line.trim().is_empty() {
            String::new()
        } else {
            format!("{to}{}", line.strip_prefix(from).unwrap_or(line))
        });
        line_start = line_end;
    }
    lines.join("\n")
}

/// The bytes to delete to remove a member declaration spanning `span`,
/// with the blank line that separates it from its neighbours.
fn declaration_removal(text: &str, (start, end): Span) -> Span {
    let line_start = text[..start].rfind('\n').map_or(0, |nl| nl + 1);
    let mut from = if text[line_start..start].trim().is_empty() {
        line_start
    } else {
        start
    };
    let rest = &text[end..];
    let mut to = match rest.find('\n') {
        Some(nl) if rest[..nl].trim().is_empty() => end + nl + 1,
        _ => end,
    };
    let rest = &text[to..];
    let blank_after = rest
        .find('\n')
        .is_some_and(|nl| rest[..nl].trim().is_empty());
    if blank_after {
        to += rest.find('\n').unwrap_or(0) + 1;
    } else if rest.trim_start().starts_with('}') {
        // The last member: the blank line before it goes instead.
        while let Some(before) = text[..from].strip_suffix('\n') {
            let before = before.strip_suffix('\r').unwrap_or(before);
            let prev_start = before.rfind('\n').map_or(0, |nl| nl + 1);
            if !before[prev_start..].trim().is_empty() || prev_start == 0 {
                break;
            }
            from = prev_start;
        }
    }
    (from, to)
}
