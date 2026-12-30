//! The argument type check: resolve every call site's argument types in one
//! walk of the AST, resolve the callable each site invokes, and compare each
//! argument with the parameter it fills.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use mago_span::HasSpan;
use mago_syntax::cst::PartialArgument;
use mago_syntax::cst::argument::Argument;
use mago_syntax::cst::expression::Expression;
use mago_syntax::cst::literal::Literal;
use mago_syntax::walker::Walker;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::class_lookup::{
    Fqn, ResolvedClassLoader, first_rejected_callable_param, missing_required_shape_keys,
    shape_breaks_list_order, undeclared_shape_keys,
};
use crate::parser::{with_parse_cache, with_parsed_program};
use crate::php_type::{PhpType, TypeKind, is_array_like_name};
use crate::resolution::FileLoaders;
use crate::symbol_map::CallSite;
use crate::type_engine::variable::iterable_elements::resolve_expression_type;
use crate::types::{FileContext, ParameterInfo, ResolvedCallableTarget};

use super::super::helpers::{
    CallTargetCache, FileDiagnosticContext, is_position_independent_call_expression,
    make_diagnostic,
};
use super::{
    TYPE_MISMATCH_ARGUMENT_CODE, fails_only_on_empty, fits_partially, has_strict_types,
    is_type_compatible,
};

// ── Resolved argument info ──────────────────────────────────────────────────

/// A single argument's resolved type plus the byte range of the
/// expression in source.  Collected inside `with_parsed_program` so
/// we don't need to keep AST references alive.
struct ResolvedArg {
    /// The resolved type of the argument expression.
    ty: PhpType,
    /// Byte offset of the argument expression start (inclusive).
    start: usize,
    /// Byte offset of the argument expression end (exclusive).
    end: usize,
    /// String literal values extracted from array argument elements,
    /// with their byte offset spans.  Used for `model-property<Model>`
    /// validation when the param type is an array with `model-property`
    /// in a generic position.
    array_string_literals: Vec<(String, usize, usize)>,
    /// Whether the argument is an array written out at the call site
    /// with every key spelled as a literal, so its resolved shape lists
    /// the value's keys in the order the value has them.  See
    /// [`enumerates_all_keys`].
    enumerates_all_keys: bool,
}

#[cfg(feature = "yii")]
/// An argument passed other than by a call expression, such as one a DI
/// definition lists for the container to pass (see
/// [`Backend::check_passed_arguments`]).
pub(crate) struct PassedArgument {
    /// The type of the value passed.
    pub(crate) ty: PhpType,
    /// Byte offset of the value's start (inclusive).
    pub(crate) start: usize,
    /// Byte offset of the value's end (exclusive).
    pub(crate) end: usize,
    /// The parameter it is passed to by name, without the `$`.
    pub(crate) name: Option<String>,
}

#[cfg(feature = "yii")]
/// A call something other than a call expression makes (see
/// [`Backend::check_passed_arguments`]).
pub(crate) struct PassedCall<'a> {
    /// What is called.
    pub(crate) target: &'a ResolvedCallableTarget,
    /// What is passed to it.
    pub(crate) args: Vec<PassedArgument>,
    /// Whether the code that makes the call declares `strict_types`, which
    /// need not be the file the arguments are written in.
    pub(crate) strict_types: bool,
}

/// All resolved argument types for a single call site.
struct ResolvedCallArgs {
    args: Vec<ResolvedArg>,
    /// The bounds of the `@template` parameters in scope at the call site.
    /// They have been substituted into each argument type, and a parameter
    /// type bound from those arguments names the same templates, so it
    /// gets the same substitution before the two are compared.
    template_bounds: HashMap<String, PhpType>,
}

/// Whether the expression is an array literal whose keys are all known
/// statically, so the order of the keys in the shape inferred from it is
/// the order of the array's keys.
///
/// A shape that came from a variable was built by watching assignments,
/// and lists its keys in the order they were seen, which a branch join
/// can reorder. An array written out at the call site has no such
/// history: every key is right there, in its place.
///
/// A single entry written without a key, or spread in with `...`, is
/// enough to disqualify the literal. `[]` itself enumerates all (zero) of
/// its keys, so it is not disqualified.
fn enumerates_all_keys(expr: &Expression<'_>) -> bool {
    use mago_syntax::cst::array::ArrayElement;

    let elements = match expr {
        Expression::Array(arr) => &arr.elements,
        Expression::LegacyArray(arr) => &arr.elements,
        _ => return false,
    };

    elements.iter().all(|elem| match elem {
        ArrayElement::KeyValue(kv) => matches!(
            kv.key,
            Expression::Literal(Literal::String(_) | Literal::Integer(_))
        ),
        _ => false,
    })
}

