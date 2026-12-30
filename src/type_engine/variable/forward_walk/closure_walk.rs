//! The diagnostic walk's statement loop and the closures it meets.
//!
//! Every closure and arrow function a statement holds is walked with its
//! captures and parameters seeded, the parameters from the signature of
//! the call it is passed to when it declares none, so the snapshots
//! recorded inside its body see the types the cursor walk would.

use super::*;

use mago_span::HasSpan;
use mago_syntax::cst::argument::Argument;
use mago_syntax::cst::sequence::TokenSeparatedSequence;

use crate::php_type::PhpType;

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

        // Snapshot the pre-statement scope for the closure walk below.
        // Closures and other references inside this statement's own
        // expression evaluate *before* the statement's assignment takes
        // effect, so they must see the pre-assignment types.  E.g. in
        // `$x = f(fn() => ..., $x)` the trailing `$x` argument must
        // resolve to `$x`'s type before the reassignment, not `f()`'s
        // result.
        let pre_stmt_scope = scope.clone();

        process_statement(stmt, scope, ctx);

        // Walk closure and arrow function bodies found in this
        // statement.  Each closure gets a fresh scope seeded with
        // `use()` variables from the outer scope and its own parameter
        // types (with callable inference from the enclosing call's
        // signature).  Arrow functions inherit the outer scope with
        // their parameter types added on top.  The body is fully
        // walked so that scope snapshots are recorded for every
        // statement inside the closure/arrow function.
        walk_closures_in_statement(stmt, &pre_stmt_scope, ctx);

        // Also record at the statement's end offset, which covers
        // member accesses that appear after the last statement in
        // a block (e.g. the closing `}` region).
        record_scope_snapshot(stmt.span().end.offset, scope);
    }
}

/// Scan a **single** statement's direct expressions for closure/arrow
/// function literals and walk their bodies with properly seeded scopes.
///
/// This function intentionally does **not** recurse into nested block
/// bodies (if/while/foreach/try/switch).  Those bodies are walked by
/// [`walk_body_forward`], which calls this function for each statement
/// it processes — at that point the scope already reflects narrowing,
/// foreach bindings, and other context from the enclosing block.
///
/// Only the expressions that are directly part of this statement (the
/// condition expression, the iteration expression, echo values, etc.)
/// are scanned for closures.  Closures inside nested block bodies will
/// be picked up when `walk_body_forward` processes the inner statements.
///
/// An echoed value and the head of a `for`, `while` or `do … while` run
/// after something else in their statement, so `outer_scope` is not what a
/// closure there captures.  [`process_statement`] walks those where it
/// reaches them, through [`process_expr_and_closures`] and
/// [`HeadClosures`].
pub(crate) fn walk_closures_in_statement<'b>(
    stmt: &'b Statement<'b>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    match stmt {
        Statement::Expression(expr_stmt) => {
            walk_closures_in_expr(expr_stmt.expression, outer_scope, ctx, None);
        }
        Statement::Return(ret) => {
            if let Some(val) = ret.value {
                walk_closures_in_expr(val, outer_scope, ctx, None);
            }
        }
        // For compound statements (if, while, foreach, etc.) only scan
        // the condition/iteration expression — not the block bodies.
        // Block bodies are walked by walk_body_forward which calls us
        // per-statement with the correct inner scope.
        Statement::If(if_stmt) => {
            walk_closures_in_expr(if_stmt.condition, outer_scope, ctx, None);
        }
        Statement::Foreach(foreach) => {
            walk_closures_in_expr(foreach.expression, outer_scope, ctx, None);
        }
        Statement::Switch(switch) => {
            walk_closures_in_expr(switch.expression, outer_scope, ctx, None);
        }
        _ => {}
    }
}

/// Whether this walk visits the bodies of the closures it meets: it
/// records diagnostic snapshots, or collects the calls a body makes, the
/// ones its closures make among them.
pub(super) fn walks_closure_bodies(ctx: &ForwardWalkCtx<'_>) -> bool {
    is_diagnostic_scope_active() || ctx.flow.object_calls.is_some()
}

