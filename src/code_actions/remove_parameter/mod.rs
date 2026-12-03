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

mod rewrite;

use std::collections::HashMap;

use mago_span::HasSpan;
use mago_syntax::cst::{
    Argument, ArgumentList, ArrayElement, Expression, Node, PartialArgument, PartialArgumentList,
    Program, UnaryPrefixOperator, Variable,
};
use tower_lsp_server::gen_lsp_types::*;

use self::rewrite::{
    Arg, ByteEdit, Param, body_reads_arguments, body_uses_variable, param_tag_lines, remove_items,
    removed_arguments,
};
use super::cursor_context::{FunctionLike, innermost_at};
use super::docblock_edit::DocblockAbove;
use super::{CodeActionData, FunctionDocblock, make_code_action_data};
use crate::Backend;
use crate::atom::bytes_to_str;
use crate::class_lookup::Fqn;
use crate::diagnostics::unused_parameters::UNUSED_PARAMETER_CODE;
use crate::text_position::{byte_range_to_lsp_range, offset_to_position, position_to_byte_offset};
use crate::types::ClassInfo;

/// The action kind used for the deferred resolve dispatch.
pub(super) const ACTION_KIND: &str = "refactor.removeParameter";

/// The id of the change annotation an edit that needs review carries.
const ANNOTATION_ID: &str = "phpantom.removeParameter";

/// A function or method declaration, read out of its file.
struct Declaration {
    name: String,
    name_start: usize,
    is_method: bool,
    params: Vec<Param>,
    /// The bytes between the parameter list's parentheses.
    interior: (usize, usize),
    body: Option<(usize, usize)>,
    docblock: Option<DocblockAbove>,
}

impl Declaration {
    fn of(program: &Program<'_>, content: &str, function: FunctionLike<'_, '_>) -> Option<Self> {
        let (name, name_span, is_method) = match function {
            FunctionLike::Function(f) => (f.name.value, f.name.span, false),
            FunctionLike::Method(m) => (m.name.value, m.name.span, true),
            _ => return None,
        };
        let list = function.parameter_list();
        let params = list
            .parameters
            .iter()
            .map(|p| {
                let span = p.span();
                // The parameter's own span starts at its `...` ahead of a
                // `&` written before it.
                let start = p.ampersand.map_or(span.start.offset, |amp| {
                    amp.start.offset.min(span.start.offset)
                });
                Param {
                    name: bytes_to_str(p.variable.name)
                        .trim_start_matches('$')
                        .to_string(),
                    span: (start as usize, span.end.offset as usize),
                    variadic: p.is_variadic(),
                    promoted: p.is_promoted_property(),
                }
            })
            .collect();
        Some(Self {
            name: bytes_to_str(name).to_string(),
            name_start: name_span.start.offset as usize,
            is_method,
            params,
            interior: (
                list.left_parenthesis.end.offset as usize,
                list.right_parenthesis.start.offset as usize,
            ),
            body: function.body().map(|block| {
                let span = block.span();
                (span.start.offset as usize, span.end.offset as usize)
            }),
            docblock: FunctionDocblock::of(program, content, function.span()).docblock,
        })
    }

    fn is_constructor(&self) -> bool {
        self.is_method && self.name.eq_ignore_ascii_case("__construct")
    }

    /// The text of its body, empty for an abstract method.
    fn body_text<'c>(&self, content: &'c str) -> &'c str {
        self.body.map_or("", |(start, end)| &content[start..end])
    }

    /// Why the parameter at `index` cannot be removed from this
    /// declaration, if it cannot.
    fn refusal(&self, content: &str, index: usize) -> Option<String> {
        let name = format!("{}()", self.name);
        let Some(param) = self.params.get(index) else {
            return Some(format!("`{name}` has a declaration without that parameter"));
        };
        let body = self.body_text(content);
        if param.promoted {
            Some(format!("`${}` declares a property", param.name))
        } else if body_uses_variable(body, &param.name) {
            Some(format!("`${}` is still used in `{name}`", param.name))
        } else if body_reads_arguments(body) {
            Some(format!("`{name}` reads its arguments by position"))
        } else {
            None
        }
    }
}

/// The function-like declaration whose name starts at `name_start`.
fn declaration_at(content: &str, name_start: usize) -> Option<Declaration> {
    crate::parser::with_parsed_program(content, "remove_parameter", |program, content| {
        innermost_at(program, name_start as u32, |node| {
            let function = FunctionLike::of(node)?;
            Declaration::of(program, content, function).filter(|decl| decl.name_start == name_start)
        })
    })
}

