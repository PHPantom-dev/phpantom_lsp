//! Signature help (`textDocument/signatureHelp`).
//!
//! When the cursor is inside the parentheses of a function or method call,
//! this module resolves the callable and returns its signature (parameter
//! names, types, and return type) along with the index of the parameter
//! currently being typed.
//!
//! The primary detection path uses precomputed [`CallSite`] data from the
//! [`SymbolMap`] (AST-based, handles chains and nesting correctly).  When
//! the symbol map has no matching call site (e.g. the parser couldn't
//! recover an unclosed paren), we fall back to text-based backward
//! scanning so that signature help still works on incomplete code.

use std::collections::HashSet;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::completion::named_args::{
    extract_call_expression, find_enclosing_open_paren, is_function_definition_paren,
    position_to_char_offset,
};
use crate::php_type::PhpType;

use crate::symbol_map::SymbolMap;
use crate::text_position::position_to_offset;
use crate::types::*;

/// Information about a signature help call site, extracted from the source
/// text around the cursor.
struct CallSiteContext {
    /// The call expression in a format suitable for resolution (same
    /// format as [`NamedArgContext::call_expression`]).
    call_expression: String,
    /// Zero-based index of the parameter the cursor is currently on,
    /// determined by counting top-level commas before the cursor.
    active_parameter: u32,
    /// Byte offset just past the call's `(`.
    args_start: usize,
}

// ─── AST-based detection ────────────────────────────────────────────────────

/// Detect the call site using precomputed [`CallSite`] data from the
/// symbol map.
///
/// Converts the LSP `Position` to a byte offset, finds the innermost
/// `CallSite` whose argument list contains the cursor, and computes the
/// active parameter index from the precomputed comma offsets.
fn detect_call_site_from_map(
    symbol_map: &SymbolMap,
    content: &str,
    position: Position,
) -> Option<CallSiteContext> {
    let cursor_byte_offset = position_to_offset(content, position);
    let cs = symbol_map.find_enclosing_call_site(cursor_byte_offset)?;
    let active = cs
        .comma_offsets
        .iter()
        .filter(|&&comma| comma < cursor_byte_offset)
        .count() as u32;
    Some(CallSiteContext {
        call_expression: cs.call_expression.to_string(),
        active_parameter: active,
        args_start: cs.args_start as usize,
    })
}

// ─── Text-based detection (fallback) ────────────────────────────────────────

/// Detect whether the cursor is inside a function/method call using
/// text-based backward scanning.
///
/// This is the **fallback** path used when the AST-based detection
/// (via `detect_call_site_from_map`) has no hit — typically because the
/// parser couldn't recover the call node from incomplete code (e.g. an
/// unclosed `(`).
///
/// Returns `None` if the cursor is not inside call parentheses.
fn detect_call_site_text_fallback(content: &str, position: Position) -> Option<CallSiteContext> {
    let chars: Vec<char> = content.chars().collect();
    let cursor = position_to_char_offset(&chars, position)?;

    // Find the enclosing open paren.  We search backward from the cursor
    // position itself (not from a word-start like named-arg detection does)
    // because signature help should fire even when the cursor is right
    // after a comma or the open paren with no identifier typed yet.
    let open_paren = find_enclosing_open_paren(&chars, cursor)?;

    // Suppress signature help when the cursor is inside the parameter
    // list of a function/method *definition* rather than a call.
    // Method definitions are already suppressed because
    // `extract_call_expression` returns a bare method name that
    // doesn't resolve as a callable.  Standalone function definitions
    // (`function foo(`) *do* resolve when a global function with the
    // same name exists, so we need an explicit check.
    if is_function_definition_paren(&chars, open_paren) {
        return None;
    }

    let call_expr = extract_call_expression(&chars, open_paren)?;
    if call_expr.is_empty() {
        return None;
    }

    // The active parameter is the number of top-level commas between the
    // `(` and the cursor.
    let args_text: String = chars[open_paren + 1..cursor].iter().collect();
    let active = crate::text_scan::top_level_commas(&args_text).count() as u32;

    Some(CallSiteContext {
        call_expression: call_expr,
        active_parameter: active,
        args_start: chars[..=open_paren].iter().map(|ch| ch.len_utf8()).sum(),
    })
}

