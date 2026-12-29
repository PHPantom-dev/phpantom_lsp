//! Right-hand-side expression resolution for variable assignments.
//!
//! This module resolves the type of the right-hand side of an assignment
//! (`$var = <expr>`) to zero or more [`ResolvedType`] values.  It handles:
//!
//!   - Scalar literals: `1` → `1`, `'hello'` → `'hello'`, etc.
//!   - Array literals: `[new Foo()]` → `list<Foo>`,
//!     `['a' => 1]` → `array{a: int}`
//!   - `new ClassName(…)` → the instantiated class
//!   - Array access: `$arr[0]` → generic element type,
//!     `$arr['key']` → array shape value type,
//!     `$arr['key'][0]` → chained bracket access
//!   - Function calls: `someFunc()` → return type
//!   - Method calls: `$this->method()`, `$obj->method()` → return type
//!   - Static calls: `ClassName::method()` → return type
//!   - Property access: `$this->prop`, `$obj->prop` → property type
//!   - Match expressions: union of all arm types
//!   - Ternary / null-coalescing: union of both branches
//!   - Clone: `clone $expr` → preserves the cloned expression's type
//!
//! The entry point is [`resolve_rhs_expression`], which dispatches to
//! specialised helpers based on the AST node kind.
//! It is shared by assignment tracking, diagnostics, callback inference,
//! and other expression consumers that need one canonical result.
//!
//! The dispatch logic lives here; specialised resolution is spread
//! across sibling files:
//!
//! - [`instantiation`]: `new ClassName(…)` and constructor template
//!   substitution.
//! - [`array_access`]: `$arr[0]` / `$arr['key']` generic element / shape
//!   value resolution.
//! - [`calls`]: the call dispatcher, function-level `@template`
//!   substitution, and the argument raw-type helpers template binding
//!   reads call arguments through.
//! - [`function_calls`], [`method_calls`], [`static_calls`]: return-type
//!   resolution for each call form, with [`owner_method_call`] resolving
//!   one owner class's method for both instance and static calls, and
//!   [`member_chain`] folding a member chain outward from its base.
//! - [`laravel_calls`]: Laravel helpers and accessors whose arguments
//!   decide their return type.
//! - [`property_access`]: `$this->prop` / `$obj->prop` resolution and
//!   the `find_*_this_property_assignment*` scanners.
//! - [`nullsafe`]: what a `?->` on a receiver that can be `null` does to
//!   the rest of the chain.
//! - [`scope_reads`]: variable reads and narrowed member paths, answered
//!   from the forward walker's scope.
//! - [`unary_prefix`]: casts, `!`, `~`, the signs, and `++`/`--`.
//! - [`magic_constants`]: `__LINE__`, `__CLASS__`, `__METHOD__`, and the
//!   other magic constants; [`constant_access`]: global constants.
//! - [`literal_text`]: types read from a constant initializer's or an
//!   array literal's source text.
//! - [`branches`]: ternaries, `??` chains, and `match`, each branch
//!   resolved under its condition's narrowing.
//! - [`assignment_value`]: the value an assignment used as an expression
//!   evaluates to, including `??=` and the compound operators.

use std::sync::Arc;

use mago_syntax::cst::*;

use crate::atom::bytes_to_str;
use crate::class_lookup::ResolvedClassLoader;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ResolvedType};

use crate::type_engine::call_resolution::HandedArg;
use crate::type_engine::resolver::{FileCtx, VarResolutionCtx};

mod arithmetic;
mod array_access;
mod assignment_value;
mod branches;
mod calls;
mod constant_access;
mod conversion_calls;
mod defined_vars;
mod exponentiation;
mod function_calls;
mod instantiation;
mod key_path_calls;
mod literal_text;
mod magic_constants;
mod member_chain;
mod method_calls;
mod nullsafe;
mod owner_method_call;
mod property_access;
mod scalar_fold;
mod scope_reads;
mod static_calls;
mod unary_prefix;

pub(crate) use magic_constants::file_magic_constant_type;
pub(in crate::type_engine) use owner_method_call::self_out_for_call;
pub(crate) use scalar_fold::{
    concat_result, fold_scalar_comparison, is_literal_string_type, php_strings_of_type,
    widen_grown_strings,
};

