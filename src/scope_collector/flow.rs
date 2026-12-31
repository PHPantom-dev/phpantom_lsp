//! Which values a variable is given that nothing ever reads.
//!
//! The access list of a [`ScopeMap`](super::ScopeMap) is flat, so it cannot
//! tell whether a write is always followed by another one before the next
//! read.  When asked to, the collector also records a control-flow graph
//! over those accesses as it walks, and [`VarFlow::dead_writes`] solves
//! liveness backwards over it.
//!
//! The graph errs towards more paths than PHP has: any point of a `try` may
//! throw, a condition may go either way, and a `finally` block continues
//! wherever any path into it was headed.  An extra path can only make a
//! value look read, never unread.

use std::collections::HashMap;

use super::scope_map::{AccessKind, AccessRole, VarAccess};

type BlockId = u32;

/// One step of a basic block, in execution order.
#[derive(Debug, Clone, Copy)]
enum Op {
    /// The access at this index of the collected list.
    Access(u32),
    /// An arrow function is created, which captures by value whatever the
    /// accesses `[params_end, end)` read.  Its parameters, which it does
    /// not capture, are the accesses `[params_start, params_end)`.
    Capture {
        params_start: u32,
        params_end: u32,
        end: u32,
    },
    /// Something that may read any variable in the scope.
    ReadAll,
}

#[derive(Debug, Clone, Copy, Default)]
struct Block {
    ops_start: u32,
    ops_end: u32,
    /// Where an exception thrown in the block continues.
    handler: Option<BlockId>,
}

/// Where a jump out of a `finally` block, or to a label, lands.
#[derive(Debug, Clone)]
pub(super) enum Target {
    Block(BlockId),
    Label(String),
}

/// A construct a `break`, `continue`, `return` or `goto` can leave.
#[derive(Debug)]
enum JumpScope {
    /// A loop or `switch`.
    Loop {
        break_to: BlockId,
        continue_to: BlockId,
    },
    /// A `try` whose `finally` block runs before the jump completes.
    Finally {
        entry: BlockId,
        pending: Vec<Target>,
    },
}

/// A variable passed straight to a call that may take it by reference, so
/// that the callee may keep hold of it (`$stmt->bind_param('s', $name)`)
/// and read what is written to it later.
#[derive(Debug, Clone)]
pub(crate) struct ReferenceArgument {
    pub(crate) name: String,
    pub(crate) offset: u32,
}

/// The enclosing function's state while a closure body is walked.
pub(super) struct Suspended {
    current: BlockId,
    handler: Option<BlockId>,
    jumps: Vec<JumpScope>,
    labels: HashMap<String, BlockId>,
    gotos: Vec<(BlockId, String)>,
    deferred: Option<Vec<u32>>,
}

/// The blocks a `try` statement needs until it is closed.
pub(super) struct TryBlocks {
    /// Where the exceptions thrown in the `try` block arrive.
    dispatch: BlockId,
    /// Where an exception no `catch` takes goes.
    outer: Option<BlockId>,
    finally: Option<BlockId>,
}

/// Builds the graph as the collector walks.  Every method does nothing
/// until [`FlowBuilder::enable`] is called, so the collector's other users
/// pay for none of it.
#[derive(Default)]
pub(super) struct FlowBuilder {
    enabled: bool,
    blocks: Vec<Block>,
    ops: Vec<Op>,
    edges: Vec<(BlockId, BlockId)>,
    /// The blocks in roughly the order they run.
    order: Vec<BlockId>,
    current: BlockId,
    handler: Option<BlockId>,
    jumps: Vec<JumpScope>,
    labels: HashMap<String, BlockId>,
    gotos: Vec<(BlockId, String)>,
    /// While an assignment's left side is walked, the writes that only
    /// happen once its right side has been evaluated.
    deferred: Option<Vec<u32>>,
    unsets: Vec<u32>,
    null_writes: Vec<u32>,
    reference_arguments: Vec<ReferenceArgument>,
}

