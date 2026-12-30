//! The diagnostic walk's statement loop and the closures it meets.
//!
//! Every closure and arrow function a statement holds is walked with its
//! captures and parameters seeded, the parameters from the signature of
//! the call it is passed to when it declares none, so the snapshots
//! recorded inside its body see the types the cursor walk would.

use super::*;

use std::collections::HashMap;

use mago_span::HasSpan;
use mago_syntax::cst::sequence::TokenSeparatedSequence;

use crate::php_type::PhpType;

/// The scopes the expression walk evaluated the closures of a statement on,
/// and the calls that hand a closure something, by node.
///
/// A closure captures the variables as they are when it is created, which
/// can be partway through an expression: after a write
/// (`f($n = new Node(), fn() => $n->id())`), or under what the condition
/// before it proved (`$n && f(fn() => $n->id())`).  Only the walk of the
/// expression around it knows that scope, so it notes it here, and the walks
/// that enter closure bodies once the statement is done
/// ([`walk_closures_in_expr`], [`try_enter_closure_expr`]) take it from here.
/// Code a loop evaluates more than once keeps the scope of its last
/// evaluation, the one its types have settled in.
#[derive(Default)]
pub(crate) struct ReachedScopes {
    scopes: RefCell<HashMap<*const (), ScopeState>>,
    /// Non-zero while something already evaluated is evaluated again to
    /// learn something else from it.
    paused: Cell<u32>,
}

impl ReachedScopes {
    fn node<T>(node: &T) -> *const () {
        std::ptr::from_ref(node).cast()
    }

    fn note<T>(&self, node: &T, scope: &ScopeState) {
        if self.paused.get() == 0 {
            self.scopes
                .borrow_mut()
                .insert(Self::node(node), scope.clone());
        }
    }

    /// The scope `node` was last evaluated on, handed out once.
    pub(super) fn take<T>(&self, node: &T) -> Option<ScopeState> {
        self.scopes.borrow_mut().remove(&Self::node(node))
    }

    /// Note nothing until the returned guard drops.
    pub(super) fn pause(&self) -> ReachedPauseGuard<'_> {
        self.paused.set(self.paused.get() + 1);
        ReachedPauseGuard(self)
    }
}

/// Lifts what [`ReachedScopes::pause`] put in place.
pub(super) struct ReachedPauseGuard<'a>(&'a ReachedScopes);

impl Drop for ReachedPauseGuard<'_> {
    fn drop(&mut self) {
        self.0.paused.set(self.0.paused.get() - 1);
    }
}

/// Whether a closure in `expr` is entered once the statement around it is
/// walked: every one is when this walk visits closure bodies, and otherwise
/// the one that holds the cursor.
fn enters_closures_in(expr: &Expression<'_>, ctx: &ForwardWalkCtx<'_>) -> bool {
    walks_closure_bodies(ctx) || span_holds_cursor(expr, ctx)
}

/// Note that the expression walk evaluates `literal`, a closure or arrow
/// function, on `scope`.
#[inline(never)]
pub(super) fn note_closure_reached(
    literal: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if enters_closures_in(literal, ctx) {
        // The scopes recorded inside the body come between this one and
        // whatever follows the closure.  Recorded even though a lookup there
        // reads the same scope now: the walk of what a by-reference capture
        // is left holding can record some of them first.
        record_scope_snapshot(literal.span().end.offset + 1, scope);
        ctx.flow.reached.note(literal, scope);
    }
}

