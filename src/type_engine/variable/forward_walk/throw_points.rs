//! The exceptions a `try` body can throw, which tells a `catch` clause no
//! exception can reach from one that may run.
//!
//! A call whose callee declares `@throws` can throw only what it declares; a
//! call to anything else, or to something that cannot be resolved, can throw
//! any exception.  Only a body that throws something, and declares all of
//! it, can rule a catch out, and only one whose class is unrelated to every
//! declared exception.

use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

use super::{ForwardWalkCtx, ScopeState, WalkFlow};
use crate::atom::bytes_to_str;
use crate::class_lookup::Fqn;
use crate::parser::extract_hint_type;
use crate::php_type::PhpType;
use crate::types::{ClassInfo, ClassLikeKind};

// ─── Throw edges ────────────────────────────────────────────────────────────
//
// A handler for an exception thrown in a `try` body starts from the state
// before the statement that threw, which can sit anywhere inside the body:
// `if (c()) { $x = 1; throw new E(); }` reaches the `catch` with `$x` set.
// So while a `try` body is walked, every statement that can throw joins
// the state before it into the walk's innermost throw frame (see
// [`WalkFlow::throw_edges`]), and the `try` reads that join back.

/// What one entry of a walk's throw-edge stack is doing.
pub(crate) enum ThrowFrame {
    /// Accumulates the state before every statement that can throw.
    ///
    /// Each entry is the join of a run of neighbouring states and how many
    /// it joins. Runs of equal length are joined as they come up, so a body
    /// that builds an array one write at a time joins its growing type a
    /// logarithmic number of times rather than once per write, in the order
    /// [`ScopeState::join_all`] would.
    Open {
        states: Vec<(ScopeState, u32)>,
        /// Where the statement the frame's owner already recorded starts.
        recorded: u32,
    },
    /// The body walked inside is another function's, whose throws do not
    /// land in the `try` around the walk.
    Barrier,
}

/// Closes the frame [`push_throw_frame`] opened.
pub(crate) struct ThrowFrameGuard<'f> {
    flow: &'f WalkFlow,
    open: bool,
}

impl ThrowFrameGuard<'_> {
    /// Close the frame and return the join of the states it recorded, or
    /// `None` when nothing the body ran can throw.
    pub(crate) fn finish(mut self) -> Option<ScopeState> {
        self.open = false;
        match self.flow.throw_edges.borrow_mut().pop() {
            Some(ThrowFrame::Open { mut states, .. }) => {
                let (mut joined, _) = states.pop()?;
                while let Some((mut earlier, _)) = states.pop() {
                    join_throw_state(&mut earlier, &joined);
                    joined = earlier;
                }
                Some(joined)
            }
            _ => None,
        }
    }
}

impl Drop for ThrowFrameGuard<'_> {
    fn drop(&mut self) {
        if self.open {
            self.flow.throw_edges.borrow_mut().pop();
        }
    }
}

/// Open a frame for the statements of a `try` body (or a `catch` clause a
/// `finally` block follows) about to be walked.
pub(crate) fn push_throw_frame(flow: &WalkFlow) -> ThrowFrameGuard<'_> {
    flow.throw_edges.borrow_mut().push(ThrowFrame::Open {
        states: Vec::new(),
        recorded: u32::MAX,
    });
    ThrowFrameGuard { flow, open: true }
}

/// Push a barrier when a frame is collecting, and say whether one was
/// pushed, for the guard that pops it.
pub(crate) fn push_throw_barrier(flow: &WalkFlow) -> bool {
    let mut frames = flow.throw_edges.borrow_mut();
    let pushed = !frames.is_empty();
    if pushed {
        frames.push(ThrowFrame::Barrier);
    }
    pushed
}

/// Whether the innermost throw frame is collecting, rather than shielded
/// by a barrier or absent.
pub(crate) fn throw_edges_collecting(flow: &WalkFlow) -> bool {
    matches!(
        flow.throw_edges.borrow().last(),
        Some(ThrowFrame::Open { .. })
    )
}

