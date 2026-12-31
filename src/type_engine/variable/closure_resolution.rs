//! Closure and arrow-function helpers for the forward walker.
//!
//! This module provides:
//!
//! - **`@param-closure-this` resolution:** detects when the cursor is
//!   inside a closure whose enclosing call site declares a
//!   `@param-closure-this` tag and overrides `$this` accordingly, or
//!   inside a body with no `$this` at all, such as a static method's or a
//!   static closure's.
//! - **Callable parameter inference helpers:** shared receiver
//!   resolution and generic-argument recovery used by
//!   `forward_walk/callable_inference.rs` to infer untyped
//!   closure/arrow-function parameter types from the enclosing callable
//!   signature (e.g. `$users->map(fn($u) => …)` infers `$u` from the
//!   `map` method's parameter type).

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::sequence::TokenSeparatedSequence;
use mago_syntax::cst::*;

use crate::atom::{atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader, is_self_or_static};
use crate::inheritance::{AccessedMember, CallingScope, magic_property_read};
use crate::laravel::ELOQUENT_BUILDER_FQN;
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::call_resolution::{CallScope, described_magic_call};
use crate::type_engine::resolver::{ResolutionCtx, VarResolutionCtx};

thread_local! {
    /// Positions currently being resolved by
    /// [`find_closure_this_types`], as `(source address, cursor
    /// offset)` pairs.
    ///
    /// The override check re-parses the program and resolves the
    /// receiver of the enclosing call expression.  If the receiver
    /// is `$this`, that triggers `resolve_target_classes_expr` →
    /// `SubjectExpr::This` → `find_closure_this_types` again.
    ///
    /// Re-entry on a *different* position is legitimate work that must
    /// proceed: for a closure nested inside another closure, resolving
    /// the inner call's `$this` receiver re-enters at a position inside
    /// the outer closure body, which is exactly where the outer
    /// `@param-closure-this` applies.  Only re-entry on the *same*
    /// position is a cycle; returning `None` there breaks it and leaves
    /// the receiver on the normal `current_class` fallback.
    static CLOSURE_THIS_IN_PROGRESS: RefCell<Vec<(usize, u32)>> =
        const { RefCell::new(Vec::new()) };
}

/// RAII entry in [`CLOSURE_THIS_IN_PROGRESS`].
struct ClosureThisGuard {
    key: (usize, u32),
}

impl ClosureThisGuard {
    /// Register the position `ctx` resolves, or return `None` when that
    /// same position is already on the stack (a cycle).
    ///
    /// The source address is part of the key so that the same offset in
    /// a different file is not mistaken for re-entry.  Both `&str`s are
    /// alive for the whole nested call tree, so their addresses cannot
    /// alias.
    fn enter(ctx: &ResolutionCtx<'_>) -> Option<Self> {
        let key = (ctx.file.content.as_ptr() as usize, ctx.cursor_offset);
        CLOSURE_THIS_IN_PROGRESS.with(|stack| {
            let mut stack = stack.borrow_mut();
            if stack.contains(&key) {
                return None;
            }
            stack.push(key);
            Some(Self { key })
        })
    }
}

impl Drop for ClosureThisGuard {
    fn drop(&mut self) {
        CLOSURE_THIS_IN_PROGRESS.with(|stack| {
            let mut stack = stack.borrow_mut();
            if let Some(pos) = stack.iter().rposition(|k| *k == self.key) {
                stack.remove(pos);
            }
        });
    }
}

use crate::parser::with_parsed_program;
use crate::types::{
    ClassInfo, FunctionInfo, MethodInfo, ParameterInfo, PropertyInfo, ResolvedType,
};

// ─── @param-closure-this resolution ─────────────────────────────────────────

/// What `$this` is at the cursor, when the code around it rather than the
/// enclosing class decides that: what a call binds the closure there to
/// (see [`find_closure_scope_types`]), or nothing at all in a body that has
/// no `$this`.
///
/// A static method has no `$this`, and neither does a static closure, which
/// nothing can bind one to, whatever the parameter it is passed to
/// declares.  Only a closure written inside such a body that a call binds
/// has one.  `Some` with no entries says there is no `$this` at the cursor;
/// `None` leaves it to the enclosing class.
pub(crate) fn find_closure_this_types(ctx: &ResolutionCtx<'_>) -> Option<Vec<ResolvedType>> {
    if crate::parser::in_method_outside_closures(ctx.file.content, ctx.cursor_offset) {
        return None;
    }
    let _guard = ClosureThisGuard::enter(ctx)?;

    with_parsed_program(ctx.file.content, "find_closure_this_types", |program, _| {
        match innermost_thisless_body(program, ctx.cursor_offset) {
            Some(body) => Some(
                walk_thisless_body_for_closure_this(body, Bound::This, ctx).unwrap_or_default(),
            ),
            None => walk_program_for_closure_this(program, Bound::This, ctx),
        }
    })
}

/// What a call scopes the closure at the cursor to: a `@param-closure-this`
/// parameter the closure is passed to, `Closure::call()` invoked on the
/// closure itself, or the scope `Closure::bind()` and `bindTo()` are given.
/// `self` and `static` name the classes it is scoped to.
///
/// This is the static-analysis equivalent of `Closure::bindTo()`:
/// frameworks like Laravel rebind closures so that `$this` inside the
/// closure body refers to a different object, and scope them to its class.
/// A static closure keeps that scope even though it has no `$this` (see
/// [`find_closure_this_types`]).
///
/// The whole type is kept: an object narrowed to an intersection before
/// `->call($obj)` stays one, and a union tag binds each alternative.
pub(crate) fn find_closure_scope_types(ctx: &ResolutionCtx<'_>) -> Option<Vec<ResolvedType>> {
    // The walker resolved the binding call where it is written.  From
    // inside the closure its receiver may be out of reach: `$this` is
    // already the bound object, and a variable may not be captured.
    if let Some(bound) = ctx.bound_scope {
        return Some(bound.to_vec());
    }
    if crate::parser::in_method_outside_closures(ctx.file.content, ctx.cursor_offset) {
        return None;
    }
    let _guard = ClosureThisGuard::enter(ctx)?;

    with_parsed_program(
        ctx.file.content,
        "find_closure_scope_types",
        |program, _| walk_program_for_closure_this(program, Bound::Scope, ctx),
    )
}

/// The classes of [`find_closure_scope_types`]: the scope of the code at the
/// cursor in place of the class it is written in.  Empty where no call binds
/// it.
pub(crate) fn closure_scope_classes(ctx: &ResolutionCtx<'_>) -> Vec<Arc<ClassInfo>> {
    find_closure_scope_types(ctx)
        .map(ResolvedType::into_arced_classes)
        .unwrap_or_default()
}

