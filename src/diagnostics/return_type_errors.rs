//! Return type mismatch diagnostics.
//!
//! Walk methods and functions in the file and flag every `return`
//! statement where the returned expression's resolved type is
//! incompatible with the declared return type.
//!
//! Uses the same conservative approach as argument type checking:
//! when in doubt (unresolved types, `mixed`, complex generics),
//! the diagnostic is suppressed to avoid false positives.

use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::array::ArrayElement;
use mago_syntax::cst::expression::Expression;
use mago_syntax::cst::literal::Literal;
use mago_syntax::cst::statement::Statement;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::{bytes_to_str, literal_bytes_to_str};
use crate::class_lookup::{ArrayMismatch, first_rejected_array_entry};
use crate::class_lookup::{Fqn, ResolvedClassLoader, SourceClassLoader, find_class_at_offset};
use crate::parser::with_parsed_program;
use crate::php_type::{PhpType, TypeKind};
use crate::return_collection::collect_returns;
use crate::type_engine::resolver::{CtxLoaders, FileCtx, LendsLoaders, Loaders, VarResolutionCtx};
use crate::type_engine::variable::iterable_elements::resolve_expression_type;
use crate::types::ClassInfo;

use super::helpers::{
    ByteRange, FileDiagnosticContext, TypeCheckCtx, make_diagnostic, template_bounds,
    template_bounds_in_scope, with_type_check_ctx,
};
use super::type_errors::{fails_only_on_empty, fits_partially, is_type_compatible};

/// Diagnostic code used for return type mismatch diagnostics.
pub(crate) const TYPE_MISMATCH_RETURN_CODE: &str = "type_mismatch_return";

/// Inline ignores and PHPStan refer to the original expression even when
/// the editor underlines one of its entries several lines below it.
pub(crate) fn return_expression_line(diagnostic: &Diagnostic) -> Option<u32> {
    let data = diagnostic.data.as_ref()?;
    if diagnostic.source.as_deref() != Some("phpantom")
        || !matches!(&diagnostic.code, Some(Code::String(code)) if code == TYPE_MISMATCH_RETURN_CODE)
    {
        return None;
    }
    let offset = u32::try_from(data.get("returnLineOffset")?.as_u64()?).ok()?;
    diagnostic.range.start.line.checked_sub(offset)
}

// ── Collected return site info ──────────────────────────────────────────────

/// A single return statement's resolved type plus the byte range of
/// the return expression in source.
struct ResolvedReturn<'a> {
    /// Present only when the type came directly from the literal.
    elements: Option<&'a [ArrayElement<'a>]>,
    /// The resolved type of the return expression, or `None` for bare `return;`.
    ty: Option<PhpType>,
    /// Byte offset of the return expression (or `return` keyword for bare returns) start (inclusive).
    start: usize,
    /// Byte offset of the return expression (or `return` keyword for bare returns) end (exclusive).
    end: usize,
    /// The declared return type of the enclosing function/method.
    declared_type: PhpType,
}

impl ResolvedReturn<'_> {
    /// An unpack, overwritten key or computed key can break the correspondence
    /// between source elements and entries in the inferred shape.
    fn array_mismatch(&self, ty: &PhpType, ctx: &TypeCheckCtx<'_>) -> Option<(ByteRange, String)> {
        let elements = self.elements?;
        let shape = ty.shape_parts()?;
        if !shape.ordered || shape.tail.is_some() || shape.entries.len() != elements.len() {
            return None;
        }
        for (element, entry) in elements.iter().zip(shape.entries) {
            match element {
                ArrayElement::Value(_) => {}
                ArrayElement::KeyValue(pair) => match pair.key {
                    Expression::Literal(Literal::Integer(n))
                        if crate::php_type::is_canonical_int_key(bytes_to_str(n.raw)) => {}
                    Expression::Literal(Literal::String(s)) => {
                        // Different escape sequences can spell the same binary key.
                        // The shape only keeps the spelling when decoding failed.
                        s.value.and_then(literal_bytes_to_str)?;
                        // A negative key can change the next index from PHP 8.3.
                        // A quoted constant name is a string, even if the shape
                        // checker can resolve it as a constant.
                        if let Some(key) = entry.key.as_deref()
                            && (key.starts_with('-') && crate::php_type::is_canonical_int_key(key)
                                || crate::php_type::class_constant_key(key).is_some())
                        {
                            return None;
                        }
                    }
                    _ => return None,
                },
                _ => return None,
            }
        }
        let (index, key, mismatch) = first_rejected_array_entry(
            shape.entries,
            &self.declared_type,
            ctx.loaders.resolved_class_loader(),
            ctx.strict_types,
        )?;
        let (key_expr, value) = match elements.get(index)? {
            ArrayElement::KeyValue(pair) => (pair.key, pair.value),
            ArrayElement::Value(item) => (item.value, item.value),
            _ => return None,
        };
        let (expr, message) = match mismatch {
            ArrayMismatch::Key(expected) => (
                key_expr,
                format!(
                    "Returned array key expects {expected}, got {} (key {key})",
                    key.widen_scalar_literals()
                ),
            ),
            ArrayMismatch::Value => (
                value,
                format!(
                    "Return expects {}, got {} (at key {key})",
                    self.declared_type,
                    shape.entries.get(index)?.value_type
                ),
            ),
        };
        let span = expr.span();
        Some((
            (span.start.offset as usize, span.end.offset as usize),
            message,
        ))
    }
}