/// Whether the `(` ending just before `args_start` is a bracket of code still
/// open at `cursor`, rather than one in a comment or a string, or the cursor
/// itself sitting in a comment.  The text fallback scans backwards and cannot
/// tell those apart on its own.
fn paren_is_open_code(content: &str, cursor: usize, args_start: usize) -> bool {
    crate::completion::source::code_context::code_context_at(content, cursor)
        .and_then(|context| context.enclosing_paren().map(|paren| paren.offset))
        .is_some_and(|offset| offset + 1 == args_start)
}

// ─── Signature building ─────────────────────────────────────────────────────

/// Format a single parameter for the signature label using the **native**
/// PHP type hint (not the docblock-enriched effective type).
///
/// Optional (non-variadic) parameters with a known default value include
/// ` = <value>` so the user can see the default at a glance.
fn format_param_label(param: &ParameterInfo) -> String {
    let mut parts = Vec::new();
    if let Some(ref th) = param.native_type_hint {
        parts.push(th.to_string());
    }
    if param.is_variadic {
        parts.push(format!("...{}", param.name));
    } else if param.is_reference {
        parts.push(format!("&{}", param.name));
    } else {
        parts.push(param.name.to_string());
    }
    let base = parts.join(" ");
    if !param.is_required
        && !param.is_variadic
        && let Some(ref dv) = param.default_value
    {
        return format!("{} = {}", base, dv);
    }
    base
}

/// Build per-parameter documentation markdown.
///
/// When the effective type (`type_hint`) differs from the native PHP type
/// (`native_type_hint`), the effective type is shown (shortened to base
/// names) in an inline code span so the user sees the richer docblock
/// type.  If a `@param` description is also present it is appended after
/// the type.
///
/// Returns `None` when there is nothing to show (no description and the
/// types are identical or absent).
fn build_param_documentation(param: &ParameterInfo) -> Option<Documentation> {
    let native = param.native_type_hint.as_ref();
    let desc = param.description.as_deref();

    let show_effective = match (param.displayed_type(), native) {
        (Some(eff), Some(nat)) => !eff.equivalent(nat),
        (Some(_), None) => true,
        _ => false,
    };

    let shortened = param.displayed_type().map(crate::hover::shorten_php_type);
    let value = match (show_effective, desc) {
        (true, Some(d)) => format!("`{}` {}", shortened.as_deref().unwrap_or(""), d),
        (true, None) => format!("`{}`", shortened.as_deref().unwrap_or("")),
        (false, Some(d)) => d.to_string(),
        (false, None) => return None,
    };

    Some(Documentation::MarkupContent(MarkupContent {
        kind: MarkupKind::Markdown,
        value,
    }))
}

/// Build a `SignatureInformation` from a callable's metadata.
///
/// The label uses **native** PHP types for parameters and a shortened
/// (base-name) effective return type.  Per-parameter documentation shows
/// the `@param` description, optionally prefixed with the effective type
/// when it differs from the native type.
fn build_signature(
    params: &[ParameterInfo],
    return_type: Option<&PhpType>,
) -> SignatureInformation {
    // Build the label: `(param1, param2, ...): ReturnType`
    // The callable name is omitted — the user already knows what they
    // are calling and the editor shows it in the surrounding code.
    let param_labels: Vec<String> = params.iter().map(format_param_label).collect();
    let params_str = param_labels.join(", ");
    let ret = format!(
        ": {}",
        return_type.map_or_else(
            || PhpType::mixed().to_string(),
            crate::hover::shorten_php_type
        )
    );
    let label = format!("({}){}", params_str, ret);

    // Build ParameterInformation using label offsets.  The offsets are
    // byte offsets into the label string (UTF-16 code unit offsets are
    // also accepted, but since PHP identifiers are ASCII the byte
    // offsets match).
    let mut param_infos = Vec::with_capacity(params.len());
    let mut offset = 1; // skip the leading `(`

    for (idx, (pl, param)) in param_labels.iter().zip(params.iter()).enumerate() {
        let start = offset as u32;
        let end = (offset + pl.len()) as u32;
        param_infos.push(ParameterInformation {
            label: ParameterInformationLabel::Tuple((start, end)),
            documentation: build_param_documentation(param),
        });
        offset += pl.len();
        if idx < param_labels.len() - 1 {
            offset += 2; // ", "
        }
    }

    SignatureInformation {
        label,
        documentation: None,
        parameters: Some(param_infos),
        active_parameter: None,
    }
}