/// Note that the expression walk starts evaluating `call` on `scope`, when
/// it runs a closure literal, binds one, or is handed one.
///
/// What the closure is handed and bound to is read off this scope: the
/// receiver and the arguments may overwrite what they read
/// (`array_filter($rows = $rows->all(), fn($row) => …)`).
#[inline(never)]
pub(super) fn note_call_reached(call: &Call<'_>, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let callee = match call {
        Call::Function(fc) => crate::parser::invoked_closure_literal(fc.function),
        Call::Method(mc) => Some(crate::parser::unwrap_parens(mc.object)),
        Call::NullSafeMethod(_) | Call::StaticMethod(_) => None,
    };
    let entered =
        |expr: &Expression<'_>| holds_closure_literal(expr) && enters_closures_in(expr, ctx);
    if callee.is_some_and(|callee| is_closure_literal(callee) && entered(callee))
        || call
            .get_argument_list()
            .arguments
            .iter()
            .any(|arg| entered(arg.value()))
    {
        ctx.flow.reached.note(call, scope);
    }
}

/// [`note_call_reached`] for `$x |> f(…)`, which hands `f` what is piped.
#[inline(never)]
pub(super) fn note_pipe_reached(pipe: &Pipe<'_>, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let hands_closure = match crate::parser::unwrap_parens(pipe.callable) {
        Expression::PartialApplication(pa) => pa
            .get_argument_list()
            .arguments
            .iter()
            .filter_map(PartialArgument::value)
            .any(holds_closure_literal),
        callable => crate::parser::invoked_closure_literal(callable).is_some(),
    };
    if hands_closure && enters_closures_in(pipe.callable, ctx) {
        ctx.flow.reached.note(pipe, scope);
    }
}

fn is_closure_literal(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::Closure(_) | Expression::ArrowFunction(_))
}

/// Whether `expr` is a closure or arrow function literal, or an array
/// literal with one among its values, at any depth.
pub(crate) fn holds_closure_literal(expr: &Expression<'_>) -> bool {
    let expr = crate::parser::unwrap_parens(expr);
    is_closure_literal(expr)
        || crate::parser::array_literal_elements(expr).is_some_and(|elements| {
            elements
                .iter()
                .filter_map(crate::parser::array_element_value)
                .any(holds_closure_literal)
        })
}

/// Walk a sequence of statements for diagnostic scope building.
///
/// Unlike [`walk_body_forward`] (which stops at the cursor), this walks
/// the **entire** body and records a scope snapshot at every statement
/// boundary.  The snapshots are stored in the thread-local
/// [`DIAGNOSTIC_SCOPE`] cache.
///
/// For each statement, this also discovers closure and arrow function
/// expressions and walks their bodies with properly seeded scopes so
/// that variables inside closures are fully resolved.
pub(crate) fn walk_body_for_diagnostics<'b>(
    statements: impl Iterator<Item = &'b Statement<'b>>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    for stmt in statements {
        // Record the scope at this statement's start offset so that
        // any member-access span inside this statement can look up
        // variable types that were established by prior statements.
        record_scope_snapshot(stmt.span().start.offset, scope);

        process_statement(stmt, scope, ctx);

        walk_closures_in_statement(stmt, ctx);

        // Also record at the statement's end offset, which covers
        // member accesses that appear after the last statement in
        // a block (e.g. the closing `}` region).
        record_scope_snapshot(stmt.span().end.offset, scope);
    }
}

/// The expressions that are directly part of `stmt`: a condition, an
/// iterated value, an echoed one, in source order.
///
/// Not those of the statements nested in it.  [`walk_body_forward`] walks
/// each of these as a statement of its own.
pub(super) fn own_expressions<'b>(stmt: &'b Statement<'b>) -> Vec<&'b Expression<'b>> {
    match stmt {
        Statement::Expression(expr_stmt) => vec![expr_stmt.expression],
        Statement::Return(ret) => ret.value.into_iter().collect(),
        Statement::Echo(echo) => echo.values.iter().copied().collect(),
        Statement::EchoTag(echo) => echo.values.iter().copied().collect(),
        Statement::If(if_stmt) => {
            let mut conditions = vec![if_stmt.condition];
            match &if_stmt.body {
                IfBody::Statement(body) => {
                    conditions.extend(body.else_if_clauses.iter().map(|ei| ei.condition));
                }
                IfBody::ColonDelimited(body) => {
                    conditions.extend(body.else_if_clauses.iter().map(|ei| ei.condition));
                }
            }
            conditions
        }
        Statement::Switch(switch) => std::iter::once(switch.expression)
            .chain(
                switch
                    .body
                    .cases()
                    .iter()
                    .filter_map(|case| case.expression()),
            )
            .collect(),
        Statement::Foreach(foreach) => vec![foreach.expression],
        Statement::While(while_stmt) => vec![while_stmt.condition],
        Statement::DoWhile(do_while) => vec![do_while.condition],
        Statement::For(for_stmt) => for_stmt
            .initializations
            .iter()
            .chain(for_stmt.conditions.iter())
            .chain(for_stmt.increments.iter())
            .copied()
            .collect(),
        _ => Vec::new(),
    }
}