/// `answer`, given the scope the code at the cursor runs in: the classes a
/// call binds the closure around it to, else the class it is written in.
pub(crate) fn with_calling_scope<T>(
    ctx: &ResolutionCtx<'_>,
    answer: impl FnOnce(&CallingScope<'_>) -> T,
) -> T {
    let find_bound = || closure_scope_classes(ctx);
    answer(&CallingScope::new(ctx.current_class, &find_bound))
}

/// [`with_calling_scope`] for an expression being resolved.  Where the
/// forward walker is the one resolving it, the walk has entered the closures
/// around it and knows what they are bound to, so nothing is looked for.
pub(crate) fn with_calling_scope_of<T>(
    ctx: &VarResolutionCtx<'_>,
    answer: impl FnOnce(&CallingScope<'_>) -> T,
) -> T {
    let Some(proofs) = ctx.scope_proofs else {
        return with_calling_scope(&ctx.as_resolution_ctx(), answer);
    };
    answer(&CallingScope::bound_to(
        ctx.current_class,
        proofs.bound_scope,
    ))
}

/// [`CallingScope::private_member_owner`] for an access written at the
/// cursor.
pub(crate) fn private_member_owner_at(
    class: &ClassInfo,
    member: AccessedMember<'_>,
    ctx: &ResolutionCtx<'_>,
) -> Option<ResolvedType> {
    with_calling_scope(ctx, |scope| {
        scope.private_member_owner(
            class,
            member,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        )
    })
}

/// [`resolve_property_read_type`](crate::inheritance::resolve_property_read_type)
/// for a read written at the cursor.
pub(crate) fn property_read_type_at(
    class: &ClassInfo,
    prop_name: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    with_calling_scope(ctx, |scope| {
        crate::inheritance::resolve_property_read_type(
            class,
            prop_name,
            scope,
            ctx.file.class_loader,
        )
    })
    .map(|read| {
        crate::type_engine::variable::forward_walk::join_assigned_to_inferred(
            read,
            ctx.file.backend,
            class,
            prop_name,
            ctx.file.class_loader,
        )
    })
}

/// [`resolve_static_property_read_type`](crate::inheritance::resolve_static_property_read_type)
/// for a read written at the cursor.
pub(crate) fn static_property_read_type_at(
    class: &ClassInfo,
    prop_name: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    with_calling_scope(ctx, |scope| {
        crate::inheritance::resolve_static_property_read_type(
            class,
            prop_name,
            scope,
            ctx.file.class_loader,
        )
    })
}

/// `classes`, the ones an access to `member` written at the cursor can be
/// made on, with each one replaced by the class PHP takes the member from
/// when that is the calling class (see [`private_member_owner_at`]).
pub(crate) fn with_private_member_owners_at(
    mut classes: Vec<Arc<ClassInfo>>,
    member: AccessedMember<'_>,
    ctx: &ResolutionCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    for class in &mut classes {
        if let Some(owner) =
            private_member_owner_at(class, member, ctx).and_then(|owner| owner.class_info)
        {
            *class = owner;
        }
    }
    classes
}

/// A virtual member, such as one a `@method` or `@property` tag declares.
#[derive(Clone, Copy)]
pub(crate) enum VirtualMember<'c> {
    Method(&'c MethodInfo),
    Property(&'c PropertyInfo),
}

/// The virtual member that describes an access to `member_name` written at
/// the cursor on `subject`, when `class` declares a member of that name the
/// code there cannot see and a magic method answers instead.
///
/// `None` when the access goes by what a lookup by name finds.
pub(crate) fn virtual_member_for_hidden_at<'c>(
    class: &'c Arc<ClassInfo>,
    member_name: &str,
    is_method: bool,
    is_static: bool,
    subject: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<VirtualMember<'c>> {
    if is_method {
        let scope = CallScope {
            ctx,
            receiver_binds_scope: is_self_or_static(subject),
        };
        return described_magic_call(class, member_name, is_static, scope)
            .map(VirtualMember::Method);
    }
    // PHP has no magic method for static properties.
    if is_static {
        return None;
    }
    with_calling_scope(ctx, |scope| {
        magic_property_read(class, member_name, scope, ctx.file.class_loader)
    })?
    .described
    .map(VirtualMember::Property)
}

/// `ty`, a type a closure literal's own signature declares, with the
/// `self`, `static` and `parent` it spells bound to the class the closure is
/// scoped to: the one a call binds it to (see [`find_closure_scope_types`]),
/// else the class it is written in.
///
/// The type leaves the closure for the call it is passed to, where a keyword
/// left bare would read as the called method's class.
///
/// `closure_end` finds the literal's end offset in the file, the last offset
/// inside its body, and is only asked for a type that spells a keyword.
pub(in crate::type_engine) fn bind_closure_signature_type(
    ty: PhpType,
    closure_end: impl FnOnce() -> Option<u32>,
    ctx: &ResolutionCtx<'_>,
) -> PhpType {
    if ctx.preserve_static || !(ty.contains_self_ref() || ty.contains_bare_parent()) {
        return ty;
    }
    let scope = closure_end().and_then(|end| {
        find_closure_scope_types(&ResolutionCtx {
            cursor_offset: end,
            bound_scope: None,
            ..*ctx
        })
    });
    if let Some(scope) = scope
        && let Some(class) = scope.iter().find_map(|rt| rt.class_info.as_ref())
    {
        let bound = ty.replace_self_with_type(&ResolvedType::types_joined(&scope));
        return match &class.parent_class {
            Some(parent) => bound.replace_bare_parent(parent),
            None => bound,
        };
    }
    match ctx.current_class {
        Some(class) if !class.name.is_empty() => {
            ty.resolve_self_refs_bounded(&class.fqn(), class.parent_class.as_deref())
        }
        _ => ty,
    }
}

/// What a walk for the call that binds a closure is after.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    /// The object the closure's `$this` is.
    This,
    /// The class the closure runs in the scope of.  Every binding but
    /// `Closure::bind()` and `bindTo()` gives the closure the scope of its
    /// `$this`; those two take the scope as an argument of its own.
    Scope,
}

/// [`find_closure_scope_types`] over an already parsed `program`.
fn walk_program_for_closure_this(
    program: &Program<'_>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    program
        .statements
        .iter()
        .find_map(|stmt| walk_stmt_for_closure_this(stmt, wanted, ctx))
}

/// The body of a function-like that has no `$this`.
#[derive(Clone, Copy)]
enum ThislessBody<'ast, 'arena> {
    /// A static method's or a static closure's statements.
    Block(&'ast Block<'arena>),
    /// A static arrow function's expression.
    Arrow(&'ast Expression<'arena>),
}

/// The innermost body holding `offset` that has no `$this`, wherever in
/// `program` it is written: a static method's, or a static closure's or
/// arrow function's.
///
/// A function is not one of them: it has no `$this` either, but an `@var`
/// annotation can give it one, as a template compiled to a function
/// rendered inside a method has.
fn innermost_thisless_body<'ast, 'arena>(
    program: &'ast Program<'arena>,
    offset: u32,
) -> Option<ThislessBody<'ast, 'arena>> {
    use mago_syntax::walker::Walker;

    type Found<'ast, 'arena> = Option<ThislessBody<'ast, 'arena>>;

    /// Descends only into the nodes that hold the offset, outermost first,
    /// so the last body it meets is the innermost one.
    struct Finder(u32);

    impl Finder {
        fn holds(&self, node: &impl HasSpan) -> bool {
            let span = node.span();
            span.start.offset <= self.0 && self.0 <= span.end.offset
        }
    }

    impl<'ast, 'arena> Walker<'ast, 'arena, Found<'ast, 'arena>> for Finder {
        crate::ast_walk::iterative_binary_walk!(Found<'ast, 'arena>);

        fn walk_statement(
            &self,
            statement: &'ast Statement<'arena>,
            found: &mut Found<'ast, 'arena>,
        ) {
            if self.holds(statement) {
                mago_syntax::walker::walk_statement(self, statement, found);
            }
        }

        fn walk_class_like_member(
            &self,
            member: &'ast ClassLikeMember<'arena>,
            found: &mut Found<'ast, 'arena>,
        ) {
            if !self.holds(member) {
                return;
            }
            // A class declared inside a body without `$this`, such as an
            // anonymous one returned from a static method, gives its own
            // members the `$this` they have.
            *found = match member {
                ClassLikeMember::Method(method)
                    if method.modifiers.contains_static()
                        && let MethodBody::Concrete(body) = &method.body
                        && self.holds(body) =>
                {
                    Some(ThislessBody::Block(body))
                }
                _ => None,
            };
            mago_syntax::walker::walk_class_like_member(self, member, found);
        }

        fn walk_expression(
            &self,
            expression: &'ast Expression<'arena>,
            found: &mut Found<'ast, 'arena>,
        ) {
            if !self.holds(expression) {
                return;
            }
            if closure_body_holds(expression, self.0) {
                match expression {
                    Expression::Closure(closure) if closure.r#static.is_some() => {
                        *found = Some(ThislessBody::Block(&closure.body));
                    }
                    Expression::ArrowFunction(arrow) if arrow.r#static.is_some() => {
                        *found = Some(ThislessBody::Arrow(arrow.expression));
                    }
                    _ => {}
                }
            }
            mago_syntax::walker::walk_expression(self, expression, found);
        }
    }

    let mut found = None;
    Finder(offset).walk_program(program, &mut found);
    found
}