// ─── Resolution ─────────────────────────────────────────────────────────────

/// Resolved callable information ready to be turned into a
/// `SignatureHelp` response.
///
/// This is a thin projection of [`ResolvedCallableTarget`] kept for
/// local use within this module.  Only the fields actually consumed by
/// `resolve_signature` are retained.
struct ResolvedCallable {
    /// The parameters of the callable.
    parameters: Vec<ParameterInfo>,
    /// Optional return type (effective / docblock-enriched).
    return_type: Option<PhpType>,
}

impl From<crate::types::ResolvedCallableTarget> for ResolvedCallable {
    fn from(t: crate::types::ResolvedCallableTarget) -> Self {
        Self {
            parameters: t.parameters.into_vec(),
            return_type: t.return_type,
        }
    }
}

// ─── First-class callable target extraction (AST-based) ────────────────────

use crate::atom::bytes_to_str;
use crate::type_engine::type_ops::condition_facts;
use mago_span::HasSpan;
use mago_syntax::cst::*;

/// A partial application assignment (`$fn = target(...)`, `$fn =
/// target(?, 1)`) recorded by [`collect_fcc_assignments`], or a later
/// assignment of some other value to a variable that held one.
pub(crate) struct FccAssignment {
    /// The assigned variable, with its `$` prefix.
    var_name: Box<str>,
    /// Where the assignment expression ends.
    end: u32,
    /// The partial application assigned, or `None` when the variable is
    /// assigned some other value and no longer holds it.
    callable: Option<AssignedCallable>,
    /// What the closure literal assigned asserts about a parameter by its
    /// body, when it is one that does.
    guard: Option<ClosureGuard>,
    /// The innermost block or control structure the assignment sits in.
    /// Only code inside it is sure to run after the assignment.
    block: (u32, u32),
    /// The index in [`FccAssignments::scopes`] of the innermost function,
    /// method, closure or arrow function the assignment sits in, or `None`
    /// at file scope.  It is only visible from that scope itself, not from
    /// a function or method declared inside it.
    scope: Option<usize>,
}

/// The parameters of a closure and what its body asserts about one of them.
pub(crate) type ClosureGuard = (Vec<ParameterInfo>, crate::types::TypeAssertion);

impl FccAssignment {
    /// Whether the value assigned is one a lookup can answer with.
    fn holds_callable(&self) -> bool {
        self.callable.is_some() || self.guard.is_some()
    }
}

/// A file's [`FccAssignment`]s, with every function-like body, so a lookup
/// can tell file scope from a body that assigns none.
#[derive(Default)]
pub(crate) struct FccAssignments {
    /// Sorted by variable, then scope, then end, so the assignments one
    /// body makes to one variable form a run a lookup can binary search.
    /// Within a body they never nest, so that run is in source order.
    assignments: Vec<FccAssignment>,
    /// In source order of their start, which the walk visits them in.
    scopes: Vec<FccScope>,
}

/// A function, method, closure or arrow function body.
struct FccScope {
    span: (u32, u32),
    /// The index in [`FccAssignments::scopes`] of the body it sits in.
    parent: Option<usize>,
    /// The variables of the enclosing body it sees.
    captures: Captures,
}

/// Which of the enclosing body's variables a function-like body sees.
enum Captures {
    /// None: a function or method.
    Nothing,
    /// Those its `use` clause lists: a closure.
    Only(Vec<Box<str>>),
    /// All but those its parameters shadow: an arrow function.
    AllBut(Vec<Box<str>>),
}

impl Captures {
    fn includes(&self, var_name: &str) -> bool {
        match self {
            Captures::Nothing => false,
            Captures::Only(names) => names.iter().any(|n| &**n == var_name),
            Captures::AllBut(names) => !names.iter().any(|n| &**n == var_name),
        }
    }
}

/// The partial application a variable holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AssignedCallable {
    /// The callable target text (`makePen`, `$obj->method`, `Foo::bar`).
    pub(crate) target: String,
    /// Where the callable was created; its receiver and imports belong to this site.
    pub(crate) offset: u32,
    /// The argument text a partial application with placeholders was
    /// written with (`1, ?`), or `None` for a first-class callable.
    pub(crate) bound: Option<String>,
}