impl FlowBuilder {
    pub(super) fn enable(&mut self) {
        self.enabled = true;
        let entry = self.new_block();
        self.enter(entry);
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    // ── Blocks and edges ────────────────────────────────────────────────

    pub(super) fn current(&self) -> BlockId {
        self.current
    }

    /// Create a block without continuing in it yet.
    pub(super) fn new_block(&mut self) -> BlockId {
        if !self.enabled {
            return 0;
        }
        self.blocks.push(Block {
            handler: self.handler,
            ..Block::default()
        });
        (self.blocks.len() - 1) as BlockId
    }

    pub(super) fn edge(&mut self, from: BlockId, to: BlockId) {
        if self.enabled {
            self.edges.push((from, to));
        }
    }

    /// Continue in `block`, which must not have been entered before: a
    /// block's steps are one contiguous run.
    pub(super) fn enter(&mut self, block: BlockId) {
        if !self.enabled {
            return;
        }
        let at = self.ops.len() as u32;
        if !self.order.is_empty() {
            self.blocks[self.current as usize].ops_end = at;
        }
        let entered = &mut self.blocks[block as usize];
        entered.ops_start = at;
        entered.ops_end = at;
        self.order.push(block);
        self.current = block;
    }

    /// Continue in a new block that runs after `from`.
    pub(super) fn enter_after(&mut self, from: BlockId) {
        let next = self.new_block();
        self.edge(from, next);
        self.enter(next);
    }

    /// Continue in a branch that may not be taken.  Returns the block it
    /// leaves from.
    pub(super) fn fork(&mut self) -> BlockId {
        let from = self.current;
        self.enter_after(from);
        from
    }

    /// Continue where the branch being walked and `other` meet.
    pub(super) fn join(&mut self, other: BlockId) {
        let from = self.current;
        self.enter_after(from);
        self.edge(other, self.current);
    }

    /// Remember where a branch ends, to join it with the others later.
    pub(super) fn end_branch(&self, ends: &mut Vec<BlockId>) {
        if self.enabled {
            ends.push(self.current);
        }
    }

    pub(super) fn join_all(&mut self, ends: &[BlockId]) {
        let next = self.new_block();
        for &end in ends {
            self.edge(end, next);
        }
        self.enter(next);
    }

    /// The code that follows is not reached from here.
    pub(super) fn terminate(&mut self) {
        let next = self.new_block();
        self.enter(next);
    }

    // ── Steps ───────────────────────────────────────────────────────────

    pub(super) fn access(&mut self, index: usize, kind: AccessKind) {
        if !self.enabled {
            return;
        }
        let index = index as u32;
        match &mut self.deferred {
            Some(deferred) if kind == AccessKind::Write => deferred.push(index),
            _ => self.ops.push(Op::Access(index)),
        }
    }

    pub(super) fn read_all(&mut self) {
        if self.enabled {
            self.ops.push(Op::ReadAll);
        }
    }

    /// Hold back the writes recorded from here on.  Returns what
    /// [`Self::apply_deferred`] needs to run them.
    pub(super) fn defer_writes(&mut self) -> Option<Vec<u32>> {
        self.deferred.replace(Vec::new())
    }

    /// Stop holding writes back, and return the ones held.
    pub(super) fn take_deferred(&mut self, outer: Option<Vec<u32>>) -> Vec<u32> {
        std::mem::replace(&mut self.deferred, outer).unwrap_or_default()
    }

    /// Run the writes held back while an assignment's left side was walked.
    pub(super) fn apply_deferred(&mut self, writes: Vec<u32>) {
        self.ops.extend(writes.into_iter().map(Op::Access));
    }

    /// The write at `index` is an `unset()`, which stores no value.
    pub(super) fn mark_unset(&mut self, index: usize) {
        if self.enabled {
            self.unsets.push(index as u32);
        }
    }

    /// The write at `index` stores `null`.
    pub(super) fn mark_null(&mut self, index: usize) {
        if self.enabled {
            self.null_writes.push(index as u32);
        }
    }

    pub(super) fn add_reference_argument(&mut self, name: String, offset: u32) {
        self.reference_arguments
            .push(ReferenceArgument { name, offset });
    }

    // ── Jumps ───────────────────────────────────────────────────────────

    pub(super) fn push_loop(&mut self, break_to: BlockId, continue_to: BlockId) {
        if self.enabled {
            self.jumps.push(JumpScope::Loop {
                break_to,
                continue_to,
            });
        }
    }

    pub(super) fn pop_loop(&mut self) {
        self.jumps.pop();
    }

    /// Leave `levels` loops with a `break`, or continue the outermost of
    /// them.  An unknown level may be any of them.
    pub(super) fn leave_loop(&mut self, levels: Option<u64>, is_continue: bool) {
        if !self.enabled {
            return;
        }
        let mut level = 0;
        let mut through = None;
        for index in (0..self.jumps.len()).rev() {
            match self.jumps[index] {
                JumpScope::Finally { entry, .. } => {
                    self.link(through, Target::Block(entry));
                    through = Some(index);
                }
                JumpScope::Loop {
                    break_to,
                    continue_to,
                } => {
                    level += 1;
                    if levels.is_none_or(|levels| levels.max(1) == level) {
                        let to = if is_continue { continue_to } else { break_to };
                        self.link(through, Target::Block(to));
                        if levels.is_some() {
                            break;
                        }
                    }
                }
            }
        }
        self.terminate();
    }

    /// Leave the function, through every `finally` around this point.
    pub(super) fn leave_function(&mut self) {
        if self.enabled {
            self.through_finallys();
            self.terminate();
        }
    }

    pub(super) fn goto(&mut self, label: &str) {
        if !self.enabled {
            return;
        }
        // Whether the label lies inside the `try` is not known yet, so the
        // jump both runs the `finally` blocks and skips them.
        let through = self.through_finallys();
        self.link(None, Target::Label(label.to_string()));
        if through.is_some() {
            self.link(through, Target::Label(label.to_string()));
        }
        self.terminate();
    }

    pub(super) fn label(&mut self, label: &str) {
        if self.enabled {
            self.fork();
            self.labels.insert(label.to_string(), self.current);
        }
    }

    fn through_finallys(&mut self) -> Option<usize> {
        let mut through = None;
        for index in (0..self.jumps.len()).rev() {
            if let JumpScope::Finally { entry, .. } = self.jumps[index] {
                self.link(through, Target::Block(entry));
                through = Some(index);
            }
        }
        through
    }

    /// Continue at `target` from here, or from the end of the `finally`
    /// block at index `through` of the jump scopes.
    fn link(&mut self, through: Option<usize>, target: Target) {
        match through.map(|index| &mut self.jumps[index]) {
            Some(JumpScope::Finally { pending, .. }) => pending.push(target),
            _ => self.link_from(self.current, target),
        }
    }

    fn link_from(&mut self, from: BlockId, target: Target) {
        match target {
            Target::Block(to) => self.edge(from, to),
            Target::Label(label) => self.gotos.push((from, label)),
        }
    }

    // ── `try` ───────────────────────────────────────────────────────────

    pub(super) fn begin_try(&mut self, has_finally: bool) -> TryBlocks {
        let outer = self.handler;
        let dispatch = self.new_block();
        let finally = (self.enabled && has_finally).then(|| self.new_block());
        if let Some(entry) = finally {
            self.jumps.push(JumpScope::Finally {
                entry,
                pending: Vec::new(),
            });
        }
        if self.enabled {
            self.handler = Some(dispatch);
            self.fork();
        }
        TryBlocks {
            dispatch,
            outer,
            finally,
        }
    }

    /// The `try` block is walked; its `catch` clauses follow.
    pub(super) fn begin_catches(&mut self, blocks: &TryBlocks) {
        if !self.enabled {
            return;
        }
        self.handler = blocks.finally.or(blocks.outer);
        if let Some(uncaught) = self.handler {
            self.edge(blocks.dispatch, uncaught);
        }
        self.order.push(blocks.dispatch);
    }

    pub(super) fn begin_catch(&mut self, blocks: &TryBlocks) {
        self.enter_after(blocks.dispatch);
    }

    /// The `catch` clauses are walked.  `ends` is where the `try` block and
    /// each of them ends.
    pub(super) fn end_catches(&mut self, blocks: &TryBlocks, ends: &[BlockId]) {
        self.handler = blocks.outer;
        let Some(entry) = blocks.finally else {
            self.join_all(ends);
            return;
        };
        for &end in ends {
            self.edge(end, entry);
        }
        self.enter(entry);
    }

    /// Start walking the `finally` block [`Self::end_catches`] entered.
    /// Returns where the jumps that run it are headed, which leave from its
    /// end.
    pub(super) fn begin_finally(&mut self) -> Vec<Target> {
        match self.enabled.then(|| self.jumps.pop()).flatten() {
            Some(JumpScope::Finally { pending, .. }) => pending,
            _ => Vec::new(),
        }
    }

    pub(super) fn end_finally(&mut self, pending: Vec<Target>) {
        if !self.enabled {
            return;
        }
        let end = self.current;
        for target in pending {
            self.link_from(end, target);
        }
        // An exception that ran the block carries on outwards.
        if let Some(outer) = self.handler {
            self.edge(end, outer);
        }
        self.enter_after(end);
    }

    // ── Closures ────────────────────────────────────────────────────────

    /// Start the graph of a closure's body, which shares no variable with
    /// the code around it.
    pub(super) fn begin_closure(&mut self) -> Option<Suspended> {
        if !self.enabled {
            return None;
        }
        let suspended = Suspended {
            current: self.current,
            handler: self.handler.take(),
            jumps: std::mem::take(&mut self.jumps),
            labels: std::mem::take(&mut self.labels),
            gotos: std::mem::take(&mut self.gotos),
            deferred: self.deferred.take(),
        };
        self.terminate();
        Some(suspended)
    }

    /// Return to the code around a closure.
    pub(super) fn end_closure(&mut self, suspended: Option<Suspended>) {
        let Some(suspended) = suspended else { return };
        self.resolve_gotos();
        self.handler = suspended.handler;
        self.jumps = suspended.jumps;
        self.labels = suspended.labels;
        self.gotos = suspended.gotos;
        self.deferred = suspended.deferred;
        self.enter_after(suspended.current);
    }

    /// An arrow function whose parameters are the accesses
    /// `[params_start, params_end)` and whose body is `[params_end, end)`
    /// captures what it reads.
    pub(super) fn capture(&mut self, params_start: usize, params_end: usize, end: usize) {
        if self.enabled {
            self.ops.push(Op::Capture {
                params_start: params_start as u32,
                params_end: params_end as u32,
                end: end as u32,
            });
        }
    }

    fn resolve_gotos(&mut self) {
        for (from, label) in std::mem::take(&mut self.gotos) {
            if let Some(&to) = self.labels.get(&label) {
                self.edges.push((from, to));
            }
        }
    }

    pub(super) fn finish(mut self) -> VarFlow {
        self.resolve_gotos();
        if self.enabled {
            self.blocks[self.current as usize].ops_end = self.ops.len() as u32;
        }
        VarFlow {
            blocks: self.blocks,
            ops: self.ops,
            edges: self.edges,
            order: self.order,
            unsets: self.unsets,
            null_writes: self.null_writes,
            reference_arguments: self.reference_arguments,
        }
    }
}

/// The control flow between the accesses of a
/// [`ScopeMap`](super::ScopeMap).
#[derive(Debug, Default)]
pub(crate) struct VarFlow {
    blocks: Vec<Block>,
    ops: Vec<Op>,
    edges: Vec<(BlockId, BlockId)>,
    order: Vec<BlockId>,
    /// Access indices, ascending.
    unsets: Vec<u32>,
    /// Access indices, in the order their assignments end.
    null_writes: Vec<u32>,
    /// Every argument a callee may hold on to by reference.
    pub(crate) reference_arguments: Vec<ReferenceArgument>,
}

/// What a step does to one of the variables being solved for.
#[derive(Clone, Copy)]
enum Effect {
    Read(u32),
    Write { variable: u32, access: u32 },
    Unset(u32),
    ReadAll,
}

impl VarFlow {
    /// The indices in `accesses`, ascending, of the writes whose value no
    /// path reads.
    ///
    /// Only variables that are written more than once, and those a `catch`
    /// binds, are looked at: a lone write is unread only when the variable
    /// is.
    pub(crate) fn dead_writes(&self, accesses: &[VarAccess]) -> Vec<usize> {
        let variables = overwritten_variables(accesses);
        if variables.is_empty() {
            return Vec::new();
        }

        let (effects, ranges) = self.effects(accesses, &variables);
        let successors = self.successors();
        let words = variables.len().div_ceil(64);
        // The variables whose value on entry to a block some path reads.
        let mut live_in = vec![0u64; words * self.blocks.len()];
        let mut live = vec![0u64; words];
        let mut thrown = vec![0u64; words];
        let mut dead = Vec::new();

        let mut settled = false;
        loop {
            let mut changed = false;
            for &block in self.order.iter().rev() {
                let row = |id: BlockId| {
                    let start = id as usize * words;
                    start..start + words
                };
                live.fill(0);
                for &next in successors.of(block) {
                    merge(&mut live, &live_in[row(next)]);
                }
                match self.blocks[block as usize].handler {
                    Some(handler) => thrown.copy_from_slice(&live_in[row(handler)]),
                    None => thrown.fill(0),
                }
                merge(&mut live, &thrown);

                for effect in effects[ranges[block as usize].clone()].iter().rev() {
                    match *effect {
                        Effect::Read(variable) => set(&mut live, variable),
                        Effect::ReadAll => live.fill(u64::MAX),
                        Effect::Write { variable, access } => {
                            if settled && !is_set(&live, variable) {
                                dead.push(access as usize);
                            }
                            clear(&mut live, variable);
                            merge(&mut live, &thrown);
                        }
                        Effect::Unset(variable) => {
                            clear(&mut live, variable);
                            merge(&mut live, &thrown);
                        }
                    }
                }

                let entry = &mut live_in[row(block)];
                if entry != live.as_slice() {
                    entry.copy_from_slice(&live);
                    changed = true;
                }
            }
            if settled {
                break;
            }
            // One more pass over the settled sets collects the writes.
            settled = !changed;
        }

        dead.sort_unstable();
        dead
    }