pub(crate) use arithmetic::{
    ArithmeticOpKind, bitwise_result_type, infer_addition_result_type,
    infer_arithmetic_result_type, infer_modulo_result_type,
};
use arithmetic::{combine_with_lhs, combines_operand_types, resolve_binary_result_type};
use array_access::resolve_rhs_array_access;
use assignment_value::resolve_assignment_as_value;
use branches::{resolve_conditional_chain, resolve_match_expression, resolve_null_coalesce_chain};
use calls::resolve_rhs_call;
use constant_access::resolve_rhs_constant_access;
use instantiation::resolve_rhs_instantiation;
use magic_constants::magic_constant_type;
use member_chain::resolve_member_chain;
use property_access::{resolve_class_constant_read, resolve_static_property_read};
use scope_reads::{
    call_reads_a_variable, narrowed_call, narrowed_subject_from_scope, refine_remembered_call,
};
use unary_prefix::stepped_numeric_type;

pub(crate) use literal_text::{
    infer_array_literal_type, infer_type_from_constant_value,
    infer_type_from_constant_value_resolved,
};
pub(crate) use scope_reads::resolve_var_types;
pub(crate) use unary_prefix::{
    CastKind, array_cast_type, bitwise_not_result_type, cast_result_type, object_cast_type,
    signed_numeric_type, unary_prefix_result_type,
};

pub(crate) use array_access::{
    class_string_inner_binding, insert_or_union, listed_entries_read, offset_read_type,
};
pub(crate) use assignment_value::{
    assignment_value, coalesce_assign_value, compound_assignment_result,
};
#[cfg(feature = "laravel")]
pub(crate) use branches::static_condition_truthiness;
pub(crate) use calls::{
    ArgWalkerTypes, ClosureReturnMemoGuard, build_function_template_subs, closure_body_type,
    first_class_callable_return_type, infer_closure_literal_type, is_array_like_wrapper,
    resolve_arg_call_raw_type, resolve_arg_iterable_raw_type, resolve_arg_variable_raw_type,
    substitute_function_templates, walker_arg_types, with_closure_return_memo,
};
pub(crate) use instantiation::{
    TemplateBindingMode, array_element_binding, bound_binding_hint, candidate_binding_modes,
    class_string_generic_binding, classify_template_binding, extract_array_position,
    remap_inherited_ctor_subs, resolve_array_literal_generic, type_contains_name,
};

/// The type of a member access whose name PHP only works out at runtime.
///
/// `$obj->{$name}()`, `Cls::{$expr}()`, `$obj->{$name}`, `Cls::${$name}`
/// and `Cls::{$name}` all name a member no static lookup can find, so the
/// only honest answer is `mixed` — the type that admits every value.
/// Answering with nothing instead would say the type engine's resolution
/// fell short, sending whoever reads the diagnostic looking for a gap in
/// the engine rather than at code PHP itself leaves open.
pub(super) fn runtime_named_member_type() -> Vec<ResolvedType> {
    vec![ResolvedType::from_type_string(PhpType::mixed())]
}

/// What a variable variable (`$$name`, `${expr}`) holds: the variable each
/// known string its name can be names, joined.  Empty when the name is not
/// made of known strings, or one of the variables it names is unknown.
fn variable_variable_type(
    variable: &Variable<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let name_types = match variable {
        Variable::Direct(dv) => {
            return resolve_var_types(bytes_to_str(dv.name), ctx, ctx.cursor_offset);
        }
        Variable::Indirect(indirect) => resolve_rhs_expression(indirect.expression, ctx),
        Variable::Nested(nested) => variable_variable_type(nested.variable, ctx),
    };
    let names = method_calls::literal_string_names(&name_types);
    let mut results: Vec<ResolvedType> = Vec::new();
    for name in names {
        let var_name = format!("${name}");
        if var_name == ctx.var_name {
            return Vec::new();
        }
        let held = resolve_var_types(&var_name, ctx, ctx.cursor_offset);
        if held.is_empty() {
            return Vec::new();
        }
        for rt in held {
            ResolvedType::push_unique(&mut results, rt);
        }
    }
    results
}