/// Join `scope` into the innermost throw frame, as the state an exception
/// leaves with.
pub(crate) fn record_throw_edge(flow: &WalkFlow, scope: &ScopeState) {
    if scope.unreachable {
        return;
    }
    if let Some(ThrowFrame::Open { states, .. }) = flow.throw_edges.borrow_mut().last_mut() {
        let mut joined = scope.clone();
        let mut length = 1;
        while let Some((mut earlier, _)) = states.pop_if(|(_, earlier)| *earlier == length) {
            join_throw_state(&mut earlier, &joined);
            joined = earlier;
            length *= 2;
        }
        states.push((joined, length));
    }
}

/// Join the state before one throw point into the states before others.
///
/// The states come from different depths of the body, so a member path or
/// offset (`$param->foo`) one of them carries can be one a condition around
/// that throw point narrowed, which the others never looked at.  Unlike a
/// variable only one branch assigned, such a key is not a value the other
/// paths lack: they hold whatever its declaration says, so the join drops
/// it and reads it from there too.
fn join_throw_state(entry: &mut ScopeState, scope: &ScopeState) {
    let one_sided: Vec<crate::atom::Atom> = entry
        .locals
        .compound_keys()
        .filter(|key| !scope.locals.contains_key(key))
        .chain(
            scope
                .locals
                .compound_keys()
                .filter(|key| !entry.locals.contains_key(key)),
        )
        .copied()
        .collect();
    entry.merge_branch(scope);
    for key in one_sided {
        entry.remove(key.as_str());
    }
}

/// Mark `stmt` as recorded by the frame's owner, so the walk of it does not
/// collect it a second time.
pub(crate) fn mark_throw_edge_recorded(flow: &WalkFlow, stmt: &Statement<'_>) {
    if let Some(ThrowFrame::Open { recorded, .. }) = flow.throw_edges.borrow_mut().last_mut() {
        *recorded = stmt.span().start.offset;
    }
}

/// Record the state before `stmt` when the code it runs on the spot can
/// throw and a `try` body around it is collecting.
///
/// The statements nested in a compound statement are walked, and so
/// recorded, one by one; only its own expressions (an `if` condition, a
/// `foreach` subject) are read here.  Those all run before the nested
/// statements, except a `do`-`while` condition and a `for` loop's
/// conditions and increments, which are read with the state before the
/// loop.
pub(crate) fn record_throw_point(
    stmt: &Statement<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    {
        let frames = ctx.flow.throw_edges.borrow();
        match frames.last() {
            Some(ThrowFrame::Open { recorded, .. }) if *recorded != stmt.span().start.offset => {}
            _ => return,
        }
    }
    if scope.unreachable {
        return;
    }
    let mut points = ThrowPoints::default();
    let header = |expr: &Expression<'_>, points: &mut ThrowPoints| {
        points.collect_expression(expr, scope, ctx);
    };
    match stmt {
        Statement::If(if_stmt) => {
            header(if_stmt.condition, &mut points);
            match &if_stmt.body {
                IfBody::Statement(body) => {
                    for clause in body.else_if_clauses.iter() {
                        header(clause.condition, &mut points);
                    }
                }
                IfBody::ColonDelimited(body) => {
                    for clause in body.else_if_clauses.iter() {
                        header(clause.condition, &mut points);
                    }
                }
            }
        }
        Statement::While(while_stmt) => header(while_stmt.condition, &mut points),
        Statement::DoWhile(do_while) => header(do_while.condition, &mut points),
        Statement::For(for_stmt) => {
            for expr in for_stmt
                .initializations
                .iter()
                .chain(for_stmt.conditions.iter())
                .chain(for_stmt.increments.iter())
            {
                header(expr, &mut points);
            }
        }
        Statement::Foreach(foreach) => header(foreach.expression, &mut points),
        Statement::Switch(switch) => header(switch.expression, &mut points),
        // Nested statements, or a declaration that runs nothing here; a
        // nested `try` hands on what leaves it when it is done.
        Statement::Block(_)
        | Statement::Try(_)
        | Statement::Declare(_)
        | Statement::Namespace(_)
        | Statement::Function(_)
        | Statement::Class(_)
        | Statement::Interface(_)
        | Statement::Trait(_)
        | Statement::Enum(_) => return,
        _ => points.collect(stmt, Some(scope), ctx),
    }
    if points.may_throw() {
        record_throw_edge(ctx.flow, scope);
    }
}

