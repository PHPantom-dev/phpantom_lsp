//! The fixed-point walk shared by every loop statement.
//!
//! A loop body is re-walked until the types it assigns stop changing, so
//! that a variable whose type depends on an earlier iteration settles
//! instead of being read from the first pass alone.

use super::*;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

use crate::type_engine::type_ops::int_interval::widen_grown_ints;
use crate::type_engine::variable::rhs_resolution::widen_grown_strings;

/// Where in a loop iteration `walk_loop_body_to_fixed_point` is invoking
/// its seeding callback.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoopSeedPoint {
    /// Straight after a walk of the body, on the types that walk left
    /// behind.  This is where a `for` loop's increment clause runs.
    AfterBody,
    /// On the entry scope of the next walk, once the previous walk's types
    /// have been merged back in: re-applies the narrowing the caller did
    /// for the first iteration.
    Entry,
}

/// Walk a loop body until its loop-carried types stop changing.
///
/// The walks stop early once one would start from the same scope as the
/// walk before it, which can discover nothing new, and never exceed
/// `assignment_depth`.
///
/// The caller has already seeded `scope` for the first iteration (bound
/// the `foreach` target, narrowed by the `while` condition, run the `for`
/// initialisers).  `seed` advances the loop for every later walk: at
/// `AfterBody` it applies whatever runs between two body executions, and
/// at `Entry` it re-applies the caller's first-iteration narrowing to the
/// merged entry scope.
///
/// A walk that uses `discovery_ctx` ignores the cursor so that
/// assignments written *below* it are still discovered.  That leaves the
/// end-of-body types in `scope`, which is wrong for a caller asking about
/// a position inside the body: a read written above a reassignment of the
/// same variable would be answered with the reassigned type instead of
/// the one the loop entry established.  So whenever the discovery context
/// suppressed the cursor and no walk has honoured it yet, a last walk
/// runs with the real one.
///
/// [`LoopWalk::fold_exit_edges`] says whether the `continue` states
/// collected by the body walk belong in `scope`.  They join at the *end*
/// of the body, so a caller asking about a position above that point must
/// not see them — after `if (!$line) { continue; }` the guard has already
/// ruled the falsy `$line` out.  They still reach the next iteration either
/// way: that is the back edge they take.
pub(crate) fn walk_loop_body_to_fixed_point<'b>(
    body_stmts: &[&'b Statement<'b>],
    scope: &mut ScopeState,
    walk: LoopWalk<'_>,
    mut seed: impl FnMut(&mut ScopeState, LoopSeedPoint),
) {
    let LoopWalk {
        pre_loop_scope,
        assignment_depth,
        self_dependent,
        fold_exit_edges,
        ctx,
        discovery_ctx,
    } = walk;
    let re_walks = assignment_depth.saturating_sub(1);

    // ── Initial walk (always performed) ─────────────────────────
    let initial_ctx = if re_walks > 0 { discovery_ctx } else { ctx };
    let mut previous_entry = (re_walks > 0).then(|| scope.clone());
    // The `continue` states of the last walk when they are kept out of
    // `scope`, still owed to the next iteration's entry.
    let mut held_continues: Vec<ScopeState> = Vec::new();
    let finish_walk = |scope: &mut ScopeState, held: &mut Vec<ScopeState>| {
        // A body that always leaves (`return`, `throw`, `break`,
        // `continue`) has no fall-through edge back to the loop head: only
        // the `continue`s it recorded start the next iteration.
        if !scope.unreachable && body_always_leaves(body_stmts, scope, ctx) {
            scope.unreachable = true;
        }
        if fold_exit_edges {
            drain_continue_edges(ctx.flow, scope);
        } else {
            *held = take_continue_edges(ctx.flow);
        }
    };
    clear_exit_frame(ctx.flow);
    walk_body_forward(body_stmts.iter().copied(), scope, initial_ctx);
    finish_walk(scope, &mut held_continues);
    let mut walked_at_cursor = re_walks == 0;

    // ── Re-walk iterations (only if types changed) ──────────────
    for iteration in 0..re_walks {
        let mut walked = scope.clone();
        merge_exit_edges(&mut walked, &std::mem::take(&mut held_continues));

        // Check for changes BEFORE re-walking: compare the scope the
        // next iteration starts from (after a `for` loop's update clause)
        // against the pre-loop scope.  If no variable has a type that
        // differs from what was known before the loop, there's nothing
        // new to propagate — skip the re-walk.
        seed(&mut walked, LoopSeedPoint::AfterBody);
        if !scope_has_changes(pre_loop_scope, &walked) {
            break;
        }

        // A walk from the entry the previous one started from comes out
        // the same, so the loop has reached its fixed point.  `scope` is
        // left as the body ended rather than advanced by `AfterBody`.
        let mut entry = merged_loop_entry_scope(pre_loop_scope, &walked, &mut seed);
        if let Some(previous) = previous_entry.as_ref() {
            if entry.walks_the_same_as(previous) {
                break;
            }
            widen_grown_locals(previous, &mut entry, self_dependent);
        }
        *scope = entry;
        if iteration + 1 < re_walks {
            previous_entry = Some(scope.clone());
        }

        // Use the real context on the final iteration so diagnostic
        // snapshots and cursor handling are correct.
        let is_final = iteration + 1 >= re_walks;
        clear_exit_frame(ctx.flow);
        walk_body_forward(
            body_stmts.iter().copied(),
            scope,
            if is_final { ctx } else { discovery_ctx },
        );
        finish_walk(scope, &mut held_continues);
        walked_at_cursor = is_final;
    }

    if !walked_at_cursor && discovery_ctx.cursor_offset != ctx.cursor_offset {
        merge_exit_edges(scope, &std::mem::take(&mut held_continues));
        seed(scope, LoopSeedPoint::AfterBody);
        *scope = merged_loop_entry_scope(pre_loop_scope, scope, &mut seed);
        if let Some(previous) = previous_entry.as_ref() {
            widen_grown_locals(previous, scope, self_dependent);
        }
        clear_exit_frame(ctx.flow);
        walk_body_forward(body_stmts.iter().copied(), scope, ctx);
        if fold_exit_edges {
            drain_continue_edges(ctx.flow, scope);
        }
    }
}

