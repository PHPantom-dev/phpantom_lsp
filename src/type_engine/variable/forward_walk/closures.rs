use super::*;

use std::cell::RefCell;

use mago_span::HasSpan;

use crate::atom::bytes_to_str;
use crate::php_type::PhpType;

// ─── Closure return edges ───────────────────────────────────────────────────
//
// The branch merge drops a branch that returns, because such a branch does
// not reach the statement after the `if`.  The end of a closure body is not
// that statement: a by-reference capture written on a path that returns
// early is visible to the caller all the same.  So a `return` records the
// state it leaves with in the walk's innermost return frame (see
// [`WalkFlow::return_edges`]), and the walk that opened the frame folds
// those states into the body's exit state.

/// What one entry of a walk's return-edge stack is doing.
pub(crate) enum ReturnFrame {
    /// Accumulates the states that `return` out of the body being walked.
    /// `None` until the first `return` is seen.
    ///
    /// Boxed because a `ScopeState` is far larger than the other variant,
    /// and the stack holds one frame per body being walked rather than one
    /// per statement, so the indirection is paid once per closure.
    Open(Option<Box<ScopeState>>),
    /// Collects what one variable holds at each `return` out of the body,
    /// in source order.
    Reads(crate::atom::Atom, Vec<ResolvedType>),
    /// A nested body's returns say nothing about the body outside it.
    Barrier,
}

/// Closes the frame [`push_return_frame`] opened.
///
/// Dropping the guard without calling [`Self::finish`] (a panic in the
/// walk) still pops the frame, so the frames of the bodies around it stay
/// aligned with the walk that owns them.
pub(crate) struct ReturnFrameGuard<'f> {
    flow: &'f WalkFlow,
    open: bool,
    /// The body is another function's, so it also holds a barrier on the
    /// throw frames (see [`push_throw_barrier`]).
    throw_barrier: bool,
}

impl ReturnFrameGuard<'_> {
    /// Close the frame and return the state its `return`s carried out, or
    /// `None` when the body has no reachable `return`.
    pub(crate) fn finish(mut self) -> Option<ScopeState> {
        self.open = false;
        match self.flow.return_edges.borrow_mut().pop() {
            Some(ReturnFrame::Open(state)) => state.map(|s| *s),
            _ => None,
        }
    }

    /// Close a frame [`push_return_reads`] opened and return the types its
    /// variable held at each `return`, one reading after another.
    pub(crate) fn finish_reads(mut self) -> Vec<ResolvedType> {
        self.open = false;
        match self.flow.return_edges.borrow_mut().pop() {
            Some(ReturnFrame::Reads(_, types)) => types,
            _ => Vec::new(),
        }
    }
}

impl Drop for ReturnFrameGuard<'_> {
    fn drop(&mut self) {
        if self.open {
            self.flow.return_edges.borrow_mut().pop();
        }
        if self.throw_barrier {
            self.flow.throw_edges.borrow_mut().pop();
        }
    }
}

/// Open a frame for a closure body about to be walked for its by-reference
/// captures.
pub(crate) fn push_return_frame(flow: &WalkFlow) -> ReturnFrameGuard<'_> {
    flow.return_edges.borrow_mut().push(ReturnFrame::Open(None));
    ReturnFrameGuard {
        flow,
        open: true,
        throw_barrier: push_throw_barrier(flow),
    }
}

/// Open a frame for the `return`s of a `try` statement, which run its
/// `finally` block on their way out of the body being walked.
///
/// Unlike [`push_return_frame`] the statements walked under it belong to
/// the same body, so what they throw still reaches the `try` around them.
pub(crate) fn push_try_return_frame(flow: &WalkFlow) -> ReturnFrameGuard<'_> {
    flow.return_edges.borrow_mut().push(ReturnFrame::Open(None));
    ReturnFrameGuard {
        flow,
        open: true,
        throw_barrier: false,
    }
}

/// Open a frame that reads `var_name` at every `return` out of the body
/// about to be walked.
///
/// Unlike [`push_return_frame`], nothing else in the scope is kept: a
/// reader after one variable joins only the paths that say something
/// about it, where a join of whole scopes would let a path that never
/// touched the variable erase what the others assigned.
pub(crate) fn push_return_reads<'f>(flow: &'f WalkFlow, var_name: &str) -> ReturnFrameGuard<'f> {
    flow.return_edges
        .borrow_mut()
        .push(ReturnFrame::Reads(crate::atom::atom(var_name), Vec::new()));
    ReturnFrameGuard {
        flow,
        open: true,
        throw_barrier: push_throw_barrier(flow),
    }
}

/// Lifts the barrier [`suspend_return_edges`] put in place.
pub(crate) struct ReturnEdgeBarrierGuard<'f> {
    flow: &'f WalkFlow,
    pushed: bool,
    throw_barrier: bool,
    /// The jumps of the body around the nested one, set aside while the
    /// nested one is walked.
    outer_gotos: GotoEdges,
}

impl Drop for ReturnEdgeBarrierGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut gotos) = self.flow.gotos.try_borrow_mut() {
            *gotos = std::mem::take(&mut self.outer_gotos);
        }
        if self.pushed {
            self.flow.return_edges.borrow_mut().pop();
        }
        if self.throw_barrier {
            self.flow.throw_edges.borrow_mut().pop();
        }
    }
}

/// Stop `return`s from reaching the enclosing closure's frame for the
/// lifetime of the returned guard.
///
/// A nested body — another closure, or an anonymous class method — walked
/// on the same [`WalkFlow`] has `return`s that belong to it rather than to
/// whatever closure is being walked further out.  Its throws likewise
/// leave it, not the `try` the walk around it is in, and its labels are
/// its own, so its `goto`s and those of the body around it never meet.
pub(crate) fn suspend_return_edges(flow: &WalkFlow) -> ReturnEdgeBarrierGuard<'_> {
    let mut frames = flow.return_edges.borrow_mut();
    // Nothing to shield when no frame is collecting.
    let pushed = !frames.is_empty();
    if pushed {
        frames.push(ReturnFrame::Barrier);
    }
    drop(frames);
    ReturnEdgeBarrierGuard {
        flow,
        pushed,
        throw_barrier: push_throw_barrier(flow),
        outer_gotos: std::mem::take(&mut *flow.gotos.borrow_mut()),
    }
}