/// Walk the bodies of the closures and arrow functions written in `stmt`'s
/// own expressions (see [`own_expressions`]), which [`process_statement`]
/// has just evaluated.
pub(crate) fn walk_closures_in_statement<'b>(stmt: &'b Statement<'b>, ctx: &ForwardWalkCtx<'_>) {
    for expr in own_expressions(stmt) {
        walk_closures_in_expr(expr, ctx, None);
    }
}

/// Whether this walk visits the bodies of the closures it meets: it
/// records diagnostic snapshots, or collects the calls a body makes, the
/// ones its closures make among them.
pub(super) fn walks_closure_bodies(ctx: &ForwardWalkCtx<'_>) -> bool {
    is_diagnostic_scope_active() || ctx.flow.object_calls.is_some()
}

/// Recursively scan an expression the walk has evaluated for closures/arrow
/// functions and walk their bodies with properly seeded scopes.
///
/// When a closure/arrow function is found:
/// 1. Build a scope for the closure body (fresh for closures, cloned
///    for arrow functions) from the one the expression walk reached the
///    closure on (see [`ReachedScopes`]).
/// 2. Seed the scope with parameter types (using callable inference
///    from the enclosing call's signature when parameters are untyped).
/// 3. Walk the body using [`walk_body_for_diagnostics`] so that scope
///    snapshots are recorded at every statement boundary.
///
/// The `inferred_params` argument carries callable parameter types
/// inferred from the enclosing call's signature.  When a closure is
/// found as a direct argument to a function/method call, the caller
/// passes the inferred types so untyped parameters get the correct
/// types.
pub(crate) fn walk_closures_in_expr<'b>(
    expr: &'b Expression<'b>,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
) {
    match expr {
        Expression::Closure(_) | Expression::ArrowFunction(_) => {
            if let Some(reached) = ctx.flow.reached.take(expr) {
                walk_closure_literal(expr, &reached, ctx, inferred_params, ClosureRun::Later);
            }
        }
        // For call expressions, try to infer callable parameter types
        // from the function/method signature before recursing into
        // the arguments.
        Expression::Call(call) => {
            walk_closures_in_call(call, ctx);
        }
        // Recurse into sub-expressions that may contain closures.
        Expression::Parenthesized(inner) => {
            walk_closures_in_expr(inner.expression, ctx, None);
        }
        Expression::Assignment(assignment) => {
            walk_closures_in_expr(assignment.rhs, ctx, None);
        }
        Expression::Access(Access::Property(pa)) => {
            walk_closures_in_member_chain(pa.object, None, ctx);
        }
        Expression::Access(Access::NullSafeProperty(pa)) => {
            walk_closures_in_member_chain(pa.object, None, ctx);
        }
        Expression::Array(_) | Expression::LegacyArray(_) => {
            let elements =
                crate::parser::array_literal_elements(expr).expect("an array literal has elements");
            for elem in elements.iter() {
                if let Some(key) = crate::parser::array_element_key(elem) {
                    walk_closures_in_expr(key, ctx, None);
                }
                if let Some(value) = crate::parser::array_element_value(elem) {
                    walk_closures_in_expr(value, ctx, None);
                }
            }
        }
        // A left-associative chain (`"a" . "b" . "c"`) nests on the left and
        // generated code can make it thousands of operators deep, so walk
        // the left spine in a loop rather than a frame per operator.
        Expression::Binary(_) => {
            let mut spine: Vec<&'b Binary<'b>> = Vec::new();
            let mut leftmost = expr;
            while let Expression::Binary(bin) = leftmost {
                spine.push(bin);
                leftmost = bin.lhs;
            }
            walk_closures_in_expr(leftmost, ctx, None);
            for bin in spine.iter().rev() {
                walk_closures_in_expr(bin.rhs, ctx, None);
            }
        }
        Expression::UnaryPrefix(prefix) => {
            walk_closures_in_expr(prefix.operand, ctx, None);
        }
        // A subscript evaluates both halves, so a closure written in
        // either one still needs its parameter scope — the immediately
        // indexed dispatch table (`['a' => fn (X $x) => …][$name]`)
        // writes it in the subscripted expression.
        Expression::ArrayAccess(aa) => {
            walk_closures_in_expr(aa.array, ctx, None);
            walk_closures_in_expr(aa.index, ctx, None);
        }
        Expression::Conditional(cond) => {
            walk_closures_in_expr(cond.condition, ctx, None);
            if let Some(then_expr) = cond.then {
                walk_closures_in_expr(then_expr, ctx, None);
            }
            walk_closures_in_expr(cond.r#else, ctx, None);
        }
        Expression::Match(m) => {
            walk_closures_in_expr(m.expression, ctx, None);
            for arm in m.arms.iter() {
                if let MatchArm::Expression(expr_arm) = arm {
                    for condition in expr_arm.conditions.iter() {
                        walk_closures_in_expr(condition, ctx, None);
                    }
                }
                walk_closures_in_expr(arm.expression(), ctx, None);
            }
        }
        Expression::Instantiation(inst) => {
            if let Some(ref args) = inst.argument_list {
                for arg in args.arguments.iter() {
                    walk_closures_in_expr(arg.value(), ctx, None);
                }
            }
        }
        Expression::AnonymousClass(anon) => {
            if let Some(ref args) = anon.argument_list {
                walk_closure_in_partial_call_args(&args.arguments, ctx);
            }
            // The anonymous class's own method bodies have their own
            // `$this` (the anonymous class), so walk them separately.  Code
            // following the class in the same expression (e.g. a sibling
            // call argument `f(new class {...}, $this->x)`) reads the
            // outer one again.
            keep_scope_from(anon.right_brace.end.offset + 1, || {
                let _barrier = suspend_return_edges(ctx.flow);
                walk_anonymous_class_member_bodies(anon, ctx);
            });
        }
        Expression::Yield(y) => match y {
            Yield::Value(yv) => {
                if let Some(val) = &yv.value {
                    walk_closures_in_expr(val, ctx, None);
                }
            }
            Yield::Pair(yp) => {
                walk_closures_in_expr(yp.key, ctx, None);
                walk_closures_in_expr(yp.value, ctx, None);
            }
            Yield::From(yf) => {
                walk_closures_in_expr(yf.iterator, ctx, None);
            }
        },
        Expression::Throw(t) => {
            walk_closures_in_expr(t.exception, ctx, None);
        }
        Expression::Clone(c) => {
            walk_closures_in_expr(c.object, ctx, None);
        }
        // A closure literal on the right receives the piped value.
        Expression::Pipe(p) => {
            walk_closures_in_expr(p.input, ctx, None);
            let pipe_scope = ctx.flow.reached.take(p);
            match (
                pipe_scope,
                crate::parser::invoked_closure_literal(p.callable),
                crate::parser::unwrap_parens(p.callable),
            ) {
                (Some(pipe_scope), Some(literal), _) => {
                    if let Some(reached) = ctx.flow.reached.take(literal) {
                        let piped = [handed_value_type(p.input, &pipe_scope, ctx)];
                        walk_closure_literal(
                            literal,
                            &reached,
                            ctx,
                            Some(&piped),
                            ClosureRun::DuringCall,
                        );
                    }
                }
                (Some(pipe_scope), None, Expression::PartialApplication(pa)) => {
                    walk_closures_in_expr(partial_application_receiver(pa), ctx, None);
                    crate::call_args::with_piped_call(pa, p.input, |call| {
                        walk_closures_in_call_args(call, Some(&pipe_scope), ctx);
                    });
                }
                _ => walk_closures_in_expr(p.callable, ctx, None),
            }
        }
        Expression::CompositeString(_) | Expression::Construct(_) => {
            for part in string_or_construct_operands(expr) {
                walk_closures_in_expr(part, ctx, None);
            }
        }
        Expression::PartialApplication(pa) => {
            walk_closures_in_expr(partial_application_receiver(pa), ctx, None);
            walk_closure_in_partial_call_args(&pa.get_argument_list().arguments, ctx);
        }
        _ => {}
    }
}

/// The expressions an interpolated string or a language construct
/// (`empty(…)`, `print …`) evaluates.
pub(super) fn string_or_construct_operands<'b>(
    expr: &'b Expression<'b>,
) -> Vec<&'b Expression<'b>> {
    match expr {
        Expression::CompositeString(string) => string
            .parts()
            .iter()
            .filter_map(|part| match part {
                StringPart::Literal(_) => None,
                StringPart::Expression(part) => Some(*part),
                StringPart::BracedExpression(part) => Some(part.expression),
            })
            .collect(),
        Expression::Construct(construct) => match construct {
            Construct::Isset(isset) => isset.values.iter().copied().collect(),
            Construct::Empty(empty) => vec![empty.value],
            Construct::Eval(eval) => vec![eval.value],
            Construct::Print(print) => vec![print.value],
            Construct::Exit(ExitConstruct { arguments, .. })
            | Construct::Die(DieConstruct { arguments, .. }) => arguments
                .iter()
                .flat_map(|args| args.arguments.iter().map(|arg| arg.value()))
                .collect(),
            Construct::Include(_)
            | Construct::IncludeOnce(_)
            | Construct::Require(_)
            | Construct::RequireOnce(_) => include_path_expr(construct).into_iter().collect(),
        },
        _ => Vec::new(),
    }
}