/// Whether every path through a loop body leaves it.
///
/// The jumps are read from the syntax alone. Spotting a call to a `never`
/// function takes its type, so only the body's last statement is resolved
/// for one: this runs after every walk of the body, and resolving each call
/// in it again on every pass is not worth the rarer shape of a loop that
/// ends somewhere in the middle on `abort()`.
pub(crate) fn body_always_leaves(
    body_stmts: &[&Statement<'_>],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    if crate::type_engine::type_ops::condition_facts::statements_leave_block(
        body_stmts.iter().copied(),
        &|_| false,
    ) {
        return true;
    }
    let mut last = body_stmts.last().copied();
    while let Some(Statement::Block(block)) = last {
        last = block.statements.last();
    }
    matches!(last, Some(Statement::Expression(_)))
        && super::if_else::branch_exits_stmts(last.into_iter(), scope, ctx)
}

/// How one loop's body should be walked.
pub(crate) struct LoopWalk<'a> {
    /// The types that were known before the loop, which the body may not
    /// have run at all.
    pub(crate) pre_loop_scope: &'a ScopeState,
    /// How many walks it takes for the body's assignment chain to settle.
    pub(crate) assignment_depth: u32,
    /// The variables the body computes from their own previous value; see
    /// [`LoopAssignments::self_dependent`].
    pub(crate) self_dependent: &'a HashSet<String>,
    /// Whether the loop's own exit edges belong in the answer — false when
    /// the caller is asking about a position inside the body.
    pub(crate) fold_exit_edges: bool,
    /// The real walk context, cursor and all.
    pub(crate) ctx: &'a ForwardWalkCtx<'a>,
    /// The context the discovery walks use, which may ignore the cursor.
    pub(crate) discovery_ctx: &'a ForwardWalkCtx<'a>,
}

/// Where the cursor sits relative to a loop body, and the contexts the
/// body's walks run in.
///
/// When the cursor is inside the body (completion, hover), the discovery
/// walks must cover the *entire* body so that assignments written below the
/// cursor are still discovered; the final walk uses the real cursor so it
/// stops there as usual.  A diagnostic pass keeps its cursor for both.
pub(crate) struct LoopBodyCtxs<'a> {
    /// Whether the cursor is inside the body.
    pub(crate) cursor_in_body: bool,
    /// The real walk context, cursor and all, marked as inside a loop.
    pub(crate) body_ctx: ForwardWalkCtx<'a>,
    discovery_ctx: ForwardWalkCtx<'a>,
}

impl<'a> LoopBodyCtxs<'a> {
    pub(crate) fn new(ctx: &ForwardWalkCtx<'a>, body: mago_span::Span) -> Self {
        let cursor_in_body =
            ctx.cursor_offset >= body.start.offset && ctx.cursor_offset <= body.end.offset;
        let body_ctx = ctx.with_in_loop(true);
        let discovery_ctx = if cursor_in_body && !is_diagnostic_scope_active() {
            body_ctx.with_cursor_offset(u32::MAX)
        } else {
            body_ctx.clone()
        };
        LoopBodyCtxs {
            cursor_in_body,
            body_ctx,
            discovery_ctx,
        }
    }