/// Record the state a `return` carries out of the body being walked.
pub(crate) fn record_return_edge(flow: &WalkFlow, scope: &ScopeState) {
    if scope.unreachable {
        return;
    }
    match flow.return_edges.borrow_mut().last_mut() {
        Some(ReturnFrame::Open(Some(accumulated))) => accumulated.merge_branch(scope),
        Some(ReturnFrame::Open(state)) => *state = Some(Box::new(scope.clone())),
        Some(ReturnFrame::Reads(var_name, types)) => {
            types.extend(scope.get(var_name.as_str()).iter().cloned());
        }
        Some(ReturnFrame::Barrier) | None => {}
    }
}

// ─── Closure return values ──────────────────────────────────────────────────

/// The values the `return`s of the body read by
/// [`walk_closure_body_exits`] or [`body_return_values`] carry.
///
/// A `return` is matched to the body by its offset rather than by a frame
/// on [`WalkFlow::return_edges`]: a `try … finally` collects the returns
/// inside it into a frame of its own, and a nested closure walked on the
/// same flow has returns of its own, but neither changes which statements
/// belong to the body.
#[derive(Default)]
pub(crate) struct ReturnValues {
    /// Where each of the body's own `return` statements starts, ascending.
    own: Vec<u32>,
    /// What each `return` the walk reached carried, by statement offset:
    /// `None` for a bare `return;`. A loop body walked again to converge
    /// reaches its `return` again, and the later reading replaces the
    /// earlier one.
    reached: Vec<(u32, Option<Vec<ResolvedType>>)>,
    /// Where each of the body's own `yield` expressions starts, ascending.
    own_yields: Vec<u32>,
    /// What each `yield` the walk reached hands out, by offset, read with
    /// the scope at the `yield`.  A re-walked loop body replaces the
    /// earlier reading, as for `reached`.
    yielded: Vec<(u32, YieldReading)>,
}

/// What one `yield` hands out, read where it runs: the key and value of
/// `yield $k => $v` (no key for a bare `yield $v`, no value for `yield`),
/// or the iterable `yield from` delegates to as the value.
#[derive(Clone)]
pub(crate) struct YieldReading {
    pub key: Option<Vec<ResolvedType>>,
    pub value: Option<Vec<ResolvedType>>,
}

impl ReturnValues {
    /// Nothing reached yet of the `return`s `statements` make themselves.
    fn of_returns<'b>(statements: impl Iterator<Item = &'b Statement<'b>>) -> Self {
        let mut own = Vec::new();
        crate::return_collection::collect_returns(statements, &mut own);
        let mut own: Vec<u32> = own
            .into_iter()
            .map(|(_, _, _, stmt_start)| stmt_start as u32)
            .collect();
        own.sort_unstable();
        Self {
            own,
            ..Self::default()
        }
    }
}

/// Record the value `ret` carries out of the body being read for its
/// returns, when it is one of that body's own.
pub(crate) fn record_return_value(ret: &Return<'_>, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let Some(values) = &ctx.flow.return_values else {
        return;
    };
    let offset = ret.r#return.span.start.offset;
    if scope.unreachable || values.borrow().own.binary_search(&offset).is_err() {
        return;
    }
    let value = ret.value.map(|val| resolve_rhs_with_scope(val, scope, ctx));
    let mut values = values.borrow_mut();
    match values.reached.iter_mut().find(|(at, _)| *at == offset) {
        Some((_, previous)) => *previous = value,
        None => values.reached.push((offset, value)),
    }
}

/// Record what `yield_expr` hands out, when it is one of the body being
/// read for its exits.  `scope` is the scope where the `yield` runs, after
/// its operands.
pub(crate) fn record_yield(yield_expr: &Yield<'_>, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let Some(values) = &ctx.flow.return_values else {
        return;
    };
    let offset = yield_expr.span().start.offset;
    if scope.unreachable || values.borrow().own_yields.binary_search(&offset).is_err() {
        return;
    }
    let read = |expr: &Expression<'_>| resolve_rhs_with_scope(expr, scope, ctx);
    let reading = match yield_expr {
        Yield::Value(value) => YieldReading {
            key: None,
            value: value.value.map(read),
        },
        Yield::Pair(pair) => YieldReading {
            key: Some(read(pair.key)),
            value: Some(read(pair.value)),
        },
        Yield::From(from) => YieldReading {
            key: None,
            value: Some(read(from.iterator)),
        },
    };
    let mut values = values.borrow_mut();
    match values.yielded.iter_mut().find(|(at, _)| *at == offset) {
        Some((_, previous)) => *previous = reading,
        None => values.yielded.push((offset, reading)),
    }
}

/// How control leaves a closure body, as [`walk_closure_body_exits`]
/// found it.
pub(crate) struct ClosureBodyExits {
    /// The value each reachable `return` carries, in source order: `None`
    /// for a bare `return;`, and an empty list for a value nothing
    /// resolves.
    pub returns: Vec<Option<Vec<ResolvedType>>>,
    /// What each `yield` the walk reached hands out, by the offset the
    /// `yield` starts at, ascending.
    pub yields: Vec<(u32, YieldReading)>,
    /// Whether some path runs off the end of the body.
    pub falls_through: bool,
    /// The scope the body leaves at its end.
    pub scope: ScopeState,
}

