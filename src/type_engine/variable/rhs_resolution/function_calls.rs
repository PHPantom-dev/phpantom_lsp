//! Plain function call return-type resolution: a named function's
//! conditional, templated, or declared return type, the builtins whose
//! arguments decide their result, and invoking a callable value (`$fn()`,
//! `($expr)()`, `Foo::method(...)()`).

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::php_type::{PhpType, TypeKind};
use crate::types::ResolvedType;

use crate::type_engine::call_resolution::{ArgPassing, HandedArg};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast;
use crate::type_engine::variable::resolution::build_var_resolver_from_ctx;

use super::calls::{
    build_function_template_subs, extract_closure_or_arrow_return_type, resolve_return_type,
    substitute_function_templates, walker_arg_types,
};
use super::method_calls::resolve_rhs_method_call_inner;
use super::static_calls::{StaticCallParts, resolve_rhs_static_call};
use super::{resolve_rhs_expression, resolve_var_types, resolved_type_with_lookup};
use crate::laravel::laravel_helper_call;

/// Resolve a plain function call: `someFunc()`, array functions, variable
/// invocations (`$fn()`), and conditional return types.
pub(super) fn resolve_rhs_function_call<'b>(
    func_call: &'b FunctionCall<'b>,
    expr: &'b Expression<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let argument_list = &func_call.argument_list;

    if let Expression::PartialApplication(pa) = func_call.function
        && let Some(resolved) = partial_application_invocation(pa, argument_list, ctx)
    {
        return resolved;
    }

    if let Expression::Identifier(ident) = func_call.function {
        let name = bytes_to_str(ident.value());
        // Byte offset of the function-name identifier, so the loader can
        // consult mago-names' per-offset resolution.  This is what lets a
        // call resolve to a function declared in a *different* `namespace`
        // block of the same file (the file-level namespace guess would miss).
        let name_offset = func_call.function.span().start.offset;
        if let Some(resolved) = compact_call(name, expr, argument_list, ctx)
            .or_else(|| super::defined_vars::defined_vars_call(name, expr, argument_list, ctx))
            .or_else(|| function_name_call(name, name_offset, argument_list, ctx))
        {
            return resolved;
        }
    }

    let seeds = if crate::parser::invoked_closure_literal(func_call.function).is_some() {
        immediately_invoked_arg_seeds(&func_call.argument_list, ctx)
    } else {
        Vec::new()
    };
    callable_invocation(
        func_call.function,
        expr,
        &seeds,
        Some(&|| handed_args(argument_list.arguments.iter(), ctx)),
        ctx,
    )
}

/// What each of `arguments` hands the callable value a call invokes.
fn handed_args<'b>(
    arguments: impl Iterator<Item = &'b Argument<'b>>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<HandedArg> {
    arguments
        .map(|arg| HandedArg {
            passing: match arg {
                Argument::Named(named) => {
                    ArgPassing::Named(bytes_to_str(named.name.value).to_string())
                }
                Argument::Positional(_) if arg.is_unpacked() => ArgPassing::Unpacked,
                Argument::Positional(_) => ArgPassing::Positional,
            },
            ty: handed_value_type(arg.value(), ctx),
        })
        .collect()
}

/// `types` with each callable that has its own templates instantiated for
/// a call handed `call_args`.
fn instantiate_invoked_templates(
    types: Vec<ResolvedType>,
    call_args: &dyn Fn() -> Vec<HandedArg>,
) -> Vec<ResolvedType> {
    let is_generic_callable =
        |ty: &PhpType| matches!(ty.kind(), TypeKind::Callable(c) if !c.templates.is_empty());
    if !types.iter().any(|rt| {
        rt.type_string
            .union_members()
            .into_iter()
            .any(is_generic_callable)
    }) {
        return types;
    }
    // A signature's templates bind by position, up to the first argument the
    // call names or unpacks.
    let args: Vec<PhpType> = call_args()
        .into_iter()
        .take_while(|arg| matches!(arg.passing, ArgPassing::Positional))
        .map(|arg| arg.ty)
        .collect();
    let instantiate = |ty: &PhpType| match ty.kind() {
        TypeKind::Callable(c) if !c.templates.is_empty() => {
            crate::type_engine::call_resolution::instantiate_callable_templates(c, &args)
        }
        _ => ty.clone(),
    };
    types
        .into_iter()
        .map(|rt| {
            let type_string = match rt.type_string.kind() {
                TypeKind::Union(members) => {
                    PhpType::union(members.iter().map(instantiate).collect())
                }
                _ => instantiate(&rt.type_string),
            };
            ResolvedType { type_string, ..rt }
        })
        .collect()
}