/// What a call written in `body`, which has no `$this` of its own, binds
/// the closure at the cursor to.
fn walk_thisless_body_for_closure_this(
    body: ThislessBody<'_, '_>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    match body {
        ThislessBody::Block(block) => block
            .statements
            .iter()
            .find_map(|stmt| walk_stmt_for_closure_this(stmt, wanted, ctx)),
        ThislessBody::Arrow(expression) => walk_expr_for_closure_this(expression, wanted, ctx),
    }
}

/// Recursively walk a statement looking for a closure argument that
/// contains the cursor and whose receiving parameter has
/// `closure_this_type`.
fn walk_stmt_for_closure_this(
    stmt: &Statement<'_>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let sp = stmt.span();
    if ctx.cursor_offset < sp.start.offset || ctx.cursor_offset > sp.end.offset {
        return None;
    }

    match stmt {
        Statement::Class(class) => {
            let start = class.left_brace.start.offset;
            let end = class.right_brace.end.offset;
            if ctx.cursor_offset < start || ctx.cursor_offset > end {
                return None;
            }
            walk_members_for_closure_this(class.members.iter(), wanted, ctx)
        }
        Statement::Expression(expr_stmt) => {
            walk_expr_for_closure_this(expr_stmt.expression, wanted, ctx)
        }
        Statement::Return(ret) => ret
            .value
            .as_ref()
            .and_then(|v| walk_expr_for_closure_this(v, wanted, ctx)),
        Statement::Function(func) => {
            let bsp = func.body.span();
            if ctx.cursor_offset >= bsp.start.offset && ctx.cursor_offset <= bsp.end.offset {
                for inner in func.body.statements.iter() {
                    if let Some(r) = walk_stmt_for_closure_this(inner, wanted, ctx) {
                        return Some(r);
                    }
                }
            }
            None
        }
        _ => crate::parser::find_map_nested_statement(stmt, |inner| {
            walk_stmt_for_closure_this(inner, wanted, ctx)
        }),
    }
}

/// Walk the bodies of a class's methods, as [`walk_stmt_for_closure_this`]
/// does a statement.
fn walk_members_for_closure_this<'ast, 'arena: 'ast>(
    members: impl IntoIterator<Item = &'ast ClassLikeMember<'arena>>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    members.into_iter().find_map(|member| {
        let ClassLikeMember::Method(method) = member else {
            return None;
        };
        let MethodBody::Concrete(body) = &method.body else {
            return None;
        };
        let span = body.span();
        if ctx.cursor_offset < span.start.offset || ctx.cursor_offset > span.end.offset {
            return None;
        }
        body.statements
            .iter()
            .find_map(|stmt| walk_stmt_for_closure_this(stmt, wanted, ctx))
    })
}

