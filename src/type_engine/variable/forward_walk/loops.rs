//! The fixed-point walk shared by every loop statement.
//!
//! A loop body is re-walked until the types it assigns stop changing, so
//! that a variable whose type depends on an earlier iteration settles
//! instead of being read from the first pass alone.

use super::*;
use crate::atom::Atom;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::rc::Rc;

use crate::php_type::{Folding, PhpType, ShapeEntry, TypeKind};
use crate::type_engine::type_ops::int_interval::{IntInterval, widen_grown_ints};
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

/// What keeps, of the pairings an entry holds about some locals, the ones
/// another pass records again; `confirm_pairings` in
/// [`walk_loop_body_to_fixed_point`].
type ConfirmPairings<'a> =
    dyn Fn(&mut ScopeState, &[Atom], &mut dyn FnMut(&mut ScopeState, LoopSeedPoint)) + 'a;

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
/// Every walk but the last uses `discovery_ctx`, which makes it a settling
/// walk (see [`ForwardWalkCtx::settling`]): a loop nested in the body walks
/// its own body once in it.  When the walks settle on one of those and a
/// nested loop in it was left unsettled, the walks have not settled at all:
/// the body is walked in full from the same entry, and every walk after
/// that is a full walk too, until they settle again.  A loop met in a
/// settling walk itself walks its body once, and reports whether that was
/// enough through [`WalkFlow::unsettled_loop`].
///
/// A walk that uses `discovery_ctx` also ignores the cursor so that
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
///
/// A loop entered from the state it was last entered from settles on the
/// same entry, so it starts there; see [`SettledLoop`].  One entered from a
/// state that only grew since (what the loop around it carries into its next
/// pass) settles on no less than it did, so its walks start from that entry
/// joined with the new state.
pub(crate) fn walk_loop_body_to_fixed_point<'b>(
    body_stmts: &[&'b Statement<'b>],
    scope: &mut ScopeState,
    walk: LoopWalk<'_>,
    mut seed: impl FnMut(&mut ScopeState, LoopSeedPoint),
) {
    let Some(key) = settled_loop_key(body_stmts, &walk) else {
        settle_loop_body(body_stmts, scope, walk, None, seed);
        return;
    };
    let known = SETTLED_LOOPS.with(|cell| cell.borrow().as_ref()?.get(&key).cloned());
    if let Some(known) = &known
        && known.max_passes == walk.max_passes
        && known.pre_loop.walks_the_same_as(walk.pre_loop_scope)
        && known.entered.walks_the_same_as(scope)
    {
        #[cfg(test)]
        TEST_REUSED_LOOPS.with(|count| count.set(count.get() + 1));
        // What runs between two passes records what it saw too (a `while`
        // condition, a `for` loop's updates), as it was run last.
        for (seeded, point) in known.last_seeded.iter() {
            seed(&mut seeded.clone(), *point);
        }
        *scope = known.answer.entry.clone();
        clear_exit_frame(walk.ctx.flow);
        if known.answer.settling {
            walk.ctx.flow.leaves_loop_unsettled(|| {
                walk_body_forward(body_stmts.iter().copied(), scope, walk.discovery_ctx)
            });
        } else {
            walk_body_forward(body_stmts.iter().copied(), scope, walk.ctx);
        }
        if !scope.unreachable && body_always_leaves(body_stmts, scope, walk.ctx) {
            scope.unreachable = true;
        }
        if walk.fold_exit_edges {
            drain_continue_edges(walk.ctx.flow, scope);
        }
        for entry in &known.answer.folded_from {
            fold_exit_locals(walk.pre_loop_scope, entry, scope, walk.self_dependent);
        }
        return;
    }

    let entered = scope.clone();
    let pre_loop = walk.pre_loop_scope.clone();
    let max_passes = walk.max_passes;
    let grown_from = known.as_ref().filter(|known| {
        known.can_grow
            && known.max_passes == max_passes
            && known.pre_loop.starts_within(walk.pre_loop_scope)
    });
    #[cfg(test)]
    TEST_GROWN_LOOPS.with(|count| count.set(count.get() + u32::from(grown_from.is_some())));
    let start = grown_from.map(|known| &known.answer.joined);
    let mut after_body = None;
    let mut entry = None;
    let answer = settle_loop_body(
        body_stmts,
        scope,
        walk,
        start,
        |next: &mut ScopeState, point| {
            let last = match point {
                LoopSeedPoint::AfterBody => &mut after_body,
                LoopSeedPoint::Entry => &mut entry,
            };
            *last = Some(next.clone());
            seed(next, point);
        },
    );
    // One walk is no more than starting from the settled entry takes.
    if answer.walks < 2 {
        return;
    }
    let last_seeded = [
        after_body.map(|scope| (scope, LoopSeedPoint::AfterBody)),
        entry.map(|scope| (scope, LoopSeedPoint::Entry)),
    ];
    // A value that nests itself one level deeper every pass is folded into a
    // type that contains itself, and that nesting ends in the value the loop
    // was entered with. Entered with another, it ends elsewhere.
    let can_grow = answer.settled && !answer.joined.folds_more_than(&pre_loop);
    let settled = Rc::new(SettledLoop {
        pre_loop,
        entered,
        max_passes,
        can_grow,
        last_seeded: last_seeded.into_iter().flatten().collect(),
        answer,
    });
    SETTLED_LOOPS.with(|cell| {
        if let Some(memo) = cell.borrow_mut().as_mut() {
            memo.insert(key, settled);
        }
    });
}

/// What the walks of a loop body settled on, kept so that the next walk of
/// the code around the loop does not work it out again when it enters the
/// loop in the same state.
///
/// Finding the entry that holds every pass takes several walks of the
/// body, each of which does the same for the loops nested in it, and a
/// body is walked for more than one reason: for what it assigns to a
/// property or an out-parameter, then for its own diagnostics.  From the
/// settled entry a single walk gives the same types and records what it
/// sees along the way.
pub(crate) struct SettledLoop {
    pre_loop: ScopeState,
    /// The scope the first walk started from.
    entered: ScopeState,
    max_passes: Option<u32>,
    /// Whether the walks can start from this answer when the loop is entered
    /// with more than it was.
    can_grow: bool,
    /// The scopes the loop's seeding last ran on.
    last_seeded: Vec<(ScopeState, LoopSeedPoint)>,
    answer: LoopAnswer,
}

/// The walk of a loop body whose end state is the loop's answer.
struct LoopAnswer {
    entry: ScopeState,
    /// `entry` before the loop narrowed it.
    joined: ScopeState,
    /// Whether the walks stopped because the next one had nothing to add,
    /// rather than because they ran out.
    settled: bool,
    /// Whether it was a settling walk, which found no nested loop left
    /// unsettled.
    settling: bool,
    /// The entries its end state was folded against; see
    /// [`fold_exit_locals`].
    folded_from: Vec<ScopeState>,
    /// How many walks it took to get there.
    walks: u32,
}

impl LoopAnswer {
    fn walk_from(&mut self, joined: &ScopeState, entry: &ScopeState, settling: bool) {
        self.entry = entry.clone();
        self.joined = joined.clone();
        self.settling = settling;
        self.folded_from.clear();
        self.walks += 1;
    }

