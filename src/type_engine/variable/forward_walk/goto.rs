//! `goto`: the state a jump carries to its label, and the code after a
//! label that a later `goto` jumps back to, which runs as a loop.
//!
//! A forward jump is held until the walk reaches its label, where it joins
//! whatever falls through to the label.  A label some `goto` further down
//! jumps back to is the head of a loop: the rest of its statement list is
//! walked to a fixed point by the same walk the loop statements use, with
//! those `goto`s as its only back edges.

use mago_span::HasSpan;

use crate::atom::{Atom, atom, bytes_to_str};

use super::*;

/// The jumps of the body being walked that have not reached their label.
#[derive(Default)]
pub(crate) struct GotoEdges {
    /// The labels whose code is being walked as a loop, innermost last,
    /// with the `goto`s back to each that the current walk of it made.
    loops: Vec<(Atom, Vec<GotoEdge>)>,
    /// Jumps ahead to a label the walk has not reached yet.
    pending: Vec<GotoEdge>,
}

/// The state one `goto` jumps with.
struct GotoEdge {
    label: Atom,
    /// Where the `goto` is written.
    from: u32,
    state: ScopeState,
}

/// Add `edge`, in place of what the same `goto` recorded before.
///
/// Code inside a loop is walked several times, and only the last walk
/// describes the jump.
fn upsert(edges: &mut Vec<GotoEdge>, edge: GotoEdge) {
    match edges.iter_mut().find(|e| e.from == edge.from) {
        Some(existing) => *existing = edge,
        None => edges.push(edge),
    }
}

/// Record the state `goto` jumps to its label with.
pub(crate) fn record_goto_edge(flow: &WalkFlow, goto: &Goto<'_>, scope: &ScopeState) {
    if scope.unreachable {
        return;
    }
    let edge = GotoEdge {
        label: atom(bytes_to_str(goto.label.value)),
        from: goto.span().start.offset,
        state: scope.clone(),
    };
    let mut gotos = flow.gotos.borrow_mut();
    let gotos = &mut *gotos;
    match gotos
        .loops
        .iter_mut()
        .rev()
        .find(|(label, _)| *label == edge.label)
    {
        Some((_, back)) => upsert(back, edge),
        None => upsert(&mut gotos.pending, edge),
    }
}

/// Walk on from `label`: join the jumps that land on it into `scope`, and
/// when a `goto` in `rest`, the statements after it in its list, jumps back
/// to it, walk `rest` as the body of a loop.
///
/// Returns whether `rest` was walked.
pub(crate) fn enter_label<'b>(
    label: &'b Label<'b>,
    rest: impl Iterator<Item = &'b Statement<'b>> + std::clone::Clone,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let name = atom(bytes_to_str(label.name.value));
    let landing: Vec<ScopeState> = {
        let mut gotos = ctx.flow.gotos.borrow_mut();
        let (landing, pending) = std::mem::take(&mut gotos.pending)
            .into_iter()
            .partition(|edge| edge.label == name);
        gotos.pending = pending;
        landing
            .into_iter()
            .map(|edge: GotoEdge| edge.state)
            .collect()
    };
    // An unreachable scope (the code above ended in a jump) is replaced by
    // the first edge it is joined with.
    merge_exit_edges(scope, &landing);

    if !rest.clone().any(|stmt| jumps_to(stmt, label.name.value)) {
        return false;
    }
    let body: Vec<&'b Statement<'b>> = rest.collect();
    let Some(last) = body.last() else {
        return false;
    };
    let pre_loop_scope = scope.clone();
    let assignments = loop_assignments(&body, std::iter::empty(), None, scope);
    let span = label.span().join(last.span());
    let loop_ctxs = LoopBodyCtxs::new(ctx, span, span);
    let marks = exit_frame_marks(ctx.flow);
    let _loop = GotoLoopGuard::push(ctx.flow, name);
    walk_loop_body_to_fixed_point(
        &body,
        scope,
        LoopWalk {
            back_edges: BackEdges::Gotos(&marks),
            ..loop_ctxs.walk(&pre_loop_scope, &assignments)
        },
        |_, _| {},
    );
    true
}

/// Whether `stmt` holds a `goto` to `label` in the body it belongs to.
fn jumps_to(stmt: &Statement<'_>, label: &[u8]) -> bool {
    match stmt {
        Statement::Goto(goto) => goto.label.value == label,
        _ => crate::parser::any_nested_statement(stmt, |inner| jumps_to(inner, label)),
    }
}

/// The open frame of a label walked as a loop.
struct GotoLoopGuard<'f> {
    flow: &'f WalkFlow,
}

impl<'f> GotoLoopGuard<'f> {
    fn push(flow: &'f WalkFlow, label: Atom) -> Self {
        flow.gotos.borrow_mut().loops.push((label, Vec::new()));
        Self { flow }
    }
}

impl Drop for GotoLoopGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut gotos) = self.flow.gotos.try_borrow_mut() {
            gotos.loops.pop();
        }
    }
}

/// Forget the `goto`s back to the innermost label walked as a loop, before
/// another walk of its code.
pub(crate) fn clear_goto_back_edges(flow: &WalkFlow) {
    if let Some((_, back)) = flow.gotos.borrow_mut().loops.last_mut() {
        back.clear();
    }
}

/// Remove and return the states the `goto`s back to the innermost label
/// walked as a loop jumped with.
pub(crate) fn take_goto_back_edges(flow: &WalkFlow) -> Vec<ScopeState> {
    flow.gotos
        .borrow_mut()
        .loops
        .last_mut()
        .map(|(_, back)| std::mem::take(back).into_iter().map(|e| e.state).collect())
        .unwrap_or_default()
}