// ── Main diagnostic collection ──────────────────────────────────────────────

impl Backend {
    /// Collect return type mismatch diagnostics for a single file.
    ///
    /// Appends diagnostics to `out`.  The caller is responsible for
    /// publishing them via `textDocument/publishDiagnostics`.
    pub fn collect_return_type_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let ctx = FileDiagnosticContext::gather(self, uri);
        self.collect_return_type_diagnostics_with_context(&ctx, uri, content, out);
    }

    /// [`Self::collect_return_type_diagnostics`] over an already-gathered
    /// [`FileDiagnosticContext`].
    pub(crate) fn collect_return_type_diagnostics_with_context(
        &self,
        ctx: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let report_possibly_empty = self.possibly_empty_mismatches_enabled();
        let report_partial_union = self.partial_union_mismatches_enabled();
        let docblock_types = self.docblock_type_mismatches_enabled();
        with_type_check_ctx(self, &ctx.file, content, |ctx| {
            let report = |ret: &ResolvedReturn<'_>| {
                let mut entry_range = None;
                let message = match &ret.ty {
                    // Bare `return;` where the declared type allows `void`,
                    // including a docblock union such as `void|string` — OK.
                    None if ret
                        .declared_type
                        .union_members()
                        .iter()
                        .any(|member| member.is_void()) =>
                    {
                        return None;
                    }
                    // Bare `return;` in a non-void function — error.
                    None => format!(
                        "A function with return type {} must return a value",
                        ret.declared_type,
                    ),
                    // `return $expr;` in a void function — error.
                    Some(_) if ret.declared_type.is_void() => {
                        "A void function must not return a value".to_string()
                    }
                    // `return $expr;` with a compatible type — OK.
                    Some(ty)
                        if is_type_compatible(
                            ty,
                            &ret.declared_type,
                            ctx.loaders.resolved_class_loader(),
                            ctx.strict_types,
                        ) =>
                    {
                        return None;
                    }
                    // Only a `null` or `false` fails, which is opt-in.
                    Some(ty)
                        if !report_possibly_empty
                            && fails_only_on_empty(
                                ty,
                                &ret.declared_type,
                                ctx.loaders.resolved_class_loader(),
                                ctx.strict_types,
                            ) =>
                    {
                        return None;
                    }
                    // Some member of the union fits, which is opt-out.
                    Some(ty)
                        if !report_partial_union
                            && fits_partially(
                                ty,
                                &ret.declared_type,
                                ctx.loaders.resolved_class_loader(),
                                ctx.strict_types,
                            ) =>
                    {
                        return None;
                    }
                    // `return $expr;` with an incompatible type — error.
                    Some(ty) => match ret.array_mismatch(ty, ctx) {
                        Some((range, message)) => {
                            entry_range = Some(range);
                            message
                        }
                        None => format!("Return expects {}, got {}", ret.declared_type, ty),
                    },
                };
                let range = self.offset_range_to_lsp_range(uri, content, ret.start, ret.end)?;
                let mut diagnostic = make_diagnostic(
                    range,
                    DiagnosticSeverity::Error,
                    TYPE_MISMATCH_RETURN_CODE,
                    message,
                );
                if let Some((start, end)) = entry_range
                    && let Some(entry) = self.offset_range_to_lsp_range(uri, content, start, end)
                {
                    diagnostic.range = entry;
                    // A relative distance survives edits in preceding functions.
                    if entry.start.line > range.start.line {
                        diagnostic.data = Some(serde_json::json!({
                            "returnLineOffset": entry.start.line - range.start.line,
                        }));
                    }
                }
                Some(diagnostic)
            };
            with_parsed_program(content, "return_type_diagnostics", |program, _content| {
                let mut resolved_returns: Vec<ResolvedReturn> = Vec::new();
                for stmt in program.statements.iter() {
                    // A top-level statement lies in one `namespace` block.
                    let offset = stmt.span().start.offset;
                    process_top_level_statement(
                        stmt,
                        uri,
                        content,
                        ctx.file_ctx,
                        ctx.loaders.class_loader_at(offset),
                        ctx.loaders.resolved_class_loader(),
                        ctx.loaders.function_loader_at(offset),
                        ctx.loaders.constant_loader_at(offset),
                        self,
                        docblock_types,
                        &mut resolved_returns,
                    );
                }
                out.extend(resolved_returns.iter().filter_map(report));
            })
        });
    }
}