/// Extract string literal values from array expression elements.
///
/// Collects both keys and values so that `model-property<Model>`
/// validation works regardless of whether the model-property type
/// is in the key or value position of the param's array generic.
fn extract_array_string_literals(expr: &Expression<'_>) -> Vec<(String, usize, usize)> {
    use mago_syntax::cst::array::ArrayElement;

    let elements = match expr {
        Expression::Array(arr) => &arr.elements,
        Expression::LegacyArray(arr) => &arr.elements,
        _ => return Vec::new(),
    };

    let mut literals = Vec::new();
    let mut push_string = |s: &mago_syntax::cst::literal::LiteralString| {
        if let Some(content) = crate::text_scan::unquote_php_string(bytes_to_str(s.raw)) {
            let start = s.span.start.offset as usize;
            let end = s.span.end.offset as usize;
            literals.push((content.to_string(), start, end));
        }
    };
    for elem in elements.iter() {
        match elem {
            ArrayElement::KeyValue(kv) => {
                if let Expression::Literal(Literal::String(s)) = kv.key {
                    push_string(s);
                }
                if let Expression::Literal(Literal::String(s)) = kv.value {
                    push_string(s);
                }
            }
            ArrayElement::Value(v) => {
                if let Expression::Literal(Literal::String(s)) = v.value {
                    push_string(s);
                }
            }
            _ => {}
        }
    }
    literals
}

/// Extract the model name from a `model-property<Model>` type that
/// appears as a generic argument of an array/list type.
fn extract_model_property_from_array_type(ty: &PhpType) -> Option<String> {
    let TypeKind::Generic(g) = ty.kind() else {
        return None;
    };
    if !is_array_like_name(&g.name) && !g.name.eq_ignore_ascii_case("list") {
        return None;
    }
    for arg in &g.args {
        if let TypeKind::Generic(inner) = arg.kind()
            && inner.name.eq_ignore_ascii_case("model-property")
            && inner.args.len() == 1
        {
            return inner.args[0].base_name().map(|s| s.to_string());
        }
    }
    None
}

// ── AST walking: collect argument expressions keyed by args_start ───────────

/// Argument expressions with their byte ranges, keyed by the call site's
/// `args_start`.
type ArgExpressions<'a> = HashMap<u32, Vec<(&'a Expression<'a>, usize, usize)>>;

/// Try to register the argument expressions of an [`ArgumentList`] if its
/// `args_start` offset matches one of the call sites we are interested in.
fn try_collect_argument_list<'a>(
    arg_list: &'a mago_syntax::cst::argument::ArgumentList<'a>,
    call_site_starts: &HashSet<u32>,
    result: &mut ArgExpressions<'a>,
) {
    let args_start = arg_list.left_parenthesis.end.offset;
    if !call_site_starts.contains(&args_start) {
        return;
    }
    let expressions: Vec<(&'a Expression<'a>, usize, usize)> = arg_list
        .arguments
        .iter()
        .map(|arg| {
            let value = match arg {
                Argument::Positional(pos) => pos.value,
                Argument::Named(named) => named.value,
            };
            let start = value.span().start.offset as usize;
            let end = value.span().end.offset as usize;
            (value, start, end)
        })
        .collect();
    result.insert(args_start, expressions);
}

/// Try to register the partial argument expressions of an [`PartialArgumentList`] if its
/// `args_start` offset matches one of the call sites we are interested in.
fn try_collect_partial_argument_list<'a>(
    arg_list: &'a mago_syntax::cst::argument::PartialArgumentList<'a>,
    call_site_starts: &HashSet<u32>,
    result: &mut ArgExpressions<'a>,
) {
    let args_start = arg_list.left_parenthesis.end.offset;
    if !call_site_starts.contains(&args_start) {
        return;
    }
    // Placeholders have no expression and therefore no type to validate.
    // Keep only supplied positional/named arguments.
    let expressions: Vec<(&'a Expression<'a>, usize, usize)> = arg_list
        .arguments
        .iter()
        .filter_map(|arg| {
            let value = match arg {
                PartialArgument::Positional(pos) => pos.value,
                PartialArgument::Named(named) => named.value,
                PartialArgument::NamedPlaceholder(_)
                | PartialArgument::Placeholder(_)
                | PartialArgument::VariadicPlaceholder(_) => return None,
            };
            let start = value.span().start.offset as usize;
            let end = value.span().end.offset as usize;
            Some((value, start, end))
        })
        .collect();
    result.insert(args_start, expressions);
}

/// Walker that records the argument expressions of every call site whose
/// `args_start` offset is one we care about (`starts`). The generated
/// traversal visits every argument list in the tree; the two overrides
/// register the ones in `starts`, and default recursion descends into
/// argument values to find nested calls.
struct CallArgWalker<'s> {
    starts: &'s HashSet<u32>,
}