/// Every first-class callable assignment in `statements`, in source
/// order, each tagged with the function-like body it sits in.
pub(crate) fn collect_fcc_assignments(
    statements: &[Statement<'_>],
    content: &str,
) -> FccAssignments {
    let names = |vars: &mut dyn Iterator<Item = &DirectVariable<'_>>| -> Vec<Box<str>> {
        vars.map(|v| bytes_to_str(v.name).into()).collect()
    };
    let mut out = FccAssignments::default();
    let mut held_callable: HashSet<Box<str>> = HashSet::new();
    for stmt in statements {
        let whole_file = (0, u32::MAX);
        crate::parser::walk_nodes_with(Node::Statement(stmt), (None, whole_file), |node, state| {
            let (scope, block) = state;
            let captures = match node {
                Node::Function(_) | Node::Method(_) => Some(Captures::Nothing),
                Node::Closure(closure) => Some(Captures::Only(names(
                    &mut closure
                        .use_clause
                        .iter()
                        .flat_map(|clause| clause.variables.iter().map(|v| &v.variable)),
                ))),
                Node::ArrowFunction(arrow) => Some(Captures::AllBut(names(
                    &mut arrow.parameter_list.parameters.iter().map(|p| &p.variable),
                ))),
                Node::ExpressionStatement(expr_stmt) => {
                    if let Some(found) = fcc_assignment_in_expr(expr_stmt.expression, scope, block, content)
                        // Another value only matters to a variable that held
                        // a callable, so the rest are not recorded.
                        && (found.holds_callable() || held_callable.contains(&found.var_name))
                    {
                        if found.holds_callable() && !held_callable.contains(&found.var_name) {
                            held_callable.insert(found.var_name.clone());
                        }
                        out.assignments.push(found);
                    }
                    None
                }
                Node::Block(_)
                | Node::If(_)
                | Node::Switch(_)
                | Node::While(_)
                | Node::DoWhile(_)
                | Node::For(_)
                | Node::Foreach(_) => {
                    let span = node.span();
                    return Some((scope, (span.start.offset, span.end.offset)));
                }
                _ => None,
            };
            if let Some(captures) = captures {
                let span = node.span();
                out.scopes.push(FccScope {
                    span: (span.start.offset, span.end.offset),
                    parent: scope,
                    captures,
                });
                let span = (span.start.offset, span.end.offset);
                return Some((Some(out.scopes.len() - 1), span));
            }
            Some(state)
        });
    }
    debug_assert!(out.scopes.is_sorted_by_key(|s| s.span.0));
    out.assignments
        .sort_by(|a, b| (&a.var_name, a.scope, a.end).cmp(&(&b.var_name, b.scope, b.end)));
    out
}

/// The partial application `var_name` (with `$` prefix) holds at
/// `cursor_offset`: the last assignment to it that ends before the cursor
/// in the body holding the cursor, when that assigns one.  A closure or
/// arrow function that captures the variable sees the last one before it
/// in the body around it.
fn find_fcc_target(
    assignments: &FccAssignments,
    var_name: &str,
    cursor_offset: u32,
) -> Option<AssignedCallable> {
    let (index, _) = last_assignment(assignments, var_name, cursor_offset)?;
    assignments.assignments[index].callable.clone()
}

/// What the closure `var_name` (with `$` prefix) holds at `cursor_offset`
/// asserts by its body.
///
/// `None` unless the closure is certain to be the one held: it is the only
/// value the body assigns the variable once it holds a callable, and the
/// assignment is not in a branch the cursor is outside of.
fn find_closure_guard(
    assignments: &FccAssignments,
    var_name: &str,
    cursor_offset: u32,
) -> Option<ClosureGuard> {
    let (index, seen_from) = last_assignment(assignments, var_name, cursor_offset)?;
    let list = &assignments.assignments;
    let found = &list[index];
    let guard = found.guard.as_ref()?;
    let same_variable =
        |other: &FccAssignment| other.var_name == found.var_name && other.scope == found.scope;
    let reassigned = index
        .checked_sub(1)
        .is_some_and(|i| same_variable(&list[i]))
        || list.get(index + 1).is_some_and(same_variable);
    let certain = (found.block.0..=found.block.1).contains(&seen_from);
    (!reassigned && certain).then(|| guard.clone())
}

