use mago_syntax::cst::{Expression, Literal};

use super::{ScopeState, WalkFlow};

// ─── Loop exit edges ────────────────────────────────────────────────────────

/// The scope states that jump out of one breakable structure.
#[derive(Default)]
pub(crate) struct ExitEdges {
    /// States that left the structure entirely (`break`).  They join the
    /// code *after* it.
    pub breaks: Vec<ScopeState>,
    /// States that skipped to the next iteration (`continue`).  They join
    /// the end of the loop body, which is what the back edge and the
    /// exit condition both see.
    pub continues: Vec<ScopeState>,
    /// The entry a keyed `foreach` over an array's own keys is visiting;
    /// see [`set_visited_entry`].
    visited_entry: Option<VisitedEntry>,
}

/// The entry a keyed `foreach` visits on each pass: the array, the key
/// variable, and the value variable it binds to what is there.
pub(crate) struct VisitedEntry {
    pub array: String,
    pub key_var: String,
    pub value_var: String,
    /// `array[key_var]`, the synthetic key of the entry.
    pub element: String,
}

/// Tell the innermost frame which entry its loop is visiting.
///
/// A `continue` that left the entry as the loop found it has nothing
/// recorded under the entry's key, so the join at the end of the body
/// would forget what every other path wrote there. The value variable
/// still stands for the entry on such a path, narrowed by what the body
/// proved about it, so the edge takes its type for the entry.
pub(crate) fn set_visited_entry(flow: &WalkFlow, entry: VisitedEntry) {
    if let Some(frame) = flow.exit_edges.borrow_mut().last_mut() {
        frame.visited_entry = Some(entry);
    }
}

/// An open exit-edge frame for a loop or `switch` whose body is being
/// walked.
///
/// [`Self::pop`] closes it and hands back what jumped out; a guard that is
/// dropped without being popped (a panic unwinding out of the body) still
/// closes its frame, so the frames of the structures around it stay
/// aligned with the walk that owns them.
#[must_use]
pub(crate) struct ExitFrameGuard<'f> {
    flow: &'f WalkFlow,
    popped: bool,
}

impl<'f> ExitFrameGuard<'f> {
    /// Open an exit-edge frame for a body about to be walked.
    pub(crate) fn push(flow: &'f WalkFlow) -> Self {
        flow.exit_edges.borrow_mut().push(ExitEdges::default());
        Self {
            flow,
            popped: false,
        }
    }

    /// Close the frame and return what jumped out of it.
    pub(crate) fn pop(mut self) -> ExitEdges {
        self.popped = true;
        self.flow.exit_edges.borrow_mut().pop().unwrap_or_default()
    }
}

impl Drop for ExitFrameGuard<'_> {
    fn drop(&mut self) {
        if self.popped {
            return;
        }
        // Unwinding through a borrow (a panic inside `record_exit_edge`)
        // must not become a second panic here.
        if let Ok(mut frames) = self.flow.exit_edges.try_borrow_mut() {
            frames.pop();
        }
    }
}

/// Discard the edges recorded so far by the innermost frame.
///
/// A loop body is walked several times to propagate loop-carried types;
/// only the last walk's edges describe the loop, so each walk starts from
/// a clean frame.
pub(crate) fn clear_exit_frame(flow: &WalkFlow) {
    if let Some(frame) = flow.exit_edges.borrow_mut().last_mut() {
        frame.breaks.clear();
        frame.continues.clear();
    }
}

/// How many `break` and `continue` states one open frame held at some
/// point of the walk; see [`exit_frame_marks`].
pub(crate) struct ExitFrameMark {
    breaks: usize,
    continues: usize,
}

/// What every open frame holds now, to rewind them to with
/// [`rewind_exit_frames`].
pub(crate) fn exit_frame_marks(flow: &WalkFlow) -> Vec<ExitFrameMark> {
    flow.exit_edges
        .borrow()
        .iter()
        .map(|frame| ExitFrameMark {
            breaks: frame.breaks.len(),
            continues: frame.continues.len(),
        })
        .collect()
}

/// Drop the states recorded into the open frames since `marks` was taken.
///
/// Code walked more than once inside a loop that is not a loop statement
/// (the code after a label a `goto` jumps back to) cannot clear the frames
/// of the loops around it, which hold their own earlier edges too; it
/// takes back only what its last walk added.
pub(crate) fn rewind_exit_frames(flow: &WalkFlow, marks: &[ExitFrameMark]) {
    let mut frames = flow.exit_edges.borrow_mut();
    for (frame, mark) in frames.iter_mut().zip(marks) {
        frame.breaks.truncate(mark.breaks);
        frame.continues.truncate(mark.continues);
    }
}