/// What calling the function `name` with `argument_list` returns, whether
/// the call is written out or reached through a first-class callable
/// (`$x |> f(...)`, `f(...)($x)`): a framework helper or builtin whose
/// arguments decide its result, else the function's own return type.
///
/// `compact()` and `get_defined_vars()` read the scope they are written in
/// and cannot be called dynamically, so only a written call tries them.
fn function_name_call<'b>(
    name: &str,
    name_offset: u32,
    argument_list: &'b ArgumentList<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    laravel_helper_call(name, argument_list, ctx)
        .or_else(|| call_user_func_return(name, argument_list, ctx))
        .or_else(|| constant_call(name, argument_list, ctx))
        .or_else(|| super::conversion_calls::conversion_call(name, argument_list, ctx))
        .or_else(|| builtin_function_call(name, argument_list, ctx))
        .or_else(|| named_function_call(name, name_offset, argument_list, ctx))
}

/// What the positional arguments of a call hand the parameters of the
/// closure literal it invokes, up to the first named or spread argument.
fn immediately_invoked_arg_seeds(
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<PhpType> {
    let mut seeds = Vec::new();
    for arg in argument_list.arguments.iter() {
        let Argument::Positional(pos) = arg else {
            break;
        };
        if pos.ellipsis.is_some() {
            break;
        }
        seeds.push(handed_value_type(pos.value, ctx));
    }
    seeds
}

/// What `value` hands the closure parameter it is passed to: `mixed` when
/// nothing resolves it.
pub(super) fn handed_value_type(value: &Expression<'_>, ctx: &VarResolutionCtx<'_>) -> PhpType {
    let resolved = resolve_rhs_expression(value, ctx);
    if resolved.is_empty() {
        PhpType::mixed()
    } else {
        ResolvedType::types_joined(&resolved)
    }
}

/// What calling the callable value `callee` returns, whatever form it is
/// written in: `$fn`, `($fn)`, `$this->handler`, a closure literal, or a
/// first-class callable such as `trim(...)`.
///
/// `at` is the expression making the call, above which an `@var` naming
/// the callable's type is looked for.  A call (`$fn()`) and a pipe
/// (`$x |> $fn`) both read their callee through here.
///
/// `param_seeds` are what the call hands a closure literal's parameters by
/// position (its arguments, or the value piped into it); any other callee
/// ignores them.  `call_args` produces the arguments the call hands over,
/// which bind the templates of a generic callable (`Closure<T>(T): T`) or of
/// the function or method the value names; it is only run for those.  `None`
/// when no call is made (`$fn(...)`).
pub(super) fn callable_invocation<'b>(
    callee: &'b Expression<'b>,
    at: &Expression<'_>,
    param_seeds: &[PhpType],
    call_args: Option<&dyn Fn() -> Vec<HandedArg>>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // `($fn)()` calls the same value `$fn()` does.
    let callee = match callee {
        Expression::Parenthesized(p) => p.expression,
        other => other,
    };
    if let Expression::Variable(Variable::Direct(dv)) = callee {
        return variable_invocation(bytes_to_str(dv.name), at, call_args, ctx);
    }
    if !param_seeds.is_empty()
        && let Some(callee) = crate::parser::invoked_closure_literal(callee)
    {
        let literal = super::calls::infer_closure_literal_type_seeded(callee, param_seeds, ctx);
        return value_invocation(&[ResolvedType::from_type_string(literal)], None, ctx);
    }
    expression_invocation(callee, call_args, ctx)
}

/// What invoking a partial application on the spot returns:
/// `Foo::method(...)()`, `$obj->method(?, 1)($id)` and `strlen(...)()` each
/// return what the call they wrap does, given the arguments it receives.
///
/// `None` when the wrapped function cannot be found, leaving the caller to
/// read the callable's own type.
fn partial_application_invocation<'b>(
    pa: &'b PartialApplication<'b>,
    argument_list: &'b ArgumentList<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if pa.is_first_class_callable() {
        return wrapped_call(pa, argument_list, ctx);
    }
    let bound = crate::call_args::bind_partial_arguments(pa.get_argument_list(), argument_list);
    let bound_list = ArgumentList {
        left_parenthesis: argument_list.left_parenthesis,
        arguments: TokenSeparatedSequence {
            nodes: &bound,
            tokens: &[],
        },
        right_parenthesis: argument_list.right_parenthesis,
    };
    wrapped_call(pa, &bound_list, ctx)
}