impl<'a, 's> Walker<'a, 'a, ArgExpressions<'a>> for CallArgWalker<'s> {
    crate::ast_walk::iterative_binary_walk!('a, 'a, ArgExpressions<'a>);

    fn walk_in_argument_list(
        &self,
        node: &'a mago_syntax::cst::argument::ArgumentList<'a>,
        context: &mut ArgExpressions<'a>,
    ) {
        try_collect_argument_list(node, self.starts, context);
    }

    fn walk_in_partial_argument_list(
        &self,
        node: &'a mago_syntax::cst::argument::PartialArgumentList<'a>,
        context: &mut ArgExpressions<'a>,
    ) {
        try_collect_partial_argument_list(node, self.starts, context);
    }
}

// ── Main diagnostic collection ──────────────────────────────────────────────

impl Backend {
    /// Collect argument type mismatch diagnostics for a single file.
    ///
    /// Appends diagnostics to `out`.  The caller is responsible for
    /// publishing them via `textDocument/publishDiagnostics`.
    pub fn collect_argument_type_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let ctx = FileDiagnosticContext::gather(self, uri);
        self.collect_argument_type_diagnostics_with_context(&ctx, uri, content, out);
    }

    /// [`Self::collect_argument_type_diagnostics`] over an already-gathered
    /// [`FileDiagnosticContext`].
    pub(crate) fn collect_argument_type_diagnostics_with_context(
        &self,
        ctx: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let symbol_map = &ctx.symbol_map;
        let file_ctx = &ctx.file;

        // Activate the thread-local parse cache so that every call to
        // `with_parsed_program(content, …)` in the resolution pipeline
        // reuses the same parsed AST instead of re-parsing the file.
        let _parse_guard = with_parse_cache(content);

        // Build the set of call site args_start offsets for the AST walk.
        // Only include sites without argument unpacking.
        let call_site_starts: HashSet<u32> = symbol_map
            .call_sites
            .iter()
            .filter(|cs| is_checked_site(cs))
            .map(|cs| cs.args_start)
            .collect();

        if call_site_starts.is_empty() {
            return;
        }

        let loaders = self.file_loaders(file_ctx);
        let (resolved_map, strict_types) =
            self.resolve_call_arguments(content, &call_site_starts, file_ctx, &loaders);
        let check = ArgumentCheck::new(
            self,
            uri,
            content,
            loaders.resolved_class_loader(),
            strict_types,
        );

        // Call-expression resolution cache: avoids re-resolving the
        // same call expression (e.g. `ClassName::method`) at every
        // call site that uses it.
        //
        // Only expressions that are guaranteed to resolve to the same
        // target everywhere in the file are cached (see
        // `is_position_independent_call_expression`).  Variable-based
        // calls (`$listener->handle`, `$repo->save`) are NOT cached
        // because the same variable name can hold different types in
        // different methods or after reassignment, and neither are
        // `self::`/`static::`/`parent::` calls, whose target depends on
        // the enclosing class at the call site.  Calls through a
        // literal class name (`Foo::bar`) and plain function calls
        // (`array_map`) are safe to cache.
        // One per `namespace` block: the same text can name a different
        // target under another block's imports.
        let call_targets = CallTargetCache::new(file_ctx);

        // ── Walk every call site ────────────────────────────────────
        for call_site in &symbol_map.call_sites {
            if !is_checked_site(&call_site) {
                continue;
            }
            let Some(args) = resolved_map.get(&call_site.args_start) else {
                continue;
            };
            let Some(target) =
                self.resolve_call_site_target(&call_site, content, file_ctx, &call_targets)
            else {
                continue;
            };
            let call = CheckedCall::new(&target, args, check.class_loader);
            check.check_call_site(&call_site, &call, out);
        }
    }