/// Walk `closure`'s body from `scope`, which holds its captures and
/// parameters, and report every way control leaves it.
///
/// A transient read, like [`resolve_in_method_body`]: it records no scope
/// snapshots, and runs on a flow of its own so no frame of the walk around
/// it sees the body's returns.
pub(crate) fn walk_closure_body_exits(
    closure: &Closure<'_>,
    mut scope: ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> ClosureBodyExits {
    let mut own_yields = Vec::new();
    crate::parser::for_each_own_yield(closure.body.statements.iter(), |y| {
        own_yields.push(y.span().start.offset);
    });
    own_yields.sort_unstable();
    let flow = WalkFlow {
        return_values: Some(RefCell::new(ReturnValues {
            own_yields,
            ..ReturnValues::of_returns(closure.body.statements.iter())
        })),
        ..WalkFlow::default()
    };
    let walk_ctx = ForwardWalkCtx {
        flow: &flow,
        cursor_offset: u32::MAX,
        ..ctx.fresh()
    };

    let _suspend = suspend_snapshot_recording();
    walk_body_forward(closure.body.statements.iter(), &mut scope, &walk_ctx);
    let falls_through = !scope.unreachable
        && !branch_exits_stmts(closure.body.statements.iter(), &scope, &walk_ctx);

    let (mut reached, mut yields) = flow
        .return_values
        .map(RefCell::into_inner)
        .map(|values| (values.reached, values.yielded))
        .unwrap_or_default();
    reached.sort_unstable_by_key(|(at, _)| *at);
    yields.sort_unstable_by_key(|(at, _)| *at);
    ClosureBodyExits {
        returns: reached.into_iter().map(|(_, value)| value).collect(),
        yields,
        falls_through,
        scope,
    }
}

/// The value each `return` of the function or method `body` carries, by
/// where the statement starts: `None` for a bare `return;`, and an empty
/// list for a value nothing resolves.  A `return` no path reaches is left
/// out.
///
/// One walk answers for all of them, where asking at each position would
/// walk the body up to it once per `return`.
pub(crate) fn body_return_values(
    body: FunctionLikeBody<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<(u32, Option<Vec<ResolvedType>>)> {
    let flow = WalkFlow {
        return_values: Some(RefCell::new(ReturnValues::of_returns(
            body.block.statements.iter(),
        ))),
        ..WalkFlow::default()
    };
    walk_whole_body(
        body,
        &ForwardWalkCtx {
            flow: &flow,
            ..ctx.clone()
        },
    );
    flow.return_values
        .map(|values| values.into_inner().reached)
        .unwrap_or_default()
}

// ─── Closure handling ───────────────────────────────────────────────────────

/// Seed a closure's own scope with what it captures from the scope it is
/// written in: `$this` unless the closure is static or that scope has none,
/// the `use (…)` variables, and the state recorded against paths read
/// through either of them.
///
/// The paths matter as much as the variables themselves.  A guard above
/// the closure records what it proved under the spelling it tested —
///
/// ```php
/// if ($param->type === null) { continue; }
/// $pairs = array_map(static fn () => new Pair($param->type), $xs);   // still non-null
/// ```
///
/// — so a closure scope that carries `$param` but not `$param->type` makes
/// the body fall back to the declaration and report the `null` the guard
/// has already ruled out.  A body that may run later forgets the writable
/// paths again (see [`ClosureRun::Later`]).
pub(crate) fn seed_closure_captures(
    closure_scope: &mut ScopeState,
    outer: &ScopeState,
    closure: &Closure<'_>,
) {
    let carry_paths_through = |root: &str, closure_scope: &mut ScopeState| {
        for key in outer.locals.compound_keys() {
            if crate::type_engine::type_ops::condition_facts::key_reads_variable(key.as_str(), root)
                && let Some(types) = outer.locals.get(key)
            {
                closure_scope.set(key.as_str(), types.clone());
                closure_scope.copy_native_bound(key.as_str(), outer);
            }
        }
    };

    // PHP closures implicitly capture `$this` from the enclosing class
    // method.  A static closure has none, whatever the code around it has,
    // and neither does one written where there is none, unless a callee
    // binds one (see `rebind_this`, which `outer` then comes from).
    closure_scope.bound_scope = outer.bound_scope.clone();
    if closure.r#static.is_some() || outer.without_this {
        closure_scope.without_this = true;
    } else {
        let this_types = outer.get("$this");
        if !this_types.is_empty() {
            closure_scope.set("$this", this_types.to_vec());
            closure_scope.rebound_this = outer.rebound_this;
            carry_paths_through("$this", closure_scope);
        }
    }

    let Some(use_clause) = closure.use_clause.as_ref() else {
        return;
    };
    for use_var in use_clause.variables.iter() {
        let var_name = bytes_to_str(use_var.variable.name).to_string();
        let from_outer = outer.get(&var_name);
        if !from_outer.is_empty() {
            closure_scope.set(&var_name, from_outer.to_vec());
            closure_scope.copy_native_bound(&var_name, outer);
        } else if outer.contains(&var_name) {
            closure_scope.set_empty(&var_name);
        } else if use_var.ampersand.is_some() {
            // Capturing an undefined variable by reference auto-vivifies
            // it as `null` in the defining scope, so the closure starts
            // out seeing that value too.
            closure_scope.set(
                &var_name,
                vec![ResolvedType::from_type_string(PhpType::null())],
            );
        }
        carry_paths_through(&var_name, closure_scope);
    }
}

/// When a closure or arrow function runs, measured from where it is
/// written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ClosureRun {
    /// Invoked on the spot, exactly once: `(function () { … })()`.
    Here,
    /// Run by the call it is handed to before that call returns, any number
    /// of times: `array_map(fn () => …, $xs)`, `Closure::call()`, `|>`.
    DuringCall,
    /// Kept to run whenever its holder decides, which may be after the code
    /// below it has written to the objects it captured.
    Later,
}

/// The property reads in a closure or arrow function body.
///
/// An anonymous class's members have a `$this` of their own, so their reads
/// are not reads of what the body captured.
struct PropertyReads;

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Vec<&'ast Expression<'arena>>>
    for PropertyReads
{
    crate::ast_walk::iterative_binary_walk!(Vec<&'ast Expression<'arena>>);

    fn walk_in_expression(
        &self,
        expr: &'ast Expression<'arena>,
        reads: &mut Vec<&'ast Expression<'arena>>,
    ) {
        if matches!(
            expr,
            Expression::Access(Access::Property(_) | Access::NullSafeProperty(_))
        ) {
            reads.push(expr);
        }
    }

    fn walk_anonymous_class(
        &self,
        _: &'ast AnonymousClass<'arena>,
        _: &mut Vec<&'ast Expression<'arena>>,
    ) {
    }
}