    /// Whether the write at `index` stores the literal `null`.
    pub(crate) fn stores_null(&self, index: usize) -> bool {
        self.null_writes.contains(&(index as u32))
    }

    /// Each block's effects on `variables`, as one list and the range of it
    /// that belongs to each block.
    fn effects(
        &self,
        accesses: &[VarAccess],
        variables: &HashMap<&str, u32>,
    ) -> (Vec<Effect>, Vec<std::ops::Range<usize>>) {
        let mut effects = Vec::new();
        let mut ranges = vec![0..0; self.blocks.len()];
        for (block, range) in self.blocks.iter().zip(&mut ranges) {
            let start = effects.len();
            for op in &self.ops[block.ops_start as usize..block.ops_end as usize] {
                match *op {
                    Op::ReadAll => effects.push(Effect::ReadAll),
                    Op::Access(access) => {
                        let VarAccess { name, kind, .. } = &accesses[access as usize];
                        let Some(&variable) = variables.get(name.as_str()) else {
                            continue;
                        };
                        effects.push(match kind {
                            // A read-write (`$x .= …`, a by-reference
                            // argument) keeps the value it read in use.
                            AccessKind::Read | AccessKind::ReadWrite => Effect::Read(variable),
                            AccessKind::Write if self.unsets.binary_search(&access).is_ok() => {
                                Effect::Unset(variable)
                            }
                            AccessKind::Write => Effect::Write { variable, access },
                        });
                    }
                    Op::Capture {
                        params_start,
                        params_end,
                        end,
                    } => {
                        let params = &accesses[params_start as usize..params_end as usize];
                        for access in &accesses[params_end as usize..end as usize] {
                            if access.kind != AccessKind::Write
                                && let Some(&variable) = variables.get(access.name.as_str())
                                && !params.iter().any(|param| param.name == access.name)
                            {
                                effects.push(Effect::Read(variable));
                            }
                        }
                    }
                }
            }
            *range = start..effects.len();
        }
        (effects, ranges)
    }