/// What `$x |> f(...)` returns: the call `f($x)` that the partial
/// application on the right of the pipe wraps. A placeholder is filled
/// the same way, so `$x |> f(?, 1)` is `f($x, 1)`.
///
/// `None` when the right-hand side is not a partial application, or the
/// function it wraps cannot be found.
pub(super) fn piped_partial_application<'b>(
    pipe: &'b Pipe<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let mut callable = pipe.callable;
    while let Expression::Parenthesized(p) = callable {
        callable = p.expression;
    }
    let Expression::PartialApplication(pa) = callable else {
        return None;
    };
    let argument = [Argument::Positional(PositionalArgument {
        ellipsis: None,
        value: pipe.input,
    })];
    let written = pa.get_argument_list();
    let piped = ArgumentList {
        left_parenthesis: written.left_parenthesis,
        arguments: TokenSeparatedSequence {
            nodes: &argument,
            tokens: &[],
        },
        right_parenthesis: written.right_parenthesis,
    };
    partial_application_invocation(pa, &piped, ctx)
}

/// What the closure a partial application with bound arguments makes
/// returns, decided by those arguments alone: `$r->make(Foo::class, ?)`
/// returns what `$r->make(Foo::class)` does.  The placeholders stay open,
/// so a bound positional argument after one is dropped (see
/// [`crate::call_args::bind_partial_arguments`]).
///
/// `None` for a first-class callable, which binds nothing, or when the
/// wrapped function cannot be found.
pub(super) fn partial_application_return<'b>(
    pa: &'b PartialApplication<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if pa.is_first_class_callable() {
        return None;
    }
    let written = pa.get_argument_list();
    let no_call = ArgumentList {
        left_parenthesis: written.left_parenthesis,
        arguments: TokenSeparatedSequence {
            nodes: &[],
            tokens: &[],
        },
        right_parenthesis: written.right_parenthesis,
    };
    partial_application_invocation(pa, &no_call, ctx)
}

/// What the call `pa` wraps returns when it receives `argument_list`.
fn wrapped_call<'b>(
    pa: &'b PartialApplication<'b>,
    argument_list: &'b ArgumentList<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    match pa {
        PartialApplication::StaticMethod(sma) => Some(resolve_rhs_static_call(
            StaticCallParts {
                class: sma.class,
                method: &sma.method,
                argument_list: Some(argument_list),
            },
            ctx,
        )),
        PartialApplication::Method(ma) => Some(resolve_rhs_method_call_inner(
            ma.object,
            &ma.method,
            argument_list,
            ctx,
        )),
        PartialApplication::Function(fa) => {
            if let Expression::Identifier(ident) = fa.function
                && let Some(resolved) = function_name_call(
                    bytes_to_str(ident.value()),
                    ident.span().start.offset,
                    argument_list,
                    ctx,
                )
            {
                return Some(resolved);
            }
            Some(resolve_return_type(
                first_class_function_return_type(fa, ctx)?,
                ctx,
            ))
        }
    }
}

/// The declared return type of the function a `name(...)` first-class
/// callable names, looked up where the name is written so a namespaced
/// call finds the function PHP would.
///
/// `None` when the callable wraps a value (`$fn(...)`) rather than naming
/// a function, or the function is not found or declares no return type.
pub(super) fn first_class_function_return_type(
    fa: &FunctionPartialApplication<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let Expression::Identifier(ident) = fa.function else {
        return None;
    };
    let function_loader = ctx.function_loader()?;
    function_loader(bytes_to_str(ident.value()), ident.span().start.offset)?.return_type
}

/// What a builtin returns when its arguments decide more than its stub
/// declares: a string function folded over literal arguments or refined by
/// them, or an array function's element or iterable type read from the
/// array it is handed.
fn builtin_function_call(
    name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    // ── String builtins ──────────────────────────────
    // The stub declares the widest string the function can return; with
    // literal arguments the call has one answer, and a caller checking
    // it against a literal union needs that answer rather than `string`.
    // Short of that, the arguments can still decide a refinement
    // (`lowercase-string`, `non-empty-string`).
    if let Some(folded) =
        crate::type_engine::variable::raw_type_inference::resolve_string_func_return_type(
            name,
            argument_list,
            ctx,
        )
    {
        return Some(vec![resolved_type_with_lookup(
            folded,
            ctx.file.all_classes,
            ctx.file.class_loader,
        )]);
    }

    // ── Known array functions ────────────────────────
    // For element-extracting functions (array_pop, etc.) resolve to the
    // element type.  An element that is not class-like (`array_pop` on a
    // `list<list<int>>` yields `list<int>`) is still the right answer;
    // falling through to the raw-type branch below would hand back the
    // container type unchanged.
    if let Some(element_type) =
        crate::type_engine::variable::raw_type_inference::resolve_array_func_element_type(
            name,
            argument_list,
            ctx,
        )
    {
        return Some(resolve_return_type(element_type, ctx));
    }

    // For type-preserving functions (array_filter, array_values, etc.)
    // the output has the same iterable type as the input array.
    // Return the full type string (e.g. `list<User>`) so that
    // downstream consumers (foreach, array access, hover) see the
    // element type without needing the raw-type pipeline's fallback.
    let raw_type = crate::type_engine::variable::raw_type_inference::resolve_array_func_raw_type(
        name,
        argument_list,
        ctx,
    )?;
    Some(resolve_return_type(raw_type, ctx))
}