    /// [`fold_exit_locals`] on the end state of the walk.
    fn fold(
        &mut self,
        pre_loop_scope: &ScopeState,
        entry: &ScopeState,
        scope: &mut ScopeState,
        self_dependent: &HashSet<String>,
    ) {
        fold_exit_locals(pre_loop_scope, entry, scope, self_dependent);
        self.folded_from.push(entry.clone());
    }
}

/// What identifies one loop: the source, the span of its body, the class
/// and the body-inference context it is walked in, and whether `global`
/// statements can read the top-level scope, as in [`WalkKey`](super::WalkKey).
pub(crate) type LoopKey = ((usize, usize), (u32, u32), Atom, u64, bool);

thread_local! {
    /// When `Some`, the last [`SettledLoop`] of each loop.  Activated with
    /// the rest of the request-scoped type-engine memos.
    static SETTLED_LOOPS: RefCell<Option<HashMap<LoopKey, Rc<SettledLoop>>>> =
        const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    static TEST_REUSED_LOOPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static TEST_GROWN_LOOPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The guard [`with_settled_loops`] hands back.
pub(crate) type SettledLoopsGuard =
    crate::type_engine::MemoGuard<HashMap<LoopKey, Rc<SettledLoop>>>;

/// Activate [`SETTLED_LOOPS`] for the current thread.  Nested activation is
/// a no-op.
pub(crate) fn with_settled_loops(scope: crate::type_engine::MemoScope) -> SettledLoopsGuard {
    crate::type_engine::activate_memo(&SETTLED_LOOPS, scope)
}

/// The key of the loop with `body_stmts`, or `None` for one whose walks say
/// more than the state they start from decides: one walked up to a cursor
/// inside it, one its `goto`s make, or one that is walked once either way.
fn settled_loop_key(body_stmts: &[&Statement<'_>], walk: &LoopWalk<'_>) -> Option<LoopKey> {
    let ctx = walk.ctx;
    let start = body_stmts.first()?.span().start.offset;
    let end = body_stmts.last()?.span().end.offset;
    let past_the_loop = ctx.cursor_offset > end;
    if ctx.settling
        || walk.assignment_depth < 2
        || !past_the_loop
        || walk.discovery_ctx.cursor_offset != ctx.cursor_offset
        || matches!(walk.back_edges, BackEdges::Gotos(_))
        || SETTLED_LOOPS.with(|cell| cell.borrow().is_none())
    {
        return None;
    }
    Some((
        (ctx.file.content.as_ptr() as usize, ctx.file.content.len()),
        (start, end),
        ctx.current_class.name,
        crate::type_engine::call_resolution::body_inference_context(),
        ctx.top_level_scope.is_some(),
    ))
}

/// [`walk_loop_body_to_fixed_point`] from the start, returning the walk
/// that left the answer in `scope`.
///
/// `start` is an entry the walks are known to pass through or settle
/// beyond, for them to start from instead of `scope`.
fn settle_loop_body<'b>(
    body_stmts: &[&'b Statement<'b>],
    scope: &mut ScopeState,
    walk: LoopWalk<'_>,
    start: Option<&ScopeState>,
    mut seed: impl FnMut(&mut ScopeState, LoopSeedPoint),
) -> LoopAnswer {
    let mut answer = LoopAnswer {
        entry: scope.clone(),
        joined: walk.pre_loop_scope.clone(),
        settled: false,
        settling: walk.assignment_depth > 1,
        folded_from: Vec::new(),
        walks: 1,
    };
    let LoopWalk {
        pre_loop_scope,
        assignment_depth,
        max_passes,
        self_dependent,
        fold_exit_edges,
        back_edges,
        ctx,
        discovery_ctx,
    } = walk;
    // The `continue` states of the last walk when they are kept out of
    // `scope`, still owed to the next iteration's entry.  For a label that
    // a `goto` jumps back to, the states of those `goto`s.
    let mut held_continues: Vec<ScopeState> = Vec::new();
    let start_walk = || match back_edges {
        BackEdges::Continues => clear_exit_frame(ctx.flow),
        BackEdges::Gotos(mark) => {
            rewind_exit_frames(ctx.flow, mark);
            clear_goto_back_edges(ctx.flow);
        }
    };
    let finish_walk = |scope: &mut ScopeState, held: &mut Vec<ScopeState>| {
        // A body that always leaves (`return`, `throw`, `break`,
        // `continue`) has no fall-through edge back to the loop head: only
        // the `continue`s it recorded start the next iteration.
        if !scope.unreachable && body_always_leaves(body_stmts, scope, ctx) {
            scope.unreachable = true;
        }
        match back_edges {
            // What falls out of the bottom of the code after a label leaves
            // it, so the `goto`s are the only way back and never part of
            // the answer.
            BackEdges::Gotos(_) => *held = take_goto_back_edges(ctx.flow),
            BackEdges::Continues if fold_exit_edges => drain_continue_edges(ctx.flow, scope),
            BackEdges::Continues => *held = take_continue_edges(ctx.flow),
        }
    };
    // The state the next iteration starts from, before the loop's own
    // seeding: the end of the body joined with the `continue`s, or for a
    // `goto` loop the `goto`s alone.
    let back_edge_state = |scope: &ScopeState, held: &[ScopeState]| {
        let mut walked = scope.clone();
        if matches!(back_edges, BackEdges::Gotos(_)) {
            walked.unreachable = true;
        }
        merge_exit_edges(&mut walked, held);
        walked
    };
    let settling_walk = |scope: &mut ScopeState| {
        ctx.flow.leaves_loop_unsettled(|| {
            walk_body_forward(body_stmts.iter().copied(), scope, discovery_ctx)
        })
    };
    // Keep, of the pairings `entry` holds about `vars`, the ones the pass
    // walked from it records again at the loop head.
    //
    // A pairing the back edge brings (`$operators` non-empty only where
    // `$operands` is still `[]`) was recorded on the passes walked so far,
    // and survives the join at the loop head because it is vacuous on the
    // edge into the loop.  The walks it was recorded on are not all the
    // passes there are when they stop at the cap, nor once widening has
    // made a value stand for passes no walk made: a later pass can break
    // it.  One that holds on every pass (`$mode` is `')'` only where the
    // depth never counted up) comes back from one more pass as it went in.
    let confirm_pairings =
        |entry: &mut ScopeState,
         vars: &[Atom],
         seed: &mut dyn FnMut(&mut ScopeState, LoopSeedPoint)| {
            let vars: Vec<Atom> = vars
                .iter()
                .filter(|var| {
                    entry.implied_narrowings.may_mention(var)
                        || entry.non_null_implications.may_mention(var)
                })
                .copied()
                .collect();
            if vars.is_empty() {
                return;
            }
            let mut probe = entry.clone();
            let mut probe_continues = Vec::new();
            start_walk();
            settling_walk(&mut probe);
            finish_walk(&mut probe, &mut probe_continues);
            let mut walked = back_edge_state(&probe, &probe_continues);
            seed(&mut walked, LoopSeedPoint::AfterBody);
            let mut seed = seed;
            let next = merged_loop_entry_scope(pre_loop_scope, &walked, &mut seed);
            entry.keep_pairings_held_by(&next, &vars);
        };

    // ── Inside a loop that is still settling: one walk ──────────
    if ctx.settling {
        let first_entry = (assignment_depth > 1).then(|| scope.clone());
        start_walk();
        walk_body_forward(body_stmts.iter().copied(), scope, ctx);
        finish_walk(scope, &mut held_continues);
        if let Some(first_entry) = first_entry {
            let mut walked = back_edge_state(scope, &held_continues);
            seed(&mut walked, LoopSeedPoint::AfterBody);
            if scope_has_changes(pre_loop_scope, &walked)
                && !merged_loop_entry_scope(pre_loop_scope, &walked, &mut seed)
                    .walks_within(&first_entry)
            {
                ctx.flow.unsettled_loop.set(true);
                // What falls out of the code after a label already left
                // it; only a loop re-tests the end of its body.
                if matches!(back_edges, BackEdges::Continues) {
                    widen_unsettled_exit(scope, &first_entry, &walked, self_dependent);
                }
            }
        }
        return answer;
    }

    // A loop that runs a known few times is walked once for each pass it
    // can make, and no more: the last walk then starts from every entry the
    // body can have, with nothing widened, and a walk past it would start
    // from a pass the loop never makes.
    let no_widening = HashSet::new();
    let bounded = max_passes.is_some_and(|passes| (1..=MAX_LOOP_WALKS).contains(&passes));
    let (assignment_depth, self_dependent) = match max_passes {
        Some(passes) if bounded => (passes, &no_widening),
        _ => (assignment_depth, self_dependent),
    };
    let re_walks = assignment_depth.saturating_sub(1);
    answer.settling = re_walks > 0;

    // ── Initial walk (always performed) ─────────────────────────
    let mut previous_entry = (re_walks > 0).then(|| scope.clone());
    // `previous_entry` before the loop narrowed it, which is what the next
    // entry is widened against: the narrowing can write (`$i++ < 10`), and
    // compared with an entry it has not run on yet, the value it wrote
    // would look like growth, or hide it.
    let mut previous_joined = pre_loop_scope.clone();
    // Whether `previous_entry` is the scope the loop was entered with, which
    // no pass has run before; see [`widen_grown_locals`].
    let mut previous_is_first = true;
    start_walk();
    // Whether the last walk was a settling walk that left a nested loop
    // unsettled, so that what it typed is not final.
    let mut unsettled = false;
    // The context of a walk that is not a settling walk but still covers
    // the whole body, made once the walks stop being settling walks; see
    // below.
    let mut full_ctx: Option<ForwardWalkCtx<'_>> = None;
    // The entry of the last walk, when that was one of those and is final
    // if the walks settle on it.
    let mut full_entry: Option<ScopeState> = None;
    // Every pass from `start` is one the walks from the state before the
    // loop would come to as well, so nothing they settle on is wider for
    // starting there.  Most of the time the first walk is the last, so it
    // covers the whole body.
    if let Some(known) = start.filter(|_| re_walks > 0 && !bounded) {
        let joined = joined_loop_entry_scope(pre_loop_scope, known);
        *scope = joined.clone();
        seed(scope, LoopSeedPoint::Entry);
        answer.walk_from(&joined, scope, false);
        previous_joined = joined;
        previous_entry = Some(scope.clone());
        full_entry = Some(scope.clone());
        start_walk();
        let full_ctx = full_ctx.insert(ctx.with_cursor_offset(discovery_ctx.cursor_offset));
        walk_body_forward(body_stmts.iter().copied(), scope, full_ctx);
    } else if re_walks > 0 {
        unsettled = settling_walk(scope);
    } else {
        walk_body_forward(body_stmts.iter().copied(), scope, ctx);
    }
    finish_walk(scope, &mut held_continues);
    let mut walked_final = re_walks == 0;

    // ── Re-walk iterations (only if types changed) ──────────────
    // Whether the walks stopped because the entry of the next one held
    // nothing the entry of the last one (`previous_entry`) did not.
    let mut settled_on_previous = false;
    // Whether a walk has started from an entry within the one before it,
    // to take back the bounds widening opened up; see below.
    let mut descended = false;
    let mut iteration = 0;
    while iteration < re_walks {
        let mut walked = back_edge_state(scope, &held_continues);
        settled_on_previous = false;

        // Check for changes BEFORE re-walking: compare the scope the
        // next iteration starts from (after a `for` loop's update clause)
        // against the pre-loop scope.  If no variable has a type that
        // differs from what was known before the loop, there's nothing
        // new to propagate — skip the re-walk.
        //
        // A walk from the entry the previous one started from comes out
        // the same, so the loop has reached its fixed point.  `scope` is
        // left as the body ended rather than advanced by `AfterBody`.
        seed(&mut walked, LoopSeedPoint::AfterBody);
        let mut next = None;
        if scope_has_changes(pre_loop_scope, &walked) {
            let mut widened = Vec::new();
            let mut joined = joined_loop_entry_scope(pre_loop_scope, &walked);
            // An entry that holds nothing the last walk's did not can find
            // nothing that walk did not.  Widening a value that grew may
            // fold the entry back into that one too, once the loop's own
            // narrowing cuts it back down: `int<0, max>` is `int<0, 9>`
            // again under `$i < 10`.
            let mut entry = joined.clone();
            seed(&mut entry, LoopSeedPoint::Entry);
            let mut settled = previous_entry
                .as_ref()
                .is_some_and(|previous| entry.walks_within(previous));
            if !settled && let Some(previous) = previous_entry.as_ref() {
                widened = widen_grown_locals(
                    pre_loop_scope,
                    &previous_joined,
                    &mut joined,
                    self_dependent,
                    !previous_is_first,
                );
                if !widened.is_empty() {
                    entry = joined.clone();
                    seed(&mut entry, LoopSeedPoint::Entry);
                    settled = entry.walks_within(previous);
                }
            }
            // An entry the last walk's holds can still bound a counter
            // that one widened: walk once more from it, which finds no
            // value the last walk did not, to take the bound back.
            if settled
                && !descended
                && let Some(previous) = previous_entry.as_ref()
                && tightens_int_bounds(&entry, previous)
            {
                descended = true;
                settled = false;
            }
            settled_on_previous = settled;
            if !settled {
                // The last walk the cap allows starts from an entry the
                // walks have not settled on, unless the loop cannot make
                // more passes than were walked.
                if iteration + 1 >= re_walks && !bounded {
                    widened = rewritten_locals(pre_loop_scope, &entry);
                }
                confirm_pairings(&mut entry, &widened, &mut seed);
                next = Some((joined, entry));
            }
        }
        let Some(entry) = next else {
            if !unsettled {
                if settled_on_previous
                    && !self_dependent.is_empty()
                    && let Some(previous) = previous_entry.as_ref()
                {
                    answer.fold(pre_loop_scope, previous, scope, self_dependent);
                }
                answer.settled = true;
                break;
            }
            // The walk walked a nested loop once, and what one pass of it
            // leaves can be less than it leaves in full: a counter it
            // steps up to a bound is `never` after one pass.  So the loop
            // only looks settled.  Walk the body in full from the same
            // entry, and every walk after that too, since a settling walk
            // would fall back to the one pass.  This walk is not one of
            // the `re_walks`: the one it repeats found nothing.
            *scope = back_edge_state(scope, &held_continues);
            seed(scope, LoopSeedPoint::AfterBody);
            let joined;
            (joined, *scope) = widened_loop_entry_scope(
                pre_loop_scope,
                scope,
                previous_entry
                    .is_some()
                    .then_some((&previous_joined, !previous_is_first)),
                self_dependent,
                &mut seed,
                &confirm_pairings,
            );
            settled_on_previous = false;
            unsettled = false;
            let full_ctx =
                full_ctx.get_or_insert_with(|| ctx.with_cursor_offset(discovery_ctx.cursor_offset));
            full_entry = Some(scope.clone());
            answer.walk_from(&joined, scope, false);
            start_walk();
            walk_body_forward(body_stmts.iter().copied(), scope, full_ctx);
            finish_walk(scope, &mut held_continues);
            continue;
        };
        let (joined, entry) = entry;
        *scope = entry;
        answer.walk_from(
            &joined,
            scope,
            iteration + 1 < re_walks && full_ctx.is_none(),
        );
        if iteration + 1 < re_walks {
            previous_entry = Some(scope.clone());
            previous_joined = joined;
            previous_is_first = false;
        }

        // Use the real context on the final iteration so diagnostic
        // snapshots, cursor handling and nested loops are final.
        let is_final = iteration + 1 >= re_walks;
        let final_entry = (is_final && !self_dependent.is_empty()).then(|| scope.clone());
        full_entry = None;
        start_walk();
        if is_final {
            walk_body_forward(body_stmts.iter().copied(), scope, ctx);
        } else if let Some(full_ctx) = full_ctx.as_ref() {
            full_entry = Some(scope.clone());
            walk_body_forward(body_stmts.iter().copied(), scope, full_ctx);
        } else {
            unsettled = settling_walk(scope);
        }
        finish_walk(scope, &mut held_continues);
        if let Some(entry) = final_entry {
            answer.fold(pre_loop_scope, &entry, scope, self_dependent);
        }
        walked_final = is_final;
        iteration += 1;
    }

    // The walks settled on one that walked the body in full, which is
    // final unless it ignored the cursor.
    if let Some(entry) = full_entry
        && discovery_ctx.cursor_offset == ctx.cursor_offset
    {
        if !self_dependent.is_empty() {
            answer.fold(pre_loop_scope, &entry, scope, self_dependent);
        }
        walked_final = true;
    }

    if !walked_final && (unsettled || discovery_ctx.cursor_offset != ctx.cursor_offset) {
        // The walks settled on the entry of the last one, which holds every
        // entry after it: walk the body from there again.
        let joined;
        match previous_entry.as_ref() {
            Some(previous) if settled_on_previous && !unsettled => {
                *scope = previous.clone();
                joined = previous_joined.clone();
            }
            _ => {
                *scope = back_edge_state(scope, &held_continues);
                seed(scope, LoopSeedPoint::AfterBody);
                (joined, *scope) = widened_loop_entry_scope(
                    pre_loop_scope,
                    scope,
                    previous_entry
                        .is_some()
                        .then_some((&previous_joined, !previous_is_first)),
                    self_dependent,
                    &mut seed,
                    &confirm_pairings,
                );
            }
        }
        let final_entry = (!self_dependent.is_empty()).then(|| scope.clone());
        answer.walk_from(&joined, scope, false);
        start_walk();
        walk_body_forward(body_stmts.iter().copied(), scope, ctx);
        // A walk that stopped at the cursor inside the body leaves the
        // scope there, which is the answer as it stands.
        if fold_exit_edges {
            finish_walk(scope, &mut held_continues);
        }
        if let Some(entry) = final_entry {
            answer.fold(pre_loop_scope, &entry, scope, self_dependent);
        }
    }
    answer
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

/// What starts the next iteration of a loop.
#[derive(Clone, Copy)]
pub(crate) enum BackEdges<'a> {
    /// The end of the body and its `continue`s: a loop statement.
    Continues,
    /// Only the `goto`s that jump back to a label: the code after it (see
    /// [`enter_label`]).  The marks are the exit-edge frames of the
    /// loops around it as they stood before its first walk, which each walk
    /// rewinds them to, since the frames are theirs to clear.
    Gotos(&'a [ExitFrameMark]),
}

/// How one loop's body should be walked.
pub(crate) struct LoopWalk<'a> {
    /// The types that were known before the loop, which the body may not
    /// have run at all.
    pub(crate) pre_loop_scope: &'a ScopeState,
    /// How many walks it takes for the body's assignment chain to settle.
    pub(crate) assignment_depth: u32,
    /// How many times the body can run at the most, when the loop says
    /// (a `foreach` over a shape).  A walk for each pass covers them all,
    /// so nothing is widened.
    pub(crate) max_passes: Option<u32>,
    /// The variables the body computes from their own previous value; see
    /// [`LoopAssignments::self_dependent`].
    pub(crate) self_dependent: &'a HashSet<String>,
    /// Whether the loop's own exit edges belong in the answer — false when
    /// the caller is asking about a position inside the body.
    pub(crate) fold_exit_edges: bool,
    /// Where the walks that start the next iteration come from.
    pub(crate) back_edges: BackEdges<'a>,
    /// The context of the last walk, whose types and snapshots are final.
    pub(crate) ctx: &'a ForwardWalkCtx<'a>,
    /// The context the discovery walks use: a settling walk, which may
    /// ignore the cursor.
    pub(crate) discovery_ctx: &'a ForwardWalkCtx<'a>,
}

/// Where the cursor sits relative to a loop body, and the contexts the
/// body's walks run in.
///
/// The discovery walks are settling walks (see
/// [`ForwardWalkCtx::settling`]).  When the cursor is inside the body
/// (completion, hover), they must also cover the *entire* body so that
/// assignments written below the cursor are still discovered; the final
/// walk uses the real cursor so it stops there as usual.  A diagnostic pass
/// keeps its cursor for both.
///
/// When the cursor is in the part of the head every iteration evaluates
/// again ([`LoopBodyCtxs::with_head`]), no walk of the body has it to stop
/// at, and each of them covers the whole body: the head reads what the
/// iterations before it wrote.
pub(crate) struct LoopBodyCtxs<'a> {
    /// Whether the cursor is inside the body.
    pub(crate) cursor_in_body: bool,
    /// The real walk context, marked as inside a loop.  It has the real
    /// cursor unless that is in the loop's head.
    pub(crate) body_ctx: ForwardWalkCtx<'a>,
    discovery_ctx: ForwardWalkCtx<'a>,
}