/// Pass every `break` and `continue` state recorded into the open frames
/// since `marks` was taken through `through`, which may leave it
/// unreachable to drop it.
///
/// A jump out of a `try` body runs its `finally` block on the way, so the
/// state that reaches the loop is the one the block leaves. The states are
/// taken out of the frames before `through` runs, since a jump the block
/// makes itself records into the same frames.
pub(crate) fn pass_exit_edges_since(
    flow: &WalkFlow,
    marks: &[ExitFrameMark],
    mut through: impl FnMut(&mut ScopeState),
) {
    let mut taken: Vec<(usize, Vec<ScopeState>, Vec<ScopeState>)> = {
        let mut frames = flow.exit_edges.borrow_mut();
        frames
            .iter_mut()
            .zip(marks)
            .enumerate()
            .filter(|(_, (frame, mark))| {
                frame.breaks.len() > mark.breaks || frame.continues.len() > mark.continues
            })
            .map(|(index, (frame, mark))| {
                (
                    index,
                    frame.breaks.split_off(mark.breaks.min(frame.breaks.len())),
                    frame
                        .continues
                        .split_off(mark.continues.min(frame.continues.len())),
                )
            })
            .collect()
    };
    if taken.is_empty() {
        return;
    }
    for (_, breaks, continues) in &mut taken {
        for state in breaks.iter_mut().chain(continues.iter_mut()) {
            through(state);
        }
    }
    let mut frames = flow.exit_edges.borrow_mut();
    for (index, breaks, continues) in taken {
        if let Some(frame) = frames.get_mut(index) {
            frame
                .breaks
                .extend(breaks.into_iter().filter(|state| !state.unreachable));
            frame
                .continues
                .extend(continues.into_iter().filter(|state| !state.unreachable));
        }
    }
}

/// Fold the innermost frame's `continue` states into `scope` and remove
/// them.
///
/// A `continue` rejoins the loop at the end of the body, so its state is
/// an alternative to the fall-through both for the next iteration and for
/// the exit condition that follows.
pub(crate) fn drain_continue_edges(flow: &WalkFlow, scope: &mut ScopeState) {
    merge_exit_edges(scope, &take_continue_edges(flow));
}

/// Remove and return the innermost frame's `continue` states.
pub(crate) fn take_continue_edges(flow: &WalkFlow) -> Vec<ScopeState> {
    flow.exit_edges
        .borrow_mut()
        .last_mut()
        .map(|frame| std::mem::take(&mut frame.continues))
        .unwrap_or_default()
}

/// Record the state a `break` or `continue` carries out of the structure
/// its `level` names (1 = innermost, the default).
///
/// A level naming more structures than are open (or one written as
/// something other than an integer literal) is attributed to the
/// outermost open frame, which is the closest reachable approximation.
pub(crate) fn record_exit_edge(
    flow: &WalkFlow,
    level: Option<u32>,
    is_break: bool,
    scope: &ScopeState,
) {
    if scope.unreachable {
        return;
    }
    let mut frames = flow.exit_edges.borrow_mut();
    let depth = frames.len();
    if depth == 0 {
        return;
    }
    let level = level.unwrap_or(1).max(1) as usize;
    let index = depth.saturating_sub(level);
    let frame = &mut frames[index];
    if is_break {
        frame.breaks.push(scope.clone());
        return;
    }
    let mut state = scope.clone();
    if let Some(entry) = &frame.visited_entry
        && !state.contains(&entry.element)
        && state.is_existing_key(&entry.array, &entry.key_var)
        && state.holds_same_keys(&entry.value_var, &entry.element)
    {
        let value = state.get(&entry.value_var);
        if !value.is_empty() {
            let value = value.to_vec();
            state.set(&entry.element, value);
        }
    }
    frame.continues.push(state);
}

/// The integer level of a `break`/`continue`, when it is written as a
/// literal.  `break;` and a computed level both yield `None`.
pub(crate) fn exit_level(level: Option<&Expression<'_>>) -> Option<u32> {
    match level? {
        Expression::Literal(Literal::Integer(lit)) => {
            crate::atom::bytes_to_str(lit.raw).parse().ok()
        }
        _ => None,
    }
}

/// Fold a set of exit states into `scope` as alternative incoming paths.
///
/// A member path, offset or call key only one of them holds is read afresh,
/// as at the end of an `if`: a path that wrote the array a `count($a)` was
/// remembered for before it left no longer holds that count.
pub(crate) fn merge_exit_edges(scope: &mut ScopeState, edges: &[ScopeState]) {
    for edge in edges {
        scope.merge_branch_rereading_one_sided_keys(edge);
    }
}