/// What the statements of a `try` body can throw.
#[derive(Default)]
pub(crate) struct ThrowPoints {
    /// Exception classes a `throw` or a callee's `@throws` names.
    explicit: Vec<String>,
    /// Some statement may throw an exception nothing declares.
    implicit: bool,
}

impl ThrowPoints {
    /// Add what `stmt` can throw.
    ///
    /// `scope` is the state before the statement, used to find the class a
    /// variable receiver or a `throw $e` holds.  A statement that nests
    /// others can reassign the variable before the call runs, so the caller
    /// passes `None` for those and such a call counts as undeclared.
    pub(crate) fn collect(
        &mut self,
        stmt: &Statement<'_>,
        scope: Option<&ScopeState>,
        ctx: &ForwardWalkCtx<'_>,
    ) {
        if self.implicit {
            return;
        }
        let mut collect = Collect {
            ctx,
            scope,
            outer_scopes: Vec::new(),
            points: self,
        };
        walk_throw_sites(stmt, &mut collect);
    }

    /// Add what `expr` can throw, read with `scope`.
    fn collect_expression(
        &mut self,
        expr: &Expression<'_>,
        scope: &ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) {
        if self.implicit {
            return;
        }
        let mut collect = Collect {
            ctx,
            scope: Some(scope),
            outer_scopes: Vec::new(),
            points: self,
        };
        ThrowSiteWalker.walk_expression(expr, &mut collect);
    }

    /// Whether an exception the body throws can land in `catch`.
    pub(crate) fn reach(&self, catch: &TryCatchClause<'_>, ctx: &ForwardWalkCtx<'_>) -> bool {
        // A body that neither calls nor throws anything declares nothing to
        // rule the catch out against, so the catch is kept: whoever wrote
        // `try { $ok = true; } catch (...)` expects it to be able to run.
        if self.implicit || self.explicit.is_empty() {
            return true;
        }
        let hint = extract_hint_type(&catch.hint);
        hint.union_members().into_iter().any(|member| {
            // The name as written: `base_name` would drop the leading `\` of
            // `catch (\RuntimeException $e)`, turning it namespace-relative.
            let crate::php_type::TypeKind::Named(name) = member.kind() else {
                return true;
            };
            self.reaches_class(&ctx.written_names().resolve_class(name), ctx)
        })
    }

    /// Record, for each class the catch clause names, whether an exception
    /// the body throws can land in it.  A no-op unless the walk collects
    /// them (see [`WalkFlow::collecting_unreachable`]).
    pub(crate) fn record_catch_types(&self, catch: &TryCatchClause<'_>, ctx: &ForwardWalkCtx<'_>) {
        if ctx.flow.catch_types.is_none() || super::snapshot_recording_suspended() {
            return;
        }
        let mut names = Vec::new();
        written_catch_names(&catch.hint, &mut names);
        for ident in names {
            let class = ctx
                .written_names()
                .resolve_class(bytes_to_str(ident.value()));
            let span = ident.span();
            let reached =
                self.implicit || self.explicit.is_empty() || self.reaches_class(&class, ctx);
            super::record_catch_type(
                ctx.flow,
                CatchTypeReach {
                    start: span.start.offset,
                    end: span.end.offset,
                    class,
                    reached,
                },
            );
        }
    }

    /// Whether an exception the body declares can land in a catch of the
    /// resolved class `catch_name`.
    fn reaches_class(&self, catch_name: &str, ctx: &ForwardWalkCtx<'_>) -> bool {
        self.explicit
            .iter()
            .any(|thrown| may_catch(catch_name, thrown, ctx))
    }