/// Where the cursor of a code-action request is.
enum CursorSite {
    /// On the parameter at `param` of the declaration named at
    /// `name_start`.
    Declaration { name_start: usize, param: usize },
    /// On an argument of a call: the offset of the name it calls, and
    /// whether it constructs an object.
    Call {
        callee: usize,
        constructs: bool,
        argument: ArgumentAt,
    },
}

/// The argument the cursor is on, as the call passes it.
enum ArgumentAt {
    Position(usize),
    Name(String),
}

fn within(span: mago_span::Span, offset: u32) -> bool {
    span.start.offset <= offset && offset <= span.end.offset
}

fn cursor_site(program: &Program<'_>, offset: u32) -> Option<CursorSite> {
    let declaration = innermost_at(program, offset, |node| {
        let function = FunctionLike::of(node).filter(|f| !f.is_anonymous())?;
        let name = match function {
            FunctionLike::Function(f) => f.name.span,
            FunctionLike::Method(m) => m.name.span,
            _ => return None,
        };
        // Anywhere else in the declaration, a call is handled below.
        let param = function
            .parameter_list()
            .parameters
            .iter()
            .position(|p| within(p.span(), offset));
        Some(param.map(|param| CursorSite::Declaration {
            name_start: name.start.offset as usize,
            param,
        }))
    });
    if let Some(Some(site)) = declaration {
        return Some(site);
    }

    innermost_at(program, offset, |node| {
        let (callee, list, constructs) = match node {
            Node::FunctionCall(call) => match call.function {
                Expression::Identifier(name) => (name.span(), &call.argument_list, false),
                _ => return None,
            },
            Node::MethodCall(call) => (call.method.span(), &call.argument_list, false),
            Node::NullSafeMethodCall(call) => (call.method.span(), &call.argument_list, false),
            Node::StaticMethodCall(call) => (call.method.span(), &call.argument_list, false),
            Node::Instantiation(new) => match (new.class, &new.argument_list) {
                (Expression::Identifier(name), Some(list)) => (name.span(), list, true),
                _ => return None,
            },
            _ => return None,
        };
        let argument = argument_at(list, offset)?;
        // Definition lookup reads the last segment of a qualified name.
        Some(CursorSite::Call {
            callee: callee.end.offset.saturating_sub(1) as usize,
            constructs,
            argument,
        })
    })
}

/// The argument of `list` the cursor at `offset` is on.
fn argument_at(list: &ArgumentList<'_>, offset: u32) -> Option<ArgumentAt> {
    let (index, argument) = list
        .arguments
        .iter()
        .enumerate()
        .find(|(_, arg)| within(arg.span(), offset))?;
    Some(match argument {
        Argument::Positional(_) => ArgumentAt::Position(index),
        Argument::Named(named) => ArgumentAt::Name(bytes_to_str(named.name.value).to_string()),
    })
}

/// What a reference location in a file turned out to be.
enum Found {
    Declaration(Declaration),
    Call(CallSite),
    /// A comment, or an import: nothing to rewrite.
    Ignored,
    /// A reference the edit cannot follow: a callable string, a
    /// first-class callable, an argument placeholder.
    Unhandled,
}

/// A call's arguments and where they are written.
struct CallSite {
    args: Vec<Arg>,
    /// The bytes between its parentheses.
    interior: (usize, usize),
}

impl CallSite {
    fn of(list: &ArgumentList<'_>) -> Self {
        Self {
            args: list.arguments.iter().map(arg_of).collect(),
            interior: list_interior(list.left_parenthesis, list.right_parenthesis),
        }
    }

    fn of_partial(list: &PartialArgumentList<'_>) -> Option<Self> {
        let args = list
            .arguments
            .iter()
            .map(|arg| match arg {
                PartialArgument::Positional(p) => Some(arg_of(&Argument::Positional(p.clone()))),
                PartialArgument::Named(n) => Some(arg_of(&Argument::Named(n.clone()))),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            args,
            interior: list_interior(list.left_parenthesis, list.right_parenthesis),
        })
    }
}

fn list_interior(left: mago_span::Span, right: mago_span::Span) -> (usize, usize) {
    (left.end.offset as usize, right.start.offset as usize)
}

fn arg_of(argument: &Argument<'_>) -> Arg {
    let span = argument.span();
    let (value, name, unpack) = match argument {
        Argument::Positional(p) => (p.value, None, p.ellipsis.is_some()),
        Argument::Named(n) => (n.value, Some(bytes_to_str(n.name.value).to_string()), false),
    };
    Arg {
        span: (span.start.offset as usize, span.end.offset as usize),
        name,
        unpack,
        has_side_effects: !is_side_effect_free(value),
    }
}