/// Apply `expr` to `scope`, and walk the closures written in it on the
/// scope it started from.
pub(super) fn process_expr_and_closures<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let before =
        (walks_closure_bodies(ctx) && last_closure_end(expr).is_some()).then(|| scope.clone());
    process_assignment_expr(expr, scope, ctx);
    if let Some(before) = before {
        walk_closures_in_expr(expr, &before, ctx, None);
    }
}

/// The closures in the condition clauses of a loop, which every iteration
/// evaluates again.
///
/// What they capture is only settled once the loop's types are, so each
/// evaluation notes the scope its clauses start from, and the closures are
/// walked once, on the last ones noted.
pub(super) struct HeadClosures<'b> {
    /// Each clause with the scope it was last evaluated on.  `None` when
    /// there is no closure body to walk.
    clauses: Option<Vec<(&'b Expression<'b>, ScopeState)>>,
}

impl<'b> HeadClosures<'b> {
    pub(super) fn new(
        mut clauses: impl Iterator<Item = &'b Expression<'b>>,
        ctx: &ForwardWalkCtx<'_>,
    ) -> Self {
        let wanted =
            walks_closure_bodies(ctx) && clauses.any(|clause| last_closure_end(clause).is_some());
        Self {
            clauses: wanted.then(Vec::new),
        }
    }

    /// Note that `clause` is being evaluated on `scope`.
    pub(super) fn evaluated(&mut self, clause: &'b Expression<'b>, scope: &ScopeState) {
        let Some(clauses) = &mut self.clauses else {
            return;
        };
        match clauses
            .iter_mut()
            .find(|(noted, _)| std::ptr::eq(*noted, clause))
        {
            Some((_, noted)) => *noted = scope.clone(),
            None => clauses.push((clause, scope.clone())),
        }
    }

    /// Walk the closures on the scopes last noted.
    pub(super) fn walk(self, ctx: &ForwardWalkCtx<'_>) {
        for (clause, scope) in self.clauses.into_iter().flatten() {
            // The closure walk of the clause before puts that clause's
            // scope back just past the closure, which can be where this
            // one starts.
            record_scope_snapshot(clause.span().start.offset, &scope);
            walk_closures_in_expr(clause, &scope, ctx, None);
        }
    }
}