impl<'a> LoopBodyCtxs<'a> {
    /// The contexts for walking a loop body spanning `body`.
    pub(crate) fn new(ctx: &ForwardWalkCtx<'a>, body: mago_span::Span) -> Self {
        let cursor_in_body =
            ctx.cursor_offset >= body.start.offset && ctx.cursor_offset <= body.end.offset;
        let body_ctx = ctx.in_repeated_body();
        let mut discovery_ctx = body_ctx.for_settling_walk();
        if cursor_in_body && !is_diagnostic_scope_active() {
            discovery_ctx.cursor_offset = u32::MAX;
        }
        LoopBodyCtxs {
            cursor_in_body,
            body_ctx,
            discovery_ctx,
        }
    }

    /// [`Self::new`] for a loop that evaluates what is written from
    /// `head_start` up to its body again on every iteration.
    pub(crate) fn with_head(
        ctx: &ForwardWalkCtx<'a>,
        head_start: u32,
        body: mago_span::Span,
    ) -> Self {
        if (head_start..body.start.offset).contains(&ctx.cursor_offset) {
            Self::new(&ctx.with_cursor_offset(u32::MAX), body)
        } else {
            Self::new(ctx, body)
        }
    }

    /// Whether the walk that stopped at the cursor inside the body is the
    /// answer: the request asks about that position, so the state after
    /// the loop is of no interest.  A diagnostic pass always needs it.
    pub(crate) fn answers_cursor(&self) -> bool {
        self.cursor_in_body && !is_diagnostic_scope_active()
    }