/// Walk an expression looking for a call whose closure argument
/// contains the cursor and whose parameter has `closure_this_type`.
fn walk_expr_for_closure_this(
    expr: &Expression<'_>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let sp = expr.span();
    if ctx.cursor_offset < sp.start.offset || ctx.cursor_offset > sp.end.offset {
        return None;
    }

    match expr {
        Expression::Call(call) => walk_call_for_closure_this(call, wanted, ctx),
        Expression::Parenthesized(p) => walk_expr_for_closure_this(p.expression, wanted, ctx),
        Expression::Assignment(a) => walk_expr_for_closure_this(a.lhs, wanted, ctx)
            .or_else(|| walk_expr_for_closure_this(a.rhs, wanted, ctx)),
        Expression::Binary(bin) => walk_expr_for_closure_this(bin.lhs, wanted, ctx)
            .or_else(|| walk_expr_for_closure_this(bin.rhs, wanted, ctx)),
        Expression::Conditional(cond) => walk_expr_for_closure_this(cond.condition, wanted, ctx)
            .or_else(|| {
                cond.then
                    .and_then(|e| walk_expr_for_closure_this(e, wanted, ctx))
            })
            .or_else(|| walk_expr_for_closure_this(cond.r#else, wanted, ctx)),
        Expression::Array(arr) => {
            for elem in arr.elements.iter() {
                let found = match elem {
                    ArrayElement::KeyValue(kv) => walk_expr_for_closure_this(kv.key, wanted, ctx)
                        .or_else(|| walk_expr_for_closure_this(kv.value, wanted, ctx)),
                    ArrayElement::Value(v) => walk_expr_for_closure_this(v.value, wanted, ctx),
                    ArrayElement::Variadic(v) => walk_expr_for_closure_this(v.value, wanted, ctx),
                    _ => None,
                };
                if found.is_some() {
                    return found;
                }
            }
            None
        }
        Expression::LegacyArray(arr) => {
            for elem in arr.elements.iter() {
                let found = match elem {
                    ArrayElement::KeyValue(kv) => walk_expr_for_closure_this(kv.key, wanted, ctx)
                        .or_else(|| walk_expr_for_closure_this(kv.value, wanted, ctx)),
                    ArrayElement::Value(v) => walk_expr_for_closure_this(v.value, wanted, ctx),
                    ArrayElement::Variadic(v) => walk_expr_for_closure_this(v.value, wanted, ctx),
                    _ => None,
                };
                if found.is_some() {
                    return found;
                }
            }
            None
        }
        Expression::Match(m) => {
            if let Some(r) = walk_expr_for_closure_this(m.expression, wanted, ctx) {
                return Some(r);
            }
            for arm in m.arms.iter() {
                if let Some(r) = walk_expr_for_closure_this(arm.expression(), wanted, ctx) {
                    return Some(r);
                }
            }
            None
        }
        Expression::Access(access) => match access {
            Access::Property(pa) => walk_expr_for_closure_this(pa.object, wanted, ctx),
            Access::NullSafeProperty(pa) => walk_expr_for_closure_this(pa.object, wanted, ctx),
            Access::StaticProperty(pa) => walk_expr_for_closure_this(pa.class, wanted, ctx),
            Access::ClassConstant(pa) => walk_expr_for_closure_this(pa.class, wanted, ctx),
        },
        Expression::Instantiation(inst) => {
            if let Some(ref args) = inst.argument_list {
                walk_args_for_closure_this(&args.arguments, wanted, ctx, &|_| None)
            } else {
                None
            }
        }
        Expression::AnonymousClass(class) => {
            walk_members_for_closure_this(class.members.iter(), wanted, ctx)
        }
        Expression::UnaryPrefix(u) => walk_expr_for_closure_this(u.operand, wanted, ctx),
        Expression::UnaryPostfix(u) => walk_expr_for_closure_this(u.operand, wanted, ctx),
        Expression::Yield(y) => match y {
            Yield::Value(yv) => yv
                .value
                .as_ref()
                .and_then(|v| walk_expr_for_closure_this(v, wanted, ctx)),
            Yield::Pair(yp) => walk_expr_for_closure_this(yp.key, wanted, ctx)
                .or_else(|| walk_expr_for_closure_this(yp.value, wanted, ctx)),
            Yield::From(yf) => walk_expr_for_closure_this(yf.iterator, wanted, ctx),
        },
        Expression::Throw(t) => walk_expr_for_closure_this(t.exception, wanted, ctx),
        Expression::Clone(c) => walk_expr_for_closure_this(c.object, wanted, ctx),
        Expression::Pipe(p) => walk_expr_for_closure_this(p.input, wanted, ctx)
            .or_else(|| walk_expr_for_closure_this(p.callable, wanted, ctx)),
        // A closure/arrow-function met here is not itself a call
        // argument (assigned to a variable, stored in an array, etc.),
        // so it does not rebind `$this`.  Still descend into its body
        // looking for a nested call whose closure argument contains the
        // cursor; that nested call may sit under a `@param-closure-this`
        // parameter.
        Expression::Closure(_) | Expression::ArrowFunction(_) => {
            walk_closure_body_for_closure_this(expr, wanted, ctx)
        }
        _ => None,
    }
}

/// Walk a call expression, checking each closure/arrow-function argument
/// to see if the cursor is inside it and the target parameter has
/// `closure_this_type`.
fn walk_call_for_closure_this(
    call: &Call<'_>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if wanted == Bound::Scope
        && let Some(scope) = closure_bind_scope(call, ctx)
    {
        return Some(scope);
    }
    let (receiver, argument_list) = match call {
        Call::Function(fc) => (Some(fc.function), &fc.argument_list),
        Call::Method(mc) => {
            if let Some(r) = closure_call_this(mc, wanted, ctx) {
                return Some(r);
            }
            (Some(mc.object), &mc.argument_list)
        }
        Call::NullSafeMethod(mc) => (Some(mc.object), &mc.argument_list),
        Call::StaticMethod(sc) => (Some(sc.class), &sc.argument_list),
    };
    if let Some(r) = receiver.and_then(|receiver| walk_expr_for_closure_this(receiver, wanted, ctx))
    {
        return Some(r);
    }
    walk_args_for_closure_this(&argument_list.arguments, wanted, ctx, &|arg_idx| {
        closure_this_for_argument(call, arg_idx, ctx)
    })
    // Recurse into arguments that are not closures (e.g. nested calls).
    .or_else(|| {
        argument_list
            .arguments
            .iter()
            .map(|arg| arg.value())
            .filter(|arg_expr| !is_closure_like(arg_expr))
            .find_map(|arg_expr| walk_expr_for_closure_this(arg_expr, wanted, ctx))
    })
}

/// What `$this` is bound to inside a closure passed as argument `arg_idx`
/// of `call`, when the parameter receiving it carries
/// `@param-closure-this`.
pub(crate) fn closure_this_for_argument(
    call: &Call<'_>,
    arg_idx: usize,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    fn method_name<'a>(selector: &ClassLikeMemberSelector<'a>) -> Option<&'a str> {
        match selector {
            ClassLikeMemberSelector::Identifier(ident) => Some(bytes_to_str(ident.value)),
            _ => None,
        }
    }
    match call {
        Call::Function(fc) => {
            let Expression::Identifier(ident) = fc.function else {
                return None;
            };
            let fi = ctx
                .function_loader
                .and_then(|fl| fl(bytes_to_str(ident.value()), fc.function.span().start.offset))?;
            closure_this_from_function_params(&fi, arg_idx, &fc.argument_list, ctx)
        }
        Call::Method(MethodCall {
            object,
            method,
            argument_list,
            ..
        })
        | Call::NullSafeMethod(NullSafeMethodCall {
            object,
            method,
            argument_list,
            ..
        }) => {
            let args = CallArgsText::of(argument_list, ctx);
            closure_this_from_receiver(object, method_name(method)?, arg_idx, &args, ctx)
        }
        Call::StaticMethod(sc) => {
            let args = CallArgsText::of(&sc.argument_list, ctx);
            closure_this_from_static_receiver(
                sc.class,
                method_name(&sc.method)?,
                arg_idx,
                &args,
                ctx,
            )
        }
    }
}

/// `(function () { … })->call($obj)` runs the closure with `$this` bound
/// to `$obj`.
fn closure_call_this(
    mc: &MethodCall<'_>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let ClassLikeMemberSelector::Identifier(ident) = &mc.method else {
        return None;
    };
    if !bytes_to_str(ident.value).eq_ignore_ascii_case("call") {
        return None;
    }
    let closure = crate::parser::unwrap_parens(mc.object);
    if !cursor_inside_closure_body(closure, ctx) {
        return None;
    }
    if let Some(nested) = walk_closure_body_for_closure_this(closure, wanted, ctx) {
        return Some(nested);
    }
    if cursor_inside_class_within(closure, ctx) {
        return None;
    }
    let new_this = mc.argument_list.arguments.first()?.value();
    let types = resolve_receiver_types(new_this, ctx);
    (!types.is_empty()).then_some(types)
}

/// The closure literal `Closure::bind(function () { … }, $obj, Foo::class)`
/// and `(function () { … })->bindTo($obj, Foo::class)` are written with, and
/// the scope they give it.
///
/// `None` when the call names no scope, or the scope `'static'`: either
/// keeps the one the closure already has.
fn closure_bind_parts<'a, 'arena>(
    call: &'a Call<'arena>,
    ctx: &ResolutionCtx<'_>,
) -> Option<(&'a Expression<'arena>, &'a Expression<'arena>)> {
    fn argument<'a, 'arena>(
        args: &'a ArgumentList<'arena>,
        position: usize,
        name: &[u8],
    ) -> Option<&'a Expression<'arena>> {
        args.arguments
            .iter()
            .enumerate()
            .find_map(|(index, argument)| match argument {
                Argument::Named(named) => (named.name.value == name).then_some(named.value),
                Argument::Positional(positional) => {
                    (index == position && positional.ellipsis.is_none()).then_some(positional.value)
                }
            })
    }
    let is_named = |selector: &ClassLikeMemberSelector<'_>, name: &str| {
        matches!(selector, ClassLikeMemberSelector::Identifier(ident)
            if bytes_to_str(ident.value).eq_ignore_ascii_case(name))
    };

    let (closure, scope) = match call {
        Call::Method(mc) if is_named(&mc.method, "bindTo") => {
            (mc.object, argument(&mc.argument_list, 1, b"newScope")?)
        }
        Call::StaticMethod(sc)
            if is_named(&sc.method, "bind")
                && ctx
                    .written_names()
                    .static_receiver_class_name(sc.class)
                    .is_some_and(|name| name.eq_ignore_ascii_case("Closure")) =>
        {
            (
                argument(&sc.argument_list, 0, b"closure")?,
                argument(&sc.argument_list, 2, b"newScope")?,
            )
        }
        _ => return None,
    };
    if let Expression::Literal(Literal::String(literal)) = scope
        && literal.value == Some(b"static".as_slice())
    {
        return None;
    }
    Some((closure, scope))
}