    /// Walk the AST once, collect the argument expressions of the call
    /// sites starting at `call_site_starts`, and resolve their types — all
    /// inside the `with_parsed_program` closure so AST references never
    /// escape the arena lifetime.  Also answers whether the file declares
    /// `strict_types=1`.
    fn resolve_call_arguments(
        &self,
        content: &str,
        call_site_starts: &HashSet<u32>,
        file_ctx: &FileContext,
        loaders: &FileLoaders,
    ) -> (HashMap<u32, ResolvedCallArgs>, bool) {
        let resolved_class_loader = loaders.resolved_class_loader();
        with_parsed_program(content, "type_error_diagnostics", |program, _content| {
            let strict_types = has_strict_types(program);

            // Phase 1: walk the AST and collect raw argument expressions
            // keyed by args_start offset.
            let mut expr_map: ArgExpressions<'_> = HashMap::new();
            let walker = CallArgWalker {
                starts: call_site_starts,
            };
            for stmt in program.statements.iter() {
                walker.walk_statement(stmt, &mut expr_map);
            }

            // Phase 2: resolve types for each collected expression.
            let mut result: HashMap<u32, ResolvedCallArgs> = HashMap::new();
            for (args_start, exprs) in &expr_map {
                let var_ctx = loaders.var_ctx_at(content, *args_start);
                let current_class_info = var_ctx.current_class;

                let template_bounds = super::super::helpers::template_bounds_in_scope(
                    current_class_info,
                    super::super::helpers::method_declared_before(current_class_info, *args_start),
                    resolved_class_loader,
                    &self.resolved_class_cache,
                );

                let mut resolved_args = Vec::with_capacity(exprs.len());
                for &(arg_expr, start, end) in exprs {
                    // Use the argument expression's own start offset
                    // as the cursor position so that variable
                    // resolution only sees assignments *before* this
                    // expression.  Without this, `$type = Enum::from($type)`
                    // would resolve the RHS `$type` to `Enum` (the
                    // result of the assignment on the same line)
                    // instead of the prior `string` value from the
                    // foreach key.
                    let arg_ctx = var_ctx.with_cursor_offset(start as u32);
                    let ty = resolve_expression_type(arg_expr, &arg_ctx)
                        .unwrap_or_else(PhpType::untyped);
                    // A template in scope is known only by its bound, and
                    // must not be looked up as a class of the same name.
                    let ty = if template_bounds.is_empty() {
                        ty
                    } else {
                        ty.substitute(&template_bounds)
                    };
                    // Resolve any short class names in the arg type
                    // to FQN via the class loader.  Variable
                    // resolution may return raw docblock names
                    // (e.g. `SubscriptionProduct` instead of its
                    // FQN) — normalise them so that comparisons
                    // against parameter types (which are already
                    // FQN from resolve_parent_class_names) succeed.
                    let ty = ty.resolve_names(&|name: &str| {
                        // Don't FQN-ify anonymous class names — they
                        // use synthetic names (`__anonymous@<offset>`)
                        // that are only resolvable via the local-class
                        // shortcut in the class loader.  Prepending
                        // the namespace would break that lookup.
                        if name.contains("__anonymous@") {
                            return name.to_string();
                        }
                        if let Some(cls) = resolved_class_loader(Fqn::new(name)) {
                            cls.fqn().to_string()
                        } else {
                            name.to_string()
                        }
                    });
                    // Expand @phpstan-type / @psalm-type aliases so
                    // that e.g. `Payload` becomes `array{name: string,
                    // phone: string}` before the compatibility check.
                    let ty = crate::type_engine::type_ops::aliases::resolve_type_alias_typed(
                        &ty,
                        &current_class_info.fqn(),
                        &file_ctx.classes,
                        resolved_class_loader,
                    )
                    .unwrap_or(ty);
                    let array_string_literals = extract_array_string_literals(arg_expr);
                    resolved_args.push(ResolvedArg {
                        ty,
                        start,
                        end,
                        array_string_literals,
                        enumerates_all_keys: enumerates_all_keys(arg_expr),
                    });
                }
                result.insert(
                    *args_start,
                    ResolvedCallArgs {
                        args: resolved_args,
                        template_bounds,
                    },
                );
            }
            (result, strict_types)
        })
    }

    #[cfg(feature = "yii")]
    /// Check the arguments of `call`, which something other than a call
    /// expression makes, the way the arguments of a call are checked.
    pub(crate) fn check_passed_arguments(
        &self,
        uri: &str,
        content: &str,
        class_loader: &ResolvedClassLoader<'_>,
        call: PassedCall<'_>,
        out: &mut Vec<Diagnostic>,
    ) {
        let PassedCall {
            target,
            args,
            strict_types,
        } = call;
        let check = ArgumentCheck::new(self, uri, content, class_loader, strict_types);
        let mut names = Vec::with_capacity(args.len());
        let resolved = ResolvedCallArgs {
            args: args
                .into_iter()
                .map(|arg| {
                    names.push(arg.name);
                    ResolvedArg {
                        ty: arg.ty,
                        start: arg.start,
                        end: arg.end,
                        array_string_literals: Vec::new(),
                        enumerates_all_keys: false,
                    }
                })
                .collect(),
            template_bounds: HashMap::new(),
        };
        let call = CheckedCall::new(target, &resolved, class_loader);
        let mut positional_idx = 0;
        for (arg_idx, (arg, name)) in resolved.args.iter().zip(&names).enumerate() {
            let Some(param) =
                param_for_argument(name.as_deref(), &target.parameters, &mut positional_idx)
            else {
                continue;
            };
            check.check_argument(
                &call,
                FilledParam {
                    arg,
                    arg_idx,
                    positional_idx,
                    param,
                },
                out,
            );
        }
    }

    /// Resolve the callable a call site invokes.
    ///
    /// Class-level template substitution happens inside
    /// `resolve_callable_target` (driven by the variable's generic type
    /// string); method-level template substitution uses the site's
    /// argument text.  So a site is resolved on its own when its target
    /// depends on where it is (a receiver variable's assigned type, or the
    /// enclosing class behind `self::`/`static::`/`parent::`) or when it
    /// passes arguments, and only a position-independent call without
    /// arguments goes through the per-file cache.
    fn resolve_call_site_target(
        &self,
        call_site: &CallSite,
        content: &str,
        file_ctx: &FileContext,
        call_targets: &CallTargetCache,
    ) -> Option<ResolvedCallableTarget> {
        let expr = call_site.call_expression;
        // The raw argument text, from which method-level @template
        // parameters are resolved.
        let call_args_text = content
            .get(call_site.args_start as usize..call_site.args_end as usize)
            .map(str::trim)
            .filter(|text| !text.is_empty());

        if !is_position_independent_call_expression(expr) || call_args_text.is_some() {
            self.resolve_callable_target_with_args_at_offset(
                expr,
                content,
                call_site.args_start,
                file_ctx,
                call_args_text,
            )
        } else {
            call_targets.target(self, expr, content, call_site.args_start, file_ctx)
        }
    }
}