/// Forget what `scope`, the scope a body that may run later starts from,
/// records about the writable properties the body reads.
///
/// A closure captures an object by handle, so a property the code around
/// it narrowed can be written again before the closure runs:
///
/// ```php
/// if ($holder->value === null) { return 0; }
/// $length = fn () => strlen($holder->value);   // ?string, not string
/// $holder->value = null;
/// ```
///
/// A readonly property is written once, so what was proved about it holds
/// whenever the body runs.  A path through a writable property is
/// forgotten along with everything read through it.
fn forget_writable_property_reads(
    reads: &[&Expression<'_>],
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let has_proofs = !scope.proofs().is_empty();
    if reads.is_empty() || (!has_proofs && scope.locals.compound_keys().next().is_none()) {
        return;
    }
    let mut stale = Vec::new();
    for read in reads {
        let (object, property) = match read {
            Expression::Access(Access::Property(pa)) => (pa.object, &pa.property),
            Expression::Access(Access::NullSafeProperty(pa)) => (pa.object, &pa.property),
            _ => continue,
        };
        let Some(key) = crate::type_engine::type_ops::condition_facts::expr_to_subject_key(read)
        else {
            continue;
        };
        let recorded = has_proofs
            || scope.locals.compound_keys().any(|k| {
                k.as_str() == key
                    || crate::type_engine::type_ops::condition_facts::key_reads_variable(k, &key)
            });
        if !recorded || stale.contains(&key) {
            continue;
        }
        let readonly = match property {
            ClassLikeMemberSelector::Identifier(ident) => {
                property_is_readonly(object, bytes_to_str(ident.value), scope, ctx)
            }
            _ => false,
        };
        if !readonly {
            stale.push(key);
        }
    }
    // A path goes back to what its declaration promises rather than out of
    // the scope: with no entry at all, a read of `$this->prop` in the body
    // would find the assignment above the closure by scanning back.
    for key in &stale {
        scope.remove(key);
        scope.invalidate_dependent_keys(key);
        let declared = super::cond_narrowing::declared_key_type(key, scope, ctx);
        if !declared.is_empty() {
            scope.set(key, declared);
        }
    }
}

/// Whether `name` is a readonly property on every class `object` may hold.
fn property_is_readonly(
    object: &Expression<'_>,
    name: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let classes = super::by_ref::receiver_classes(object, scope, ctx);
    !classes.is_empty()
        && classes.iter().all(|class| {
            let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
                class,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            );
            merged
                .get_property(name)
                .is_some_and(|p| !p.is_static && (p.is_readonly || merged.is_readonly))
        })
}

/// Forget what `scope` records about the writable properties `closure`'s
/// body reads, unless it runs before anything else can write them.
fn forget_writable_property_reads_in_closure(
    closure: &Closure<'_>,
    run: ClosureRun,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if run != ClosureRun::Later {
        return;
    }
    let mut reads = Vec::new();
    for stmt in closure.body.statements.iter() {
        mago_syntax::walker::Walker::walk_statement(&PropertyReads, stmt, &mut reads);
    }
    forget_writable_property_reads(&reads, scope, ctx);
}

/// The scope to enter the closure literal `mc` is called on from, and when
/// it runs, or `None` when `mc` does not rebind it.
///
/// `Closure::call()` runs the closure with `$this` bound to its first
/// argument, so the closure captures that instead of the enclosing
/// `$this`, along with nothing recorded against the old one.  `bindTo()`
/// gives it a scope to run in later.
pub(crate) fn closure_receiver_scope(
    call: &Call<'_>,
    outer: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<(ScopeState, ClosureRun)> {
    let Call::Method(mc) = call else {
        return None;
    };
    let ClassLikeMemberSelector::Identifier(ident) = &mc.method else {
        return None;
    };
    if !bytes_to_str(ident.value).eq_ignore_ascii_case("call") {
        return closure_bind_scope(call, mc.object, outer, ctx)
            .map(|scope| (scope, ClosureRun::Later));
    }
    if !is_bindable_closure(crate::parser::unwrap_parens(mc.object)) {
        return None;
    }
    let new_this = mc.argument_list.arguments.first()?.value();
    let bound = resolve_rhs_with_scope(new_this, outer, ctx);
    if bound.is_empty() {
        return None;
    }
    Some((rebind_this(outer, bound), ClosureRun::DuringCall))
}

/// The scope to enter the closure `literal` from when `call` is the
/// `Closure::bind()` or `bindTo()` that gives it a class to run in.
fn closure_bind_scope(
    call: &Call<'_>,
    literal: &Expression<'_>,
    outer: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ScopeState> {
    let bound = with_resolution_ctx(outer, ctx, |rctx| {
        crate::type_engine::variable::closure_resolution::closure_bind_scope_of(call, literal, rctx)
    })?;
    let mut scope = outer.clone();
    scope.bound_scope = Some(bound.into());
    Some(scope)
}

/// The scope to enter the closure `literal`, argument `arg_idx` of `call`,
/// from when the call binds it.
pub(crate) fn closure_argument_scope(
    call: &Call<'_>,
    arg_idx: usize,
    literal: &Expression<'_>,
    outer: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ScopeState> {
    if let Some(scope) = closure_bind_scope(call, literal, outer, ctx) {
        return Some(scope);
    }
    if !matches!(
        literal,
        Expression::Closure(_) | Expression::ArrowFunction(_)
    ) {
        return None;
    }
    let bound = closure_this_argument_types(call, arg_idx, outer, ctx)?;
    if is_bindable_closure(literal) {
        return Some(rebind_this(outer, bound));
    }
    // A static closure has no `$this`, but still runs in the class's scope.
    let mut scope = outer.clone();
    scope.bound_scope = Some(bound.into());
    Some(scope)
}

/// Whether `expr` is a closure or arrow function literal a callee can bind
/// `$this` in: any but a static one, which has no `$this`.
pub(crate) fn is_bindable_closure(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Closure(closure) => closure.r#static.is_none(),
        Expression::ArrowFunction(arrow) => arrow.r#static.is_none(),
        _ => false,
    }
}

/// Take `$this` out of `scope`, which a static arrow function's body
/// starts from: it has no `$this`, whatever the code around it has.
fn drop_this(scope: &mut ScopeState) {
    scope.remove("$this");
    scope.invalidate_dependent_keys("$this");
    scope.rebound_this = false;
    scope.without_this = true;
}

/// Seed `scope`, the scope around `arrow`, as the scope its body starts in:
/// its parameters (from `inferred` where they are untyped), no `$this`
/// when it is static, and nothing proved about the writable properties it
/// reads when it may run later.
pub(crate) fn enter_arrow_function_scope(
    arrow: &ArrowFunction<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred: Option<&[PhpType]>,
    run: ClosureRun,
) {
    if arrow.r#static.is_some() {
        drop_this(scope);
    }
    if run == ClosureRun::Later {
        let mut reads = Vec::new();
        mago_syntax::walker::Walker::walk_expression(&PropertyReads, arrow.expression, &mut reads);
        forget_writable_property_reads(&reads, scope, ctx);
    }
    let filtered_inferred = filter_resolvable_inferred_params(inferred.unwrap_or(&[]), ctx);
    seed_closure_params(
        scope,
        &arrow.parameter_list,
        arrow.span().start.offset,
        &filtered_inferred,
        ctx,
    );
}

/// What the callee binds `$this` to in a closure passed as argument
/// `arg_idx` of `call`, or `None` when the parameter receiving it does not
/// carry `@param-closure-this`.
pub(crate) fn closure_this_argument_types(
    call: &Call<'_>,
    arg_idx: usize,
    outer: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    with_resolution_ctx(outer, ctx, |rctx| {
        crate::type_engine::variable::closure_resolution::closure_this_for_argument(
            call, arg_idx, rctx,
        )
    })
}

/// `answer`, given a context that reads its variables from `scope`.
fn with_resolution_ctx<T>(
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    answer: impl FnOnce(&crate::type_engine::resolver::ResolutionCtx<'_>) -> T,
) -> T {
    let scope_resolver = |var_name: &str| -> Vec<ResolvedType> {
        scope
            .locals
            .get(&crate::atom::atom(var_name))
            .cloned()
            .unwrap_or_default()
    };
    let var_ctx = ctx.var_ctx_for_with_scope(
        "$__infer",
        ctx.cursor_offset,
        &scope_resolver,
        Some(scope.proofs()),
    );
    answer(&var_ctx.as_resolution_ctx())
}

/// `outer` with `$this` bound to `bound`, keeping nothing recorded
/// against the `$this` it replaces.  A closure written where there is no
/// `$this` has one once bound.
pub(crate) fn rebind_this(outer: &ScopeState, bound: Vec<ResolvedType>) -> ScopeState {
    let mut scope = outer.clone();
    scope.remove("$this");
    scope.invalidate_dependent_keys("$this");
    scope.bound_scope = Some(bound.as_slice().into());
    scope.set("$this", bound);
    scope.rebound_this = true;
    scope.without_this = false;
    scope
}

/// Try to enter a closure or arrow function if the cursor is inside one.
///
/// Returns `true` if the cursor was inside a closure and the scope was
/// updated accordingly.
pub(crate) fn try_enter_closure<'b>(
    stmt: &'b Statement<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    if let Statement::Expression(expr_stmt) = stmt {
        return try_enter_closure_expr(expr_stmt.expression, scope, ctx, None);
    }
    if let Statement::Return(ret) = stmt
        && let Some(val) = ret.value
    {
        return try_enter_closure_expr(val, scope, ctx, None);
    }
    // Closures/arrow functions can appear inside if/while/switch
    // conditions (e.g. `if (array_any($items, fn($x) => $x->...))`).
    // Recurse into these condition expressions so the forward walker
    // can enter the closure scope.
    if let Statement::If(if_stmt) = stmt {
        if try_enter_closure_expr(if_stmt.condition, scope, ctx, None) {
            return true;
        }
        // Also check elseif conditions for closures.
        match &if_stmt.body {
            IfBody::Statement(body) => {
                for ei in body.else_if_clauses.iter() {
                    if try_enter_closure_expr(ei.condition, scope, ctx, None) {
                        return true;
                    }
                }
            }
            IfBody::ColonDelimited(body) => {
                for ei in body.else_if_clauses.iter() {
                    if try_enter_closure_expr(ei.condition, scope, ctx, None) {
                        return true;
                    }
                }
            }
        }
    }
    if let Statement::While(while_stmt) = stmt
        && try_enter_closure_expr(while_stmt.condition, scope, ctx, None)
    {
        return true;
    }
    if let Statement::Switch(switch) = stmt {
        if try_enter_closure_expr(switch.expression, scope, ctx, None) {
            return true;
        }
        for case in switch.body.cases().iter() {
            if let Some(cond) = case.expression()
                && try_enter_closure_expr(cond, scope, ctx, None)
            {
                return true;
            }
        }
    }
    false
}