/// The scope a [`closure_bind_parts`] call runs its closure literal in, when
/// the cursor is in that literal.
fn closure_bind_scope(call: &Call<'_>, ctx: &ResolutionCtx<'_>) -> Option<Vec<ResolvedType>> {
    let (closure, scope) = closure_bind_parts(call, ctx)?;
    let closure = crate::parser::unwrap_parens(closure);
    if !cursor_inside_closure_body(closure, ctx) {
        return None;
    }
    if let Some(nested) = walk_closure_body_for_closure_this(closure, Bound::Scope, ctx) {
        return Some(nested);
    }
    if cursor_inside_class_within(closure, ctx) {
        return None;
    }
    bind_scope_types(scope, ctx)
}

/// The scope `call` runs `literal`, a closure written in it, in when it is
/// a [`closure_bind_parts`] call binding that literal.
pub(in crate::type_engine) fn closure_bind_scope_of(
    call: &Call<'_>,
    literal: &Expression<'_>,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let (closure, scope) = closure_bind_parts(call, ctx)?;
    (crate::parser::unwrap_parens(closure).span() == crate::parser::unwrap_parens(literal).span())
        .then(|| bind_scope_types(scope, ctx))
        .flatten()
}

/// The classes the scope argument `scope` of a `Closure::bind()` names.
fn bind_scope_types(scope: &Expression<'_>, ctx: &ResolutionCtx<'_>) -> Option<Vec<ResolvedType>> {
    let classes: Vec<ResolvedType> = resolve_static_receiver_classes(scope, ctx)
        .iter()
        .map(|class| {
            ResolvedType::from_arc(crate::virtual_members::resolve_class_fully_maybe_cached(
                class,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            ))
        })
        .collect();
    (!classes.is_empty()).then_some(classes)
}

/// Whether the cursor is inside the body of `expr`, a closure or arrow
/// function literal.
fn cursor_inside_closure_body(expr: &Expression<'_>, ctx: &ResolutionCtx<'_>) -> bool {
    closure_body_holds(expr, ctx.cursor_offset)
}

/// Whether the cursor is inside a class declared in the body of `closure`.
/// Its methods have their own `$this` and scope, whatever the closure is
/// bound to.
fn cursor_inside_class_within(closure: &Expression<'_>, ctx: &ResolutionCtx<'_>) -> bool {
    ctx.current_class.is_some_and(|class| {
        class.start_offset > closure.span().start.offset
            && (class.start_offset..=class.end_offset).contains(&ctx.cursor_offset)
    })
}

/// Whether `offset` is inside the body of `expr`, a closure or arrow
/// function literal.
fn closure_body_holds(expr: &Expression<'_>, offset: u32) -> bool {
    match expr {
        Expression::Closure(closure) => {
            let body_start = closure.body.left_brace.start.offset;
            let body_end = closure.body.right_brace.end.offset;
            offset >= body_start && offset <= body_end
        }
        Expression::ArrowFunction(arrow) => {
            let arrow_body_span = arrow.expression.span();
            offset >= arrow.arrow.start.offset && offset <= arrow_body_span.end.offset
        }
        _ => false,
    }
}

fn is_closure_like(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::Closure(_) | Expression::ArrowFunction(_))
}

/// Walk call arguments.  For each closure/arrow-function argument whose
/// body contains the cursor, call `lookup_fn(arg_idx)` to check whether
/// the target parameter has `closure_this_type`.
///
/// A call nested inside that body is checked first: the innermost
/// `@param-closure-this` is the one that binds `$this` at the cursor.
fn walk_args_for_closure_this<F>(
    arguments: &TokenSeparatedSequence<'_, Argument<'_>>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
    lookup_fn: &F,
) -> Option<Vec<ResolvedType>>
where
    F: Fn(usize) -> Option<Vec<ResolvedType>>,
{
    for (arg_idx, arg) in arguments.iter().enumerate() {
        let arg_expr = arg.value();
        let arg_span = arg_expr.span();
        if ctx.cursor_offset < arg_span.start.offset || ctx.cursor_offset > arg_span.end.offset {
            continue;
        }

        if cursor_inside_closure_body(arg_expr, ctx) {
            if let Some(nested) = walk_closure_body_for_closure_this(arg_expr, wanted, ctx) {
                return Some(nested);
            }
            if cursor_inside_class_within(arg_expr, ctx) {
                return None;
            }
            return lookup_fn(arg_idx);
        }
    }
    None
}

/// Walk the body of a closure/arrow-function argument, looking for a
/// nested call whose own closure argument contains the cursor.
///
/// Only closures passed *as call arguments* rebind `$this`; a closure
/// merely defined inside the body inherits `$this` from its enclosing
/// scope, which is why the walk descends through calls rather than
/// through every closure it meets.
fn walk_closure_body_for_closure_this(
    arg_expr: &Expression<'_>,
    wanted: Bound,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    match arg_expr {
        Expression::Closure(closure) => {
            for stmt in closure.body.statements.iter() {
                if let Some(r) = walk_stmt_for_closure_this(stmt, wanted, ctx) {
                    return Some(r);
                }
            }
            None
        }
        Expression::ArrowFunction(arrow) => {
            walk_expr_for_closure_this(arrow.expression, wanted, ctx)
        }
        _ => None,
    }
}

/// Look up `closure_this_type` on the parameter of a standalone function
/// that argument `arg_idx` of `args` fills.
fn closure_this_from_function_params(
    fi: &FunctionInfo,
    arg_idx: usize,
    args: &ArgumentList<'_>,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let param = param_filled_by(&fi.parameters, args, arg_idx)?;
    let php_type = param.closure_this_type.as_ref()?;
    resolve_closure_this_type(php_type, None, ReceiverBinding::Fixed, ctx)
}

/// The parameter argument `arg_idx` of `args` fills: the one a named
/// argument names, and a trailing variadic one for the positional
/// arguments past the last.
fn param_filled_by<'p>(
    params: &'p [ParameterInfo],
    args: &ArgumentList<'_>,
    arg_idx: usize,
) -> Option<&'p ParameterInfo> {
    let declared = crate::call_args::resolve_declared_arg_indices(params, args.arguments.nodes)
        .get(arg_idx)
        .copied()
        .flatten()?;
    params.get(declared)
}

// ─── Shared receiver resolution ─────────────────────────────────────────
//
// These helpers resolve "the receiver/owner class of a call's method"
// from the AST, independent of what the caller extracts from the target
// method once found.  The `@param-closure-this` resolution above and the
// forward walker's passes over a call's arguments (callable-parameter
// inference, relation callbacks, by-reference parameters and captures)
// all need this same receiver resolution; they differ only in what they
// pull out of the matched method.

/// Resolve the receiver of an instance/nullsafe method call, `object`.
///
/// Resolves at the object's start so that variable resolution looks up the
/// scope snapshot *before* the call (where the receiver variable is
/// actually in scope), not at a position inside a later closure argument
/// where the variable doesn't exist yet.
pub(in crate::type_engine) fn resolve_receiver_types(
    object: &Expression<'_>,
    ctx: &ResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let at = object.span().start.offset;
    let placeholder;
    let current_class = match ctx.current_class {
        Some(class) => class,
        None => {
            placeholder = crate::class_lookup::class_context_placeholder(ctx.file.content, at);
            &placeholder
        }
    };
    let var_ctx = crate::type_engine::resolver::VarResolutionCtx {
        loaders: crate::type_engine::resolver::Loaders::with_function(ctx.function_loader),
        resolved_class_cache: ctx.resolved_class_cache,
        scope_var_resolver: ctx.scope_var_resolver,
        without_this: ctx.without_this,
        ..crate::type_engine::resolver::VarResolutionCtx::new("", ctx.file, current_class, at)
    };
    super::rhs_resolution::resolve_rhs_expression(object, &var_ctx)
}