/// `constant('NAME')` and `constant('Foo::NAME')`: what the constant or
/// enum case a literal (or union of literals) names holds.
///
/// The string is always a fully qualified name, read without the calling
/// file's namespace or imports. `None` when any alternative is not a
/// literal or names nothing that can be found, leaving the declared `mixed`.
fn constant_call(
    name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if !name
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("constant")
    {
        return None;
    }
    let Some(Argument::Positional(arg)) = argument_list.arguments.first() else {
        return None;
    };
    let arg_ty = crate::type_engine::variable::resolution::resolve_arg_raw_type(arg.value, ctx)?;
    let mut values: Vec<PhpType> = Vec::new();
    for member in arg_ty.union_members() {
        let written = member.as_literal()?.string_content()?;
        let written = written.trim_start_matches('\\');
        let value = match written.split_once("::") {
            Some((class_name, const_name)) => {
                named_class_constant_type(class_name, const_name, ctx)?
            }
            None => super::constant_access::global_constant_type(&format!("\\{written}"), 0, ctx)?,
        };
        if !values.contains(&value) {
            values.push(value);
        }
    }
    Some(vec![resolved_type_with_lookup(
        PhpType::union(values),
        ctx.file.all_classes,
        ctx.file.class_loader,
    )])
}

/// `compact('a', ['b'])`: a shape keyed by the named variables, each holding
/// the variable's type here.
///
/// A name whose variable is not in scope, or was assigned on only some of
/// the paths reaching the call, may be undefined, which `compact()` skips,
/// so its key is optional. A name that is not written as
/// a literal (or a nested array of literals) could be anything, giving
/// `array<string, mixed>`.
fn compact_call(
    name: &str,
    call: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if !name
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("compact")
    {
        return None;
    }
    let mut names: Vec<&str> = Vec::new();
    let mut known = true;
    for arg in argument_list.arguments.iter() {
        match arg {
            Argument::Positional(positional) if positional.ellipsis.is_none() => {
                known &= compact_names(positional.value, &mut names);
            }
            _ => known = false,
        }
    }
    let ty = if known {
        let offset = call.span().start.offset;
        let entries = names
            .into_iter()
            .map(|var| {
                let name = format!("${var}");
                let types = resolve_var_types(&name, ctx, offset);
                // A variable in scope with no type is one that holds
                // something we cannot spell, not one that may be missing.
                let in_scope = match ctx.scope_contains_resolver {
                    Some(contains) => contains(&name),
                    None => !types.is_empty(),
                };
                let maybe_undefined = ctx.scope_proofs.is_some_and(|proofs| {
                    proofs
                        .maybe_undefined
                        .contains_key(&crate::atom::atom(&name))
                });
                crate::php_type::ShapeEntry {
                    key: Some(var.to_string()),
                    optional: !in_scope || maybe_undefined,
                    value_type: if types.is_empty() {
                        PhpType::mixed()
                    } else {
                        ResolvedType::types_joined(&types)
                    },
                }
            })
            .collect();
        PhpType::array_shape(entries)
    } else {
        PhpType::generic_array(PhpType::string(), PhpType::mixed())
    };
    Some(vec![ResolvedType::from_type_string(ty)])
}

/// Collect the variable names `compact()` reads from one argument, in
/// order and without repeats. `false` when the argument is not made of
/// string literals.
fn compact_names<'b>(expr: &'b Expression<'b>, names: &mut Vec<&'b str>) -> bool {
    match expr {
        Expression::Parenthesized(inner) => compact_names(inner.expression, names),
        Expression::Literal(Literal::String(string)) => {
            let Some(name) = string
                .value
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
            else {
                return false;
            };
            if !names.contains(&name) {
                names.push(name);
            }
            true
        }
        Expression::Array(Array { elements, .. })
        | Expression::LegacyArray(LegacyArray { elements, .. }) => {
            elements.iter().all(|element| match element {
                ArrayElement::KeyValue(kv) => compact_names(kv.value, names),
                ArrayElement::Value(v) => compact_names(v.value, names),
                ArrayElement::Missing(_) => true,
                ArrayElement::Variadic(_) => false,
            })
        }
        _ => false,
    }
}

/// The type `Class::NAME` holds for a fully qualified `class_name`: the
/// enum case it names, or the class constant's value.
fn named_class_constant_type(
    class_name: &str,
    const_name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let class_loader = ctx.file.class_loader;
    let class = class_loader(crate::class_lookup::Fqn::new(class_name))?;
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        &class,
        class_loader,
        ctx.resolved_class_cache,
    );
    let constant = merged.constants.iter().find(|c| c.name == const_name)?;
    if constant.is_enum_case {
        return Some(PhpType::enum_case(merged.fqn(), constant.name));
    }
    crate::type_engine::call_resolution::class_constant_type(
        &merged,
        const_name,
        &ctx.as_resolution_ctx(),
    )
}