/// Whether the argument check looks at a call site.  Calls with argument
/// unpacking are skipped: the types of the individual arguments are
/// unknown.
fn is_checked_site(call_site: &CallSite) -> bool {
    !call_site.has_unpacking && super::super::incremental::reports_site(call_site.args_start)
}

/// The parameter an argument fills: the one called `name` for a named
/// argument, else the next positional one, counted by `positional_idx`.  A
/// trailing variadic parameter collects the positional arguments past it and
/// the named ones no other parameter answers to.
fn param_for_argument<'p>(
    name: Option<&str>,
    params: &'p [ParameterInfo],
    positional_idx: &mut usize,
) -> Option<&'p ParameterInfo> {
    let variadic = || params.last().filter(|p| p.is_variadic);
    if let Some(name) = name {
        return params
            .iter()
            .find(|p| p.name.trim_start_matches('$') == name)
            .or_else(variadic);
    }
    let param = params.get(*positional_idx).or_else(variadic);
    *positional_idx += 1;
    param
}

/// The name a call site passes argument `arg_idx` by, when it does.
fn named_argument<'c>(call_site: &CallSite<'c>, arg_idx: usize) -> Option<&'c str> {
    let index = arg_idx as u32;
    let position = call_site
        .named_arg_indices
        .iter()
        .position(|&i| i == index)?;
    call_site.named_arg_names.get(position)
}

/// The type each argument to an untyped variadic must have, given the
/// type its `@param` tag declares.  A tag spelling an array type
/// (Mockery's `@param array<class-string<T>|T> $args` on `...$args`)
/// describes the array the arguments are collected into, so each
/// argument is one of its elements, as PHPStan reads it. A bare `array`
/// (Magento's `@param array $argc` on `__(...$argc)`) names no element
/// type, so every argument is accepted: `None`.
fn variadic_tag_element(tag_type: &PhpType) -> Option<&PhpType> {
    const ARRAY_KEYWORDS: [&str; 4] = ["array", "list", "non-empty-array", "non-empty-list"];
    let is_array = match tag_type.kind() {
        TypeKind::Array(_) => true,
        TypeKind::Generic(g) => ARRAY_KEYWORDS
            .iter()
            .any(|keyword| g.name.eq_ignore_ascii_case(keyword)),
        TypeKind::Named(name) => {
            if ARRAY_KEYWORDS
                .iter()
                .any(|keyword| name.eq_ignore_ascii_case(keyword))
            {
                return None;
            }
            false
        }
        _ => false,
    };
    if is_array {
        Some(tag_type.extract_value_type(false).unwrap_or(tag_type))
    } else {
        Some(tag_type)
    }
}

/// What every argument check in one file shares.
pub(super) struct ArgumentCheck<'a> {
    backend: &'a Backend,
    uri: &'a str,
    content: &'a str,
    pub(super) class_loader: &'a ResolvedClassLoader<'a>,
    pub(super) strict_types: bool,
    report_possibly_empty: bool,
    report_partial_union: bool,
    /// Whether an argument is checked against the parameter's docblock
    /// type, or only its native one.
    docblock_types: bool,
}

/// One call site's callee and resolved arguments.
struct CheckedCall<'a> {
    target: &'a ResolvedCallableTarget,
    args: &'a ResolvedCallArgs,
    /// Class that `self` / `static` / `parent` in the signature refer to.
    /// This is the class the callable was resolved on, never the
    /// syntactic prefix of the call expression: in
    /// `$this->state->canChangeTo(…)` the enclosing class is not the one
    /// declaring `canChangeTo`.  `self` on an inherited method is already
    /// bound to its declaring class by the inheritance merge, so anything
    /// still bare here was declared on the owner itself.
    context_class: Option<String>,
    context_parent: Option<String>,
}

/// One argument of a call and the parameter it fills.
#[derive(Clone, Copy)]
struct FilledParam<'a> {
    arg: &'a ResolvedArg,
    arg_idx: usize,
    /// How many positional arguments there are up to and including this one.
    positional_idx: usize,
    param: &'a ParameterInfo,
}

impl<'a> CheckedCall<'a> {
    fn new(
        target: &'a ResolvedCallableTarget,
        args: &'a ResolvedCallArgs,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Self {
        let context_class = target.owner_class.map(|fqn| fqn.to_string());
        let context_parent = context_class.as_ref().and_then(|fqn| {
            class_loader(Fqn::new(fqn))
                .and_then(|cls| cls.parent_class.as_ref().map(|p| p.to_string()))
        });
        Self {
            target,
            args,
            context_class,
            context_parent,
        }
    }

