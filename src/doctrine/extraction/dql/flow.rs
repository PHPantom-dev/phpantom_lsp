//! The paths through a function body, followed to find the uses of a DQL
//! variable that some path to the query never declares.

use crate::symbol_map::extraction::prelude::*;

/// A query builder call along a path: one declaring a variable, or one
/// using the variable of the tracked use at the index.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PathEvent<'a> {
    Declare(&'a str),
    Use(usize),
}

/// For each use the events `Use` mark, of the variable `aliases` gives at
/// its index, whether some path through `statements` makes the use and
/// never declares its variable.  `events` are the calls made along the
/// paths, by where each is made.
pub(crate) fn undeclared_on_some_path(
    statements: &[Statement<'_>],
    events: &mut [(u32, PathEvent<'_>)],
    aliases: &[&str],
) -> Vec<bool> {
    events.sort_by_key(|(at, _)| *at);
    let paths = Paths { events, aliases };
    let flow = paths.statements(statements, vec![NOTHING_YET; aliases.len()]);
    let mut exits = flow.next;
    merge(&mut exits, &flow.exits);
    exits.iter().map(|state| state & UNDECLARED != 0).collect()
}

/// For each use a function body's paths are followed for, the states the
/// paths reaching a point are in, one bit each: whether the use's variable
/// has been declared, and whether the use has been passed.  The variables
/// a builder declares count however late in its path they are declared,
/// so a use is only wrong on a path that passes it and never declares its
/// variable, and paths that agree on both can be merged.  An empty set
/// means no path reaches the point.
type States = Vec<u8>;

const NOTHING_YET: u8 = 0b0001;

const DECLARED: u8 = 0b0010;

const UNDECLARED: u8 = 0b0100;

const USED_DECLARED: u8 = 0b1000;

fn merge(into: &mut States, from: &States) {
    for (a, b) in into.iter_mut().zip(from) {
        *a |= b;
    }
}

fn unreachable(states: &States) -> bool {
    states.iter().all(|s| *s == 0)
}

/// Where the paths through a statement go: on to the next one, out of the
/// loop or `switch` around it, to the loop's next iteration, or out of
/// the function.  A path that throws goes nowhere a query is run.
struct Flow {
    next: States,
    breaks: States,
    continues: States,
    exits: States,
}

impl Flow {
    fn to_next(next: States) -> Self {
        let len = next.len();
        Self {
            next,
            breaks: vec![0; len],
            continues: vec![0; len],
            exits: vec![0; len],
        }
    }

    fn nowhere(len: usize) -> Self {
        Self::to_next(vec![0; len])
    }

    /// Take in the paths of another branch alongside this one's.
    fn join(&mut self, other: &Flow) {
        merge(&mut self.next, &other.next);
        self.leave_with(other);
    }

    /// Take in the paths that leave `other` other than by going on.
    fn leave_with(&mut self, other: &Flow) {
        merge(&mut self.breaks, &other.breaks);
        merge(&mut self.continues, &other.continues);
        merge(&mut self.exits, &other.exits);
    }
}

/// Follows the tracked uses of a function body along each path through
/// its statements.  Control flow inside an expression (`?:`, `&&`,
/// `match`) is read as though every part of it runs, which can only make
/// a path declare more.
struct Paths<'p, 'a> {
    events: &'p [(u32, PathEvent<'a>)],
    aliases: &'p [&'p str],
}

impl Paths<'_, '_> {
    /// Apply the calls made in the source range `start..end`.
    fn apply(&self, states: &mut States, start: u32, end: u32) {
        let from = self.events.partition_point(|(at, _)| *at < start);
        for (at, event) in &self.events[from..] {
            if *at >= end {
                break;
            }
            match event {
                PathEvent::Use(index) => {
                    let s = &mut states[*index];
                    *s = ((*s & (NOTHING_YET | DECLARED)) << 2)
                        | (*s & (UNDECLARED | USED_DECLARED));
                }
                PathEvent::Declare(alias) => {
                    for (site_alias, s) in self.aliases.iter().zip(states.iter_mut()) {
                        if site_alias != alias {
                            continue;
                        }
                        let mut next = 0;
                        if *s & (NOTHING_YET | DECLARED) != 0 {
                            next |= DECLARED;
                        }
                        if *s & (UNDECLARED | USED_DECLARED) != 0 {
                            next |= USED_DECLARED;
                        }
                        *s = next;
                    }
                }
            }
        }
    }

    fn apply_span(&self, states: &mut States, node: &impl HasSpan) {
        let span = node.span();
        self.apply(states, span.start.offset, span.end.offset);
    }