    /// How to walk the body, whose assignments are `assignments`, to its
    /// fixed point from `pre_loop_scope`.
    pub(crate) fn walk<'s>(
        &'s self,
        pre_loop_scope: &'s ScopeState,
        assignments: &'s LoopAssignments,
    ) -> LoopWalk<'s> {
        LoopWalk {
            pre_loop_scope,
            assignment_depth: assignments.depth,
            max_passes: None,
            self_dependent: &assignments.self_dependent,
            fold_exit_edges: !self.cursor_in_body,
            back_edges: BackEdges::Continues,
            ctx: &self.body_ctx,
            discovery_ctx: &self.discovery_ctx,
        }
    }
}

/// Widen every self-dependent local of `entry` whose integers reach past
/// what it held at the `previous` entry, or that holds a literal string it
/// did not hold then, and the same for what an array of it holds; see
/// [`widen_grown`].
///
/// A counter's next value is computed from its last one, so a bound that
/// moved from one pass to the next keeps moving for as many passes as the
/// loop makes, which the walks cannot count, and so does a string built
/// onto itself.  A variable the body assigns from elsewhere (`$state = 1`)
/// has every value it can take by the second pass and is left exact.
///
/// An offset of a self-dependent array (`$counts[$k]`) is one too: it is
/// written along with the array.
///
/// What an array holds is only compared once `previous` is itself an entry
/// some pass led to (`arrays`), as PHPStan's loop generalizes from its
/// second pass on.  Against the scope the loop was entered with, every
/// value the body writes is new, which says nothing about whether the
/// writes grow from one pass to the next: `$list = ['foo', 'bar']` with
/// `$list[] = 'baz'` in the body enters the second pass holding `'baz'`
/// too, and the third holding nothing more.
///
/// A value the body nests in itself is folded into a type that contains
/// itself first; see [`fold_recursion`].
///
/// Returns the locals it widened.
fn widen_grown_locals(
    pre_loop_scope: &ScopeState,
    previous: &ScopeState,
    entry: &mut ScopeState,
    self_dependent: &HashSet<String>,
    arrays: bool,
) -> Vec<Atom> {
    if self_dependent.is_empty() {
        return Vec::new();
    }
    // A literal string some local held at the entry before was not built by
    // the loop: `$a ??= $b` copies what `$b` held a pass earlier.
    let mut held_elsewhere: Vec<PhpType> = Vec::new();
    for (_, types) in previous.locals.variables() {
        for rt in types {
            for member in rt.type_string.union_members() {
                if member.is_string_literal() && !held_elsewhere.contains(member) {
                    held_elsewhere.push(member.clone());
                }
            }
        }
    }
    let mut widened = Vec::new();
    let _ = entry
        .locals
        .diff::<()>(&previous.locals, |name, now, before| {
            if let (Some(now), Some(before)) = (now, before)
                && is_self_dependent(name.as_str(), self_dependent)
            {
                let entered = pre_loop_scope
                    .locals
                    .get(name)
                    .map_or(&[][..], Vec::as_slice);
                let folded = fold_recursion(entered, before, now, Folding::Entry);
                match widen_grown_holding(
                    before,
                    folded.as_deref().unwrap_or(now),
                    arrays,
                    &held_elsewhere,
                ) {
                    Some(types) => widened.push((*name, types)),
                    None => {
                        if let Some(folded) = folded {
                            widened.push((*name, folded));
                        }
                    }
                }
            }
            ControlFlow::Continue(())
        });
    let mut names = Vec::with_capacity(widened.len());
    for (name, types) in widened {
        entry.locals.insert(name, types);
        names.push(name);
    }
    names
}