/// The index in [`FccAssignments::assignments`] of the assignment
/// [`find_fcc_target`] reads, and where the body it sits in sees it from:
/// the cursor, or the start of the closure that captures the variable.
fn last_assignment(
    assignments: &FccAssignments,
    var_name: &str,
    cursor_offset: u32,
) -> Option<(usize, u32)> {
    // Bodies nest, so every body holding the cursor encloses the last one
    // to start before it, and the innermost is the first on its way out.
    let scopes = &assignments.scopes;
    let mut scope = scopes
        .partition_point(|s| s.span.0 <= cursor_offset)
        .checked_sub(1);
    while let Some(i) = scope
        && scopes[i].span.1 < cursor_offset
    {
        scope = scopes[i].parent;
    }
    let mut before = cursor_offset;
    loop {
        let key = (var_name, scope);
        let list = &assignments.assignments;
        let run_end =
            list.partition_point(|a| (&*a.var_name, a.scope, a.end) <= (var_name, scope, before));
        if let Some(found) = run_end
            .checked_sub(1)
            .filter(|&i| (&*list[i].var_name, list[i].scope) == key)
        {
            return Some((found, before));
        }
        let body = &assignments.scopes[scope?];
        if !body.captures.includes(var_name) {
            return None;
        }
        before = body.span.0;
        scope = body.parent;
    }
}

/// The assignment to a variable `expr` makes, recording the partial
/// application it assigns (`$fn = target(...)`), if any.
fn fcc_assignment_in_expr(
    expr: &Expression<'_>,
    scope: Option<usize>,
    block: (u32, u32),
    content: &str,
) -> Option<FccAssignment> {
    let Expression::Assignment(assignment) = expr else {
        return None;
    };
    let Expression::Variable(Variable::Direct(dv)) = assignment.lhs else {
        return None;
    };
    let callable = match assignment.rhs {
        Expression::PartialApplication(pa) => Some(AssignedCallable {
            target: extract_callable_text_from_partial(pa, content)?,
            offset: pa.span().start.offset,
            bound: (!pa.is_first_class_callable())
                .then(|| {
                    let list = pa.get_argument_list();
                    content.get(
                        list.left_parenthesis.end.offset as usize
                            ..list.right_parenthesis.start.offset as usize,
                    )
                })
                .flatten()
                .map(|text| text.trim().to_string()),
        }),
        // `Closure::fromCallable([$this, 'm'])` makes the same closure
        // `$this->m(...)` does.
        Expression::Call(Call::StaticMethod(call)) => from_callable_target(call, content),
        _ => None,
    };
    let guard = condition_facts::closure_assertion(crate::parser::unwrap_parens(assignment.rhs))
        .map(|(parameters, assertion)| {
            let parameters = crate::parser::extract_parameters(parameters, None, None, None);
            (parameters, assertion)
        });
    Some(FccAssignment {
        var_name: bytes_to_str(dv.name).into(),
        end: assignment.span().end.offset,
        callable,
        guard,
        block,
        scope,
    })
}

/// The function or method `Closure::fromCallable(…)` wraps, when its
/// argument names one (a callable string or an array callable).
fn from_callable_target(call: &StaticMethodCall<'_>, content: &str) -> Option<AssignedCallable> {
    let Expression::Identifier(class) = call.class else {
        return None;
    };
    let ClassLikeMemberSelector::Identifier(method) = &call.method else {
        return None;
    };
    if !bytes_to_str(class.value())
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("Closure")
        || !bytes_to_str(method.value).eq_ignore_ascii_case("fromCallable")
    {
        return None;
    }
    let [Argument::Positional(arg)] = call.argument_list.arguments.as_slice() else {
        return None;
    };
    if arg.ellipsis.is_some() {
        return None;
    }
    let span = arg.value.span();
    let text = content.get(span.start.offset as usize..span.end.offset as usize)?;
    let target = crate::type_engine::variable::array_func_rules::named_callable_callee(text)?;
    // `[Foo::class, 'm']` may name an instance method, which PHP refuses
    // to call statically; read as the call `Foo::m()` it would not be.
    if target.contains("::") {
        return None;
    }
    Some(AssignedCallable {
        target,
        offset: span.start.offset,
        bound: None,
    })
}