    fn statements(&self, statements: &[Statement<'_>], states: States) -> Flow {
        let mut flow = Flow::to_next(states);
        for statement in statements {
            if unreachable(&flow.next) {
                break;
            }
            let next = std::mem::take(&mut flow.next);
            let inner = self.statement(statement, next);
            flow.next = inner.next.clone();
            flow.leave_with(&inner);
        }
        flow
    }

    fn statement(&self, statement: &Statement<'_>, mut states: States) -> Flow {
        let len = states.len();
        match statement {
            Statement::Block(block) => self.statements(block.statements.as_slice(), states),
            Statement::Namespace(namespace) => {
                self.statements(namespace.statements().as_slice(), states)
            }
            Statement::If(if_stmt) => {
                self.apply_span(&mut states, if_stmt.condition);
                let mut flow = self.statements(if_stmt.body.statements(), states.clone());
                for (condition, statements) in if_stmt.body.else_if_clauses() {
                    self.apply_span(&mut states, condition);
                    flow.join(&self.statements(statements, states.clone()));
                }
                match if_stmt.body.else_statements() {
                    Some(statements) => flow.join(&self.statements(statements, states)),
                    None => merge(&mut flow.next, &states),
                }
                flow
            }
            Statement::While(while_stmt) => {
                self.apply_span(&mut states, while_stmt.condition);
                let body = self.statements(while_stmt.body.statements(), states.clone());
                self.after_loop(states, body, |_| {})
            }
            Statement::Foreach(foreach) => {
                self.apply(
                    &mut states,
                    foreach.span().start.offset,
                    foreach.body.span().start.offset,
                );
                let body = self.statements(foreach.body.statements(), states.clone());
                self.after_loop(states, body, |_| {})
            }
            Statement::For(for_stmt) => {
                for expr in for_stmt
                    .initializations
                    .iter()
                    .chain(for_stmt.conditions.iter())
                {
                    self.apply_span(&mut states, *expr);
                }
                let body = self.statements(for_stmt.body.statements(), states.clone());
                self.after_loop(states, body, |next| {
                    for expr in for_stmt.increments.iter().chain(for_stmt.conditions.iter()) {
                        self.apply_span(next, *expr);
                    }
                })
            }
            Statement::DoWhile(do_while) => {
                let body = self.statements(std::slice::from_ref(do_while.statement), states);
                let mut next = body.next.clone();
                merge(&mut next, &body.continues);
                self.apply_span(&mut next, do_while.condition);
                merge(&mut next, &body.breaks);
                let mut flow = Flow::to_next(next);
                merge(&mut flow.exits, &body.exits);
                flow
            }
            Statement::Switch(switch) => {
                self.apply_span(&mut states, switch.expression);
                let mut flow = Flow::nowhere(len);
                let mut unmatched = states;
                let mut falling = vec![0; len];
                let mut has_default = false;
                for case in switch.body.cases().iter() {
                    match case {
                        SwitchCase::Expression(case) => {
                            self.apply_span(&mut unmatched, case.expression);
                        }
                        SwitchCase::Default(_) => has_default = true,
                    }
                    merge(&mut falling, &unmatched);
                    let body = self.statements(case.statements(), falling);
                    falling = body.next;
                    // A `continue` aimed at a `switch` acts as a `break`.
                    merge(&mut flow.next, &body.breaks);
                    merge(&mut flow.next, &body.continues);
                    merge(&mut flow.exits, &body.exits);
                }
                merge(&mut flow.next, &falling);
                if !has_default {
                    merge(&mut flow.next, &unmatched);
                }
                flow
            }
            Statement::Try(try_stmt) => {
                let body = self.statements(try_stmt.block.statements.as_slice(), states.clone());
                // A catch is entered from anywhere in the block; from its
                // start or its end, a path has made fewer calls or more.
                let mut caught = states;
                merge(&mut caught, &body.next);
                let mut flow = Flow::to_next(body.next.clone());
                flow.leave_with(&body);
                for catch in try_stmt.catch_clauses.iter() {
                    let handler =
                        self.statements(catch.block.statements.as_slice(), caught.clone());
                    flow.join(&handler);
                }
                let Some(finally) = &try_stmt.finally_clause else {
                    return flow;
                };
                let block = finally.block.statements.as_slice();
                for leaving in [&mut flow.breaks, &mut flow.continues, &mut flow.exits] {
                    self.apply_span(leaving, &finally.block);
                }
                let after = self.statements(block, std::mem::take(&mut flow.next));
                flow.next = after.next.clone();
                flow.leave_with(&after);
                flow
            }
            Statement::Return(ret) => {
                self.apply_span(&mut states, ret);
                let mut flow = Flow::nowhere(len);
                flow.exits = states;
                flow
            }
            Statement::Break(brk) => {
                let mut flow = Flow::nowhere(len);
                if loop_level(brk.level) == 1 {
                    flow.breaks = states;
                }
                flow
            }
            Statement::Continue(cont) => {
                let mut flow = Flow::nowhere(len);
                if loop_level(cont.level) == 1 {
                    flow.continues = states;
                }
                flow
            }
            Statement::Expression(expr_stmt) if ends_script(expr_stmt.expression) => {
                Flow::nowhere(len)
            }
            _ => {
                self.apply_span(&mut states, statement);
                Flow::to_next(states)
            }
        }
    }

    /// The paths out of a loop entered with `entry`, whose body is `body`
    /// and whose next iteration starts with `repeat`.  One pass through
    /// the body is enough: a path that goes round more than once only
    /// adds calls to one that goes round once.
    fn after_loop(&self, entry: States, body: Flow, repeat: impl FnOnce(&mut States)) -> Flow {
        let mut again = body.next;
        merge(&mut again, &body.continues);
        repeat(&mut again);
        let mut next = entry;
        merge(&mut next, &again);
        merge(&mut next, &body.breaks);
        let mut flow = Flow::to_next(next);
        merge(&mut flow.exits, &body.exits);
        flow
    }
}

/// How many loops a `break` or `continue` leaves.  Paths that leave more
/// than one are not followed.
fn loop_level(level: Option<&Expression<'_>>) -> u64 {
    match level {
        None => 1,
        Some(Expression::Literal(literal::Literal::Integer(integer))) => integer.value.unwrap_or(0),
        Some(_) => 0,
    }
}

/// Whether the expression statement `expr` throws or exits.
fn ends_script(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Throw(_) | Expression::Construct(Construct::Exit(_) | Construct::Die(_))
    )
}