/// The function, object or class a partial application calls on.
pub(super) fn partial_application_receiver<'b>(
    pa: &'b PartialApplication<'b>,
) -> &'b Expression<'b> {
    match pa {
        PartialApplication::Function(fa) => fa.function,
        PartialApplication::Method(ma) => ma.object,
        PartialApplication::StaticMethod(sma) => sma.class,
    }
}

/// Walk the body of `literal`, a closure or arrow function created on
/// `outer_scope` that runs as `run` says.  Anything else has no body to
/// walk.
pub(super) fn walk_closure_literal<'b>(
    literal: &'b Expression<'b>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
    run: ClosureRun,
) {
    // Code following the closure in the same expression (e.g.
    // `->where('product_id', $product->id)` after a `whereHas(function
    // (Builder $q) { ... })`) sees the variables of the scope around the
    // closure, not the closure's.
    keep_scope_from(literal.span().end.offset + 1, || match literal {
        Expression::Closure(closure) => {
            // The same entry scope the cursor walk builds: captures (with
            // the paths read through them, so a captured path keeps what
            // the code above the closure proved about it), parameters, and
            // by-reference captures widened by what earlier runs wrote.
            let mut closure_scope = super::closures::closure_entry_scope(
                closure,
                outer_scope,
                ctx,
                inferred_params,
                run,
            );

            // Record the scope at the body start.
            let body_span = closure.body.span();
            record_scope_snapshot(body_span.start.offset, &closure_scope);

            // Walk the closure body.
            {
                let _barrier = suspend_return_edges(ctx.flow);
                walk_body_for_diagnostics(closure.body.statements.iter(), &mut closure_scope, ctx);
            }

            // Record at body end (closure scope).
            record_scope_snapshot(body_span.end.offset, &closure_scope);
        }
        Expression::ArrowFunction(arrow) => {
            // Arrow functions inherit the enclosing scope, with their
            // parameters seeded on top, using callable inference when
            // available.
            let mut arrow_scope = outer_scope.clone();
            enter_arrow_function_scope(arrow, &mut arrow_scope, ctx, inferred_params, run);

            // Record the scope at the body expression.
            let body_span = arrow.expression.span();
            record_scope_snapshot(body_span.start.offset, &arrow_scope);
            // The body is `return <expr>;`, and writes and narrows what
            // that statement would: a snapshot at the end of each
            // assignment, at each `&&` / `||` operand the narrowing the
            // operands before it prove (`fn($x) => $x instanceof Foo &&
            // $x->bar()`), and in each ternary or `match` arm the narrowing
            // that arm runs under.
            process_assignment_expr(arrow.expression, &mut arrow_scope, ctx);
            record_scope_snapshot(body_span.end.offset, &arrow_scope);

            // Recurse into the body expression for nested closures.
            walk_closures_in_expr(arrow.expression, ctx, None);
        }
        _ => {}
    });
}