/// Look up a class by its FQN: local classes first, then the cross-file
/// loader.
pub(in crate::type_engine) fn find_owner_by_name(
    fqn: &str,
    all_classes: &[Arc<ClassInfo>],
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<Arc<ClassInfo>> {
    all_classes
        .iter()
        .find(|c| c.fqn().eq_ignore_ascii_case(fqn))
        .map(Arc::clone)
        .or_else(|| class_loader(Fqn::new(fqn)))
}

/// Every class the class expression of a static call or `new` names.
///
/// A name, `self`, `static` or `parent` names one class.  Any other
/// expression (`$class::make()`, `new $class`, `$this->model::query()`) is
/// evaluated, and names the classes its value names as a class name (a
/// `class-string<T>`, or a string spelling a class), or else the class of
/// the object it holds, which PHP dispatches a static call on just the
/// same.
pub(crate) fn resolve_static_receiver_classes(
    class_expr: &Expression<'_>,
    ctx: &ResolutionCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    if let Some(name) = ctx.written_names().static_receiver_class_name(class_expr) {
        return find_owner_by_name(&name, ctx.file.all_classes, ctx.file.class_loader)
            .into_iter()
            .collect();
    }
    let held = resolve_receiver_types(class_expr, ctx);
    let owning_class = ctx.current_class.map(ClassInfo::fqn).unwrap_or_default();
    let mut named: Vec<Arc<ClassInfo>> = Vec::new();
    for rt in &held {
        ClassInfo::extend_unique_arc(
            &mut named,
            super::class_string_resolution::classes_named_by_type(
                &rt.type_string,
                &owning_class,
                ctx.file.all_classes,
                ctx.file.class_loader,
            ),
        );
    }
    if named.is_empty() {
        ResolvedType::into_arced_classes(held)
    } else {
        named
    }
}

/// Look up `closure_this_type` on the instance method parameter that
/// argument `arg_idx` fills, resolving the receiver `object`.
///
/// A receiver that may be one of several classes binds `$this` to what
/// each of their methods declares.
fn closure_this_from_receiver(
    object: &Expression<'_>,
    method_name: &str,
    arg_idx: usize,
    args: &CallArgsText<'_, '_>,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let mut bound: Option<Vec<ResolvedType>> = None;
    for receiver in resolve_receiver_types(object, ctx) {
        let Some(cls) = receiver.class_info.as_ref() else {
            continue;
        };
        let binding = ReceiverBinding::of(&receiver.type_string, cls);
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            cls,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        let declaring = private_method_owner(cls, method_name, false, ctx);
        let declaring = declaring.as_ref().unwrap_or(&resolved);
        if let Some(method) = declaring.get_method(method_name)
            && let Some(result) = closure_this_from_method_params(
                method, arg_idx, declaring, &resolved, binding, args, ctx,
            )
        {
            ResolvedType::extend_unique(bound.get_or_insert_default(), result);
        }
    }
    bound
}

/// The calling class, when a call to `method_name` on `class` reaches a
/// private method of it (see [`private_member_owner_at`]).
fn private_method_owner(
    class: &ClassInfo,
    method_name: &str,
    through_class: bool,
    ctx: &ResolutionCtx<'_>,
) -> Option<Arc<ClassInfo>> {
    let member = AccessedMember::method(method_name, through_class);
    private_member_owner_at(class, member, ctx)?.class_info
}

/// How a call's receiver binds the `static` and `$this` a callee's
/// `@param-closure-this` names, the way it binds a `@return static` on the
/// same call: late static binding only carries across a call on `$this`, or
/// on a value that is still bound late itself.
#[derive(Clone, Copy)]
enum ReceiverBinding {
    /// The receiver fixes its class (`$foo->`, `Foo::`, a function), so
    /// both keywords are exactly that class.
    Fixed,
    /// The call is made on `static(C)`: both keywords are whichever class
    /// at or below `C` it runs on.
    Static,
    /// The call is made on `$this(C)`: `static` is whichever class at or
    /// below `C` it runs on, and `$this` the very instance.
    This,
}

impl ReceiverBinding {
    /// The binding a receiver of type `receiver` gives a call to a method of
    /// `class`, one of the classes it resolved to.
    fn of(receiver: &PhpType, class: &ClassInfo) -> Self {
        // Nothing extends a final class or an enum, so late static binding
        // has nothing left to pick there.
        if class.is_final_for_types() || class.kind == crate::types::ClassLikeKind::Enum {
            return Self::Fixed;
        }
        match receiver
            .late_bound_form_of(&class.fqn())
            .map(|ty| ty.kind())
        {
            Some(TypeKind::ThisType(..)) => Self::This,
            Some(TypeKind::StaticType(..)) => Self::Static,
            _ => Self::Fixed,
        }
    }

    /// `class`, which the keyword `declared` resolved to, as this binding
    /// leaves it: late-bound over the class for `static` and `$this` on a
    /// forwarding call, the class itself otherwise.
    fn bind(self, declared: &PhpType, class: Arc<ClassInfo>) -> ResolvedType {
        let is_this = match declared.kind() {
            TypeKind::Named(name) if name.eq_ignore_ascii_case("static") => false,
            TypeKind::Named(name) if name.as_str() == "$this" => true,
            _ => return ResolvedType::from_arc(class),
        };
        let ty = match self {
            Self::Fixed => return ResolvedType::from_arc(class),
            Self::This if is_this => PhpType::this_type(class.fqn()),
            Self::This | Self::Static => PhpType::static_type(class.fqn()),
        };
        ResolvedType::from_both_arc(ty, class)
    }
}

/// Look up `closure_this_type` on the static method parameter that
/// argument `arg_idx` fills.
///
/// Like [`closure_this_from_receiver`], a class expression naming
/// several classes binds `$this` to what each of their methods declares.
fn closure_this_from_static_receiver(
    class_expr: &Expression<'_>,
    method_name: &str,
    arg_idx: usize,
    args: &CallArgsText<'_, '_>,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let mut bound: Option<Vec<ResolvedType>> = None;
    for owner in &resolve_static_receiver_classes(class_expr, ctx) {
        if let Some(result) = closure_this_from_static_owner(owner, method_name, arg_idx, args, ctx)
        {
            ResolvedType::extend_unique(bound.get_or_insert_default(), result);
        }
    }
    bound
}

/// [`closure_this_from_static_receiver`] for one class the receiver names.
fn closure_this_from_static_owner(
    owner: &Arc<ClassInfo>,
    method_name: &str,
    arg_idx: usize,
    args: &CallArgsText<'_, '_>,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if method_name.eq_ignore_ascii_case("macro")
        && arg_idx == 1
        && let Some(resolve_macro_this) = ctx.laravel_macro_this_resolver
        && let Some(bound) = resolve_macro_this(&owner.fqn())
    {
        return Some(vec![ResolvedType::from_arc(
            crate::virtual_members::resolve_class_fully_maybe_cached(
                &bound,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            ),
        )]);
    }
    let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
        owner,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let declaring = private_method_owner(owner, method_name, true, ctx);
    let declaring = declaring.as_ref().unwrap_or(&resolved);
    let method = declaring.get_method(method_name)?;
    closure_this_from_method_params(
        method,
        arg_idx,
        declaring,
        &resolved,
        ReceiverBinding::Fixed,
        args,
        ctx,
    )
}

/// The source text of a call's arguments, which decides a
/// `@param-closure-this` type that depends on them.
struct CallArgsText<'a, 'b> {
    list: &'a ArgumentList<'b>,
    content: &'a str,
}

impl<'a, 'b> CallArgsText<'a, 'b> {
    fn of(list: &'a ArgumentList<'b>, ctx: &ResolutionCtx<'a>) -> Self {
        Self {
            list,
            content: ctx.file.content,
        }
    }

    /// Everything between the parentheses.
    fn whole(&self) -> &'a str {
        let span = self.list.span();
        self.content
            .get(span.start.offset as usize + 1..(span.end.offset as usize).saturating_sub(1))
            .unwrap_or_default()
    }

    /// Each argument on its own.
    fn each(&self) -> Vec<&'a str> {
        self.list
            .arguments
            .iter()
            .filter_map(|arg| {
                let span = arg.value().span();
                self.content
                    .get(span.start.offset as usize..span.end.offset as usize)
            })
            .collect()
    }
}