/// Recursively scan an expression tree for closures/arrow functions
/// and walk their bodies with properly seeded scopes.
///
/// When a closure/arrow function is found:
/// 1. Build a scope for the closure body (fresh for closures, cloned
///    from outer for arrow functions).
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
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
) {
    match expr {
        Expression::Closure(_) | Expression::ArrowFunction(_) => {
            walk_closure_literal(expr, outer_scope, ctx, inferred_params, ClosureRun::Later);
        }
        // For call expressions, try to infer callable parameter types
        // from the function/method signature before recursing into
        // the arguments.
        Expression::Call(call) => {
            walk_closures_in_call(call, outer_scope, ctx);
        }
        // Recurse into sub-expressions that may contain closures.
        Expression::Parenthesized(inner) => {
            walk_closures_in_expr(inner.expression, outer_scope, ctx, None);
        }
        Expression::Assignment(assignment) => {
            walk_closures_in_expr(assignment.rhs, outer_scope, ctx, None);
        }
        Expression::Access(Access::Property(pa)) => {
            walk_closures_in_member_chain(pa.object, None, outer_scope, ctx);
        }
        Expression::Access(Access::NullSafeProperty(pa)) => {
            walk_closures_in_member_chain(pa.object, None, outer_scope, ctx);
        }
        Expression::Array(_) | Expression::LegacyArray(_) => {
            let elements =
                crate::parser::array_literal_elements(expr).expect("an array literal has elements");
            for elem in elements.iter() {
                if let Some(key) = crate::parser::array_element_key(elem) {
                    walk_closures_in_expr(key, outer_scope, ctx, None);
                }
                if let Some(value) = crate::parser::array_element_value(elem) {
                    walk_closures_in_expr(value, outer_scope, ctx, None);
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
            walk_closures_in_expr(leftmost, outer_scope, ctx, None);
            for bin in spine.iter().rev() {
                // The right operand of `&&` runs only when the left one was
                // truthy, and that of `||` only when it was falsy.
                let polarity = match bin.operator {
                    BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => Some(true),
                    BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => Some(false),
                    _ => None,
                };
                match polarity {
                    Some(truthy) => walk_closures_in_branch(bin.rhs, outer_scope, ctx, |scope| {
                        narrow_by_condition(bin.lhs, truthy, scope, ctx);
                    }),
                    None => walk_closures_in_expr(bin.rhs, outer_scope, ctx, None),
                }
            }
        }
        Expression::UnaryPrefix(prefix) => {
            walk_closures_in_expr(prefix.operand, outer_scope, ctx, None);
        }
        // A subscript evaluates both halves, so a closure written in
        // either one still needs its parameter scope — the immediately
        // indexed dispatch table (`['a' => fn (X $x) => …][$name]`)
        // writes it in the subscripted expression.
        Expression::ArrayAccess(aa) => {
            walk_closures_in_expr(aa.array, outer_scope, ctx, None);
            walk_closures_in_expr(aa.index, outer_scope, ctx, None);
        }
        // Each branch of a ternary and each arm of a `match` runs under
        // what its condition proved, the way an `if` body does.
        Expression::Conditional(cond) => {
            walk_closures_in_expr(cond.condition, outer_scope, ctx, None);
            if let Some(then_expr) = cond.then {
                walk_closures_in_branch(then_expr, outer_scope, ctx, |scope| {
                    narrow_by_condition(cond.condition, true, scope, ctx);
                });
            }
            walk_closures_in_branch(cond.r#else, outer_scope, ctx, |scope| {
                narrow_by_condition(cond.condition, false, scope, ctx);
            });
        }
        Expression::Match(m) => {
            walk_closures_in_expr(m.expression, outer_scope, ctx, None);
            for arm in m.arms.iter() {
                walk_closures_in_branch(arm.expression(), outer_scope, ctx, |scope| {
                    apply_match_arm_body_narrowing(m, arm, scope, ctx);
                });
            }
        }
        Expression::Instantiation(inst) => {
            if let Some(ref args) = inst.argument_list {
                walk_closures_in_call_args(&args.arguments, None, outer_scope, ctx);
            }
        }
        Expression::AnonymousClass(anon) => {
            // Constructor arguments evaluate in the outer scope (with the
            // outer `$this`), so scan them for closures there.
            if let Some(ref args) = anon.argument_list {
                walk_closure_in_partial_call_args(&args.arguments, outer_scope, ctx);
            }
            // The anonymous class's own method bodies have their own
            // `$this` (the anonymous class), so walk them separately.
            {
                let _barrier = suspend_return_edges(ctx.flow);
                walk_anonymous_class_member_bodies(anon, ctx);
            }

            // Restore the outer scope immediately after the anonymous
            // class body so that code following it in the same expression
            // (e.g. a sibling call argument `f(new class {...}, $this->x)`)
            // sees the outer `$this`, not the anonymous class's.
            record_scope_snapshot(anon.right_brace.end.offset + 1, outer_scope);
        }
        Expression::Yield(y) => match y {
            Yield::Value(yv) => {
                if let Some(val) = &yv.value {
                    walk_closures_in_expr(val, outer_scope, ctx, None);
                }
            }
            Yield::Pair(yp) => {
                walk_closures_in_expr(yp.key, outer_scope, ctx, None);
                walk_closures_in_expr(yp.value, outer_scope, ctx, None);
            }
            Yield::From(yf) => {
                walk_closures_in_expr(yf.iterator, outer_scope, ctx, None);
            }
        },
        Expression::Throw(t) => {
            walk_closures_in_expr(t.exception, outer_scope, ctx, None);
        }
        Expression::Clone(c) => {
            walk_closures_in_expr(c.object, outer_scope, ctx, None);
        }
        // A closure literal on the right receives the piped value.
        Expression::Pipe(p) => {
            walk_closures_in_expr(p.input, outer_scope, ctx, None);
            if let Some(literal) = crate::parser::invoked_closure_literal(p.callable) {
                let piped = [handed_value_type(p.input, outer_scope, ctx)];
                walk_closure_literal(
                    literal,
                    outer_scope,
                    ctx,
                    Some(&piped),
                    ClosureRun::DuringCall,
                );
            } else if let Expression::PartialApplication(pa) =
                crate::parser::unwrap_parens(p.callable)
            {
                walk_closures_in_piped_call(pa, p.input, outer_scope, ctx);
            } else {
                walk_closures_in_expr(p.callable, outer_scope, ctx, None);
            }
        }
        Expression::PartialApplication(pa) => {
            walk_closures_in_expr(partial_application_receiver(pa), outer_scope, ctx, None);
            walk_closure_in_partial_call_args(&pa.get_argument_list().arguments, outer_scope, ctx);
        }
        _ => {}
    }
}

/// Walk the closures `piped |> f(?, …)` is written with, as arguments of
/// the call `f(piped, …)` it makes.
fn walk_closures_in_piped_call<'b>(
    pa: &'b PartialApplication<'b>,
    piped: &'b Expression<'b>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    walk_closures_in_expr(partial_application_receiver(pa), outer_scope, ctx, None);
    crate::call_args::with_piped_call(pa, piped, |call| {
        let arguments = match call {
            Call::Function(fc) => &fc.argument_list.arguments,
            Call::Method(mc) => &mc.argument_list.arguments,
            Call::NullSafeMethod(mc) => &mc.argument_list.arguments,
            Call::StaticMethod(sc) => &sc.argument_list.arguments,
        };
        walk_closures_in_call_args(arguments, Some(call), outer_scope, ctx);
    });
}