/// What a call to the function `name` returns: the branch its conditional
/// return type or its arguments decide, its return type with function-level
/// `@template` parameters bound from the arguments, or its declared return
/// type.
///
/// `None` when no such function is loaded or it declares no return type.
fn named_function_call<'b>(
    name: &str,
    name_offset: u32,
    argument_list: &'b ArgumentList<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let function_loader = ctx.function_loader()?;
    let func_info = function_loader(name, name_offset)?;
    let current_class_fqn = ctx.current_class.fqn();
    let current_class_name: &str = &current_class_fqn;

    // A return type the call site decides (a conditional keyed on an
    // argument, or a builtin whose arguments decide its result) is
    // authoritative, so it is tried before the declared type.
    let call_site_name =
        crate::type_engine::type_ops::call_site_returns::call_site_name(&func_info);
    if func_info.conditional_return.is_some() || call_site_name.is_some() {
        let var_resolver = build_var_resolver_from_ctx(ctx);
        let rctx = ctx.as_resolution_ctx();
        // `is <Type>` conditions on an argument that isn't a literal
        // (`preg_replace($p, $r, $subject)`) are decided by the
        // argument's resolved type, so the branch a call takes matches
        // what it was actually handed.
        let arg_ty_resolver = |t: &str| Backend::resolve_arg_text_to_type(t, &rctx);
        let default_ty_resolver = |t: &str, namespace: Option<&str>| {
            Backend::resolve_arg_text_to_type(t, &rctx.written_in(namespace))
        };
        let arg_texts = extract_arg_texts_from_ast(argument_list, ctx.file.content);
        let text_args = arg_texts.join(", ");
        // A function whose arguments decide its result (`json_encode(…,
        // JSON_THROW_ON_ERROR)` never returning `false`, `filter_var()`
        // returning what its filter produces, `wp_parse_args()` merging two
        // shapes) is decided at the call site, more closely than its
        // conditional can say. The arguments are read through the walker
        // first, which types an inline options array as its shape where
        // the text resolver only sees `array`.
        let call_site = call_site_name.and_then(|name| {
            let walker_types = walker_arg_types(argument_list, ctx);
            let arg_ty_resolver = |t: &str| walker_types(t).or_else(|| arg_ty_resolver(t));
            // The file's own classes first: an anonymous class is only
            // found there.
            let class_loader = |fqn: crate::class_lookup::Fqn<'_>| {
                crate::class_lookup::find_or_load_resolved(
                    fqn.as_str(),
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                )
            };
            let element_reads = |array: &str| -> Vec<PhpType> {
                ctx.scope_proofs.as_ref().map_or_else(Vec::new, |proofs| {
                    proofs
                        .locals
                        .element_reads(array)
                        .map(|types| ResolvedType::types_joined(types))
                        .collect()
                })
            };
            crate::type_engine::type_ops::call_site_returns::call_site_return_type(
                name,
                &func_info.parameters,
                &text_args,
                func_info.return_type.as_ref(),
                Some(&arg_ty_resolver),
                Some(&element_reads),
                Some(&class_loader),
            )
        });
        let resolved_type = call_site.or_else(|| func_info.conditional_return.as_ref().and_then(|cond| {
            // A condition over a template is judged by what the arguments
            // bound it to, so the bindings are read before it is decided.
            let subs = (!func_info.template_bindings.is_empty()).then(|| {
                let walker_types = walker_arg_types(argument_list, ctx);
                crate::type_engine::conditional_resolution::template_subs_within_bounds(
                    build_function_template_subs(&func_info, &arg_texts, Some(&walker_types), &rctx),
                    &func_info.template_param_bounds,
                    ctx.file.class_loader,
                )
            });
            let tpl = crate::type_engine::type_ops::conditional::TemplateContext {
                defaults: None,
                params: &func_info.template_params,
                bindings: &func_info.template_bindings,
                arg_type_resolver: Some(&arg_ty_resolver),
                default_type_resolver: Some(&default_ty_resolver),
                this_type: None,
                subs: subs.as_ref(),
            };
            crate::type_engine::conditional_resolution::resolve_conditional_with_text_args_and_defaults(
                cond,
                &func_info.parameters,
                &text_args,
                Some(&var_resolver),
                crate::type_engine::conditional_resolution::ConditionalClassContext {
                    calling: Some(current_class_name),
                    declaring: None,
                    written_class: Some(&|name: &str| ctx.written_names().resolve_class(name)),
                    namespace: func_info.namespace.as_deref(),
                },
                ctx.file.class_loader,
                &tpl,
            )
        }));
        if let Some(ty) = resolved_type {
            // The winning branch can name a function-level `@template`
            // (`tap()` returns `TValue`), which only the call-site
            // arguments fill in.
            let walker_types = walker_arg_types(argument_list, ctx);
            let ty = substitute_function_templates(
                &func_info,
                ty,
                &arg_texts,
                Some(&walker_types),
                &rctx,
            );
            return Some(resolve_return_type(ty, ctx));
        }
    }

    // ── Function-level @template substitution ────────────
    // When the function has template params and bindings,
    // infer concrete types from the arguments and apply
    // substitution to the return type before resolving.
    if !func_info.template_params.is_empty()
        && let Some(ref ret) = func_info.return_type
    {
        let arg_texts = extract_arg_texts_from_ast(argument_list, ctx.file.content);
        let rctx = ctx.as_resolution_ctx();
        let walker_types = walker_arg_types(argument_list, ctx);
        let subs = build_function_template_subs(&func_info, &arg_texts, Some(&walker_types), &rctx);
        if !subs.is_empty() {
            let substituted = crate::type_engine::call_resolution::substitute_call_return(
                ret,
                &subs,
                &func_info.template_params,
                &func_info.template_param_bounds,
            );
            let resolved = crate::type_engine::type_resolution::type_hint_to_classes_typed(
                &substituted,
                current_class_name,
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            if !resolved.is_empty() {
                return Some(ResolvedType::from_classes_with_hint(resolved, substituted));
            }
            // The substituted type didn't resolve to any classes
            // (e.g. `mixed|null`, `int|null`, `array-key|null`).
            // Return it as a type-string-only entry so that
            // downstream consumers see the substituted type
            // instead of the raw template name.
            return Some(vec![ResolvedType::from_type_string(substituted)]);
        }
    }

    // No return type to go on: read it off the body, as for a method
    // without one.
    if func_info.return_type.is_none()
        && let Some(backend) = ctx.file.backend
        && let Some(inferred) =
            crate::type_engine::call_resolution::try_infer_function_body_return_type(
                backend, &func_info,
            )
    {
        return Some(vec![resolved_type_with_lookup(
            inferred,
            ctx.file.all_classes,
            ctx.file.class_loader,
        )]);
    }

    Some(resolve_return_type(func_info.return_type?, ctx))
}