/// Whether some local holds integers in narrower bounds at `entry` than at
/// `previous`, an entry that holds every value `entry` does.
///
/// Widening opens a counter up (`int<0, max>`), and the entry after it,
/// narrowed by the loop, bounds it again (`int<0, 9>`): only a walk from
/// that entry says so.  An entry that only spells the same bounds out in
/// more pieces (`1|int<10, max>` within `int<1, max>`) has nothing to add.
fn tightens_int_bounds(entry: &ScopeState, previous: &ScopeState) -> bool {
    let hull = |types: &[ResolvedType]| -> Option<IntInterval> {
        let ints: Vec<IntInterval> = types
            .iter()
            .flat_map(|rt| rt.type_string.union_members())
            .filter(|member| member.is_int_subtype())
            .filter_map(IntInterval::of_int)
            .collect();
        (!ints.is_empty()).then(|| IntInterval::hull_of(&ints))
    };
    entry
        .locals
        .diff(&previous.locals, |_, now, before| {
            if let (Some(now), Some(before)) = (now, before)
                && let (Some(now), Some(before)) = (hull(now), hull(before))
            {
                let raised = match (before.min, now.min) {
                    (None, Some(_)) => true,
                    (Some(before), Some(now)) => now > before,
                    _ => false,
                };
                let lowered = match (before.max, now.max) {
                    (None, Some(_)) => true,
                    (Some(before), Some(now)) => now < before,
                    _ => false,
                };
                if raised || lowered {
                    return ControlFlow::Break(());
                }
            }
            ControlFlow::Continue(())
        })
        .is_break()
}

/// The locals whose types at `entry` differ from what they held before
/// the loop.
fn rewritten_locals(pre_loop_scope: &ScopeState, entry: &ScopeState) -> Vec<Atom> {
    let mut rewritten = Vec::new();
    let _ = entry
        .locals
        .diff::<()>(&pre_loop_scope.locals, |name, _, _| {
            rewritten.push(*name);
            ControlFlow::Continue(())
        });
    rewritten
}

/// Join into `scope` what a loop's self-dependent locals grow to over the
/// passes a settling walk skips, when its one walk of the body did not
/// settle: what they hold at the start of the next pass (`walked`), widened
/// where they grew since the `first_entry`.  `scope` is the end of that one
/// walk, which the loop's exit test reads.
///
/// One pass leaves a counter at its first step, and the exit test rules that
/// value out (`for ($i = 0; $i < 10; $i++)` re-tests `1 < 10`), so the code
/// after the loop would look unreachable.  The enclosing loop's settling
/// walk would then find nothing changed past it and fall back to walking
/// its body in full, and so would every loop around that one: the time
/// would grow exponentially with the nesting depth.
fn widen_unsettled_exit(
    scope: &mut ScopeState,
    first_entry: &ScopeState,
    walked: &ScopeState,
    self_dependent: &HashSet<String>,
) {
    if scope.unreachable || self_dependent.is_empty() {
        return;
    }
    let mut grown = scope.clone();
    let mut any = false;
    let _ = walked
        .locals
        .diff::<()>(&first_entry.locals, |name, now, before| {
            if let (Some(now), Some(before)) = (now, before)
                && is_self_dependent(name.as_str(), self_dependent)
                && let Some(types) = widen_grown(before, now, false)
            {
                grown.locals.insert(*name, types);
                any = true;
            }
            ControlFlow::Continue(())
        });
    if any {
        scope.merge_branch(&grown);
    }
}