    /// Whether anything was found that can throw.
    pub(crate) fn may_throw(&self) -> bool {
        self.implicit || !self.explicit.is_empty()
    }

    /// Add everything `other` can throw.
    pub(crate) fn absorb(&mut self, other: ThrowPoints) {
        if self.implicit {
            return;
        }
        self.implicit = other.implicit;
        for name in other.explicit {
            self.add_class(name);
        }
    }

    fn add_class(&mut self, name: String) {
        if !self.explicit.contains(&name) {
            self.explicit.push(name);
        }
    }

    /// Add what a callee declares it throws; one that declares nothing can
    /// throw anything.
    fn add_declared(&mut self, throws: &[PhpType]) {
        if throws.is_empty() {
            self.implicit = true;
            return;
        }
        for ty in throws {
            for member in ty.union_members() {
                if member.is_void() || member.is_never() {
                    continue;
                }
                match member.base_name() {
                    Some(name) => self.add_class(name.to_string()),
                    None => self.implicit = true,
                }
            }
        }
    }
}

/// One class a `catch` clause names, and whether anything the `try` body
/// throws can land in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CatchTypeReach {
    /// Where the class name is written.
    pub start: u32,
    pub end: u32,
    /// The class, resolved.
    pub class: String,
    pub reached: bool,
}

/// The class names a `catch` hint lists, as written.
fn written_catch_names<'a, 'arena>(hint: &'a Hint<'arena>, out: &mut Vec<&'a Identifier<'arena>>) {
    match hint {
        Hint::Identifier(ident) => out.push(ident),
        Hint::Union(union) => {
            written_catch_names(union.left, out);
            written_catch_names(union.right, out);
        }
        Hint::Parenthesized(inner) => written_catch_names(inner.hint, out),
        _ => {}
    }
}

/// Whether a `catch` of `catch_name` can take an exception declared as
/// `thrown`: one of the two classes extends the other.  An interface on
/// either side could be implemented by a subclass of the other, and a class
/// that cannot be loaded is unknown, so both count as a possible match.
fn may_catch(catch_name: &str, thrown: &str, ctx: &ForwardWalkCtx<'_>) -> bool {
    let Some(catch_class) = (ctx.file.class_loader)(Fqn::new(catch_name)) else {
        return true;
    };
    let Some(thrown_class) = load_fqn(thrown, ctx) else {
        return true;
    };
    if catch_class.kind == ClassLikeKind::Interface || thrown_class.kind == ClassLikeKind::Interface
    {
        return true;
    }
    crate::class_lookup::is_subtype_of(&thrown_class, &catch_class.fqn(), ctx.file.class_loader)
        || crate::class_lookup::is_subtype_of(
            &catch_class,
            &thrown_class.fqn(),
            ctx.file.class_loader,
        )
}

/// Load a class by the canonical name a `@throws` tag was resolved to.
///
/// A backslash-free name there is a global class, so it must not go
/// through the current file's `use` map the way a name typed in source does.
fn load_fqn(name: &str, ctx: &ForwardWalkCtx<'_>) -> Option<Arc<ClassInfo>> {
    (ctx.file.class_loader)(Fqn::new(name))
}

struct Collect<'c, 'w> {
    ctx: &'c ForwardWalkCtx<'w>,
    scope: Option<&'c ScopeState>,
    /// The scopes an immediately invoked closure's body set aside.
    outer_scopes: Vec<Option<&'c ScopeState>>,
    points: &'c mut ThrowPoints,
}