/// A closure value of type `closure_ty` (`Closure(): T` or bare `Closure`).
///
/// It is always resolved against the plain `Closure` class so that methods
/// like `bindTo()` are available for completion, with the typed callable
/// kept as the hint so invoking it still reads its signature.
fn closure_value(closure_ty: PhpType, ctx: &VarResolutionCtx<'_>) -> Vec<ResolvedType> {
    let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
        &PhpType::closure(),
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    );
    if classes.is_empty() {
        vec![ResolvedType::from_type_string(closure_ty)]
    } else {
        ResolvedType::from_classes_with_hint(classes, closure_ty)
    }
}

/// Create a `ResolvedType` from a `PhpType`, looking up class info when the type names a class.
///
/// When the `PhpType` has a `base_name()` that resolves to a known class, returns
/// `ResolvedType::from_both(ty, class)`. Otherwise returns `ResolvedType::from_type_string(ty)`.
fn resolved_type_with_lookup(
    ty: PhpType,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> ResolvedType {
    if let Some(base) = ty.base_name() {
        let base = base.strip_prefix('\\').unwrap_or(base);
        // Don't try to look up scalars/pseudo-types
        if !crate::php_type::is_keyword_type(base)
            && let Some(class) =
                crate::class_lookup::find_or_load_resolved(base, all_classes, class_loader)
        {
            return ResolvedType::from_both_arc(ty, class);
        }
    }
    ResolvedType::from_type_string(ty)
}

/// Resolve a right-hand-side expression to zero or more
/// [`ResolvedType`] values.
///
/// This is the single place where an arbitrary PHP expression is
/// resolved to a type.  It handles scalars, array literals,
/// instantiations, calls, property access, match/ternary/null-coalesce,
/// clone, closures, generators, pipe, and bare variables.
///
/// Entries may have `class_info: None` (e.g. scalar literals, array
/// shapes).  Callers that need only class-backed results should
/// filter with [`ResolvedType::into_classes`].
///
/// Used by `check_expression_for_assignment` (for `$var = <expr>`),
/// `check_expression_for_raw_type` (for hover/diagnostics type strings),
/// and recursively by multi-branch constructs (match, ternary, `??`).
///
/// Resolution recurses along the nesting of the expression, so the
/// shapes PHP code really does write long (`$a ?? $b ?? … ?? $z`,
/// ternaries nested in their own `else` branch, stacked `(…)` / `@`
/// wrappers, and fluent method chains) are walked iteratively here
/// instead: they nest one AST level per link, and recursing them would
/// spend a stack frame per link to reach a type the loops below reach
/// for free.
pub(crate) fn resolve_rhs_expression<'b>(
    expr: &'b Expression<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    if let Some(recorded) = ctx.recorded_expr_type(expr) {
        return recorded.to_vec();
    }
    let peeled = peel_type_transparent(expr);
    // The walker records a node as itself, not as the `(…)` around it:
    // `($j += 1) + 1` recorded `$j += 1`.
    if !std::ptr::eq(peeled, expr)
        && let Some(recorded) = ctx.recorded_expr_type(peeled)
    {
        return recorded.to_vec();
    }
    let expr = peeled;
    match expr {
        Expression::Binary(binary) if binary.operator.is_null_coalesce() => {
            resolve_null_coalesce_chain(binary, ctx)
        }
        Expression::Conditional(conditional) => resolve_conditional_chain(conditional, ctx),
        Expression::Call(Call::Method(_) | Call::NullSafeMethod(_))
        | Expression::Access(Access::Property(_) | Access::NullSafeProperty(_)) => {
            resolve_member_chain(expr, ctx)
        }
        Expression::Assignment(assignment) => resolve_assignment_as_value(assignment, ctx),
        _ => resolve_rhs_expression_inner(expr, ctx),
    }
}