/// `now`, the types a value the loop body nests in itself holds at one
/// entry of the body, with the arrays among them that nest the arrays it
/// held at the entry before (`before`) folded into a type that contains
/// itself, or `None` when there are none.
///
/// Without that the value never stops changing: `$node = ['next' =>
/// $node]` holds one level more on every pass, and the walks would end on
/// a type as deep as the passes they made, claiming the innermost level is
/// the value the loop started from. The type that contains itself holds
/// every pass instead, so the next walk enters with it and the one after
/// adds nothing: what that walk leaves, the type written out one level, is
/// folded back into it here.
///
/// What the value held before the loop (`entered`) is a value of its own
/// rather than a pass nested in the next one, so it is neither folded nor
/// folded into: it is where the nesting ends.
///
/// Where the value nests in itself in more than one way, or too deep for one
/// repeated step to show, all its arrays are folded together; see
/// [`PhpType::fold_loop_growth`].
///
/// `folding` says whether `now` is the entry of a pass
/// ([`PhpType::fold_loop_nesting`]) or the end of the last one
/// ([`PhpType::fold_loop_exit`]).
pub(super) fn fold_recursion(
    entered: &[ResolvedType],
    before: &[ResolvedType],
    now: &[ResolvedType],
    folding: Folding,
) -> Option<Vec<ResolvedType>> {
    let entered = ResolvedType::types_joined(entered);
    let before = ResolvedType::types_joined(before);
    if !now.iter().any(|rt| {
        rt.type_string
            .union_members()
            .iter()
            .any(|member| member.is_array_like())
    }) {
        return None;
    }
    // The alternatives of one value may each have an entry, and only all of
    // them together show that they hold each other.
    let (plain, with_class): (Vec<&ResolvedType>, Vec<&ResolvedType>) =
        now.iter().partition(|rt| rt.class_info.is_none());
    let joined = PhpType::union(
        plain
            .iter()
            .flat_map(|rt| rt.type_string.union_members())
            .cloned()
            .collect(),
    );
    if let Some(folded) = joined.fold_loop_growth(&before, &entered, folding) {
        let mut types = vec![ResolvedType::from_type_string(folded)];
        types.extend(with_class.into_iter().cloned());
        return Some(types);
    }
    let fold = match folding {
        Folding::Entry => PhpType::fold_loop_nesting,
        Folding::Exit => PhpType::fold_loop_exit,
    };
    let mut folded_any = false;
    let types = now
        .iter()
        .map(|rt| match fold(&rt.type_string, &before, &entered) {
            Some(folded) => {
                folded_any = true;
                let mut rt = rt.clone();
                rt.type_string = folded;
                rt
            }
            None => rt.clone(),
        })
        .collect();
    folded_any.then_some(types)
}

/// Fold the self-dependent locals of `scope`, as the last walk of a loop
/// body left them, against `entry`, the scope that walk started from (see
/// [`PhpType::fold_loop_exit`]).
///
/// The walks before the last one are settling walks, which walk a loop
/// nested in the body only once, so a type that contains itself folded
/// from them holds what one pass of the nested loop leaves. The last walk
/// nests what the nested loop leaves in full.
fn fold_exit_locals(
    pre_loop_scope: &ScopeState,
    entry: &ScopeState,
    scope: &mut ScopeState,
    self_dependent: &HashSet<String>,
) {
    let mut folded = Vec::new();
    let _ = scope.locals.diff::<()>(&entry.locals, |name, now, before| {
        if let (Some(now), Some(before)) = (now, before)
            && is_self_dependent(name.as_str(), self_dependent)
        {
            let entered = pre_loop_scope
                .locals
                .get(name)
                .map_or(&[][..], Vec::as_slice);
            if let Some(types) = fold_recursion(entered, before, now, Folding::Exit) {
                folded.push((*name, types));
            }
        }
        ControlFlow::Continue(())
    });
    for (name, types) in folded {
        scope.locals.insert(name, types);
    }
}

/// Whether the scope key `name` holds a self-dependent value: it is one of
/// `self_dependent`, or an offset of one (`$counts[$k]`, `$this->rows[0]`).
fn is_self_dependent(name: &str, self_dependent: &HashSet<String>) -> bool {
    self_dependent.contains(name)
        || name
            .find('[')
            .is_some_and(|bracket| self_dependent.contains(&name[..bracket]))
}

/// `now`, the types a loop-carried value holds at one entry of the loop
/// body, with whatever grew since `before`, what it held at the entry
/// before, widened, or `None` when nothing grew.
///
/// The integers and literal strings it holds widen as described at
/// [`widen_grown_ints`] and [`widen_grown_strings`], and what an array of it
/// holds widens the same way, against what the array held at the entry
/// before (see [`widen_grown_type`]).  A value written into an array in the
/// loop keeps its literals until it changes: `$labels[$node] = self::WHITE`
/// stays `array<int, 0>`, while `$counts[$k]++`, which enters the body as
/// `array<K, 1>` and then as `array<K, 1|2>`, settles on
/// `array<K, int<1, max>>`.  Arrays are left alone unless `arrays` says so
/// (see [`widen_grown_locals`]).
///
/// A literal string counts as new only when `before` held it nowhere, at
/// any depth: a value nested into itself (`$node = ['kind' => 'row',
/// 'next' => $node]`) holds at each level what the shallower levels held
/// a pass earlier, which is not growth.
pub(super) fn widen_grown(
    before: &[ResolvedType],
    now: &[ResolvedType],
    arrays: bool,
) -> Option<Vec<ResolvedType>> {
    widen_grown_holding(before, now, arrays, &[])
}

/// [`widen_grown`], with the literal strings in `held` counted as ones
/// `before` held.
fn widen_grown_holding(
    before: &[ResolvedType],
    now: &[ResolvedType],
    arrays: bool,
    held: &[PhpType],
) -> Option<Vec<ResolvedType>> {
    let mut known = held.to_vec();
    if arrays {
        for rt in before {
            collect_nested_string_literals(&rt.type_string, false, &mut known);
        }
    }
    widen_grown_knowing(before, now, arrays, &known)
}

/// The literal strings `ty` holds inside an array, at any depth, added to
/// `out`. `nested` says whether `ty` is itself inside one.
fn collect_nested_string_literals(ty: &PhpType, nested: bool, out: &mut Vec<PhpType>) {
    match ty.kind() {
        TypeKind::Literal(_) if nested && ty.is_string_literal() => {
            if !out.contains(ty) {
                out.push(ty.clone());
            }
        }
        TypeKind::Union(members) => {
            for member in members {
                collect_nested_string_literals(member, nested, out);
            }
        }
        TypeKind::Nullable(inner) => collect_nested_string_literals(inner, nested, out),
        TypeKind::Array(inner) => collect_nested_string_literals(inner, true, out),
        TypeKind::ArrayShape(entries, _) => {
            for entry in entries {
                collect_nested_string_literals(&entry.value_type, true, out);
            }
        }
        TypeKind::Generic(generic)
            if matches!(
                generic.name.as_str(),
                "array" | "non-empty-array" | "list" | "non-empty-list"
            ) =>
        {
            for arg in &generic.args {
                collect_nested_string_literals(arg, true, out);
            }
        }
        _ => {}
    }
}