/// Finish the type operators a declared return type reads through a
/// constant.
///
/// `@return value-of<ID_TABLE>` names the values a table holds, but the
/// docblock parser only ever saw the constant's name.  Reading it here means
/// the body is checked against those values, where an unevaluated operator
/// widens to whatever a value could be in general and proves nothing.
fn evaluate_declared_return(
    declared: PhpType,
    current_class: &ClassInfo,
    file: FileCtx<'_>,
    loaders: CtxLoaders<'_>,
    backend: &Backend,
) -> PhpType {
    if !declared.needs_constant_evaluation() {
        return declared;
    }
    let ctx = backend.resolution_ctx_at(file, Some(current_class), 0, loaders);
    crate::type_engine::call_resolution::evaluate_constant_operands(&declared, &ctx)
        .unwrap_or(declared)
}

#[allow(clippy::too_many_arguments)]
/// Resolve the type of a return expression and push a `ResolvedReturn`.
///
/// For bare `return;` statements (`maybe_expr` is `None`), pushes with
/// `ty: None` — the diagnostic emission handles these specially.
/// For `return $expr;`, resolves the expression type and pushes with
/// `ty: Some(resolved_type)`.
fn resolve_return_and_push<'a>(
    maybe_expr: Option<&'a Expression<'a>>,
    start: usize,
    end: usize,
    stmt_start: usize,
    declared_return: &PhpType,
    template_bounds: &HashMap<String, PhpType>,
    current_class: &ClassInfo,
    content: &str,
    file_ctx: &crate::types::FileContext,
    class_loader: &SourceClassLoader<'_>,
    resolved_class_loader: &ResolvedClassLoader<'_>,
    loaders: Loaders<'_>,
    backend: &Backend,
    out: &mut Vec<ResolvedReturn<'a>>,
) {
    if !super::incremental::reports_site(start as u32) {
        return;
    }
    match maybe_expr {
        None => {
            // Bare `return;` — push with ty: None for the emission logic.
            out.push(ResolvedReturn {
                elements: None,
                ty: None,
                start,
                end,
                declared_type: declared_return.clone(),
            });
        }
        Some(expr) => {
            // `return $expr;` — skip void-declared functions here;
            // they'll be flagged regardless of the expression type.
            if declared_return.is_void() {
                out.push(ResolvedReturn {
                    elements: None,
                    ty: Some(PhpType::untyped()), // placeholder; message ignores it
                    start,
                    end,
                    declared_type: declared_return.clone(),
                });
                return;
            }

            // `name_loader` is the source-name loader for a type read from a
            // docblock, and the resolved-name loader for one the engine
            // produced.  The template bounds are resolved names, so they go
            // in after the type's own names are read.
            let resolve_class_names =
                |ty: PhpType, name_loader: &dyn Fn(&str) -> Option<Arc<ClassInfo>>| {
                    let ty = ty.resolve_names(&|name: &str| {
                        if name.contains("__anonymous@") {
                            return name.to_string();
                        }
                        if let Some(cls) = name_loader(name) {
                            cls.fqn().to_string()
                        } else {
                            name.to_string()
                        }
                    });
                    let ty = if template_bounds.is_empty() {
                        ty
                    } else {
                        ty.substitute(template_bounds)
                    };
                    // A Laravel model operator is a name for a class too, and
                    // this is where names become classes. Leaving it for the
                    // comparison alone would report the operator's own
                    // spelling back at the reader, who wrote a type that does
                    // name something.
                    crate::laravel::expand_model_type(&ty, resolved_class_loader)
                };

            // A standalone `/** @var Type */` docblock (no variable name)
            // immediately above the `return` keyword casts the returned
            // expression's type outright (PHPStan semantics), so it wins
            // over whatever the expression itself resolves to.
            if let Some(cast) =
                crate::type_engine::variable::forward_walk::find_preceding_nameless_var_cast(
                    content, stmt_start,
                )
                && !cast.is_untyped()
                && !cast.is_empty()
            {
                out.push(ResolvedReturn {
                    elements: None,
                    ty: Some(resolve_class_names(cast, class_loader)),
                    start,
                    end,
                    declared_type: declared_return.clone(),
                });
                return;
            }

            let var_ctx = VarResolutionCtx {
                loaders,
                resolved_class_cache: Some(&backend.resolved_class_cache),
                ..VarResolutionCtx::new(
                    "",
                    FileCtx::new(
                        content,
                        &file_ctx.classes,
                        resolved_class_loader,
                        class_loader,
                    )
                    .with_imports(Some(file_ctx.use_map_at(start as u32)))
                    .with_backend(Some(backend))
                    .with_uri(file_ctx.uri.as_deref()),
                    current_class,
                    start as u32,
                )
            };

            let ty = resolve_expression_type(expr, &var_ctx).unwrap_or_else(PhpType::untyped);

            // Skip unresolved types.
            if ty.is_untyped()
                || ty.is_empty()
                || matches!(&ty.kind(), TypeKind::Raw(s) if s.is_empty())
            {
                return;
            }

            // Resolve short class names to FQN.
            let ty = resolve_class_names(ty, &|name| resolved_class_loader(Fqn::new(name)));

            out.push(ResolvedReturn {
                elements: match expr {
                    Expression::Array(array) => Some(array.elements.as_slice()),
                    Expression::LegacyArray(array) => Some(array.elements.as_slice()),
                    _ => None,
                },
                ty: Some(ty),
                start,
                end,
                declared_type: declared_return.clone(),
            });
        }
    }
}