/// What `$fn()` returns: read from the variable's annotation, the callable
/// type it holds, an array callable, or its class's `__invoke()`.
fn variable_invocation(
    var_name: &str,
    expr: &Expression<'_>,
    call_args: Option<&dyn Fn() -> Vec<HandedArg>>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // Closures, arrow functions, and first-class callables are all
    // inferred by `resolve_rhs_expression` as a `TypeKind::Callable` (see
    // `infer_closure_literal_type`), so `$fn`'s embedded return type
    // covers `$fn = function(): T {}`, `$fn = fn(): T => …`, and
    // `$fn = strlen(...)` / `$fn = $obj->method(...)` alike.
    let types = resolve_var_types(var_name, ctx, ctx.cursor_offset);

    // That type was read with no arguments, so a template the call's
    // arguments bind is only bound by making the call the partial
    // application wraps.
    if let Expression::Call(Call::Function(call)) = expr
        && types.iter().any(|rt| rt.type_string.is_closure())
    {
        let list = &call.argument_list;
        let args = ctx
            .file
            .content
            .get(
                list.left_parenthesis.end.offset as usize
                    ..list.right_parenthesis.start.offset as usize,
            )
            .unwrap_or("");
        if let Some(wrapped) = Backend::invoked_partial_application_call(
            var_name,
            ctx.file.content,
            expr.span().start.offset,
            args,
        ) {
            let resolved = crate::type_engine::resolver::resolve_target_classes(
                &wrapped,
                crate::types::AccessKind::Arrow,
                &ctx.as_resolution_ctx(),
            );
            if !resolved.is_empty() {
                return resolved;
            }
        }
    }
    instantiated_invocation(types, call_args, ctx)
}

/// What calling a value of one of `types` returns: the callable signature
/// its type carries, the method an array or `'Class::method'` callable
/// names, the function a callable string names, or its class's
/// `__invoke()`.
///
/// `call_args` is as for [`callable_invocation`].
pub(super) fn value_invocation(
    types: &[ResolvedType],
    call_args: Option<&dyn Fn() -> Vec<HandedArg>>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    if let Some(resolved) = callable_typed_return(types, ctx) {
        return resolved;
    }
    let named = Backend::named_callable_return(
        types.iter().map(|rt| &rt.type_string),
        call_args,
        &ctx.as_resolution_ctx(),
    );
    if let Some(returned) = named {
        let resolved = callable_return_resolution(&returned, ctx);
        if !resolved.is_empty() {
            return resolved;
        }
    }
    invoke_method_return(types, ctx)
}