/// [`widen_grown`] with `known`, the literal strings the value held
/// somewhere inside an array at the entry before, counted as held.
fn widen_grown_knowing(
    before: &[ResolvedType],
    now: &[ResolvedType],
    arrays: bool,
    known: &[PhpType],
) -> Option<Vec<ResolvedType>> {
    let ints = widen_grown_ints(before, now);
    let current = ints.as_deref().unwrap_or(now);
    let strings = if known.is_empty() {
        widen_grown_strings(before, current)
    } else {
        let mut held = before.to_vec();
        held.push(ResolvedType::from_type_string(PhpType::union(
            known.to_vec(),
        )));
        widen_grown_strings(&held, current)
    };
    let scalars = strings.or(ints);
    if !arrays {
        return scalars;
    }
    let current = scalars.as_deref().unwrap_or(now);
    let before_arrays: Vec<&PhpType> = before
        .iter()
        .flat_map(|rt| rt.type_string.union_members())
        .filter(|member| member.is_array_like())
        .collect();
    if before_arrays.is_empty() {
        return scalars;
    }
    let mut arrays_grew = false;
    let types: Vec<ResolvedType> = current
        .iter()
        .map(|rt| {
            let members = rt.type_string.union_members();
            let rebuilt: Vec<Option<PhpType>> = members
                .iter()
                .map(|member| widen_grown_array(&before_arrays, member, known))
                .collect();
            if rebuilt.iter().all(Option::is_none) {
                return rt.clone();
            }
            arrays_grew = true;
            let mut widened = rt.clone();
            widened.type_string = PhpType::union(join_same_keyed_shapes(
                members
                    .iter()
                    .zip(rebuilt)
                    .map(|(member, widened)| widened.unwrap_or_else(|| (*member).clone()))
                    .collect(),
            ));
            widened
        })
        .collect();
    if arrays_grew { Some(types) } else { scalars }
}

/// `members` with the shapes among them that list the same keys joined
/// into one, as PHPStan's loop generalizes them.
///
/// A branch join keeps shapes a literal tells apart (`array{count: 0}` and
/// `array{count: int<1, max>}`), which is worth it while the literals stay
/// put; once a loop shows them growing, the alternatives say no more than
/// the one shape that holds them all, and keep the type from multiplying
/// with every branch the body takes.
fn join_same_keyed_shapes(members: Vec<PhpType>) -> Vec<PhpType> {
    let keys_of = |shape: &PhpType| -> Option<Vec<String>> {
        let entries = shape.shape_entries()?;
        if shape.as_unsealed_shape().is_some() || entries.iter().any(|entry| entry.key.is_none()) {
            return None;
        }
        let mut keys: Vec<String> = entries
            .iter()
            .filter_map(|entry| entry.key.clone())
            .collect();
        keys.sort_unstable();
        Some(keys)
    };
    if members
        .iter()
        .filter(|member| keys_of(member).is_some())
        .count()
        < 2
    {
        return members;
    }
    let mut joined: Vec<(Option<Vec<String>>, PhpType)> = Vec::with_capacity(members.len());
    for member in members {
        let keys = keys_of(&member);
        if keys.is_some()
            && let Some((_, shape)) = joined
                .iter_mut()
                .find(|(other, _)| other.is_some() && *other == keys)
            && let Some(merged) = shape.join_shapes(&member)
        {
            *shape = merged;
            continue;
        }
        joined.push((keys, member));
    }
    joined.into_iter().map(|(_, member)| member).collect()
}

/// [`widen_grown`] for one type.
///
/// What an array holds is often a union of unions (a shape's entries,
/// joined), whose literals [`widen_grown_strings`] would not find among
/// the members, so both sides are compared flat.
fn widen_grown_type(before: &PhpType, now: &PhpType, known: &[PhpType]) -> Option<PhpType> {
    if before == now {
        return None;
    }
    widen_grown_knowing(
        &[ResolvedType::from_type_string(flattened(before))],
        &[ResolvedType::from_type_string(flattened(now))],
        true,
        known,
    )
    .map(|types| ResolvedType::types_joined(&types))
}

/// `ty` with the unions among its members spelled out as members of its
/// own (`('a'|'b')|'c'` is `'a'|'b'|'c'`).
fn flattened(ty: &PhpType) -> PhpType {
    fn push(ty: &PhpType, members: &mut Vec<PhpType>) {
        match ty.kind() {
            TypeKind::Union(nested) => nested.iter().for_each(|member| push(member, members)),
            _ if !members.contains(ty) => members.push(ty.clone()),
            _ => {}
        }
    }
    let TypeKind::Union(members) = ty.kind() else {
        return ty.clone();
    };
    if !members
        .iter()
        .any(|member| matches!(member.kind(), TypeKind::Union(_)))
    {
        return ty.clone();
    }
    let mut flat = Vec::with_capacity(members.len());
    push(ty, &mut flat);
    PhpType::union(flat)
}