/// Enter the closure holding the cursor in the part of `stmt` that runs
/// after something else in it: a loop's head, or an echoed value.
///
/// Such a closure captures what ran before it (`do { $n = next(); } while
/// (check(fn() => $n->ok()));`), so `scope` is the one the walk of `stmt`
/// reached the cursor with, where [`try_enter_closure`] takes the scope
/// before the statement.
pub(crate) fn try_enter_closure_from_reached_scope<'b>(
    stmt: &'b Statement<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let mut enter = |expr: &'b Expression<'b>| {
        span_holds_cursor(expr, ctx) && try_enter_closure_expr(expr, scope, ctx, None)
    };
    match stmt {
        Statement::DoWhile(do_while) => enter(do_while.condition),
        Statement::Foreach(foreach) => enter(foreach.expression),
        Statement::For(for_stmt) => for_stmt
            .initializations
            .iter()
            .chain(for_stmt.conditions.iter())
            .chain(for_stmt.increments.iter())
            .any(|part| enter(part)),
        Statement::Echo(echo) => echo.values.iter().any(|value| enter(value)),
        Statement::EchoTag(echo) => echo.values.iter().any(|value| enter(value)),
        _ => false,
    }
}

/// Whether the cursor sits inside `closure`'s body.
fn closure_body_holds_cursor(closure: &Closure<'_>, ctx: &ForwardWalkCtx<'_>) -> bool {
    let body_span = closure.body.span();
    ctx.cursor_offset >= body_span.start.offset && ctx.cursor_offset <= body_span.end.offset
}

/// Whether the cursor sits inside `arrow`'s body expression.
fn arrow_body_holds_cursor(arrow: &ArrowFunction<'_>, ctx: &ForwardWalkCtx<'_>) -> bool {
    let body_span = arrow.expression.span();
    ctx.cursor_offset >= body_span.start.offset && ctx.cursor_offset <= body_span.end.offset
}