/// The function, object or class a partial application calls on.
fn partial_application_receiver<'b>(pa: &'b PartialApplication<'b>) -> &'b Expression<'b> {
    match pa {
        PartialApplication::Function(fa) => fa.function,
        PartialApplication::Method(ma) => ma.object,
        PartialApplication::StaticMethod(sma) => sma.class,
    }
}

/// Walk `expr` as [`walk_closures_in_expr`] does, except that when it is a
/// closure or arrow function literal it runs as `run` says.
pub(super) fn walk_closure_literal<'b>(
    expr: &'b Expression<'b>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
    run: ClosureRun,
) {
    match expr {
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

            // Restore the outer scope immediately after the closure body
            // so that code following the closure in the same expression
            // (e.g. `->where('product_id', $product->id)` after a
            // `whereHas(function (Builder $q) { ... })`) sees the outer
            // scope's variables, not the closure's.
            record_scope_snapshot(body_span.end.offset + 1, outer_scope);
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

            // Restore the outer scope after the arrow body (same
            // reasoning as for closures above).
            record_scope_snapshot(body_span.end.offset + 1, outer_scope);

            // Recurse into the body expression for nested closures.
            walk_closures_in_expr(arrow.expression, &arrow_scope, ctx, None);
        }
        _ => walk_closures_in_expr(expr, outer_scope, ctx, inferred_params),
    }
}

/// Walk the closures in a branch that runs only under some narrowing of
/// `outer_scope`, which `narrow` applies.
///
/// A closure captures the variables it uses when it is created, so one
/// written in the right operand of `$c && …`, in a ternary branch or in a
/// `match` arm sees them as that branch's condition left them, exactly as
/// a closure written inside an `if ($c)` block does.  The scope is only
/// copied and narrowed when the branch holds something
/// [`ClosureFinder`] reports.
fn walk_closures_in_branch<'b>(
    branch: &'b Expression<'b>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    narrow: impl FnOnce(&mut ScopeState),
) {
    let Some(last_closure_end) = last_closure_end(branch) else {
        return;
    };
    let mut branch_scope = outer_scope.clone();
    narrow(&mut branch_scope);
    walk_closures_in_expr(branch, &branch_scope, ctx, None);

    // A closure or anonymous class puts the scope it was walked in back
    // just past its end.  When it is the last thing in the branch, that
    // lands outside the branch, where the narrowing no longer holds: the
    // `$c` in `f($c && fn () => 1, $c)` is not proven truthy.
    let restore = last_closure_end + 1;
    if restore >= branch.span().end.offset {
        record_scope_snapshot(restore, outer_scope);
    }
}