/// [`value_invocation`], with the templates of a generic callable among
/// `types` bound by the call first.
fn instantiated_invocation(
    types: Vec<ResolvedType>,
    call_args: Option<&dyn Fn() -> Vec<HandedArg>>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let Some(call_args) = call_args else {
        return value_invocation(&instantiate_invoked_templates(types, &Vec::new), None, ctx);
    };
    // Both steps may ask for the arguments, and resolving them twice at
    // every level of `$f($f($f($x)))` would double the work each time.
    let resolved = std::cell::OnceCell::new();
    let call_args = || resolved.get_or_init(call_args).clone();
    let types = instantiate_invoked_templates(types, &call_args);
    value_invocation(&types, Some(&call_args), ctx)
}

/// What `call_user_func($callback, …)` and `call_user_func_array($callback,
/// …)` return: whatever calling `$callback` does.
fn call_user_func_return(
    name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let name = name.strip_prefix('\\').unwrap_or(name);
    if !name.eq_ignore_ascii_case("call_user_func")
        && !name.eq_ignore_ascii_case("call_user_func_array")
    {
        return None;
    }
    let callback = crate::call_args::first_param_arg(argument_list, "callback")?;
    if callback.is_unpacked() {
        return None;
    }
    if let Some(resolved) = forwarded_named_call(
        callback,
        argument_list,
        name.eq_ignore_ascii_case("call_user_func_array"),
        ctx,
    ) {
        return Some(resolved);
    }
    let call_args = || {
        let rest = argument_list
            .arguments
            .iter()
            .filter(|arg| !std::ptr::eq(*arg, callback));
        let mut args = handed_args(rest, ctx);
        // `call_user_func_array($f, $args)` is the call `$f(...$args)`.
        if name.eq_ignore_ascii_case("call_user_func_array") {
            for arg in &mut args {
                arg.passing = ArgPassing::Unpacked;
            }
        }
        args
    };
    let types = resolve_rhs_expression(callback.value(), ctx);
    let resolved = instantiated_invocation(types, Some(&call_args), ctx);
    (!resolved.is_empty()).then_some(resolved)
}

/// What `call_user_func()` or `call_user_func_array()` returns when its
/// callback names a function or method (`'generic'`, `[$this, 'm']`): the
/// call to it with the arguments handed on, so those bind its templates
/// and decide its conditional return as they would written directly.
///
/// `None` when the callback names nothing, or `call_user_func_array()`'s
/// arguments are not an array literal.
fn forwarded_named_call(
    callback: &Argument<'_>,
    argument_list: &ArgumentList<'_>,
    from_array: bool,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let text_of = |expr: &Expression<'_>| {
        let span = expr.span();
        ctx.file
            .content
            .get(span.start.offset as usize..span.end.offset as usize)
    };
    let callee = crate::type_engine::variable::array_func_rules::named_callable_callee(text_of(
        callback.value(),
    )?)?;
    // `[Foo::class, 'm']` may name an instance method, which PHP refuses to
    // call statically; read as the call `Foo::m()` it would not be.
    if callee.contains("::") {
        return None;
    }
    let rest = argument_list
        .arguments
        .iter()
        .filter(|arg| !std::ptr::eq(*arg, callback));
    let mut args: Vec<String> = Vec::new();
    if from_array {
        let mut handed = rest.filter(|arg| match arg {
            Argument::Positional(_) => true,
            Argument::Named(named) => bytes_to_str(named.name.value) == "args",
        });
        let (Some(handed), None) = (handed.next(), handed.next()) else {
            return None;
        };
        if handed.is_unpacked() {
            return None;
        }
        for element in crate::parser::array_literal_elements(handed.value())?.iter() {
            args.push(match element {
                ArrayElement::Value(value) => text_of(value.value)?.to_string(),
                ArrayElement::Variadic(spread) => format!("...{}", text_of(spread.value)?),
                ArrayElement::KeyValue(entry) => {
                    // A string key names the parameter it binds; any other
                    // key makes the call fail at runtime.
                    let Expression::Literal(Literal::String(key)) = entry.key else {
                        return None;
                    };
                    let key = bytes_to_str(key.value?);
                    format!("{key}: {}", text_of(entry.value)?)
                }
                ArrayElement::Missing(_) => return None,
            });
        }
    } else {
        for arg in rest {
            let span = arg.span();
            args.push(
                ctx.file
                    .content
                    .get(span.start.offset as usize..span.end.offset as usize)?
                    .to_string(),
            );
        }
    }
    let call = format!("{callee}({})", args.join(", "));
    let resolved = crate::type_engine::resolver::resolve_target_classes(
        &call,
        crate::types::AccessKind::Arrow,
        &ctx.as_resolution_ctx(),
    );
    (!resolved.is_empty()).then_some(resolved)
}