/// The scope a closure's body starts in, entered from `outer`.
///
/// Closures have an isolated scope in PHP, so this is a fresh one holding
/// what the closure captures and its parameters (typed from callable
/// inference when available).  A by-reference capture starts out on what
/// the body itself may have written to it, since the closure can run any
/// number of times before this run.  One invoked where it is written runs
/// exactly once, so its captures start out on the values they hold there.
/// One that may run later keeps nothing proved about the writable
/// properties it reads.
///
/// Every walker that enters a closure body starts from here, so hover,
/// completion and diagnostics see the same scope inside it.
pub(crate) fn closure_entry_scope<'b>(
    closure: &'b Closure<'b>,
    outer: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
    run: ClosureRun,
) -> ScopeState {
    let invoked_immediately = run == ClosureRun::Here;
    let mut closure_scope = ScopeState::new();
    seed_closure_captures(&mut closure_scope, outer, closure);
    forget_writable_property_reads_in_closure(closure, run, &mut closure_scope, ctx);
    if !invoked_immediately {
        widen_by_ref_captures_by_later_writes(closure, &mut closure_scope, outer, ctx);
    }

    // Filter out inferred params whose base type is unresolvable (e.g.
    // PHPStan pseudo-types like `collection-of<T>`) so they don't poison
    // the scope: the param simply isn't seeded.
    let inferred = inferred_params.unwrap_or(&[]);
    let filtered_inferred = filter_resolvable_inferred_params(inferred, ctx);
    seed_closure_params(
        &mut closure_scope,
        &closure.parameter_list,
        closure.span().start.offset,
        &filtered_inferred,
        ctx,
    );

    if !invoked_immediately {
        let captured = by_ref_captured_names(closure);
        seed_by_ref_capture_fixed_point(closure, &mut closure_scope, ctx, &captured);
    }
    closure_scope
}

/// Enter `closure` if the cursor is inside its body, from the scope
/// [`closure_entry_scope`] builds.
fn try_enter_closure_body<'b>(
    closure: &'b Closure<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
    run: ClosureRun,
) -> bool {
    if !closure_body_holds_cursor(closure, ctx) {
        return false;
    }
    let mut closure_scope = closure_entry_scope(closure, scope, ctx, inferred_params, run);

    {
        let _barrier = suspend_return_edges(ctx.flow);
        walk_body_forward(closure.body.statements.iter(), &mut closure_scope, ctx);
    }

    *scope = closure_scope;
    true
}

/// Resolve the scope at the cursor inside an arrow function's body.
///
/// Arrow functions inherit the enclosing scope, with their parameters
/// seeded on top (using callable inference when available), and without
/// `$this` when static (see [`enter_arrow_function_scope`]).  The body is
/// `return <expr>;`, so it writes and narrows what that statement would:
/// `fn () => $x = $this->make()` assigns `$x`, `fn () => ($x = f()) &&
/// $x->ok()` reads it back, and `fn ($x) => $x instanceof Foo &&
/// $x->bar()` reads a `Foo`.  The walk records the scope it reached the
/// cursor with, as `walk_body_forward` does for a statement.
///
/// Kept out of [`try_enter_closure_expr`], which recurses once per link of
/// a method chain: the scopes held here would otherwise grow every one of
/// those frames.
#[inline(never)]
fn enter_arrow_function_body<'b>(
    arrow: &'b ArrowFunction<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
    run: ClosureRun,
) {
    enter_arrow_function_scope(arrow, scope, ctx, inferred_params, run);
    let at_cursor = CursorScope::for_walk(ctx);
    let mut walked = scope.clone();
    process_assignment_expr(
        arrow.expression,
        &mut walked,
        &ctx.with_cursor_scope(Some(&at_cursor)),
    );
    let reached = at_cursor.take().unwrap_or(walked);
    // A closure nested in the body (an argument of a call inside it, say)
    // that holds the cursor has a scope of its own, entered from the scope
    // the walk reached it with.
    let mut nested = reached.clone();
    *scope = if try_enter_closure_expr(arrow.expression, &mut nested, ctx, None) {
        nested
    } else {
        reached
    };
}

/// Enter the closure holding the cursor among `call`'s arguments, with the
/// parameter types the callee's signature gives it.
fn try_enter_closure_in_call_args<'b>(
    call: &'b Call<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    // Check if any argument is a closure containing the cursor.
    // Infer callable parameter types from the function/method
    // signature so closure params get generic-substituted types
    // (mirroring the diagnostic path's walk_closures_in_call).
    let args = match call {
        Call::Function(fc) => &fc.argument_list,
        Call::Method(mc) => &mc.argument_list,
        Call::NullSafeMethod(mc) => &mc.argument_list,
        Call::StaticMethod(sc) => &sc.argument_list,
    };
    let mut next_positional = 0;
    for (arg_idx, arg) in args.arguments.iter().enumerate() {
        let (arg_expr, selector) = arg_expr_and_selector(arg, &mut next_positional);
        if let Some(entries) = crate::laravel::eager_callback_arguments(call, arg_idx, scope, ctx) {
            for entry in entries {
                if try_enter_closure_expr(entry.expression, scope, ctx, Some(&entry.parameters)) {
                    return true;
                }
            }
            continue;
        }
        let inferred = infer_callable_params_for_call(call, arg_idx, scope, ctx);
        let inferred_opt = if inferred.is_empty() {
            None
        } else {
            Some(inferred.as_slice())
        };
        let arg_span = arg_expr.span();
        let holds_cursor =
            ctx.cursor_offset >= arg_span.start.offset && ctx.cursor_offset <= arg_span.end.offset;
        let run = if holds_cursor {
            closure_argument_run(call, &selector, arg_expr, scope, ctx)
        } else {
            ClosureRun::Later
        };
        if holds_cursor
            && let Some(mut rebound) = closure_argument_scope(call, arg_idx, arg_expr, scope, ctx)
        {
            if try_enter_closure_literal(arg_expr, &mut rebound, ctx, inferred_opt, run) {
                *scope = rebound;
                return true;
            }
            continue;
        }
        if try_enter_closure_literal(arg_expr, scope, ctx, inferred_opt, run) {
            return true;
        }
    }
    false
}