    fn successors(&self) -> Successors {
        let mut starts = vec![0u32; self.blocks.len() + 1];
        for &(from, _) in &self.edges {
            starts[from as usize + 1] += 1;
        }
        for index in 1..starts.len() {
            starts[index] += starts[index - 1];
        }
        let mut next = starts.clone();
        let mut targets = vec![0; self.edges.len()];
        for &(from, to) in &self.edges {
            let slot = &mut next[from as usize];
            targets[*slot as usize] = to;
            *slot += 1;
        }
        Successors { starts, targets }
    }
}

/// Every block's successors, stored back to back.
struct Successors {
    starts: Vec<u32>,
    targets: Vec<BlockId>,
}

impl Successors {
    fn of(&self, block: BlockId) -> &[BlockId] {
        let block = block as usize;
        &self.targets[self.starts[block] as usize..self.starts[block + 1] as usize]
    }
}

/// Number the variables a write can be dead for while another is read.
fn overwritten_variables(accesses: &[VarAccess]) -> HashMap<&str, u32> {
    let mut writes: HashMap<&str, u32> = HashMap::new();
    for access in accesses {
        if access.kind == AccessKind::Write {
            *writes.entry(access.name.as_str()).or_default() +=
                if access.role == AccessRole::CatchBinding {
                    2
                } else {
                    1
                };
        }
    }
    writes.retain(|_, count| *count > 1);
    for (index, number) in writes.values_mut().enumerate() {
        *number = index as u32;
    }
    writes
}

fn merge(into: &mut [u64], from: &[u64]) {
    for (into, from) in into.iter_mut().zip(from) {
        *into |= from;
    }
}

fn set(bits: &mut [u64], index: u32) {
    bits[index as usize / 64] |= 1 << (index % 64);
}

fn clear(bits: &mut [u64], index: u32) {
    bits[index as usize / 64] &= !(1 << (index % 64));
}

fn is_set(bits: &[u64], index: u32) -> bool {
    bits[index as usize / 64] & (1 << (index % 64)) != 0
}