/// Whether evaluating `expression` can do nothing but produce its value, so
/// a call that stops passing it behaves the same.
fn is_side_effect_free(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::Literal(_)
        | Expression::MagicConstant(_)
        | Expression::ConstantAccess(_)
        | Expression::Identifier(_)
        | Expression::Self_(_)
        | Expression::Static(_)
        | Expression::Parent(_)
        | Expression::Closure(_)
        | Expression::ArrowFunction(_)
        | Expression::CompositeString(_)
        | Expression::Variable(Variable::Direct(_)) => true,
        Expression::Parenthesized(inner) => is_side_effect_free(inner.expression),
        Expression::Access(access) => match access {
            mago_syntax::cst::Access::Property(p) => is_side_effect_free(p.object),
            mago_syntax::cst::Access::NullSafeProperty(p) => is_side_effect_free(p.object),
            mago_syntax::cst::Access::StaticProperty(p) => is_side_effect_free(p.class),
            mago_syntax::cst::Access::ClassConstant(c) => is_side_effect_free(c.class),
        },
        Expression::ArrayAccess(access) => {
            is_side_effect_free(access.array) && is_side_effect_free(access.index)
        }
        Expression::Array(array) => array.elements.iter().all(element_is_side_effect_free),
        Expression::LegacyArray(array) => array.elements.iter().all(element_is_side_effect_free),
        Expression::UnaryPrefix(unary) => {
            matches!(
                unary.operator,
                UnaryPrefixOperator::Not(_)
                    | UnaryPrefixOperator::Negation(_)
                    | UnaryPrefixOperator::Plus(_)
                    | UnaryPrefixOperator::BitwiseNot(_)
            ) && is_side_effect_free(unary.operand)
        }
        Expression::Binary(binary) => {
            is_side_effect_free(binary.lhs) && is_side_effect_free(binary.rhs)
        }
        Expression::Conditional(conditional) => {
            is_side_effect_free(conditional.condition)
                && conditional.then.is_none_or(is_side_effect_free)
                && is_side_effect_free(conditional.r#else)
        }
        _ => false,
    }
}

fn element_is_side_effect_free(element: &ArrayElement<'_>) -> bool {
    match element {
        ArrayElement::KeyValue(kv) => is_side_effect_free(kv.key) && is_side_effect_free(kv.value),
        ArrayElement::Value(v) => is_side_effect_free(v.value),
        ArrayElement::Variadic(v) => is_side_effect_free(v.value),
        ArrayElement::Missing(_) => true,
    }
}

/// What the reference at `offset` is.
fn classify(program: &Program<'_>, content: &str, offset: usize) -> Found {
    let at = offset as u32;
    let in_comment = program.trivia.iter().any(|trivia| {
        trivia.kind.is_comment() && trivia.span.start.offset <= at && at < trivia.span.end.offset
    });
    if in_comment {
        return Found::Ignored;
    }
    let on = |span: mago_span::Span| span.start.offset <= at && at < span.end.offset;
    innermost_at(program, at, |node| match node {
        Node::Use(_) => Some(Found::Ignored),
        Node::Function(_) | Node::Method(_) => {
            let function = FunctionLike::of(node)?;
            let decl = Declaration::of(program, content, function)?;
            let name_end = decl.name_start + decl.name.len();
            (decl.name_start <= offset && offset < name_end).then_some(Found::Declaration(decl))
        }
        Node::FunctionCall(call) if on(call.function.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        Node::MethodCall(call) if on(call.method.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        Node::NullSafeMethodCall(call) if on(call.method.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        Node::StaticMethodCall(call) if on(call.method.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        // `new Foo` without parentheses passes nothing to remove.
        Node::Instantiation(new) if on(new.class.span()) => Some(
            new.argument_list
                .as_ref()
                .map_or(Found::Ignored, |list| Found::Call(CallSite::of(list))),
        ),
        Node::Attribute(attribute) if on(attribute.name.span()) => {
            Some(match &attribute.argument_list {
                Some(list) => CallSite::of_partial(list).map_or(Found::Unhandled, Found::Call),
                None => Found::Ignored,
            })
        }
        Node::FunctionPartialApplication(p) if on(p.function.span()) => Some(Found::Unhandled),
        Node::MethodPartialApplication(p) if on(p.method.span()) => Some(Found::Unhandled),
        Node::StaticMethodPartialApplication(p) if on(p.method.span()) => Some(Found::Unhandled),
        _ => None,
    })
    .unwrap_or(Found::Unhandled)
}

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
        let Some(site) =
            crate::parser::with_parsed_program(content, "remove_parameter", |program, _| {
                cursor_site(program, offset)
            })
        else {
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
            crate::parser::with_parsed_program(&content, "remove_parameter", |program, text| {
                for offset in offsets {
                    match classify(program, text, offset) {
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
            });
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