/// The array `now`, one alternative of a loop-carried value, with what it
/// holds widened where it grew since the arrays `before` it held at the
/// entry before, or `None` when nothing grew.
///
/// A generic array's keys and values are widened against the keys and
/// values the arrays before held, and a shape's values key by key against
/// the same key of the shapes before.
fn widen_grown_array(before: &[&PhpType], now: &PhpType, known: &[PhpType]) -> Option<PhpType> {
    if let Some(widened) = now.widen_lengthened_shape(before) {
        return Some(widened);
    }
    match now.raw_kind() {
        TypeKind::ListShape(inner) => {
            widen_grown_array(before, inner, known).map(PhpType::as_list_shape)
        }
        TypeKind::NonEmptyShape(inner) => {
            widen_grown_array(before, inner, known).map(PhpType::non_empty_shape)
        }
        TypeKind::NextIndexShape(inner, next) => widen_grown_array(before, inner, known)
            .map(|shape| PhpType::with_next_index(shape, *next)),
        TypeKind::ArrayShape(entries, _) => {
            let mut grew = false;
            let mut positional = 0usize;
            let widened: Vec<ShapeEntry> = entries
                .iter()
                .map(|entry| {
                    let key = match &entry.key {
                        Some(key) => key.clone(),
                        None => {
                            positional += 1;
                            (positional - 1).to_string()
                        }
                    };
                    let held: Vec<PhpType> = before
                        .iter()
                        .filter_map(|array| array.shape_value_type(&key).cloned())
                        .collect();
                    if held.is_empty() {
                        return entry.clone();
                    }
                    match widen_grown_type(&PhpType::union(held), &entry.value_type, known) {
                        Some(value_type) => {
                            grew = true;
                            ShapeEntry {
                                value_type,
                                ..entry.clone()
                            }
                        }
                        None => entry.clone(),
                    }
                })
                .collect();
            grew.then(|| PhpType::array_shape(widened))
        }
        TypeKind::Generic(generic)
            if matches!(
                generic.name.as_str(),
                "array" | "non-empty-array" | "list" | "non-empty-list"
            ) =>
        {
            let held_values: Vec<PhpType> = before
                .iter()
                .filter_map(|array| array.iterable_element_type())
                .collect();
            let held_keys: Vec<PhpType> = before
                .iter()
                .filter_map(|array| array.iterable_key_type())
                .collect();
            let widen = |held: Vec<PhpType>, now: &PhpType| {
                (!held.is_empty())
                    .then(|| widen_grown_type(&PhpType::union(held), now, known))
                    .flatten()
            };
            let (key, value) = match &generic.args[..] {
                [key, value] => (Some(key), value),
                [value] => (None, value),
                _ => return None,
            };
            let widened_key = key.and_then(|key| widen(held_keys, key));
            let widened_value = widen(held_values, value);
            if widened_key.is_none() && widened_value.is_none() {
                return None;
            }
            let value = widened_value.unwrap_or_else(|| value.clone());
            let args = match key {
                Some(key) => vec![widened_key.unwrap_or_else(|| key.clone()), value],
                None => vec![value],
            };
            Some(PhpType::generic_atom(generic.name, args))
        }
        TypeKind::Array(value) => {
            let held: Vec<PhpType> = before
                .iter()
                .filter_map(|array| array.iterable_element_type())
                .collect();
            if held.is_empty() {
                return None;
            }
            widen_grown_type(&PhpType::union(held), value, known).map(PhpType::array_of)
        }
        _ => None,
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
    let mut next_scope = joined_loop_entry_scope(pre_loop_scope, walked);
    seed(&mut next_scope, LoopSeedPoint::Entry);
    next_scope
}

/// [`merged_loop_entry_scope`] before the loop narrows it.
fn joined_loop_entry_scope(pre_loop_scope: &ScopeState, walked: &ScopeState) -> ScopeState {
    let mut next_scope = pre_loop_scope.clone();
    next_scope.merge_branch_rereading_one_sided_keys(walked);
    next_scope
}

/// [`merged_loop_entry_scope`], with the locals that grew since the
/// `previous` entry, as it was before the loop narrowed it, widened (see
/// [`widen_grown_locals`]; the flag says whether to compare arrays) and the
/// pairings the widened values hold confirmed by `confirm`.  The entry comes
/// second, after what it was before the loop narrowed it.
///
/// The values are widened before the loop narrows the entry, so that the
/// narrowing bounds what the widening opened up: a counter the loop steps
/// past its last value widens to `int<0, max>`, which `$i < 10` brings back
/// to `int<0, 9>`.
fn widened_loop_entry_scope(
    pre_loop_scope: &ScopeState,
    walked: &ScopeState,
    previous: Option<(&ScopeState, bool)>,
    self_dependent: &HashSet<String>,
    seed: &mut dyn FnMut(&mut ScopeState, LoopSeedPoint),
    confirm: &ConfirmPairings<'_>,
) -> (ScopeState, ScopeState) {
    let mut joined = joined_loop_entry_scope(pre_loop_scope, walked);
    let widened = previous.map(|(previous, arrays)| {
        widen_grown_locals(
            pre_loop_scope,
            previous,
            &mut joined,
            self_dependent,
            arrays,
        )
    });
    let mut entry = joined.clone();
    seed(&mut entry, LoopSeedPoint::Entry);
    if let Some(widened) = widened {
        confirm(&mut entry, &widened, seed);
    }
    (joined, entry)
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
    collect_nested_expr_assignment_deps(if_stmt.condition, &mut writes);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The outer loop walks its body again for what the inner one leaves in
    /// `$before`, which the inner one never reads.
    #[test]
    fn a_loop_entered_in_the_same_state_starts_from_what_it_settled_on() {
        let uri = "file:///reader.php";
        let php = r#"<?php
function takesInt(int $value): void {}
function read(): void {
    $kept = null;
    $before = null;
    while (rand(0, 1)) {
        takesInt($kept);
        $kept = $before;
        $now = null;
        $last = null;
        while (rand(0, 1)) {
            takesInt($last);
            $last = $now;
            $now = rand(0, 1) ? 'text' : 1.5;
        }
        $before = $last;
    }
}
"#;
        let backend = crate::Backend::new_test();
        backend.update_ast(uri, php);
        let before = TEST_REUSED_LOOPS.with(std::cell::Cell::get);
        let mut out = Vec::new();
        backend.collect_slow_diagnostics(uri, php, &mut out);
        assert!(TEST_REUSED_LOOPS.with(std::cell::Cell::get) > before);

        // The reused walk records the types of every pass, not the first.
        let messages: Vec<String> = out.iter().map(|d| format!("{:?}", d.message)).collect();
        for line in [6, 11] {
            let found = out
                .iter()
                .zip(&messages)
                .find(|(d, _)| d.range.start.line == line)
                .unwrap_or_else(|| panic!("nothing on line {line}: {messages:?}"));
            assert!(
                found.1.contains("text") && found.1.contains("1.5"),
                "line {line}: {}",
                found.1
            );
        }
    }

    /// Diagnoses `php`, and returns the messages with how many loops were
    /// settled from what they settled on before they were entered with more.
    fn diagnose(php: &str) -> (Vec<String>, u32) {
        let uri = "file:///grown.php";
        let backend = crate::Backend::new_test();
        backend.update_ast(uri, php);
        let before = TEST_GROWN_LOOPS.with(std::cell::Cell::get);
        let mut out = Vec::new();
        backend.collect_slow_diagnostics(uri, php, &mut out);
        let messages = out
            .iter()
            .map(|d| format!("{}: {:?}", d.range.start.line, d.message))
            .collect();
        (
            messages,
            TEST_GROWN_LOOPS.with(std::cell::Cell::get) - before,
        )
    }

    /// What the inner loop leaves in `$last` takes it several passes, and is
    /// what the outer one hands it in `$kept` on its next.
    #[test]
    fn a_loop_entered_with_more_starts_from_what_it_settled_on() {
        let (messages, grown) = diagnose(
            r#"<?php
function takesInt(int $value): void {}
function read(): void {
    $kept = 1.5;
    while (rand(0, 1)) {
        $now = null;
        $last = null;
        while (rand(0, 1)) {
            takesInt($last);
            $last = $now;
            $now = rand(0, 1) ? 'text' : $kept;
        }
        $kept = $last;
    }
}
"#,
        );
        assert!(grown > 0);
        let found = messages
            .iter()
            .find(|message| message.starts_with("8:"))
            .unwrap_or_else(|| panic!("nothing on line 8: {messages:?}"));
        assert!(found.contains("text") && found.contains("1.5"), "{found}");
    }

    /// The function is walked a second time with what its first call may leave
    /// in `$known`. Reading a key of it gives `null` only while it is `[]`,
    /// so nothing the first walk read out of it belongs in the second.
    #[test]
    fn a_loop_does_not_keep_what_it_read_out_of_an_array_that_was_empty() {
        let (messages, _) = diagnose(
            r#"<?php
class Theme {}
/**
 * @param array<string, array{root: string}> $dirs
 * @return array<string, Theme>
 */
function themes(array $dirs): array {
    $themes = [];
    static $known = [];
    foreach ($dirs as $name => $dir) {
        if (isset($known[$dir['root'] . '/' . $name])) {
            $themes[$name] = $known[$dir['root'] . '/' . $name];
        } else {
            $themes[$name] = new Theme();
            $known[$dir['root'] . '/' . $name] = $themes[$name];
        }
    }
    return $themes;
}
"#,
        );
        assert!(messages.is_empty(), "{messages:?}");
    }
}