/// Strip wrappers that cannot change the type of the expression they
/// wrap: parentheses, the error-suppression operator `@`, and `&`.
///
/// `&$expr` used as a value (`$a =& $var`'s own value, an argument to a
/// legacy by-ref call) is whatever `$expr` currently holds; the operator
/// only affects how the *target* is bound, which is the forward walker's
/// concern (`process_expr` / `process_assignment_expr`),
/// not this read-only pipeline's.
pub(crate) fn peel_type_transparent<'b>(mut expr: &'b Expression<'b>) -> &'b Expression<'b> {
    loop {
        match expr {
            Expression::Parenthesized(parenthesized) => expr = parenthesized.expression,
            Expression::UnaryPrefix(unary)
                if unary.operator.is_error_control()
                    || matches!(unary.operator, unary::UnaryPrefixOperator::Reference(_)) =>
            {
                expr = unary.operand
            }
            _ => return expr,
        }
    }
}

/// The value of type `ty` an operator produced, with the class loaded for
/// each object it can be: `$gmp + 1` is a `GMP`, whose members a later
/// access has to find.  Nearly every operator produces a scalar, which
/// names no class to look up.
///
/// The object `(object) ['n' => 0]` builds stays a bare type: its shape says
/// what the properties held when it was built, and reading them off it would
/// keep answering `0` after a call it was handed to had changed them.
pub(crate) fn operator_value(
    ty: PhpType,
    current_class: &ClassInfo,
    file: &FileCtx<'_>,
) -> Vec<ResolvedType> {
    let holds_shape = |member: &PhpType| {
        member
            .intersection_members()
            .iter()
            .any(|part| matches!(part.kind(), TypeKind::ObjectShape(_)))
    };
    if ty.is_scalar()
        || ty.union_members().iter().all(|member| member.is_scalar())
        || ty.union_members().into_iter().any(holds_shape)
    {
        return vec![ResolvedType::from_type_string(ty)];
    }
    crate::type_engine::type_resolution::resolved_types_for_hint(
        ty,
        &current_class.fqn(),
        file.all_classes,
        file.class_loader,
    )
}

/// Resolve a concatenation, arithmetic, or bitwise operator.
///
/// These are left-associative, so `"a" . "b" . "c"` nests on the left, and
/// generated code can chain thousands of them.  Resolving each operator's
/// left operand recursively costs a stack frame per operator, so walk the
/// left spine down to its first operand and fold the operators back up in
/// a loop.  The spine stops where the recursion would have done something
/// other than reach this function again: an operand with a recorded type,
/// or one that is not another operand-combining operator.
fn resolve_operand_chain<'b>(
    binary: &'b Binary<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let mut spine = vec![binary];
    let mut leftmost = binary.lhs;
    while ctx.recorded_expr_type(leftmost).is_none()
        && let Expression::Binary(inner) = peel_type_transparent(leftmost)
        && combines_operand_types(&inner.operator)
    {
        spine.push(inner);
        leftmost = inner.lhs;
    }
    let mut types = resolve_rhs_expression(leftmost, ctx);
    for binary in spine.iter().rev() {
        types = combine_with_lhs(binary, types, ctx);
    }
    types
}