/// Handle a call expression: infer callable parameter types from the
/// function/method signature and pass them when walking closure arguments.
pub(crate) fn walk_closures_in_call<'b>(call: &'b Call<'b>, ctx: &ForwardWalkCtx<'_>) {
    match call {
        Call::Function(fc) => {
            let call_scope = ctx.flow.reached.take(call);
            // Recurse into the function expression (for closures in
            // chained calls like `$fn()($anotherClosure)`).  An
            // immediately invoked closure's parameters receive the call's
            // arguments.
            match (
                &call_scope,
                crate::parser::invoked_closure_literal(fc.function),
            ) {
                (Some(call_scope), Some(literal)) => {
                    if let Some(reached) = ctx.flow.reached.take(literal) {
                        let args =
                            immediately_invoked_arg_types(&fc.argument_list, call_scope, ctx);
                        let inferred = (!args.is_empty()).then_some(args.as_slice());
                        walk_closure_literal(literal, &reached, ctx, inferred, ClosureRun::Here);
                    }
                }
                _ => walk_closures_in_expr(fc.function, ctx, None),
            }
            walk_closures_in_call_args(call, call_scope.as_ref(), ctx);
        }
        Call::Method(mc) => walk_closures_in_member_chain(mc.object, Some(call), ctx),
        Call::NullSafeMethod(mc) => walk_closures_in_member_chain(mc.object, Some(call), ctx),
        Call::StaticMethod(sc) => {
            walk_closures_in_expr(sc.class, ctx, None);
            walk_closures_in_call_args(call, ctx.flow.reached.take(call).as_ref(), ctx);
        }
    }
}