    /// `ty` with `self` / `static` / `parent` bound to the class the
    /// callable was resolved on.
    fn bind_relative_class_refs<'t>(&self, ty: &'t PhpType) -> Cow<'t, PhpType> {
        match &self.context_class {
            Some(fqn) if ty.contains_relative_class_ref() => {
                Cow::Owned(ty.resolve_self_refs_bounded(fqn, self.context_parent.as_deref()))
            }
            _ => Cow::Borrowed(ty),
        }
    }
}

impl<'a> ArgumentCheck<'a> {
    fn new(
        backend: &'a Backend,
        uri: &'a str,
        content: &'a str,
        class_loader: &'a ResolvedClassLoader<'a>,
        strict_types: bool,
    ) -> Self {
        Self {
            backend,
            uri,
            content,
            class_loader,
            strict_types,
            // Read once for the whole pass, so the flags cannot change
            // mid-pass.
            report_possibly_empty: backend.possibly_empty_mismatches_enabled(),
            report_partial_union: backend.partial_union_mismatches_enabled(),
            docblock_types: backend.docblock_type_mismatches_enabled(),
        }
    }

    pub(super) fn range(&self, start: usize, end: usize) -> Option<Range> {
        self.backend
            .offset_range_to_lsp_range(self.uri, self.content, start, end)
    }

    fn check_call_site(&self, call_site: &CallSite, call: &CheckedCall, out: &mut Vec<Diagnostic>) {
        // Track how many positional args we've seen so far for
        // mapping positional args to parameter indices.
        let mut positional_idx: usize = 0;
        let mut first_param_arg = None;
        for (arg_idx, arg) in call.args.args.iter().enumerate() {
            // Skip spread arguments.
            if call_site.spread_arg_indices.contains(&(arg_idx as u32)) {
                continue;
            }
            // An argument beyond the declared parameters has none to
            // be checked against.
            let Some(param) = param_for_argument(
                named_argument(call_site, arg_idx),
                &call.target.parameters,
                &mut positional_idx,
            ) else {
                continue;
            };
            if std::ptr::eq(param, call.target.parameters.as_ptr()) {
                first_param_arg = Some((&arg.ty, arg.start, arg.end));
            }
            self.check_argument(
                call,
                FilledParam {
                    arg,
                    arg_idx,
                    positional_idx,
                    param,
                },
                out,
            );
        }
        self.check_enum_from(
            call_site,
            call.context_class.as_deref(),
            first_param_arg,
            out,
        );
    }

    /// Check one argument against the parameter it fills.
    fn check_argument(
        &self,
        call: &CheckedCall,
        filled: FilledParam<'_>,
        out: &mut Vec<Diagnostic>,
    ) {
        let FilledParam { arg, param, .. } = filled;
        // An out-parameter's declared type describes what the
        // callee *writes* through the reference, not what the
        // caller has to hand over. The value going in is whatever
        // the variable happened to hold, and the standard library
        // — where nearly every parameter of this shape comes from
        // — does not check it: `preg_match_all(…, $matches,
        // PREG_OFFSET_CAPTURE)` inside a loop is handed the
        // previous iteration's shape, and PHP accepts a `$matches`
        // holding a string just as readily as one that does not
        // exist yet. There is nothing here for this check to
        // compare against; what the *call* leaves behind is typed
        // by the by-reference write-back instead.
        if param.is_reference && param.defaults_to_null() {
            return;
        }

        let arg_type = &arg.ty;
        // Skip unresolved / empty / Raw("") sentinel types.
        if arg_type.is_untyped()
            || arg_type.is_empty()
            || matches!(arg_type.kind(), TypeKind::Raw(s) if s.is_empty())
        {
            return;
        }

        let native = param.enforced_type();
        if self.docblock_types {
            // Skip the declared type of a parameter whose substituted type
            // came solely from resolving this very argument (e.g. PHPUnit's
            // `assertSame(ExpectedType $expected, mixed $actual)`,
            // where `ExpectedType` is bound only by `$expected`).
            // Comparing the argument to its own substitution is
            // circular and can only produce false positives.
            // Its template's `of` bound is still a constraint, so that is
            // what the argument is checked against instead.
            //
            // A tag that names no parameter of the signature describes the
            // arguments without declaring a type for them.
            let declared = match call.target.self_bound_params.get(&param.name) {
                _ if param.is_docblock_only => None,
                Some(bound) => bound.as_ref(),
                None => param.type_hint.as_ref(),
            };
            let declared = if param.is_variadic && native.is_none() {
                declared.and_then(variadic_tag_element)
            } else {
                declared
            };
            if let Some(declared) = declared
                && self.check_against(call, filled, declared, out)
            {
                return;
            }
            // The native hint holds whatever a template in the docblock is
            // bound to: `@param T $animal` on `Animal $animal` takes only an
            // `Animal`, even on a `Pen<object>`. A signature reached through
            // `__call` has no native hints to enforce.
            if param.native_type_hint.as_ref() == declared || !call.target.binds_named_args {
                return;
            }
        }
        if let Some(native) = native {
            self.check_against(call, filled, &native, out);
        }
    }