impl Collect<'_, '_> {
    /// The classes a receiver or thrown expression holds, or `None` when
    /// any of them is not a class this can name.
    ///
    /// `$this` is the class the walk is inside, unless a callee bound the
    /// closure being walked to another object, which the scope holds.
    fn classes_of(&self, expr: &Expression<'_>) -> Option<Vec<String>> {
        match expr {
            Expression::Variable(Variable::Direct(dv))
                if dv.name == b"$this" && !self.scope.is_some_and(|scope| scope.rebound_this) =>
            {
                Some(vec![self.ctx.current_class.fqn().to_string()])
            }
            Expression::Variable(Variable::Direct(dv)) => {
                let types = self.scope?.get(bytes_to_str(dv.name));
                if types.is_empty() {
                    return None;
                }
                types
                    .iter()
                    .map(|rt| {
                        let name = rt.type_string.base_name()?;
                        (!crate::php_type::is_primitive_scalar_name(name)).then(|| name.to_string())
                    })
                    .collect()
            }
            // Any other receiver (`$this->repo`, `$this->repo()`, a chain)
            // goes through the shared resolver.
            _ => {
                let scope = self.scope?;
                let scope_resolver = super::callable_inference::scope_variable_resolver(scope);
                let var_ctx = self.ctx.var_ctx_for_with_scope(
                    "$__throws",
                    expr.span().start.offset,
                    &scope_resolver,
                    Some(scope.proofs()),
                );
                let types = crate::type_engine::variable::rhs_resolution::resolve_rhs_expression(
                    expr, &var_ctx,
                );
                if types.is_empty() {
                    return None;
                }
                types
                    .iter()
                    .map(|rt| {
                        let cls = rt.class_info.as_ref()?;
                        Some(cls.fqn().to_string())
                    })
                    .collect()
            }
        }
    }

    /// Add what calling `method_name` on each of `classes` can throw.
    fn add_method_call(
        &mut self,
        classes: Option<Vec<String>>,
        method: &ClassLikeMemberSelector<'_>,
        through_class: bool,
    ) {
        let ClassLikeMemberSelector::Identifier(ident) = method else {
            self.points.implicit = true;
            return;
        };
        let Some(classes) = classes else {
            self.points.implicit = true;
            return;
        };
        let method_name = bytes_to_str(ident.value);
        for class_name in classes {
            let owner = (self.ctx.file.class_loader)(Fqn::new(&class_name)).map(|class| {
                self.ctx
                    .method_owner(&class, method_name, through_class, self.scope)
            });
            match owner
                .as_ref()
                .and_then(|owner| owner.get_method(method_name))
            {
                Some(method) => self.points.add_declared(method.throws()),
                None => self.points.implicit = true,
            }
        }
    }

    fn merged_class(&self, class_name: &str) -> Option<Arc<ClassInfo>> {
        let cls = (self.ctx.file.class_loader)(Fqn::new(class_name))?;
        Some(crate::virtual_members::resolve_class_fully_maybe_cached(
            &cls,
            self.ctx.file.class_loader,
            self.ctx.resolved_class_cache,
        ))
    }

    fn class_name(&self, expr: &Expression<'_>) -> Option<String> {
        self.ctx.written_names().static_receiver_class_name(expr)
    }
}

/// Where the code of a statement can raise an exception, as reported by
/// [`walk_throw_sites`]: everything that runs where the statement is
/// written, and nothing that only runs once something calls it.
pub(crate) trait ThrowSiteSink<'ast, 'arena> {
    fn function_call(&mut self, call: &'ast FunctionCall<'arena>);
    fn method_call(
        &mut self,
        object: &'ast Expression<'arena>,
        method: &'ast ClassLikeMemberSelector<'arena>,
    );
    fn static_method_call(&mut self, call: &'ast StaticMethodCall<'arena>);
    fn instantiation(&mut self, new: &'ast Instantiation<'arena>);
    fn throw(&mut self, throw: &'ast Throw<'arena>);
    /// Code that can raise any exception at all: an anonymous class, the
    /// `yield` a generator can be handed an exception at, an `include`.
    fn any_exception(&mut self);
    /// The body of an immediately invoked closure starts: it has variables
    /// of its own, so none of the enclosing scope applies inside it.
    fn enter_invoked_closure(&mut self) {}
    fn leave_invoked_closure(&mut self) {}
    /// A `try` statement, before its blocks are walked.
    fn try_statement(&mut self, _try: &'ast Try<'arena>) {}
}