/// Extract `closure_this_type` from the method parameter that argument
/// `arg_idx` fills and resolve it to the classes it names.  `declaring` is
/// the class the method was found on and `receiver` the one it is called
/// on; they differ for a private method called on a subclass.
///
/// A type naming the method's templates (`@param-closure-this T`) reads
/// them as the call binds them, and a conditional one is decided by the
/// call's arguments.
fn closure_this_from_method_params(
    method: &MethodInfo,
    arg_idx: usize,
    declaring: &Arc<ClassInfo>,
    receiver: &Arc<ClassInfo>,
    binding: ReceiverBinding,
    args: &CallArgsText<'_, '_>,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let param = param_filled_by(&method.parameters, args.list, arg_idx)?;
    let declared = param.closure_this_type.as_ref()?;
    let mut php_type = Cow::Borrowed(declared);
    let mut subs = HashMap::new();
    if !method.template_params().is_empty() {
        subs = crate::Backend::build_method_template_subs(
            declaring,
            method.name.as_str().into(),
            &args.each(),
            ctx,
        );
        if !subs.is_empty() {
            php_type = Cow::Owned(php_type.substitute(&subs));
        }
    }
    if php_type.contains_conditional() {
        let arg_ty_resolver = |t: &str| crate::Backend::resolve_arg_text_to_type(t, ctx);
        let default_ty_resolver = |t: &str, namespace: Option<&str>| {
            crate::Backend::resolve_arg_text_to_type(t, &ctx.written_in(namespace))
        };
        let tpl = crate::type_engine::type_ops::conditional::TemplateContext {
            defaults: Some(&subs),
            params: method.template_params(),
            bindings: method.template_bindings(),
            arg_type_resolver: Some(&arg_ty_resolver),
            default_type_resolver: Some(&default_ty_resolver),
            this_type: None,
            subs: None,
        };
        php_type = Cow::Owned(
            crate::type_engine::type_ops::conditional::evaluate_nested_conditionals_text(
                &php_type,
                &method.parameters,
                args.whole(),
                None,
                crate::type_engine::type_ops::conditional::ConditionalClassContext {
                    calling: ctx.current_class.map(|c| c.fqn().as_str()),
                    declaring: Some(declaring.fqn().as_str()),
                    written_class: Some(&|name: &str| ctx.written_names().resolve_class(name)),
                    namespace: method.default_namespace(),
                },
                ctx.file.class_loader,
                &tpl,
            ),
        );
    }
    resolve_closure_this_type(&php_type, Some(receiver), binding, ctx)
}

/// Resolve a `@param-closure-this` type to the classes it names: one,
/// every member of an intersection (`TestCase&CreatesProducts`), or each
/// alternative of a union (`WebContext|ApiContext`).
///
/// Handles `$this`, `static`, and `self` by mapping them to the class the
/// method was called on (owner), and resolves fully-qualified class names
/// through the class loader.  `static` and `$this` stay bound late when
/// `binding` says the call forwards late static binding.  A union
/// alternative that names no loadable class is skipped; the others still
/// bind.
fn resolve_closure_this_type(
    php_type: &PhpType,
    owner: Option<&Arc<ClassInfo>>,
    binding: ReceiverBinding,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let resolved: Vec<ResolvedType> = match php_type.kind() {
        TypeKind::Union(members) => {
            let mut resolved = Vec::new();
            for member in members {
                if let Some(alternative) = resolve_closure_this_type(member, owner, binding, ctx) {
                    ResolvedType::extend_unique(&mut resolved, alternative);
                }
            }
            resolved
        }
        TypeKind::Intersection(members) => {
            let mut resolved: Vec<ResolvedType> = members
                .iter()
                .filter_map(|member| resolve_closure_this_class(member, owner, ctx))
                .map(ResolvedType::from_arc)
                .collect();
            ResolvedType::tag_as_intersection(&mut resolved);
            resolved
        }
        _ => vec![binding.bind(php_type, resolve_closure_this_class(php_type, owner, ctx)?)],
    };
    (!resolved.is_empty()).then_some(resolved)
}

fn resolve_closure_this_class(
    php_type: &PhpType,
    owner: Option<&Arc<ClassInfo>>,
    ctx: &ResolutionCtx<'_>,
) -> Option<Arc<ClassInfo>> {
    if php_type.is_self_like() {
        return owner
            .cloned()
            .or_else(|| ctx.current_class.cloned().map(Arc::new));
    }

    // Extract the base class name without stringifying.
    let type_str = php_type.base_name()?;

    // Try local classes first, then the cross-file loader.
    if let Some(cls) = ctx
        .file
        .all_classes
        .iter()
        .find(|c| c.fqn().eq_ignore_ascii_case(type_str))
    {
        return Some(Arc::clone(cls));
    }

    let resolved = (ctx.file.class_loader)(Fqn::new(type_str))?;
    Some(crate::virtual_members::resolve_class_fully_maybe_cached(
        &resolved,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    ))
}

/// Check whether the inferred callable-signature type is a more specific
/// version of the explicit type hint.
///
/// Returns `true` when generic or element information refines the hint:
///
/// * The explicit hint is a bare class name (e.g. `Collection`) and the
///   inferred type is the same class with generic arguments (e.g.
///   `Collection<int, Customer>`).  Names are compared as FQNs, so an
///   unrelated class that only shares the short name does not match.
/// * The explicit hint is a bare `array`/`iterable` keyword, which says
///   nothing about the elements, and the inferred type is an array-like
///   type that does describe them (e.g. `array{Foo, string}`,
///   `list<User>`, `User[]`).  A closure passed to `array_map()` over
///   `list<array{Foo, string}>` may declare its parameter as plain
///   `array`; the call site still knows the shape.
/// * The inferred generic class is a subclass of the explicit bare class,
///   such as a custom Eloquent builder passed to a `Builder` parameter.
pub(in crate::type_engine) fn inferred_type_is_more_specific(
    explicit_hint: &PhpType,
    inferred: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    if let TypeKind::Union(parts) = inferred.kind() {
        return parts
            .iter()
            .all(|part| inferred_type_is_more_specific(explicit_hint, part, class_loader));
    }
    if let TypeKind::Union(parts) = explicit_hint.kind() {
        return parts
            .iter()
            .any(|part| inferred_type_is_more_specific(part, inferred, class_loader));
    }
    // The explicit hint must be a bare name (no generic args).
    let explicit_base = match explicit_hint.kind() {
        TypeKind::Named(name) => name.as_str(),
        _ => return false,
    };

    if explicit_base.eq_ignore_ascii_case("array") || explicit_base.eq_ignore_ascii_case("iterable")
    {
        let allow_iterable = explicit_base.eq_ignore_ascii_case("iterable");
        return describes_elements(inferred, allow_iterable);
    }

    // The inferred type must be a generic type (carries generic args).
    let inferred_base = match inferred.kind() {
        TypeKind::Generic(g) => g.name.as_str(),
        _ => return false,
    };

    let explicit_base = explicit_base.trim_start_matches('\\');
    explicit_base.eq_ignore_ascii_case(inferred_base.trim_start_matches('\\'))
        || class_loader(Fqn::new(explicit_base)).is_some_and(|explicit| {
            crate::class_lookup::is_subtype_of_typed(
                inferred,
                &PhpType::named(explicit.fqn()),
                class_loader,
            )
        })
}