    /// Check one argument against `param_type`, one of the types its
    /// parameter declares. Returns whether that settled the argument, by
    /// reporting it or by leaving nothing else to check.
    fn check_against(
        &self,
        call: &CheckedCall,
        filled: FilledParam<'_>,
        param_type: &PhpType,
        out: &mut Vec<Diagnostic>,
    ) -> bool {
        let FilledParam {
            arg,
            arg_idx,
            positional_idx,
            param,
        } = filled;
        if param_type.is_untyped() || param_type.is_mixed() {
            return false;
        }
        let arg_type = &arg.ty;
        let effective_param_type = call.bind_relative_class_refs(param_type);
        let effective_param_type = if call.args.template_bounds.is_empty() {
            effective_param_type
        } else {
            Cow::Owned(effective_param_type.substitute(&call.args.template_bounds))
        };
        let effective_param_type = effective_param_type.as_ref();

        if self.check_view_string_argument(arg, effective_param_type, out) {
            return true;
        }

        // The compatibility layer treats an array shape as an open
        // description, where a key it does not mention may still be
        // there at runtime. A sealed argument shape lists every key
        // the value has, so a required key that is not among them is
        // genuinely absent. A key that *is* there with the wrong
        // value type stays the compatibility layer's call.
        let missing_keys =
            missing_required_shape_keys(arg_type, effective_param_type, self.class_loader);

        // The order of a shape's keys is another matter: only a
        // literal that spells every key out proves the value's keys
        // are in an order `array_is_list()` would reject.
        let breaks_list_order =
            arg.enumerates_all_keys && shape_breaks_list_order(arg_type, effective_param_type);

        if missing_keys.is_empty()
            && !breaks_list_order
            && is_type_compatible(
                arg_type,
                effective_param_type,
                self.class_loader,
                self.strict_types,
            )
        {
            self.check_model_property_literals(arg, param_type, out);
            return false;
        }

        if self.compatible_with_overload(call, arg_type, positional_idx) {
            return false;
        }

        if !self.report_possibly_empty
            && missing_keys.is_empty()
            && !breaks_list_order
            && fails_only_on_empty(
                arg_type,
                effective_param_type,
                self.class_loader,
                self.strict_types,
            )
        {
            return false;
        }

        if !self.report_partial_union
            && missing_keys.is_empty()
            && !breaks_list_order
            && fits_partially(
                arg_type,
                effective_param_type,
                self.class_loader,
                self.strict_types,
            )
        {
            return false;
        }

        let Some(range) = self.range(arg.start, arg.end) else {
            return false;
        };
        let message = self.mismatch_message(
            arg_idx,
            &param.name,
            arg_type,
            effective_param_type,
            &missing_keys,
            breaks_list_order,
        );
        out.push(make_diagnostic(
            range,
            DiagnosticSeverity::Error,
            TYPE_MISMATCH_ARGUMENT_CODE,
            message,
        ));
        true
    }