/// What `($expr)()` returns when the callee is an arbitrary expression
/// (`($this->foo)()`, `(getFactory())()`, a closure literal invoked on the
/// spot): what the callable type the expression resolves to returns (for
/// a literal, what its body returns narrowed by what it declares), or its
/// class's `__invoke()`.
fn expression_invocation<'b>(
    callee_expr: &'b Expression<'b>,
    call_args: Option<&dyn Fn() -> Vec<HandedArg>>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // A callable-typed value carries its return type in the type string
    // itself (`callable(): Scope`, `Closure(): Item`), which is how a
    // property or a method result annotated that way arrives here.
    instantiated_invocation(resolve_rhs_expression(callee_expr, ctx), call_args, ctx)
}

/// What calling a value of one of `types` returns, read from the callable
/// signature its type carries (`callable(): Scope`, `Closure(): Item`).
fn callable_typed_return(
    types: &[ResolvedType],
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if let Some(ret_type) = joined_callable_return(types) {
        let resolved = callable_return_resolution(&ret_type, ctx);
        if !resolved.is_empty() {
            return Some(resolved);
        }
    }
    types.iter().find_map(|rt| {
        let resolved = callable_return_resolution(rt.type_string.callable_return_type()?, ctx);
        (!resolved.is_empty()).then_some(resolved)
    })
}

/// What calling an object of one of `types` returns through its class's
/// `__invoke()` method.
fn invoke_method_return(types: &[ResolvedType], ctx: &VarResolutionCtx<'_>) -> Vec<ResolvedType> {
    for owner in types.iter().filter_map(|rt| rt.class_info.as_ref()) {
        if let Some(invoke) = owner.get_method("__invoke")
            && let Some(ref ret) = invoke.return_type
        {
            // A return type that names no class (e.g. `Item[]`) still
            // comes back as a type-string-only entry, so callers like
            // foreach resolution can extract its element type.
            let resolved = callable_return_resolution(ret, ctx);
            if !resolved.is_empty() {
                return resolved;
            }
        }
    }
    vec![]
}

/// What calling a value of one of `types` returns, when every alternative
/// is callable by its type alone, or `None` when some alternative is not.
///
/// Each alternative contributes its own return type, so the answer is
/// their join: `(Route&callable)|(callable(): Route)` can return anything,
/// because the callable `Route` subclass declares no return type.  A
/// callable spelled without a signature returns `mixed`.  An alternative
/// that is callable only through a class's `__invoke()` is left to the
/// callers' own lookup.
fn joined_callable_return(types: &[ResolvedType]) -> Option<PhpType> {
    fn member_return(member: &PhpType) -> Option<PhpType> {
        match member.kind() {
            TypeKind::Callable(c) => Some(c.return_type.clone().unwrap_or_else(PhpType::mixed)),
            TypeKind::Named(_) if member.is_callable() => Some(PhpType::mixed()),
            TypeKind::Intersection(parts) => parts.iter().find_map(member_return),
            _ => None,
        }
    }
    let mut returns: Vec<PhpType> = Vec::new();
    for rt in types {
        for member in rt.type_string.union_members() {
            if member.is_null() {
                continue;
            }
            returns.push(member_return(member)?);
        }
    }
    // A single alternative already has its answer in the per-entry paths,
    // which also know how to resolve the `Closure` stub's `__invoke()`.
    if returns.len() < 2 {
        return None;
    }
    Some(PhpType::join_runtime_value_types(returns))
}

/// What calling a value whose callable type returns `ret_type` produces.
pub(super) fn callable_return_resolution(
    ret_type: &PhpType,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    if ret_type.is_empty() {
        return vec![];
    }
    resolve_return_type(ret_type.clone(), ctx)
}

/// What `(closure)->call($obj)` returns: whatever the closure literal does,
/// run with `$this` bound to `$obj`.
pub(super) fn closure_call_return(
    object: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let closure = crate::parser::unwrap_parens(object);
    if let Some(declared) = extract_closure_or_arrow_return_type(closure, ctx) {
        let resolved = callable_return_resolution(&declared, ctx);
        return (!resolved.is_empty()).then_some(resolved);
    }
    let Expression::ArrowFunction(arrow) = closure else {
        return None;
    };
    let bound = argument_list
        .arguments
        .first()
        .map(|new_this| resolve_rhs_expression(new_this.value(), ctx))
        .unwrap_or_default();
    let mut body_ctx = ctx.clone();
    if !bound.is_empty() {
        body_ctx
            .match_arm_narrowing
            .insert("$this".to_string(), bound.clone());
        if let Some(proofs) = &mut body_ctx.scope_proofs {
            proofs.bound_scope = Some(&bound);
        }
    }
    let resolved = resolve_rhs_expression(arrow.expression, &body_ctx);
    (!resolved.is_empty()).then_some(resolved)
}