/// Recursively search an expression for a closure/arrow function
/// containing the cursor.
///
/// The last sub-expression searched (a call's receiver, a property
/// access's object) is followed in a loop rather than by recursion, so a
/// generated fluent chain thousands of links long costs one stack frame.
pub(crate) fn try_enter_closure_expr<'b>(
    mut expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    mut inferred_params: Option<&[PhpType]>,
) -> bool {
    loop {
        match expr {
            Expression::Closure(_) | Expression::ArrowFunction(_) => {
                return try_enter_closure_literal(
                    expr,
                    scope,
                    ctx,
                    inferred_params,
                    ClosureRun::Later,
                );
            }
            // Recurse into sub-expressions that might contain closures.
            Expression::Parenthesized(inner) => {
                expr = inner.expression;
                inferred_params = None;
                continue;
            }
            Expression::Assignment(assignment) => {
                // A closure the cursor sits in has to be written on the
                // right-hand side, and only then is processing the assignment
                // first (so the left-hand side is in scope for it) worth
                // anything.  Every other cursor position would apply the
                // assignment a second time — `process_statement` walks it too
                // — and `$x = $x->format()` would resolve against the string
                // the first pass already stored rather than the object.
                let rhs_span = assignment.rhs.span();
                if ctx.cursor_offset < rhs_span.start.offset
                    || ctx.cursor_offset > rhs_span.end.offset
                {
                    return false;
                }
                // The same goes for a right-hand side the cursor sits in
                // that holds no closure: its writes (`[$j => $j++]`) must
                // land once, when `process_statement` walks it.
                let mut entered = scope.clone();
                process_assignment_expr(expr, &mut entered, ctx);
                if try_enter_closure_expr(assignment.rhs, &mut entered, ctx, None) {
                    *scope = entered;
                    return true;
                }
                return false;
            }
            Expression::Call(call) => {
                if let Call::Method(mc) = call
                    && let Some((mut call_scope, run)) = closure_receiver_scope(call, scope, ctx)
                    && try_enter_closure_literal(
                        crate::parser::unwrap_parens(mc.object),
                        &mut call_scope,
                        ctx,
                        None,
                        run,
                    )
                {
                    *scope = call_scope;
                    return true;
                }
                // An immediately invoked closure (`(function () { … })()`) is
                // the callee itself, and its parameters receive the call's
                // arguments.
                if let Call::Function(fc) = call {
                    let entered = match crate::parser::invoked_closure_literal(fc.function) {
                        Some(Expression::Closure(closure))
                            if closure_body_holds_cursor(closure, ctx) =>
                        {
                            let args = immediately_invoked_arg_types(&fc.argument_list, scope, ctx);
                            try_enter_closure_body(
                                closure,
                                scope,
                                ctx,
                                Some(&args),
                                ClosureRun::Here,
                            )
                        }
                        Some(Expression::Closure(_)) => false,
                        Some(literal @ Expression::ArrowFunction(arrow))
                            if arrow_body_holds_cursor(arrow, ctx) =>
                        {
                            let args = immediately_invoked_arg_types(&fc.argument_list, scope, ctx);
                            try_enter_closure_literal(
                                literal,
                                scope,
                                ctx,
                                Some(&args),
                                ClosureRun::Here,
                            )
                        }
                        _ => try_enter_closure_expr(
                            crate::parser::unwrap_parens(fc.function),
                            scope,
                            ctx,
                            None,
                        ),
                    };
                    if entered {
                        return true;
                    }
                }
                if try_enter_closure_in_call_args(call, scope, ctx) {
                    return true;
                }
                // A closure passed to an earlier call in a chain
                // (`$a->with(function () { … })->run()`) sits in the receiver.
                expr = match call {
                    Call::Method(mc) => mc.object,
                    Call::NullSafeMethod(mc) => mc.object,
                    Call::StaticMethod(sc) => sc.class,
                    Call::Function(_) => return false,
                };
                inferred_params = None;
                continue;
            }
            Expression::Access(access) => match access {
                Access::Property(pa) => {
                    expr = pa.object;
                    inferred_params = None;
                    continue;
                }
                Access::NullSafeProperty(pa) => {
                    expr = pa.object;
                    inferred_params = None;
                    continue;
                }
                _ => {}
            },
            Expression::Array(Array { elements, .. })
            | Expression::LegacyArray(LegacyArray { elements, .. }) => {
                return elements.iter().any(|elem| {
                    [
                        crate::parser::array_element_key(elem),
                        crate::parser::array_element_value(elem),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|part| try_enter_closure_expr(part, scope, ctx, None))
                });
            }
            Expression::Instantiation(inst) => {
                return inst.argument_list.as_ref().is_some_and(|args| {
                    args.arguments
                        .iter()
                        .any(|arg| try_enter_closure_expr(arg.value(), scope, ctx, None))
                });
            }
            // Only the constructor's arguments run in this scope: the class
            // body is its own.
            Expression::AnonymousClass(anon) => {
                return anon.argument_list.as_ref().is_some_and(|args| {
                    args.arguments
                        .iter()
                        .filter_map(PartialArgument::value)
                        .any(|arg| try_enter_closure_expr(arg, scope, ctx, None))
                });
            }
            Expression::UnaryPrefix(prefix) => {
                expr = prefix.operand;
                inferred_params = None;
                continue;
            }
            Expression::Throw(throw) => {
                expr = throw.exception;
                inferred_params = None;
                continue;
            }
            Expression::Clone(clone) => {
                expr = clone.object;
                inferred_params = None;
                continue;
            }
            Expression::Yield(r#yield) => {
                expr = match r#yield {
                    Yield::Value(value) => match value.value {
                        Some(value) => value,
                        None => return false,
                    },
                    Yield::Pair(pair) => {
                        if try_enter_closure_expr(pair.key, scope, ctx, None) {
                            return true;
                        }
                        pair.value
                    }
                    Yield::From(from) => from.iterator,
                };
                inferred_params = None;
                continue;
            }
            // A closure literal on the right of `|>` receives the piped
            // value.
            Expression::Pipe(pipe) => {
                if try_enter_closure_expr(pipe.input, scope, ctx, None) {
                    return true;
                }
                let literal = crate::parser::invoked_closure_literal(pipe.callable);
                let holds_cursor = match literal {
                    Some(Expression::Closure(closure)) => closure_body_holds_cursor(closure, ctx),
                    Some(Expression::ArrowFunction(arrow)) => arrow_body_holds_cursor(arrow, ctx),
                    _ => false,
                };
                if let Some(literal) = literal.filter(|_| holds_cursor) {
                    let piped = [handed_value_type(pipe.input, scope, ctx)];
                    return try_enter_closure_literal(
                        literal,
                        scope,
                        ctx,
                        Some(&piped),
                        ClosureRun::DuringCall,
                    );
                }
                // `$x |> f(?, fn ($v) => …)` hands the closure what the call
                // `f($x, fn ($v) => …)` would.
                if let Expression::PartialApplication(pa) =
                    crate::parser::unwrap_parens(pipe.callable)
                    && crate::call_args::with_piped_call(pa, pipe.input, |call| {
                        try_enter_closure_in_call_args(call, scope, ctx)
                    })
                {
                    return true;
                }
                expr = pipe.callable;
                inferred_params = None;
                continue;
            }
            // With no value for its placeholders, a partial application's
            // closures are entered without parameter types.
            Expression::PartialApplication(pa) => {
                if pa
                    .get_argument_list()
                    .arguments
                    .iter()
                    .filter_map(PartialArgument::value)
                    .any(|arg| try_enter_closure_expr(arg, scope, ctx, None))
                {
                    return true;
                }
                expr = match pa {
                    PartialApplication::Function(fa) => fa.function,
                    PartialApplication::Method(ma) => ma.object,
                    PartialApplication::StaticMethod(sma) => sma.class,
                };
                inferred_params = None;
                continue;
            }
            // The immediately indexed dispatch table
            // (`['a' => fn (X $x) => …][$name]`) writes its closures inside
            // the subscripted expression, so both halves are searched.
            Expression::ArrayAccess(aa) => {
                if try_enter_closure_expr(aa.array, scope, ctx, None) {
                    return true;
                }
                expr = aa.index;
                inferred_params = None;
                continue;
            }
            // A closure in a ternary branch, a `match` arm, or the right
            // operand of `&&` / `||` is entered from the scope that branch
            // runs under, as the diagnostic walk's `walk_closures_in_branch`
            // does.
            Expression::Conditional(cond) => {
                if span_holds_cursor(cond.condition, ctx) {
                    expr = cond.condition;
                } else if let Some(then_expr) = cond.then.filter(|e| span_holds_cursor(e, ctx)) {
                    return try_enter_closure_in_branch(then_expr, scope, ctx, |s| {
                        apply_condition_narrowing(cond.condition, s, ctx);
                    });
                } else {
                    return try_enter_closure_in_branch(cond.r#else, scope, ctx, |s| {
                        apply_condition_narrowing_inverse(cond.condition, s, ctx);
                    });
                }
                inferred_params = None;
                continue;
            }
            Expression::Match(m) => {
                if span_holds_cursor(m.expression, ctx) {
                    expr = m.expression;
                    inferred_params = None;
                    continue;
                }
                let Some(arm) = m
                    .arms
                    .iter()
                    .find(|arm| span_holds_cursor_in(arm.span(), ctx))
                else {
                    return false;
                };
                if let MatchArm::Expression(expr_arm) = arm
                    && !span_holds_cursor(expr_arm.expression, ctx)
                {
                    return expr_arm
                        .conditions
                        .iter()
                        .any(|condition| try_enter_closure_expr(condition, scope, ctx, None));
                }
                return try_enter_closure_in_branch(arm.expression(), scope, ctx, |s| {
                    apply_match_arm_body_narrowing(m, arm, s, ctx);
                });
            }
            Expression::Binary(bin) => {
                if !span_holds_cursor(bin.rhs, ctx) {
                    expr = bin.lhs;
                    inferred_params = None;
                    continue;
                }
                return match bin.operator {
                    BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => {
                        try_enter_closure_in_branch(bin.rhs, scope, ctx, |s| {
                            apply_condition_narrowing(bin.lhs, s, ctx);
                        })
                    }
                    BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => {
                        try_enter_closure_in_branch(bin.rhs, scope, ctx, |s| {
                            apply_condition_narrowing_inverse(bin.lhs, s, ctx);
                        })
                    }
                    _ => try_enter_closure_expr(bin.rhs, scope, ctx, None),
                };
            }
            _ => {}
        }
        return false;
    }
}