/// Narrow `scope` by what `condition` proves when it is truthy, or by
/// what it proves when it is falsy.
fn narrow_by_condition<'b>(
    condition: &'b Expression<'b>,
    truthy: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if truthy {
        apply_condition_narrowing(condition, scope, ctx);
    } else {
        apply_condition_narrowing_inverse(condition, scope, ctx);
    }
}

/// Where the last thing in `expr` that [`walk_closures_in_expr`] walks a
/// body of ends, or `None` when there is no such thing.
fn last_closure_end<'b>(expr: &'b Expression<'b>) -> Option<u32> {
    let mut last_end = None;
    mago_syntax::walker::Walker::walk_expression(&ClosureFinder, expr, &mut last_end);
    last_end
}

/// Records where the last closure, arrow function or anonymous class it
/// reaches ends, without descending into one.  These are everything
/// [`walk_closures_in_expr`] walks a body of; a branch holding none of
/// them has nothing to walk.
struct ClosureFinder;

impl ClosureFinder {
    fn found(end: u32, last_end: &mut Option<u32>) {
        *last_end = Some(last_end.map_or(end, |last| last.max(end)));
    }
}

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Option<u32>> for ClosureFinder {
    crate::ast_walk::iterative_binary_walk!(Option<u32>);

    fn walk_closure(&self, closure: &'ast Closure<'arena>, last_end: &mut Option<u32>) {
        Self::found(closure.span().end.offset, last_end);
    }

    fn walk_arrow_function(&self, arrow: &'ast ArrowFunction<'arena>, last_end: &mut Option<u32>) {
        Self::found(arrow.span().end.offset, last_end);
    }

    fn walk_anonymous_class(&self, anon: &'ast AnonymousClass<'arena>, last_end: &mut Option<u32>) {
        Self::found(anon.right_brace.end.offset, last_end);
    }
}

/// Handle a call expression: infer callable parameter types from the
/// function/method signature and pass them when walking closure arguments.
pub(crate) fn walk_closures_in_call<'b>(
    call: &'b Call<'b>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let arguments = match call {
        Call::Function(fc) => {
            // Recurse into the function expression (for closures in
            // chained calls like `$fn()($anotherClosure)`).  An
            // immediately invoked closure's parameters receive the call's
            // arguments.
            match crate::parser::invoked_closure_literal(fc.function) {
                Some(literal) => {
                    let args = immediately_invoked_arg_types(&fc.argument_list, outer_scope, ctx);
                    let inferred = (!args.is_empty()).then_some(args.as_slice());
                    walk_closure_literal(literal, outer_scope, ctx, inferred, ClosureRun::Here);
                }
                None => walk_closures_in_expr(fc.function, outer_scope, ctx, None),
            }
            &fc.argument_list.arguments
        }
        Call::Method(mc) => {
            return walk_closures_in_member_chain(mc.object, Some(call), outer_scope, ctx);
        }
        Call::NullSafeMethod(mc) => {
            return walk_closures_in_member_chain(mc.object, Some(call), outer_scope, ctx);
        }
        Call::StaticMethod(sc) => {
            walk_closures_in_expr(sc.class, outer_scope, ctx, None);
            &sc.argument_list.arguments
        }
    };
    walk_closures_in_call_args(arguments, Some(call), outer_scope, ctx);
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
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut links = vec![call];
    let mut base = object;
    while let Some((receiver, call)) = member_link(base) {
        links.push(call);
        base = receiver;
    }

    // `(function () { … })->call($obj)` runs the closure with `$this`
    // rebound, and only a literal closure receiver can be rebound, so only
    // the link on the base can do it.
    let rebound = match links.last() {
        Some(Some(call @ Call::Method(mc))) => {
            closure_receiver_scope(call, outer_scope, ctx).map(|scope| (mc, scope))
        }
        _ => None,
    };
    match rebound {
        Some((mc, (call_scope, run))) => {
            walk_closure_literal(
                crate::parser::unwrap_parens(base),
                &call_scope,
                ctx,
                None,
                run,
            );
            // Only the closure runs with `$this` rebound: the arguments,
            // the new `$this` among them, are read in the scope around the
            // call.
            record_scope_snapshot(mc.argument_list.span().start.offset, outer_scope);
        }
        None => walk_closures_in_expr(base, outer_scope, ctx, None),
    }

    for call in links.iter().rev().flatten() {
        let arguments = match call {
            Call::Method(mc) => &mc.argument_list.arguments,
            Call::NullSafeMethod(mc) => &mc.argument_list.arguments,
            Call::Function(_) | Call::StaticMethod(_) => continue,
        };
        walk_closures_in_call_args(arguments, Some(call), outer_scope, ctx);
    }
}