/// The receiver of a property read or method call, and the call when it is
/// one.
fn member_link<'b>(expr: &'b Expression<'b>) -> Option<(&'b Expression<'b>, Option<&'b Call<'b>>)> {
    match expr {
        Expression::Access(Access::Property(pa)) => Some((pa.object, None)),
        Expression::Access(Access::NullSafeProperty(pa)) => Some((pa.object, None)),
        Expression::Call(call @ Call::Method(mc)) => Some((mc.object, Some(call))),
        Expression::Call(call @ Call::NullSafeMethod(mc)) => Some((mc.object, Some(call))),
        _ => None,
    }
}

/// Walk a chain of property reads and method calls whose outermost link
/// reads `object` and, when it is a call, is `call`.
///
/// A fluent chain nests on its receiver and generated code can make it
/// thousands of links deep, so walk the receivers in a loop rather than a
/// frame per link: the chain's base first, then each call's arguments from
/// the innermost call out, the order the calls run in.
fn walk_closures_in_member_chain<'b>(
    object: &'b Expression<'b>,
    call: Option<&'b Call<'b>>,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut links = vec![call];
    let mut base = object;
    while let Some((receiver, call)) = member_link(base) {
        links.push(call);
        base = receiver;
    }

    let mut calls = links.iter().rev().copied();
    // `(function () { … })->call($obj)` runs the closure with `$this`
    // rebound, and only a literal closure receiver can be rebound, so only
    // the link on the base can do it.
    let first = calls.next().flatten();
    let first_scope = first.and_then(|call| ctx.flow.reached.take(call));
    let literal = crate::parser::unwrap_parens(base);
    match (first, &first_scope) {
        (Some(call), Some(call_scope)) if is_closure_literal(literal) => {
            if let Some(reached) = ctx.flow.reached.take(literal) {
                let (scope, run) = closure_receiver_scope(call, call_scope, &reached, ctx)
                    .unwrap_or((reached, ClosureRun::Later));
                walk_closure_literal(literal, &scope, ctx, None, run);
            }
        }
        _ => walk_closures_in_expr(base, ctx, None),
    }

    if let Some(call) = first {
        walk_closures_in_call_args(call, first_scope.as_ref(), ctx);
    }
    for call in calls.flatten() {
        walk_closures_in_call_args(call, ctx.flow.reached.take(call).as_ref(), ctx);
    }
}