/// The return type the index holds for the function `uri` declares at
/// `func_offset`, with the `@return` docblock already merged over the native
/// hint, or only the native hint when `docblock_types` is off.
///
/// Only this file's own declaration will do.  A same-named function in another
/// file has a docblock that says nothing about the body being checked, so the
/// index entry is accepted only when it was contributed by `uri`, and a name
/// another file won the race for is looked up among the runners-up instead.
fn indexed_return_type(
    backend: &Backend,
    file_ctx: &crate::types::FileContext,
    uri: &str,
    func_name: &str,
    func_offset: u32,
    docblock_types: bool,
) -> Option<(PhpType, HashMap<String, PhpType>)> {
    let fqn = file_ctx.resolve_name_at(func_name, func_offset);
    let declared = || {
        {
            let fmap = backend.global_functions().read();
            for name in [fqn.as_str(), func_name] {
                if let Some((decl_uri, fi)) = fmap.get(name)
                    && decl_uri == uri
                {
                    return Some(fi.clone());
                }
            }
        }
        let dups = backend.symbols.duplicate_functions.read();
        [fqn.as_str(), func_name]
            .into_iter()
            .find_map(|name| dups.get(name).and_then(|by_uri| by_uri.get(uri)).cloned())
    };

    let mut fi = declared()?;
    if !docblock_types {
        return Some((fi.native_return_type?, HashMap::new()));
    }
    // Checked once the index is no longer locked: it loads classes.
    backend.verify_function_doc_types(&mut fi);
    let bounds = template_bounds(&fi.template_params, &fi.template_param_bounds);
    Some((fi.return_type?, bounds))
}