/// Report to `sink` where the code of `statement` can raise an exception.
///
/// Code in a closure, a nested declaration or an anonymous class body does
/// not run where it is written; calling it is the throw point.  An
/// immediately invoked closure runs on the spot, so its body is walked.
pub(crate) fn walk_throw_sites<'ast, 'arena, S: ThrowSiteSink<'ast, 'arena>>(
    statement: &'ast Statement<'arena>,
    sink: &mut S,
) {
    ThrowSiteWalker.walk_statement(statement, sink);
}

impl<'ast, 'arena> ThrowSiteSink<'ast, 'arena> for Collect<'_, '_> {
    fn function_call(&mut self, call: &'ast FunctionCall<'arena>) {
        let (Expression::Identifier(ident), Some(fl)) =
            (call.function, self.ctx.loaders.function_loader)
        else {
            self.points.implicit = true;
            return;
        };
        let Some(func) = fl(
            bytes_to_str(ident.value()),
            call.function.span().start.offset,
        ) else {
            self.points.implicit = true;
            return;
        };
        if !crate::type_engine::type_ops::call_site_returns::has_call_site_throws(&func) {
            self.points.add_declared(&func.throws);
            return;
        }
        let rctx = self.ctx.as_resolution_ctx();
        let resolve = |text: &str| crate::Backend::resolve_arg_text_to_type(text, &rctx);
        match crate::type_engine::type_ops::call_site_returns::call_site_throws(
            &func,
            &call.argument_list,
            self.ctx.file.content,
            Some(&resolve),
        ) {
            // What the arguments make it throw is all it throws beyond its
            // declaration, so a call that declares nothing else throws
            // only that.
            Some(thrown) => {
                let mut throws = func.throws.clone();
                throws.push(thrown);
                self.points.add_declared(&throws);
            }
            None => self.points.add_declared(&func.throws),
        }
    }

    fn method_call(
        &mut self,
        object: &'ast Expression<'arena>,
        method: &'ast ClassLikeMemberSelector<'arena>,
    ) {
        let classes = self.classes_of(object);
        self.add_method_call(classes, method, false);
    }

    fn static_method_call(&mut self, call: &'ast StaticMethodCall<'arena>) {
        let classes = self.class_name(call.class).map(|name| vec![name]);
        self.add_method_call(classes, &call.method, true);
    }

    fn instantiation(&mut self, new: &'ast Instantiation<'arena>) {
        let Some(merged) = self
            .class_name(new.class)
            .and_then(|name| self.merged_class(&name))
        else {
            self.points.implicit = true;
            return;
        };
        let Some(constructor) = merged.get_method("__construct") else {
            return;
        };
        // An exception's constructor only stores its arguments, which is
        // what lets `throw new Foo()` throw just `Foo`.
        if constructor.throws().is_empty()
            && crate::class_lookup::is_subtype_of(&merged, "Throwable", self.ctx.file.class_loader)
        {
            return;
        }
        self.points.add_declared(constructor.throws());
    }

    fn throw(&mut self, throw: &'ast Throw<'arena>) {
        let classes = match throw.exception {
            Expression::Instantiation(new) => self.class_name(new.class).map(|name| vec![name]),
            other => self.classes_of(other),
        };
        match classes {
            Some(classes) => {
                for name in classes {
                    match (self.ctx.file.class_loader)(Fqn::new(&name)) {
                        Some(cls) => self.points.add_class(cls.fqn().to_string()),
                        None => self.points.implicit = true,
                    }
                }
            }
            None => self.points.implicit = true,
        }
    }

    fn any_exception(&mut self) {
        self.points.implicit = true;
    }

    fn enter_invoked_closure(&mut self) {
        self.outer_scopes.push(self.scope.take());
    }

    fn leave_invoked_closure(&mut self) {
        self.scope = self.outer_scopes.pop().flatten();
    }
}

struct ThrowSiteWalker;

impl<'ast, 'arena, S: ThrowSiteSink<'ast, 'arena>> Walker<'ast, 'arena, S> for ThrowSiteWalker {
    crate::ast_walk::iterative_binary_walk!(S);