/// Extract the callable target text from a `PartialApplication` AST
/// node by reading the source text for the callee portion (everything
/// before the argument list).
fn extract_callable_text_from_partial(
    pa: &partial_application::PartialApplication<'_>,
    content: &str,
) -> Option<String> {
    let (callee_start, callee_end) = match pa {
        partial_application::PartialApplication::Function(f) => {
            let span = f.function.span();
            (span.start.offset as usize, span.end.offset as usize)
        }
        partial_application::PartialApplication::Method(m) => {
            let start = m.object.span().start.offset as usize;
            let end = m.method.span().end.offset as usize;
            (start, end)
        }
        partial_application::PartialApplication::StaticMethod(s) => {
            let start = s.class.span().start.offset as usize;
            let end = s.method.span().end.offset as usize;
            (start, end)
        }
    };

    let text = content.get(callee_start..callee_end)?.trim();
    if text.is_empty() {
        return None;
    }
    Some(text.to_string())
}

impl Backend {
    /// Handle a `textDocument/signatureHelp` request.
    ///
    /// Returns `Some(SignatureHelp)` when the cursor is inside a
    /// function or method call and the callable can be resolved, or
    /// `None` otherwise.
    ///
    /// Detection strategy:
    /// 1. **AST-based** — look up the precomputed `CallSite` in the
    ///    symbol map.  This handles chains, nesting, and strings correctly.
    /// 2. **Text fallback** — when the symbol map has no hit (e.g. the
    ///    parser couldn't recover the call node from incomplete code),
    ///    fall back to the text-based backward scanner.
    pub(crate) fn handle_signature_help(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<SignatureHelp> {
        let cursor_offset = position_to_offset(content, position);
        let ctx = self.file_context_at(uri, cursor_offset);

        // ── Early bail-out: cursor inside a closure/arrow-fn body ───
        // When the cursor is inside a closure or arrow function body
        // that is itself an argument to a call, suppress signature help
        // for that outer call.  The user is writing code *inside* the
        // closure, not filling in arguments to the outer call.
        //
        // This check runs once, before both detection paths, so it
        // covers the AST-based path and the text-based fallback alike.
        let symbol_map = self.symbol_map_for(uri);
        if let Some(ref sm) = symbol_map
            && let Some(call) = sm.find_enclosing_call_site(cursor_offset)
            && sm.is_inside_nested_scope_of_call(cursor_offset, call)
        {
            return None;
        }

        // A template's lowering passes what the template wrote to calls of
        // its own (an echo to `e()`, a directive to its helper), which the
        // template never wrote and so has no signature to show.
        let lowering_call =
            |site: &CallSiteContext| self.is_template_lowering_call(uri, content, site.args_start);

        // ── Primary path: AST-based detection via symbol map ────────
        let map_site = symbol_map
            .as_ref()
            .and_then(|sm| detect_call_site_from_map(sm, content, position));
        if map_site.as_ref().is_some_and(lowering_call) {
            return None;
        }
        if let Some(site) = map_site
            && let Some(result) = self.resolve_signature(&site, content, position, &ctx)
        {
            return Some(result);
        }

        // ── Fallback: text-based detection ──────────────────────────
        // The parser may not have produced a call node (e.g. unclosed
        // paren while typing).  The text scanner handles this because
        // it only needs an unmatched `(`.
        if let Some(site) = detect_call_site_text_fallback(content, position)
            && !lowering_call(&site)
            && paren_is_open_code(content, cursor_offset as usize, site.args_start)
        {
            // Try with current AST first.
            if let Some(result) = self.resolve_signature(&site, content, position, &ctx) {
                return Some(result);
            }

            // Patch content (insert `);` at cursor) and retry with
            // a re-parsed AST so resolution can find class context.
            let patched = Self::patch_content_for_signature(content, position);
            if patched != content {
                let reparsed = self.reparse_file(&patched);
                if !reparsed.is_empty() {
                    let patched_ctx = self.with_reparsed_file(&ctx, reparsed);
                    if let Some(result) =
                        self.resolve_signature(&site, &patched, position, &patched_ctx)
                    {
                        return Some(result);
                    }
                }
            }
        }

        None
    }

    fn resolve_signature(
        &self,
        site: &CallSiteContext,
        content: &str,
        position: Position,
        ctx: &FileContext,
    ) -> Option<SignatureHelp> {
        let resolved = self.resolve_callable(&site.call_expression, content, position, ctx)?;

        let sig = build_signature(&resolved.parameters, resolved.return_type.as_ref());
        Some(SignatureHelp {
            signatures: vec![sig],
            active_signature: Some(0),
            active_parameter: Some(ActiveParameter::Int(clamp_active_param(
                site.active_parameter,
                &resolved.parameters,
            ))),
        })
    }

    /// Resolve a call expression string to the callable's metadata.
    ///
    /// Delegates to the shared [`Backend::resolve_callable_target`] and
    /// converts the result into the local [`ResolvedCallable`] type.
    fn resolve_callable(
        &self,
        expr: &str,
        content: &str,
        position: Position,
        ctx: &FileContext,
    ) -> Option<ResolvedCallable> {
        self.resolve_callable_target(expr, content, position, ctx)
            .map(ResolvedCallable::from)
    }

    /// Find the partial application a variable holds, from an assignment
    /// like `$fn = someTarget(...)`: its callable target string (e.g.
    /// `"makePen"`, `"$obj->method"`, `"ClassName::method"`) and the
    /// arguments it binds.
    ///
    /// This enables signature help for first-class callable invocations:
    /// `$fn = makePen(...); $fn()` shows `makePen`'s parameters.
    ///
    /// Looks the assignment up among the file's partial application
    /// assignments, which the active parse cache collects once per pass.
    pub(crate) fn extract_callable_target_from_variable(
        var_name: &str,
        content: &str,
        cursor_offset: u32,
    ) -> Option<AssignedCallable> {
        crate::parser::with_fcc_assignments(content, |assignments| {
            find_fcc_target(assignments, var_name, cursor_offset)
        })
    }

    /// What the closure literal `var_name` holds at `cursor_offset` asserts
    /// about a parameter by its body, with the closure's parameters.  Class
    /// names are left as the file writes them.
    pub(crate) fn closure_guard_held_by(
        var_name: &str,
        content: &str,
        cursor_offset: u32,
    ) -> Option<ClosureGuard> {
        crate::parser::with_fcc_assignments(content, |assignments| {
            find_closure_guard(assignments, var_name, cursor_offset)
        })
    }

    /// The call invoking `var_name` with `call_args` at `cursor_offset`
    /// makes, as source text, when the variable holds a partial application
    /// of a named function or method: `$fn = $r->make(1, ?); $fn($class)`
    /// calls `$r->make(1, $class)`.
    ///
    /// `None` for a partial application of another callable value, whose
    /// type already says what invoking it returns.
    pub(crate) fn invoked_partial_application_call(
        var_name: &str,
        content: &str,
        cursor_offset: u32,
        call_args: &str,
    ) -> Option<String> {
        let assigned =
            Self::extract_callable_target_from_variable(var_name, content, cursor_offset)?;
        if assigned.target.starts_with('$') && !assigned.target.contains("->") {
            return None;
        }
        let args = match assigned.bound.as_deref() {
            Some(bound) => crate::call_args::bind_partial_text_arguments(bound, call_args),
            None => call_args.to_string(),
        };
        Some(format!("{}({})", assigned.target, args))
    }

    /// Insert `);` at the cursor position so that an unclosed call
    /// expression becomes syntactically valid.
    ///
    /// This is the same patching strategy used by named-argument
    /// completion (see `handler::patch_content_at_cursor`).
    fn patch_content_for_signature(content: &str, position: Position) -> String {
        // Convert the LSP position (UTF-16 column) to an absolute byte
        // offset, preserving the original line terminators (including
        // CRLF), then splice `);` in at that point.
        let byte_offset = crate::text_position::position_to_byte_offset(content, position);
        let mut result = String::with_capacity(content.len() + 2);
        result.push_str(&content[..byte_offset]);
        result.push_str(");");
        result.push_str(&content[byte_offset..]);
        result
    }
}

/// Clamp the active parameter index so it doesn't exceed the parameter
/// count.  For variadic parameters, the index stays on the last parameter
/// even when the user types additional arguments.
fn clamp_active_param(active: u32, params: &[ParameterInfo]) -> u32 {
    if params.is_empty() {
        return 0;
    }
    let last = (params.len() - 1) as u32;
    active.min(last)
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
#[path = "signature_help_tests.rs"]
mod tests;