    /// A `view-string` parameter demands a name some Blade template
    /// answers to, which the compatibility layer cannot judge: the
    /// project's templates settle it, not the type. Report the name
    /// rather than the type, the same way a `view('…')` call naming
    /// nothing is reported, and let anything that is not a literal
    /// through — a variable may well hold a real view name.
    ///
    /// Returns whether the argument was a literal for a `view-string`
    /// parameter, which leaves nothing else to check.
    fn check_view_string_argument(
        &self,
        arg: &ResolvedArg,
        param_type: &PhpType,
        out: &mut Vec<Diagnostic>,
    ) -> bool {
        if !param_type.is_view_string() {
            return false;
        }
        let TypeKind::Literal(lit) = arg.ty.kind() else {
            return false;
        };
        let Some(view) = lit.string_content() else {
            return false;
        };
        if self.backend.view_string_literal_is_unknown(&view)
            && let Some(range) = self.range(arg.start, arg.end)
        {
            out.push(make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                "invalid_laravel_view",
                format!("Unknown view '{view}'"),
            ));
        }
        true
    }

    /// Even when the array types are compatible, validate string literals
    /// against `model-property<Model>` when the param type is an array
    /// with `model-property` in a generic position.
    fn check_model_property_literals(
        &self,
        arg: &ResolvedArg,
        param_type: &PhpType,
        out: &mut Vec<Diagnostic>,
    ) {
        if arg.array_string_literals.is_empty() {
            return;
        }
        let Some(model_fqn) = extract_model_property_from_array_type(param_type) else {
            return;
        };
        let Some(cls) = (self.class_loader)(Fqn::new(&model_fqn)) else {
            return;
        };
        let resolved = crate::virtual_members::resolve_class_fully_cached(
            &cls,
            self.class_loader,
            &self.backend.resolved_class_cache,
        );
        for (lit, lit_start, lit_end) in &arg.array_string_literals {
            let found = resolved.properties.iter().any(|p| p.name == lit.as_str());
            if !found && let Some(range) = self.range(*lit_start, *lit_end) {
                out.push(make_diagnostic(
                    range,
                    DiagnosticSeverity::Error,
                    TYPE_MISMATCH_ARGUMENT_CODE,
                    format!(
                        "Property {}::${} not found",
                        model_fqn.trim_start_matches('\\'),
                        lit,
                    ),
                ));
            }
        }
    }

    /// When the function has overloaded signatures, whether the argument
    /// fits the same positional parameter of one of them: the diagnostic
    /// is only emitted when every signature rejects it.
    fn compatible_with_overload(
        &self,
        call: &CheckedCall,
        arg_type: &PhpType,
        positional_idx: usize,
    ) -> bool {
        call.target.overloads.iter().any(|alt_params| {
            // An overload with fewer params has no parameter for this
            // argument, so it is not relevant for this check.
            let Some(alt_param) = alt_params
                .get(positional_idx.saturating_sub(1))
                .or_else(|| alt_params.last().filter(|p| p.is_variadic))
            else {
                return false;
            };
            match &alt_param.type_hint {
                Some(alt_type) if !alt_type.is_untyped() && !alt_type.is_mixed() => {
                    is_type_compatible(
                        arg_type,
                        &call.bind_relative_class_refs(alt_type),
                        self.class_loader,
                        self.strict_types,
                    )
                }
                // No type hint on the alternative parameter accepts anything.
                _ => true,
            }
        })
    }

    /// The mismatch message for an argument.
    fn mismatch_message(
        &self,
        arg_idx: usize,
        param_name: &str,
        arg_type: &PhpType,
        param_type: &PhpType,
        missing_keys: &[String],
        breaks_list_order: bool,
    ) -> String {
        let compatible = |arg: &PhpType, param: &PhpType| {
            is_type_compatible(arg, param, self.class_loader, self.strict_types)
        };
        // Always show full type names (FQN) so the developer
        // can actually find and fix the types.  Short names
        // strip the namespace which is the very information
        // needed to resolve the mismatch.  Report the same
        // branch-union collapse the compatibility check made, so
        // an undecided conditional is named by the types it can
        // actually be rather than as a type expression.
        let mut message = format!(
            "Argument {} ({}) expects {}, got {}",
            arg_idx + 1,
            param_name,
            param_type.conditionals_as_branch_unions(),
            arg_type,
        );
        // Two signatures printed side by side leave the reader to
        // diff them by eye, so name the half that disagrees.  The return
        // type is judged as the compatibility check judges it, without the
        // `strict_types` coercions.
        if let (TypeKind::Callable(arg_sig), TypeKind::Callable(param_sig)) =
            (arg_type.kind(), param_type.kind())
        {
            if let (Some(arg_return), Some(param_return)) =
                (&arg_sig.return_type, &param_sig.return_type)
                && !is_type_compatible(arg_return, param_return, self.class_loader, true)
            {
                message.push_str(&format!(
                    " (return type {arg_return} does not satisfy {param_return})"
                ));
            } else if let Some((pos, passed, accepts)) = first_rejected_callable_param(
                arg_sig,
                param_sig,
                self.class_loader,
                self.strict_types,
            ) {
                message.push_str(&format!(
                    " (parameter {} accepts {accepts}, but is passed {passed})",
                    pos + 1
                ));
            }
        }
        // "got void" reads as a type the value happens to have
        // rather than as the absence of one, so say what the call
        // site actually did.
        if arg_type.is_void() {
            message.push_str(" (from a call that returns nothing)");
        }
        // Two shapes that differ by a key the developer forgot
        // read as two long type expressions to diff by eye. Name
        // the keys that are missing instead.
        if !missing_keys.is_empty() {
            message.push_str(&format!(
                " (missing required key{} {})",
                if missing_keys.len() == 1 { "" } else { "s" },
                missing_keys
                    .iter()
                    .map(|key| format!("'{key}'"))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        let undeclared_keys = undeclared_shape_keys(arg_type, param_type, self.class_loader);
        if !undeclared_keys.is_empty() {
            message.push_str(&format!(
                " (undeclared key{} {})",
                if undeclared_keys.len() == 1 { "" } else { "s" },
                undeclared_keys
                    .iter()
                    .map(|key| format!("'{key}'"))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        // The two types printed above can look interchangeable when
        // the only thing separating them is the order of the keys,
        // so say that that is the complaint.
        if breaks_list_order {
            message.push_str(" (keys are not in list order)");
        }
        // Name the specific member(s) that broke a partially
        // compatible union, rather than leaving the developer to
        // work out which one out of the full union is at fault.
        if let TypeKind::Union(members) = arg_type.kind() {
            let unsatisfied: Vec<&PhpType> = members
                .iter()
                .filter(|m| !compatible(m, param_type))
                .collect();
            if !unsatisfied.is_empty() && unsatisfied.len() < members.len() {
                message.push_str(&format!(
                    " ({} does not satisfy {})",
                    unsatisfied
                        .iter()
                        .map(|m| m.to_string())
                        .collect::<Vec<_>>()
                        .join("|"),
                    param_type.conditionals_as_branch_unions(),
                ));
            }
        }
        message
    }
}