    fn walk_closure(&self, _: &'ast Closure<'arena>, _: &mut S) {}
    fn walk_arrow_function(&self, _: &'ast ArrowFunction<'arena>, _: &mut S) {}
    fn walk_function(&self, _: &'ast Function<'arena>, _: &mut S) {}
    fn walk_class(&self, _: &'ast Class<'arena>, _: &mut S) {}
    fn walk_interface(&self, _: &'ast Interface<'arena>, _: &mut S) {}
    fn walk_trait(&self, _: &'ast Trait<'arena>, _: &mut S) {}
    fn walk_enum(&self, _: &'ast Enum<'arena>, _: &mut S) {}

    fn walk_anonymous_class(&self, _: &'ast AnonymousClass<'arena>, sink: &mut S) {
        sink.any_exception();
    }

    fn walk_in_function_call(&self, call: &'ast FunctionCall<'arena>, sink: &mut S) {
        let mut callee = call.function;
        while let Expression::Parenthesized(p) = callee {
            callee = p.expression;
        }
        // An immediately invoked closure throws what its body throws.
        match callee {
            Expression::Closure(closure) => {
                sink.enter_invoked_closure();
                for stmt in closure.body.statements.iter() {
                    self.walk_statement(stmt, sink);
                }
                sink.leave_invoked_closure();
            }
            Expression::ArrowFunction(arrow) => {
                sink.enter_invoked_closure();
                self.walk_expression(arrow.expression, sink);
                sink.leave_invoked_closure();
            }
            _ => sink.function_call(call),
        }
    }

    fn walk_in_method_call(&self, call: &'ast MethodCall<'arena>, sink: &mut S) {
        sink.method_call(call.object, &call.method);
    }

    fn walk_in_null_safe_method_call(&self, call: &'ast NullSafeMethodCall<'arena>, sink: &mut S) {
        sink.method_call(call.object, &call.method);
    }

    fn walk_in_static_method_call(&self, call: &'ast StaticMethodCall<'arena>, sink: &mut S) {
        sink.static_method_call(call);
    }

    fn walk_in_instantiation(&self, new: &'ast Instantiation<'arena>, sink: &mut S) {
        sink.instantiation(new);
    }

    fn walk_in_throw(&self, throw: &'ast Throw<'arena>, sink: &mut S) {
        sink.throw(throw);
    }

    fn walk_in_try(&self, try_statement: &'ast Try<'arena>, sink: &mut S) {
        sink.try_statement(try_statement);
    }

    fn walk_in_yield(&self, _: &'ast Yield<'arena>, sink: &mut S) {
        sink.any_exception();
    }

    fn walk_in_construct(&self, construct: &'ast Construct<'arena>, sink: &mut S) {
        if matches!(
            construct,
            Construct::Include(_)
                | Construct::IncludeOnce(_)
                | Construct::Require(_)
                | Construct::RequireOnce(_)
        ) {
            sink.any_exception();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ResolvedType;

    /// A `try` body that builds an array one write at a time records a
    /// state per write.  Joining each into all the ones before it would
    /// compare the whole array again every time.
    #[test]
    fn throw_states_join_in_runs_and_keep_their_order() {
        let flow = WalkFlow::default();
        let frame = push_throw_frame(&flow);
        for value in 0..100 {
            let mut scope = ScopeState::new();
            scope.set(
                "$x",
                vec![ResolvedType::from_type_string(PhpType::literal_int(
                    value.to_string(),
                ))],
            );
            record_throw_edge(&flow, &scope);
            if let Some(ThrowFrame::Open { states, .. }) = flow.throw_edges.borrow().last() {
                assert!(states.len() <= 7, "{} states held", states.len());
            }
        }
        let joined = frame.finish().expect("states were recorded");
        let held: Vec<String> = joined
            .get("$x")
            .iter()
            .flat_map(|rt| rt.type_string.union_members())
            .map(ToString::to_string)
            .collect();
        let expected: Vec<String> = (0..100).map(|value| value.to_string()).collect();
        assert_eq!(held, expected);
    }
}