/// Walk the closures in the arguments of `call`, evaluated on `call_scope`.
///
/// A closure or arrow function passed to `call` gets the parameter types
/// the callee's signature gives it, so untyped parameters get the correct
/// types, and a `@param-closure-this` on the parameter receiving it rebinds
/// its `$this`.  Without a `call_scope` the call is handed no closure (see
/// [`note_call_reached`]), but its arguments can still hold some.
fn walk_closures_in_call_args(
    call: &Call<'_>,
    call_scope: Option<&ScopeState>,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut next_positional = 0;
    for (arg_idx, arg) in call.get_argument_list().arguments.iter().enumerate() {
        let (arg_expr, selector) = arg_expr_and_selector(arg, &mut next_positional);
        let Some(call_scope) = call_scope else {
            walk_closures_in_expr(arg_expr, ctx, None);
            continue;
        };
        if let Some(entries) =
            crate::laravel::eager_callback_arguments(call, arg_idx, call_scope, ctx)
        {
            for entry in entries {
                walk_closures_in_expr(entry.expression, ctx, Some(&entry.parameters));
            }
            continue;
        }
        if !is_closure_literal(arg_expr) {
            walk_closures_in_expr(arg_expr, ctx, None);
        } else if let Some(reached) = ctx.flow.reached.take(arg_expr) {
            let argument = ClosureArgument {
                literal: arg_expr,
                index: arg_idx,
                selector: &selector,
            };
            walk_closure_argument(argument, call, call_scope, &reached, ctx);
        }
    }
}

/// A closure or arrow function literal handed to a call.
#[derive(Clone, Copy)]
pub(super) struct ClosureArgument<'a, 'b> {
    pub(super) literal: &'b Expression<'b>,
    pub(super) index: usize,
    pub(super) selector: &'a ArgSelector,
}

/// Walk the body of a closure `call` is handed.  The call is evaluated on
/// `call_scope`, and the closure is created on `reached`.
pub(super) fn walk_closure_argument(
    argument: ClosureArgument<'_, '_>,
    call: &Call<'_>,
    call_scope: &ScopeState,
    reached: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let entry = closure_argument_entry(argument, call, call_scope, reached, ctx);
    walk_closure_literal(
        argument.literal,
        entry.bound.as_ref().unwrap_or(reached),
        ctx,
        entry.inferred_params(),
        entry.run,
    );
}

/// Walk the closures among the partial arguments of an anonymous class's
/// constructor call.
pub(crate) fn walk_closure_in_partial_call_args<'b>(
    arguments: &'b TokenSeparatedSequence<'b, PartialArgument<'b>>,
    ctx: &ForwardWalkCtx<'_>,
) {
    for arg_expr in arguments.iter().filter_map(PartialArgument::value) {
        walk_closures_in_expr(arg_expr, ctx, None);
    }
}