/// Walk the arguments of a call expression.  A closure or arrow function
/// passed to `call` gets the parameter types the callee's signature gives
/// it, so untyped parameters get the correct types, and a
/// `@param-closure-this` on the parameter receiving it rebinds its `$this`.
pub(crate) fn walk_closures_in_call_args<'b>(
    arguments: &'b TokenSeparatedSequence<'b, Argument<'b>>,
    call: Option<&Call<'b>>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut next_positional = 0;
    for (arg_idx, arg) in arguments.iter().enumerate() {
        let (arg_expr, selector) = arg_expr_and_selector(arg, &mut next_positional);
        if let Some(entries) = call.and_then(|call| {
            crate::laravel::eager_callback_arguments(call, arg_idx, outer_scope, ctx)
        }) {
            for entry in entries {
                walk_closures_in_expr(entry.expression, outer_scope, ctx, Some(&entry.parameters));
            }
            continue;
        }
        match arg_expr {
            Expression::Closure(_) | Expression::ArrowFunction(_) => {
                walk_closure_argument(arg_expr, arg_idx, &selector, call, outer_scope, ctx);
            }
            _ => {
                walk_closures_in_expr(arg_expr, outer_scope, ctx, None);
            }
        }
    }
}

/// Walk the closure or arrow function literal `arg_expr`, which `call` is
/// handed as argument `arg_idx`.
pub(super) fn walk_closure_argument<'b>(
    arg_expr: &'b Expression<'b>,
    arg_idx: usize,
    selector: &ArgSelector,
    call: Option<&Call<'b>>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let inferred = call.map_or_else(Vec::new, |call| {
        infer_callable_params_for_call(call, arg_idx, outer_scope, ctx)
    });
    let rebound =
        call.and_then(|call| closure_argument_scope(call, arg_idx, arg_expr, outer_scope, ctx));
    let run = call.map_or(ClosureRun::Later, |call| {
        closure_argument_run(call, selector, arg_expr, outer_scope, ctx)
    });
    walk_closure_literal(
        arg_expr,
        rebound.as_ref().unwrap_or(outer_scope),
        ctx,
        if inferred.is_empty() {
            None
        } else {
            Some(&inferred)
        },
        run,
    );
    if rebound.is_some() {
        // The arguments after the closure read the enclosing
        // `$this`, not the one it was rebound to.
        record_scope_snapshot(arg_expr.span().end.offset + 1, outer_scope);
    }
}

/// Walk the closures among the partial arguments of an anonymous class's
/// constructor call.
pub(crate) fn walk_closure_in_partial_call_args<'b>(
    arguments: &'b TokenSeparatedSequence<'b, PartialArgument<'b>>,
    outer_scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    for arg_expr in arguments.iter().filter_map(PartialArgument::value) {
        walk_closures_in_expr(arg_expr, outer_scope, ctx, None);
    }
}