fn resolve_rhs_expression_inner<'b>(
    expr: &'b Expression<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    match expr {
        // ── Scalar literals ─────────────────────────────────────────
        Expression::Literal(Literal::Integer(integer)) => {
            let ty = integer
                .value
                .map(|value| PhpType::literal_int(value.to_string()))
                .unwrap_or_else(PhpType::int);
            vec![ResolvedType::from_type_string(ty)]
        }
        Expression::Literal(Literal::Float(float)) => {
            vec![ResolvedType::from_type_string(PhpType::literal_float(
                bytes_to_str(float.raw).to_string(),
            ))]
        }
        Expression::Literal(Literal::String(string)) => {
            vec![ResolvedType::from_type_string(PhpType::literal_string_raw(
                bytes_to_str(string.raw).to_string(),
            ))]
        }
        // A written `true` / `false` keeps its literal type the way every
        // other literal does, so a variable seeded with `false` can have
        // that half subtracted by a later truthiness check instead of
        // carrying an unfalsifiable `bool`.
        Expression::Literal(Literal::True(_)) => {
            vec![ResolvedType::from_type_string(PhpType::true_())]
        }
        Expression::Literal(Literal::False(_)) => {
            vec![ResolvedType::from_type_string(PhpType::false_())]
        }
        Expression::Literal(Literal::Null(_)) => {
            vec![ResolvedType::from_type_string(PhpType::null())]
        }
        Expression::Throw(_) => vec![ResolvedType::from_type_string(PhpType::never())],
        // ── Array literals ──────────────────────────────────────────
        Expression::Array(arr) => {
            let pt =
                super::raw_type_inference::infer_array_literal_raw_type(arr.elements.iter(), ctx)
                    .unwrap_or_else(PhpType::array);
            vec![ResolvedType::from_type_string(pt)]
        }
        Expression::LegacyArray(arr) => {
            let pt =
                super::raw_type_inference::infer_array_literal_raw_type(arr.elements.iter(), ctx)
                    .unwrap_or_else(PhpType::array);
            vec![ResolvedType::from_type_string(pt)]
        }
        Expression::Instantiation(inst) => resolve_rhs_instantiation(inst, ctx),
        // ── Anonymous class: `new class extends Foo { … }` ──────────
        // The parser stores these in `all_classes` with a synthetic
        // name `__anonymous@<offset>`.  Look it up by matching the
        // left-brace offset so the variable inherits the full
        // ClassInfo (parent class, traits, methods, etc.).
        Expression::AnonymousClass(anon) => {
            // One in a subject text names the class it stands for.
            let span = mago_span::HasSpan::span(expr);
            let name = ctx
                .file
                .content
                .get(span.start.offset as usize..span.end.offset as usize)
                .and_then(crate::type_engine::subject_expr::anonymous_class_name)
                .map_or_else(
                    || {
                        format!(
                            "{}{}",
                            crate::types::ANONYMOUS_CLASS_PREFIX,
                            anon.left_brace.start.offset
                        )
                    },
                    str::to_string,
                );
            if let Some(cls) = ctx.file.all_classes.iter().find(|c| c.name == name) {
                return ResolvedType::from_classes(vec![Arc::clone(cls)]);
            }
            vec![]
        }
        Expression::ArrayAccess(array_access) => {
            // Check if the scope has a narrowed type for this array
            // access (e.g. `$a["test"]` narrowed through null checks, or
            // `$config['class']` narrowed to `class-string<Foo>` by an
            // `is_a(..., true)` guard).  The completion/hover paths carry
            // a `scope_var_resolver`; the diagnostic path instead reads
            // the forward walker's snapshot cache, so both are consulted.
            if let Some(key) =
                crate::type_engine::type_ops::condition_facts::expr_to_subject_key(expr)
                && key.contains('[')
                && let Some(from_scope) = narrowed_subject_from_scope(&key, expr, ctx)
            {
                return from_scope;
            }
            resolve_rhs_array_access(array_access, expr, ctx)
        }
        // A function or static call checked earlier in the scope
        // (`if (mb_strpos($s, $m) !== false)`) reads the narrowed entry
        // the check left under the call's own text.  Method calls get the
        // same treatment one level up, in `resolve_member_chain`, where
        // the chain spine is already peeled.
        Expression::Call(call @ (Call::Function(_) | Call::StaticMethod(_))) => {
            match narrowed_call(expr, ctx) {
                Some(remembered) if call_reads_a_variable(expr) => {
                    refine_remembered_call(remembered, resolve_rhs_call(call, expr, ctx), ctx)
                }
                Some(remembered) => remembered,
                None => resolve_rhs_call(call, expr, ctx),
            }
        }
        Expression::Call(call) => resolve_rhs_call(call, expr, ctx),
        Expression::Access(Access::Property(_) | Access::NullSafeProperty(_)) => {
            resolve_member_chain(expr, ctx)
        }
        Expression::Access(Access::ClassConstant(cca)) => resolve_class_constant_read(cca, ctx),
        Expression::Access(Access::StaticProperty(spa)) => {
            // A static property (`self::$repo`) the walker recorded a
            // write to or a check on reads what the scope holds for it:
            // reading straight from the declaration is what loses them.
            // A ternary or match arm describes its own branch, where the
            // scope entry describes the statement as a whole, so the arm
            // is looked up first.
            if let Some(key) =
                crate::type_engine::type_ops::condition_facts::expr_to_subject_key(expr)
            {
                if let Some(narrowed) = ctx.match_arm_narrowing.get(&key) {
                    return narrowed.clone();
                }
                if let Some(from_scope) = narrowed_subject_from_scope(&key, expr, ctx) {
                    return from_scope;
                }
            }
            resolve_static_property_read(spa, ctx)
        }
        // `++$x` / `--$x` evaluate to the value *after* the step, so a
        // numeric operand keeps its own domain (`int` stays `int` rather
        // than widening to `array-key` when used as an array write key).
        Expression::UnaryPrefix(unary) if unary.operator.is_increment_or_decrement() => {
            match stepped_numeric_type(&resolve_rhs_expression(unary.operand, ctx)) {
                Some(ty) => vec![ResolvedType::from_type_string(ty)],
                None => vec![],
            }
        }
        // `$x++` / `$x--` evaluate to the value *before* the step, which is
        // exactly the operand's type.
        Expression::UnaryPostfix(unary) => resolve_rhs_expression(unary.operand, ctx),
        // Type casts (`(int) $x`), `!`, `~`, and the signs.  The result
        // depends on the operator, not on how the expression is reached, so
        // a cast in a ternary branch resolves the same as one assigned
        // directly.  The signs are separate AST nodes rather than part of
        // numeric literals, so `-1` keeps its exact value through here.
        Expression::UnaryPrefix(unary) => {
            // A scalar cast checked earlier (`isset($map[(string) $k])`)
            // reads the entry the check left under the cast's key, the
            // way a function call does.
            if unary.operator.is_cast()
                && let Some(narrowed) = narrowed_call(expr, ctx)
            {
                return narrowed;
            }
            match unary_prefix_result_type(
                &unary.operator,
                unary.operand,
                || resolve_rhs_expression(unary.operand, ctx),
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            ) {
                Some(ty) => operator_value(ty, ctx.current_class, &ctx.file),
                None => vec![],
            }
        }
        Expression::Match(match_expr) => resolve_match_expression(match_expr, ctx),
        Expression::Clone(clone_expr) => {
            clone_result(resolve_rhs_expression(clone_expr.object, ctx))
        }
        // ── Pipe operator (PHP 8.5): `$expr |> $callable` ──
        // The pipe calls the callable with `$expr`, so it returns what the
        // callable does, however it is written: `trim(...)`,
        // `$obj->method(...)`, a closure, or a variable holding one.
        Expression::Pipe(pipe) => {
            // `$x |> f(...)` is the call `f($x)`, so the piped value binds
            // the callable's templates and decides its conditional return.
            if let Some(resolved) = function_calls::piped_partial_application(pipe, ctx) {
                return resolved;
            }
            let seeds = if crate::parser::invoked_closure_literal(pipe.callable).is_some() {
                vec![function_calls::handed_value_type(pipe.input, ctx)]
            } else {
                Vec::new()
            };
            let piped = || {
                vec![HandedArg::positional(function_calls::handed_value_type(
                    pipe.input, ctx,
                ))]
            };
            function_calls::callable_invocation(pipe.callable, expr, &seeds, Some(&piped), ctx)
        }
        Expression::PartialApplication(_)
        | Expression::Closure(_)
        | Expression::ArrowFunction(_) => {
            // Closures produce a `Closure` instance at runtime, but when we
            // can infer their body return type (explicit `: T`, generator
            // yields, or arrow-body expression), preserve it in the
            // `TypeKind::Callable` so callers like template binding can use
            // it through `$closure` variables.
            closure_value(infer_closure_literal_type(expr, ctx), ctx)
        }
        // ── Generator yield-assignment: `$var = yield $expr` ──
        // The value of a yield expression is the TSend type from
        // the enclosing function's `@return Generator<K, V, TSend, R>`.
        Expression::Yield(_) => {
            if let Some(ref ret_type) = ctx.enclosing_return_type
                && let Some(send_php_type) = ret_type.generator_send_type()
            {
                return crate::type_engine::type_resolution::resolved_types_for_hint(
                    send_php_type.clone(),
                    &ctx.current_class.fqn(),
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                );
            }
            vec![]
        }
        // ── Bare variable: `$a = $b` ────────────────────────────────
        // Resolve the RHS variable's type by walking assignments before
        // this point.  The caller (`check_expression_for_assignment`)
        // already set `ctx.cursor_offset` to the assignment's start
        // offset, so the recursive resolution only considers
        // assignments *before* the current one, preventing cycles.
        Expression::Variable(Variable::Direct(dv)) => {
            let rhs_var = bytes_to_str(dv.name).to_string();
            // A match arm may have narrowed the variable (`match ($x::class)
            // { Foo::class => $x }`), in which case the arm's type wins over
            // the declared one.
            if let Some(narrowed) = ctx.match_arm_narrowing.get(&rhs_var) {
                return narrowed.clone();
            }
            // Guard: never recurse into the same variable (self-assignment).
            if rhs_var == ctx.var_name {
                return vec![];
            }
            resolve_var_types(&rhs_var, ctx, ctx.cursor_offset)
        }
        // ── Variable variable: `$$name`, `${'na' . 'me'}` ─────────────
        Expression::Variable(variable) => variable_variable_type(variable, ctx),
        // ── Concatenation, arithmetic, bitwise: `"prefix" . $var` ────
        Expression::Binary(binary) if combines_operand_types(&binary.operator) => {
            resolve_operand_chain(binary, ctx)
        }
        // ── Command substitution: `` `ls` `` is `shell_exec('ls')` ────
        Expression::CompositeString(mago_syntax::cst::string::CompositeString::ShellExecute(_)) => {
            vec![ResolvedType::from_type_string(PhpType::union(vec![
                PhpType::string(),
                PhpType::false_(),
                PhpType::null(),
            ]))]
        }
        // ── Interpolated strings: `"$a-$b"`, heredocs ───────────────
        Expression::CompositeString(string)
            if !matches!(
                string,
                mago_syntax::cst::string::CompositeString::ShellExecute(_)
            ) =>
        {
            vec![ResolvedType::from_type_string(
                scalar_fold::interpolated_type(string, |part| resolve_rhs_expression(part, ctx)),
            )]
        }
        // ── Magic constants: `__LINE__`, `__FILE__`, `__CLASS__`, … ─
        Expression::MagicConstant(magic) => {
            vec![ResolvedType::from_type_string(magic_constant_type(
                magic, ctx,
            ))]
        }
        // ── Global constant access: `PHP_EOL`, `SORT_ASC`, etc. ────
        Expression::ConstantAccess(ca) => resolve_rhs_constant_access(ca, ctx),
        Expression::Construct(Construct::Isset(_) | Construct::Empty(_)) => {
            vec![ResolvedType::from_type_string(PhpType::bool())]
        }
        // ── Comparison, logical, and other binary operators ─────────
        // `??` is peeled off in `resolve_rhs_expression` before this
        // function is reached, and the operand-combining operators are
        // handled above; everything else (comparison, logical, spaceship)
        // is answered by operator kind.
        Expression::Binary(binary) => resolve_binary_result_type(binary, ctx).unwrap_or_default(),
        // ── Catch-all: unrecognised expression types ────────────────
        // Return an empty vec — callers that need a type string for
        // expressions not handled above should use the raw-type
        // inference pipeline.
        _ => vec![],
    }
}

/// What `clone $expr` gives back, from the type `$expr` has.
///
/// The copy has the operand's type, but only an object can be cloned (PHP
/// throws for anything else), so a `null` in the operand's type never
/// reaches the result, and an operand of unknown type still makes an
/// `object`.
fn clone_result(mut resolved: Vec<ResolvedType>) -> Vec<ResolvedType> {
    resolved.retain(|rt| !rt.type_string.is_null());
    for rt in &mut resolved {
        rt.strip_null();
    }
    if resolved.iter().all(|rt| rt.type_string.is_mixed()) {
        return vec![ResolvedType::from_type_string(PhpType::object())];
    }
    resolved
}