/// Enter `expr` as [`try_enter_closure_expr`] does, except that when it is
/// a closure or arrow function literal it runs as `run` says.
fn try_enter_closure_literal<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inferred_params: Option<&[PhpType]>,
    run: ClosureRun,
) -> bool {
    match expr {
        Expression::Closure(closure) => {
            try_enter_closure_body(closure, scope, ctx, inferred_params, run)
        }
        Expression::ArrowFunction(arrow) => {
            if !arrow_body_holds_cursor(arrow, ctx) {
                return false;
            }
            enter_arrow_function_body(arrow, scope, ctx, inferred_params, run);
            true
        }
        _ => try_enter_closure_expr(expr, scope, ctx, inferred_params),
    }
}

/// When the closure or arrow function `arg` passed to `call` runs.
///
/// Telling a callee that runs it during the call from one that keeps it
/// means resolving the callee, which only matters when the scope records
/// something about a property that a body run later would have to forget.
pub(crate) fn closure_argument_run(
    call: &Call<'_>,
    selector: &ArgSelector,
    arg: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> ClosureRun {
    let is_literal = matches!(arg, Expression::Closure(_) | Expression::ArrowFunction(_));
    let holds_property_facts =
        || !scope.proofs().is_empty() || scope.locals.compound_keys().any(|k| k.contains("->"));
    if is_literal
        && holds_property_facts()
        && call_invokes_arg_immediately(call, selector, scope, ctx)
    {
        ClosureRun::DuringCall
    } else {
        ClosureRun::Later
    }
}

fn span_holds_cursor(expr: &Expression<'_>, ctx: &ForwardWalkCtx<'_>) -> bool {
    span_holds_cursor_in(expr.span(), ctx)
}

fn span_holds_cursor_in(span: mago_span::Span, ctx: &ForwardWalkCtx<'_>) -> bool {
    ctx.cursor_offset >= span.start.offset && ctx.cursor_offset <= span.end.offset
}

/// Enter a closure in `branch` from the scope `narrow` leaves, keeping
/// `scope` untouched when the cursor is in no closure there (the caller
/// goes on to walk the statement from the unnarrowed scope).
fn try_enter_closure_in_branch<'b>(
    branch: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    narrow: impl FnOnce(&mut ScopeState),
) -> bool {
    let mut branch_scope = scope.clone();
    narrow(&mut branch_scope);
    if try_enter_closure_expr(branch, &mut branch_scope, ctx, None) {
        *scope = branch_scope;
        return true;
    }
    false
}

/// An expression inside an eager-loading array and its contextual parameters.
/// Non-callback expressions are retained so both walkers still visit them.
pub(crate) struct EagerCallbackArgument<'a> {
    /// The array key, value, or closure to visit.
    pub expression: &'a Expression<'a>,
    /// Parameters inferred for a direct constraint closure, if any.
    pub parameters: Vec<PhpType>,
}