#[allow(clippy::too_many_arguments)]
/// Walk a top-level statement looking for function/class declarations.
fn process_top_level_statement<'a>(
    stmt: &'a Statement<'a>,
    uri: &str,
    content: &str,
    file_ctx: &crate::types::FileContext,
    class_loader: &SourceClassLoader<'_>,
    resolved_class_loader: &ResolvedClassLoader<'_>,
    function_loader: &dyn Fn(&str, u32) -> Option<crate::types::FunctionInfo>,
    constant_loader: &dyn Fn(&str, u32) -> Option<Option<String>>,
    backend: &Backend,
    docblock_types: bool,
    out: &mut Vec<ResolvedReturn<'a>>,
) {
    match stmt {
        Statement::Namespace(ns) => {
            for inner in ns.statements().iter() {
                process_top_level_statement(
                    inner,
                    uri,
                    content,
                    file_ctx,
                    class_loader,
                    resolved_class_loader,
                    function_loader,
                    constant_loader,
                    backend,
                    docblock_types,
                    out,
                );
            }
        }
        _ if let Some(body) = crate::parser::class_like_body(stmt) => {
            for member in body.members {
                process_class_member(
                    member,
                    content,
                    file_ctx,
                    class_loader,
                    resolved_class_loader,
                    function_loader,
                    constant_loader,
                    backend,
                    docblock_types,
                    out,
                );
            }
        }
        Statement::Function(func) => {
            let func_name = bytes_to_str(func.name.value);
            let func_offset = func.name.span.start.offset;
            if !super::incremental::reports_site(func_offset) {
                return;
            }

            // Extract the declared return type.  Prefer the indexed
            // `FunctionInfo`, where the parser has already merged the
            // `@return` docblock over the native hint, so a body is checked
            // against `array<string, int>` rather than bare `array`.  Falling
            // back to the AST hint covers a function the index has not caught
            // up with yet.
            let (declared_return, template_bounds) = match indexed_return_type(
                backend,
                file_ctx,
                uri,
                func_name,
                func_offset,
                docblock_types,
            ) {
                Some((ret, bounds)) => (Some(ret), bounds),
                None => (
                    func.return_type_hint
                        .as_ref()
                        .map(|rth| crate::parser::extract_hint_type(&rth.hint)),
                    HashMap::new(),
                ),
            };

            let declared_return = match declared_return {
                Some(t) if !t.is_untyped() && !t.is_mixed() => t,
                _ => return,
            };
            let declared_return = if template_bounds.is_empty() {
                declared_return
            } else {
                declared_return.substitute(&template_bounds)
            };

            // Skip generators.
            if crate::parser::contains_own_yield(func.body.statements.iter()) {
                return;
            }

            // Collect return statements (both bare and with values).
            let mut returns: Vec<(Option<&Expression<'_>>, usize, usize, usize)> = Vec::new();
            collect_returns(func.body.statements.iter(), &mut returns);

            if returns.is_empty() {
                return;
            }

            let placeholder;
            let current_class = match find_class_at_offset(&file_ctx.classes, func_offset) {
                Some(cc) => cc,
                None => {
                    placeholder =
                        crate::class_lookup::class_context_placeholder(content, func_offset);
                    &placeholder
                }
            };

            let declared_return = evaluate_declared_return(
                declared_return,
                current_class,
                FileCtx::new(
                    content,
                    &file_ctx.classes,
                    resolved_class_loader,
                    class_loader,
                )
                .with_imports(Some(file_ctx.use_map_at(func_offset))),
                CtxLoaders::without_macro_this(function_loader),
                backend,
            );

            let owned_loaders = backend.diagnostic_loaders_over(function_loader, constant_loader);
            let loaders = owned_loaders.loaders();

            for (maybe_expr, start, end, stmt_start) in returns {
                resolve_return_and_push(
                    maybe_expr,
                    start,
                    end,
                    stmt_start,
                    &declared_return,
                    &template_bounds,
                    current_class,
                    content,
                    file_ctx,
                    class_loader,
                    resolved_class_loader,
                    loaders,
                    backend,
                    out,
                );
            }
        }
        Statement::Declare(declare) => {
            use mago_syntax::cst::declare::DeclareBody;
            match &declare.body {
                DeclareBody::Statement(inner) => {
                    process_top_level_statement(
                        inner,
                        uri,
                        content,
                        file_ctx,
                        class_loader,
                        resolved_class_loader,
                        function_loader,
                        constant_loader,
                        backend,
                        docblock_types,
                        out,
                    );
                }
                DeclareBody::ColonDelimited(body) => {
                    for s in body.statements.iter() {
                        process_top_level_statement(
                            s,
                            uri,
                            content,
                            file_ctx,
                            class_loader,
                            resolved_class_loader,
                            function_loader,
                            constant_loader,
                            backend,
                            docblock_types,
                            out,
                        );
                    }
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
/// Process a class member (looking for methods with return types).
fn process_class_member<'a>(
    member: &'a mago_syntax::cst::class_like::member::ClassLikeMember<'a>,
    content: &str,
    file_ctx: &crate::types::FileContext,
    class_loader: &SourceClassLoader<'_>,
    resolved_class_loader: &ResolvedClassLoader<'_>,
    function_loader: &dyn Fn(&str, u32) -> Option<crate::types::FunctionInfo>,
    constant_loader: &dyn Fn(&str, u32) -> Option<Option<String>>,
    backend: &Backend,
    docblock_types: bool,
    out: &mut Vec<ResolvedReturn<'a>>,
) {
    use mago_syntax::cst::class_like::member::ClassLikeMember;
    use mago_syntax::cst::class_like::method::MethodBody;

    let method = match member {
        ClassLikeMember::Method(m) => m,
        _ => return,
    };

    let body = match &method.body {
        MethodBody::Concrete(block) => &block.statements,
        MethodBody::Abstract(_) => return,
    };

    let method_name = bytes_to_str(method.name.value);
    let method_offset = method.name.span.start.offset;
    if !super::incremental::reports_site(method_offset) {
        return;
    }

    // Find the enclosing class to look up the method's declared return type.
    let enclosing = find_class_at_offset(&file_ctx.classes, method_offset);
    let current_class = match enclosing {
        Some(cls) => cls,
        None => return,
    };

    // Look up the method's declared return type from the parsed MethodInfo.
    let method_info = current_class.get_method(method_name);
    let declared_return = method_info.and_then(|mi| {
        if docblock_types {
            mi.return_type.clone()
        } else {
            mi.native_return_type.clone()
        }
    });

    let declared_return = match declared_return {
        Some(t) if !t.is_untyped() && !t.is_mixed() => t,
        _ => return,
    };
    let template_bounds = template_bounds_in_scope(
        current_class,
        method_info,
        resolved_class_loader,
        &backend.resolved_class_cache,
    );
    let declared_return = if template_bounds.is_empty() {
        declared_return
    } else {
        declared_return.substitute(&template_bounds)
    };

    // Skip generators.
    if crate::parser::contains_own_yield(body.iter()) {
        return;
    }

    // Collect return statements (both bare and with values).
    let mut returns: Vec<(Option<&Expression<'_>>, usize, usize, usize)> = Vec::new();
    collect_returns(body.iter(), &mut returns);

    if returns.is_empty() {
        return;
    }

    // Resolve the declared return type's `self`/`static`/`parent`/`$this`
    // to concrete class names for accurate comparison, then expand any
    // remaining short class names to their fully-qualified form.  Inside a
    // trait the keywords name the class using it, as they do in the body.
    let keyword = |kw: &str| {
        crate::type_engine::trait_context::resolve_class_keyword_in(
            kw,
            Some(current_class),
            &file_ctx.classes,
            resolved_class_loader,
            Some(backend),
        )
    };
    let self_fqn = keyword("self").unwrap_or_else(|| current_class.fqn().to_string());
    let parent_fqn = keyword("parent");
    let declared_return = declared_return
        .resolve_self_refs(&self_fqn, parent_fqn.as_deref())
        .resolve_names(&|name: &str| {
            if name.contains("__anonymous@") {
                return name.to_string();
            }
            if let Some(cls) = resolved_class_loader(Fqn::new(name)) {
                cls.fqn().to_string()
            } else {
                name.to_string()
            }
        });

    let declared_return = evaluate_declared_return(
        declared_return,
        current_class,
        FileCtx::new(
            content,
            &file_ctx.classes,
            resolved_class_loader,
            class_loader,
        )
        .with_imports(Some(file_ctx.use_map_at(method_offset))),
        CtxLoaders::without_macro_this(function_loader),
        backend,
    );
    let declared_return =
        crate::laravel::expand_model_type(&declared_return, resolved_class_loader);

    let owned_loaders = backend.diagnostic_loaders_over(function_loader, constant_loader);
    let loaders = owned_loaders.loaders();

    for (maybe_expr, start, end, stmt_start) in returns {
        resolve_return_and_push(
            maybe_expr,
            start,
            end,
            stmt_start,
            &declared_return,
            &template_bounds,
            current_class,
            content,
            file_ctx,
            class_loader,
            resolved_class_loader,
            loaders,
            backend,
            out,
        );
    }
}