    /// Whether the walk that stopped at the cursor inside the body is the
    /// answer: the request asks about that position, so the state after
    /// the loop is of no interest.  A diagnostic pass always needs it.
    pub(crate) fn answers_cursor(&self) -> bool {
        self.cursor_in_body && !is_diagnostic_scope_active()
    }

    /// How to walk the body to its fixed point from `pre_loop_scope`.
    pub(crate) fn walk<'s>(
        &'s self,
        pre_loop_scope: &'s ScopeState,
        assignment_depth: u32,
        self_dependent: &'s HashSet<String>,
    ) -> LoopWalk<'s> {
        LoopWalk {
            pre_loop_scope,
            assignment_depth,
            self_dependent,
            fold_exit_edges: !self.cursor_in_body,
            ctx: &self.body_ctx,
            discovery_ctx: &self.discovery_ctx,
        }
    }
}

/// Widen every self-dependent local of `entry` whose integers reach past
/// what it held at the `previous` entry, or that holds a literal string it
/// did not hold then; see [`widen_grown_ints`] and [`widen_grown_strings`].
///
/// A counter's next value is computed from its last one, so a bound that
/// moved from one pass to the next keeps moving for as many passes as the
/// loop makes, which the walks cannot count, and so does a string built
/// onto itself.  A variable the body assigns from elsewhere (`$state = 1`)
/// has every value it can take by the second pass and is left exact.
fn widen_grown_locals(
    previous: &ScopeState,
    entry: &mut ScopeState,
    self_dependent: &HashSet<String>,
) {
    if self_dependent.is_empty() {
        return;
    }
    let mut widened = Vec::new();
    let _ = entry
        .locals
        .diff::<()>(&previous.locals, |name, now, before| {
            if let (Some(now), Some(before)) = (now, before)
                && self_dependent.contains(name.as_str())
                && let Some(types) = {
                    let ints = widen_grown_ints(before, now);
                    widen_grown_strings(before, ints.as_deref().unwrap_or(now)).or(ints)
                }
            {
                widened.push((*name, types));
            }
            ControlFlow::Continue(())
        });
    for (name, types) in widened {
        entry.locals.insert(name, types);
    }
}

/// The entry scope of the next walk of a loop body: the previous walk,
/// already advanced past the end of the body, merged with what was known
/// before the loop (the body may not have run yet), then narrowed the way
/// the loop narrows its first iteration.
///
/// A member path or offset only one of the two holds is read afresh, as
/// after the loop: a property the body assigns below a read of it still
/// holds its declared type on the first pass.
fn merged_loop_entry_scope(
    pre_loop_scope: &ScopeState,
    walked: &ScopeState,
    seed: &mut impl FnMut(&mut ScopeState, LoopSeedPoint),
) -> ScopeState {
    let mut next_scope = pre_loop_scope.clone();
    next_scope.merge_branch_rereading_one_sided_keys(walked);
    seed(&mut next_scope, LoopSeedPoint::Entry);
    next_scope
}

/// The condition of a leading `if (…) { <jump past the loop> }` guard.
///
/// An `elseif` or `else` means the `if` is a branch rather than a guard, so
/// falling out of its bottom proves nothing about the condition.
pub(crate) fn guard_past_loop_condition<'b>(stmt: &'b Statement<'b>) -> Option<&'b Expression<'b>> {
    let Statement::If(if_stmt) = stmt else {
        return None;
    };
    let IfBody::Statement(body) = &if_stmt.body else {
        return None;
    };
    if !body.else_if_clauses.is_empty() || body.else_clause.is_some() {
        return None;
    }
    // A condition that assigns changes the entry the guard then talks
    // about, so what it proves is not a claim about what the collection
    // holds.
    let mut writes = HashMap::new();
    collect_expr_assignment_deps(if_stmt.condition, &mut writes);
    if !writes.is_empty() {
        return None;
    }
    statement_leaves_loop(body.statement).then_some(if_stmt.condition)
}

/// Whether a statement jumps somewhere that the code right after the
/// enclosing loop cannot be reached from.
///
/// Any `break`/`continue` level above 1 qualifies: it leaves the loop plus
/// at least one structure the code after the loop is itself inside.
fn statement_leaves_loop(stmt: &Statement<'_>) -> bool {
    match stmt {
        Statement::Return(_) => true,
        Statement::Break(brk) => exit_level(brk.level).is_some_and(|level| level >= 2),
        Statement::Continue(cont) => exit_level(cont.level).is_some_and(|level| level >= 2),
        Statement::Expression(es) => matches!(
            es.expression,
            Expression::Throw(_)
                | Expression::Construct(mago_syntax::cst::Construct::Exit(_))
                | Expression::Construct(mago_syntax::cst::Construct::Die(_))
        ),
        Statement::Block(block) => block.statements.iter().any(statement_leaves_loop),
        _ => false,
    }
}