/// Whether an array type carries element information worth keeping over a
/// bare `array`/`iterable` hint.  `array<mixed>` and a bare `array` do
/// not; `array{Foo}`, `list<User>` and `User[]` do.
///
/// The replacement must not give up what the declared hint guarantees, so
/// `iterable<T>` only qualifies when the hint was `iterable` itself
/// (`allow_iterable`), and a nullable type never does.
fn describes_elements(ty: &PhpType, allow_iterable: bool) -> bool {
    match ty.kind() {
        TypeKind::ArrayShape(entries, _) => !entries.is_empty(),
        TypeKind::Array(inner) => inner.is_informative(),
        TypeKind::Generic(g) => {
            crate::php_type::is_array_like_name(&g.name)
                && (allow_iterable || !g.name.eq_ignore_ascii_case("iterable"))
                && g.args.iter().any(|arg| arg.is_informative())
        }
        _ => false,
    }
}

// ── Callable parameter inference helpers ────────────────────────────

/// Build a `PhpType` representing the receiver class for `$this`/`static`
/// replacement in callable parameter inference.
///
/// For most classes this returns `PhpType::named(fqn)`.  For classes
/// whose template parameters have been concretely substituted (detected
/// by scanning method return types for generic signatures), the full
/// generic type is reconstructed.  For example, an Eloquent
/// `Builder<Product>` receiver produces
/// `TypeKind::Generic("Illuminate\\Database\\Eloquent\\Builder", [Named("App\\Product")])`
/// instead of a bare `PhpType::named("Illuminate\\Database\\Eloquent\\Builder")`.
///
/// This preserves generic args through callable param inference so that
/// `callable($this)` on `Builder<Product>` infers `Builder<Product>`,
/// not bare `Builder`.
pub(in crate::type_engine) fn build_receiver_self_type(
    receiver: &ClassInfo,
    _class_loader: &ResolvedClassLoader<'_>,
) -> PhpType {
    let fqn = receiver.fqn();

    // Only attempt reconstruction when the class declares template
    // params — otherwise there are no generic args to recover.
    if receiver.template_params.is_empty() {
        return PhpType::named(atom(fqn.as_ref()));
    }

    // For Eloquent Builder, extract the model name from method return
    // types where generic substitution has already been applied.
    if (receiver.name == "Builder" || fqn == ELOQUENT_BUILDER_FQN)
        && let Some(model_type) = extract_model_from_builder(receiver)
    {
        return PhpType::generic(ELOQUENT_BUILDER_FQN, vec![model_type]);
    }

    // General case: try to recover concrete generic args from method
    // return types that reference the class itself with generic params.
    // For example, if a `Collection<int, User>` has a method returning
    // `Collection<int, User>`, we can extract `[int, User]` as the
    // concrete args.
    if let Some(args) = extract_generic_args_from_methods(receiver, &fqn) {
        return PhpType::generic_atom(fqn, args);
    }

    // Fallback: if we have a parent class with @extends generics and
    // only one template param, try to extract from the parent chain.
    // This covers cases like Relation<TRelatedModel> subclasses.
    if !receiver.extends_generics.is_empty() && receiver.template_params.len() == 1 {
        for (_, args) in &receiver.extends_generics {
            if let Some(first_arg) = args.first() {
                // Skip raw template param names that weren't substituted.
                let is_unsubstituted = if let TypeKind::Named(name) = first_arg.kind() {
                    receiver.template_params.iter().any(|p| p.as_str() == name)
                } else {
                    false
                };
                if !is_unsubstituted {
                    return PhpType::generic_atom(fqn, vec![first_arg.clone()]);
                }
            }
        }
    }

    PhpType::named(atom(fqn.as_ref()))
}

/// Try to extract concrete generic args from a class's own methods.
///
/// Scans method return types for `ClassName<Arg1, Arg2, ...>` patterns
/// where the base name matches the class, and the args are concrete
/// (not raw template param names).
fn extract_generic_args_from_methods(class: &ClassInfo, class_fqn: &str) -> Option<Vec<PhpType>> {
    let class_short = crate::util::short_name(class_fqn);
    for method in &class.methods {
        if let Some(TypeKind::Generic(g)) = method.return_type.as_deref() {
            let (base, args) = (&g.name, &g.args);
            let base_short = crate::util::short_name(base);
            if (base == class_fqn || base_short.eq_ignore_ascii_case(class_short))
                && !args.is_empty()
                && args.iter().all(|a| {
                    if let TypeKind::Named(n) = a.kind() {
                        !class.template_params.iter().any(|p| p.as_str() == n)
                    } else {
                        true
                    }
                })
            {
                return Some(args.clone());
            }
        }
    }
    None
}

/// Recover the model from a resolved builder's fluent return types,
/// including scopes returning the custom builder itself.
pub(crate) fn extract_model_from_builder(builder: &ClassInfo) -> Option<PhpType> {
    let builder_fqn = builder.fqn();
    for method in &builder.methods {
        if let Some(ref ret) = method.return_type
            && let TypeKind::Generic(g) = ret.kind()
            && !g.args.is_empty()
            && (g.name == ELOQUENT_BUILDER_FQN || g.name == "Builder" || g.name == builder_fqn)
        {
            // Skip unsubstituted template params: Eloquent's own `TModel`
            // and whatever a custom builder names its model parameter.
            let unbound = match g.args[0].kind() {
                TypeKind::Named(name) => {
                    name == "TModel" || builder.template_params.iter().any(|p| p == name)
                }
                _ => false,
            };
            if !g.args[0].is_empty() && !unbound {
                return Some(g.args[0].clone());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{make_class, make_method};

    #[test]
    fn recover_model_from_custom_builder_uses_its_exact_class() {
        let mut builder = make_class("App\\Builders\\Query");
        builder.template_params.push(atom("TModelClass"));
        for (name, ret) in [
            ("other", "Other\\Builders\\Query<App\\Models\\Other>"),
            ("unbound", "App\\Builders\\Query<TModel>"),
            ("templated", "App\\Builders\\Query<TModelClass>"),
            ("scoped", "App\\Builders\\Query<App\\Models\\Post>"),
        ] {
            builder.methods.push(Arc::new(make_method(name, Some(ret))));
        }
        assert_eq!(
            extract_model_from_builder(&builder),
            Some(PhpType::named(atom("App\\Models\\Post"))),
        );
    }
}
