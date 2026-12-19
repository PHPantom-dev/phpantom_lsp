//! Seeding a function's `static $var;` locals.
//!
//! A `static` local is the one variable in a body whose value does not come
//! from anything the walker passes on its way down: it keeps whatever an
//! *earlier* call left there, and that assignment can sit in a branch this
//! call never reaches.
//!
//! ```php
//! function info(?Configuration $config = null) {
//!     static $lastConfig;
//!     if ($config !== null) {
//!         $lastConfig = $config;   // the call that stores it …
//!         return null;
//!     }
//!     $config = $lastConfig ?: new Configuration();  // … is never this one
//! }
//! ```
//!
//! Walking top to bottom reads `$lastConfig` as never assigned, because the
//! only assignment to it is behind a `return` in the other branch.  The
//! declaration is therefore seeded up front from the union of its own
//! initialiser (`null` when it has none) and every value the body assigns
//! to the name, which is the set of values a `static` can actually hold on
//! entry.
//!
//! A static the body changes in place holds whatever the calls before this
//! one grew it into, which no assignment names: after `static $calls = 0;`
//! and `$calls++;` it is any count, and after `static $cache = [];` and
//! `$cache[$key] = …;` the array those writes built.  What such a write,
//! or an assignment whose value the entry scope cannot tell (`$last =
//! $item;` inside a loop), leaves in it depends on what the body held when
//! it ran, which only the flow through the body tells, so the body is
//! walked for it: what the static holds wherever a call ends is a value the
//! next call starts from.  An operator's result (`$calls++`, `$total +=
//! $amount`) would grow without end that way, so a static an operator
//! changes has its literals widened to the types they belong to and its
//! arrays to a bare `array`.  So does one a closure changes through
//! `use (&$calls)`, whose writes the walk of the function does not apply.
//! One handed to a by-reference parameter, or bound to another name by
//! reference (`$alias = &$cache;`), could hold anything, and is left
//! untyped.  So is one a `function &name()` returns: the caller gets the
//! static's slot itself, and can store anything there for the next call to
//! find.

use std::cell::RefCell;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

use crate::atom::{atom, bytes_to_str};
use crate::parser::for_each_nested_statement_list;
use crate::php_type::{PhpType, TypeKind};
use crate::types::ResolvedType;

use super::walk_ctx::ForwardWalkCtx;
use super::{
    ScopeState, branch_exits_stmts, push_return_frame, suspend_snapshot_recording,
    walk_body_forward,
};

/// How deep to look for `static` declarations.
///
/// The walk descends through the block structure of one function body,
/// which real code keeps shallow; the bound is a backstop, not a budget.
const MAX_BODY_DEPTH: u8 = 24;

thread_local! {
    /// Bodies whose `static` locals are being settled, as `(source
    /// address, body offset)` pairs.
    ///
    /// Settling walks the body, and that walk can resolve a call to the
    /// same function, whose body is seeded in turn.  Re-entry for the same
    /// body seeds it without settling.
    static SETTLING: RefCell<Vec<(usize, u32)>> = const { RefCell::new(Vec::new()) };
}

/// RAII entry in [`SETTLING`].
struct SettlingGuard {
    key: (usize, u32),
}

impl SettlingGuard {
    fn enter(key: (usize, u32)) -> Option<Self> {
        SETTLING.with(|stack| {
            let mut stack = stack.borrow_mut();
            if stack.contains(&key) {
                return None;
            }
            stack.push(key);
            Some(Self { key })
        })
    }
}

impl Drop for SettlingGuard {
    fn drop(&mut self) {
        SETTLING.with(|stack| {
            let mut stack = stack.borrow_mut();
            if let Some(pos) = stack.iter().rposition(|k| *k == self.key) {
                stack.remove(pos);
            }
        });
    }
}

/// Seed every `static $var;` a body declares with what it can hold on
/// entry.
///
/// Call after the parameters are seeded: an assignment like
/// `$lastConfig = $config;` is resolved against the scope as it stands, so
/// the parameter it copies has to be in there already.
///
/// Costs nothing for a body with no `static` declaration, which is nearly
/// all of them: the first walk stops at the statement list it was given
/// without resolving anything.
pub(crate) fn seed_static_locals<'b>(
    scope: &mut ScopeState,
    body: &[&'b Statement<'b>],
    returns_by_reference: bool,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut declarations: Vec<(&'b str, Option<&'b Expression<'b>>)> = Vec::new();
    for stmt in body {
        collect_static_declarations(stmt, &mut declarations, 0);
    }
    if declarations.is_empty() {
        return;
    }

    let mut writes = StaticWrites {
        seeds: Vec::new(),
        returns_by_reference,
        shared: None,
        scope,
        ctx,
    };
    for (name, value) in declarations {
        if !writes.seeds.iter().any(|seed| seed.name == name) {
            writes.seeds.push(Seed::new(name));
        }
        match value {
            Some(value) => {
                let types = super::assignment::resolve_rhs_with_scope(value, scope, ctx);
                writes.add(name, types);
            }
            None => writes.add(name, vec![ResolvedType::from_type_string(PhpType::null())]),
        }
    }
    for stmt in body {
        StaticWriteCollector.walk_statement(stmt, &mut writes);
    }

    let mut seeds = writes.seeds;
    for seed in &mut seeds {
        seed.widen_for_changes();
    }
    settle_across_calls(&mut seeds, scope, body, ctx);
    seed_scope(scope, &seeds);
}

/// Bind each static's name in `scope` to what it can hold on entry.
fn seed_scope(scope: &mut ScopeState, seeds: &[Seed<'_>]) {
    for seed in seeds {
        // `static` binds the name to the function's static slot by
        // reference.
        scope.detach_reference_captures(seed.name);
        scope.unbind_reference(&atom(seed.name));
        if seed.is_known() {
            scope.set(seed.name, seed.types.clone());
        } else {
            // Holding something the walker cannot name: the variable is
            // still in scope, so record it as known-but-untyped rather than
            // leaving reads of it to look undefined.
            scope.set_empty(seed.name);
        }
    }
}

/// Grow the entry of every static the walk has to tell about by what a
/// call leaves in it, until no call can leave anything new.
///
/// Each round walks the body from the entries so far, and what a static
/// holds at each way out of it, a `return` or the end of the body, is a
/// value the next call can start from.  A round that adds nothing settles
/// them.  Widened, an operator's result is one of a few types, so a round
/// per operator to add them and one more to see that nothing changed is
/// as many as the entries need.  What the other writes leave is kept as
/// it is, which settles in a round unless a write builds on what the
/// static already held (`$seen[] = $seen`); one that has not settled
/// after two rounds is widened the way an operator's is, or given up on
/// when an assignment, not an offset, is what keeps changing it.
fn settle_across_calls(
    seeds: &mut [Seed<'_>],
    scope: &ScopeState,
    body: &[&Statement<'_>],
    ctx: &ForwardWalkCtx<'_>,
) {
    let rounds: usize = seeds
        .iter()
        .filter(|seed| seed.is_known())
        .map(|seed| seed.operator_steps + if seed.walked { 2 } else { 0 })
        .sum();
    if rounds == 0 {
        return;
    }
    let Some(first) = body.first() else {
        return;
    };
    let Some(_guard) = SettlingGuard::enter((
        ctx.file.content.as_ptr() as usize,
        first.span().start.offset,
    )) else {
        return;
    };
    let cursorless = ctx.with_cursor_offset(u32::MAX);
    let walk_ctx = cursorless.with_cursor_scope(None);
    // A transient read of the body: it must not write into an active
    // diagnostic scope cache.
    let _suspend = suspend_snapshot_recording();
    let mut growing: Vec<bool> = vec![false; seeds.len()];
    for _ in 0..=rounds {
        let mut trial = scope.clone();
        seed_scope(&mut trial, seeds);
        let Some(exit) = scope_at_exits(body, trial, &walk_ctx) else {
            return;
        };
        growing.fill(false);
        for (seed, grew) in seeds.iter_mut().zip(growing.iter_mut()) {
            if !seed.settles() {
                continue;
            }
            // A path that unset the name leaves the static's slot as it
            // was.
            if !exit.contains(seed.name) {
                continue;
            }
            let left = exit.get(seed.name);
            if left.is_empty() {
                seed.unknown = true;
            } else {
                *grew = seed.absorb(left);
            }
        }
        if !growing.contains(&true) {
            return;
        }
    }
    for (seed, _) in seeds
        .iter_mut()
        .zip(&growing)
        .filter(|(seed, grew)| **grew && !seed.widened)
    {
        if seed.assigned_by_walk {
            seed.unknown = true;
        } else {
            seed.widened = true;
            seed.widen_for_changes();
        }
    }
}

/// The scope a walk of `body` from `scope` leaves with, joined over every
/// way out: each `return`, and the end of the body when a path falls
/// through to it.  `None` when every path throws.
fn scope_at_exits(
    body: &[&Statement<'_>],
    mut scope: ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ScopeState> {
    let return_frame = push_return_frame(ctx.flow);
    walk_body_forward(body.iter().copied(), &mut scope, ctx);
    let returned = return_frame.finish();
    let falls_through =
        !scope.unreachable && !branch_exits_stmts(body.iter().copied(), &scope, ctx);
    match returned {
        Some(returned) if falls_through => {
            scope.merge_branch(&returned);
            Some(scope)
        }
        Some(returned) => Some(returned),
        None if falls_through => Some(scope),
        None => None,
    }
}

/// Record every `static $a, $b = expr;` declaration in a statement tree,
/// with its initialiser.
fn collect_static_declarations<'b>(
    stmt: &'b Statement<'b>,
    declarations: &mut Vec<(&'b str, Option<&'b Expression<'b>>)>,
    depth: u8,
) {
    if depth > MAX_BODY_DEPTH {
        return;
    }
    if let Statement::Static(static_stmt) = stmt {
        for item in static_stmt.items.iter() {
            declarations.push((bytes_to_str(item.variable().name), item.value()));
        }
        return;
    }
    for_each_nested_statement_list(stmt, |nested| {
        for inner in nested {
            collect_static_declarations(inner, declarations, depth + 1);
        }
    });
}

/// What one `static` local can hold on entry.
struct Seed<'b> {
    name: &'b str,
    /// Its initialiser and every value the body assigns to it, and once
    /// settled, what a call can leave in it.
    types: Vec<ResolvedType>,
    /// The body changes it in a way a walk of the body cannot follow
    /// exactly across calls: through an operator, or from a closure that
    /// shares it.  Its literals and arrays are widened.
    widened: bool,
    /// How many of those changes are an operator (`$calls++`,
    /// `$log .= $line`), whose result a walk of the body has to read.
    operator_steps: usize,
    /// The body writes it where only a walk of the body tells what it
    /// leaves: one of its offsets (`$cache[$key] = …`), or an assignment
    /// whose value depends on where it runs (`$last = $item;` in a loop).
    walked: bool,
    /// One of those writes is an assignment.
    assigned_by_walk: bool,
    /// Given a value the seeding cannot name, so `types` is not all of it.
    unknown: bool,
}

impl<'b> Seed<'b> {
    fn new(name: &'b str) -> Self {
        Self {
            name,
            types: Vec::new(),
            widened: false,
            operator_steps: 0,
            walked: false,
            assigned_by_walk: false,
            unknown: false,
        }
    }

    fn is_known(&self) -> bool {
        !self.unknown && !self.types.is_empty()
    }

    /// Whether what a call leaves in it is read from a walk of the body.
    fn settles(&self) -> bool {
        self.is_known() && (self.operator_steps > 0 || self.walked)
    }

    /// Widen what a static changed in place holds to what it can hold
    /// after any number of calls changed it.
    fn widen_for_changes(&mut self) {
        if !self.widened || !self.is_known() {
            return;
        }
        let mut entry = Vec::with_capacity(self.types.len());
        for rt in std::mem::take(&mut self.types) {
            ResolvedType::push_unique(&mut entry, grown(rt));
        }
        self.types = entry;
    }

    /// Add what a call leaves in the static, widened when it is, and say
    /// whether that was anything it could not hold already.
    fn absorb(&mut self, left: &[ResolvedType]) -> bool {
        let mut reach = ResolvedType::types_joined(&self.types).simplified();
        let mut grew = false;
        for rt in left {
            let rt = if self.widened {
                grown(rt.clone())
            } else {
                rt.clone()
            };
            let widened = PhpType::union(vec![reach.clone(), rt.type_string.clone()]).simplified();
            if widened != reach {
                reach = widened;
                ResolvedType::push_unique(&mut self.types, rt);
                grew = true;
            }
        }
        grew
    }
}

/// `rt` as a value changed in place can hold it, keeping what it knows
/// beyond its type when widening leaves the type as it was.
fn grown(rt: ResolvedType) -> ResolvedType {
    let grown = grown_type(&rt.type_string);
    if grown == rt.type_string {
        rt
    } else {
        ResolvedType::from_type_string(grown)
    }
}

/// `ty` as a value changed in place can hold it after any number of calls:
/// its literals widened to the types they belong to, and its arrays to a
/// bare `array`, whose keys and values the writes are free to change.
fn grown_type(ty: &PhpType) -> PhpType {
    if let TypeKind::Nullable(inner) = ty.kind() {
        return PhpType::nullable(grown_type(inner));
    }
    let mut members: Vec<PhpType> = Vec::new();
    for member in ty.union_members() {
        let grown = match member.kind() {
            TypeKind::Nullable(_) => grown_type(member),
            TypeKind::Named(name) if name.eq_ignore_ascii_case("iterable") => member.clone(),
            _ if member.is_array_like() => PhpType::array(),
            _ => member.widen_scalar_literals(),
        };
        if !members.contains(&grown) {
            members.push(grown);
        }
    }
    match members.len() {
        1 => members.pop().unwrap_or_else(PhpType::mixed),
        _ => PhpType::union(members),
    }
}

/// What a body does to its `static` locals, gathered by
/// [`StaticWriteCollector`].
struct StaticWrites<'b, 's, 'c> {
    seeds: Vec<Seed<'b>>,
    /// The `return` of the body being walked (the function's, or a
    /// closure's) hands out a reference, not a copy.
    returns_by_reference: bool,
    /// Inside a closure, the statics it shares through `use (&$name)`:
    /// the only names there that are the function's statics.
    shared: Option<Vec<&'b str>>,
    scope: &'s ScopeState,
    ctx: &'s ForwardWalkCtx<'c>,
}

impl<'b> StaticWrites<'b, '_, '_> {
    fn seed(&mut self, name: &str) -> Option<&mut Seed<'b>> {
        if !self.in_view(name) {
            return None;
        }
        self.seeds.iter_mut().find(|seed| seed.name == name)
    }

    fn is_tracked(&self, name: &str) -> bool {
        self.in_view(name) && self.seeds.iter().any(|seed| seed.name == name)
    }

    fn in_view(&self, name: &str) -> bool {
        self.shared
            .as_ref()
            .is_none_or(|shared| shared.contains(&name))
    }

    fn add(&mut self, name: &str, types: Vec<ResolvedType>) {
        if let Some(seed) = self.seed(name) {
            if types.is_empty() {
                seed.unknown = true;
            } else {
                ResolvedType::extend_unique(&mut seed.types, types);
            }
        }
    }

    fn mark_unknown(&mut self, name: &str) {
        if let Some(seed) = self.seed(name) {
            seed.unknown = true;
        }
    }

    /// `name` is given the value of `expr`, resolved against the seeding
    /// scope.  A value that scope cannot tell (`$item` before the loop
    /// that binds it) is left to the walk of the body, which sees what it
    /// is where it is stored.  A closure's walk is not the function's, so
    /// there it is not known.
    fn assigned(&mut self, name: &str, expr: &Expression<'_>) {
        if !self.is_tracked(name) {
            return;
        }
        let in_closure = self.shared.is_some();
        let types = if in_closure {
            super::assignment::resolve_rhs_with_scope(expr, &ScopeState::new(), self.ctx)
        } else {
            super::assignment::resolve_rhs_with_scope(expr, self.scope, self.ctx)
        };
        let Some(seed) = self.seed(name) else {
            return;
        };
        if !types.is_empty() {
            ResolvedType::extend_unique(&mut seed.types, types);
        } else if in_closure {
            seed.unknown = true;
        } else {
            seed.walked = true;
            seed.assigned_by_walk = true;
        }
    }

    fn expression(&mut self, expr: &'b Expression<'b>) {
        if let Some(operand) = super::increment_decrement_operand(expr) {
            self.changed_in_place(operand, true);
            return;
        }
        match expr {
            Expression::Assignment(assignment) => self.assignment(assignment),
            Expression::Call(_) | Expression::Instantiation(_) => {
                let passed = super::by_reference_arguments(
                    expr,
                    |name| self.is_tracked(name),
                    self.scope,
                    self.ctx,
                );
                for name in passed {
                    self.mark_unknown(name);
                }
            }
            _ => {}
        }
    }

    fn assignment(&mut self, assignment: &'b Assignment<'b>) {
        // `$alias = &$x;` (or `&$x['k']`) lets `$alias` write the static
        // where no write to `$x` shows it.
        if let Expression::UnaryPrefix(prefix) = crate::parser::unwrap_parens(assignment.rhs)
            && matches!(prefix.operator, UnaryPrefixOperator::Reference(_))
        {
            if let Some(name) = written_root(prefix.operand) {
                self.mark_unknown(name);
            }
            // `$x = &$other;` takes `$x` off the static's slot, so what the
            // walk finds in `$x` from there on is not the static's.
            if let Expression::Variable(Variable::Direct(dv)) = assignment.lhs {
                self.mark_unknown(bytes_to_str(dv.name));
            }
            return;
        }
        match assignment.lhs {
            Expression::Variable(Variable::Direct(dv)) => {
                let name = bytes_to_str(dv.name);
                match &assignment.operator {
                    // `??=` stores its right-hand side when it stores
                    // anything.
                    AssignmentOperator::Assign(_) | AssignmentOperator::Coalesce(_) => {
                        self.assigned(name, assignment.rhs);
                    }
                    _ => self.changed_in_place(assignment.lhs, true),
                }
            }
            // `[$a, $b] = $pair;` takes each value out of an array the
            // seeding does not take apart.
            Expression::Array(_) | Expression::List(_) => {
                let mut bound = std::collections::HashSet::new();
                super::collect_assignment_target_vars(assignment.lhs, &mut bound);
                for name in &bound {
                    self.mark_unknown(name);
                }
            }
            target => self.changed_in_place(target, false),
        }
    }

    /// `target`, a static or an offset or property of one, is changed in
    /// place, by an operator applied to the static itself when
    /// `by_operator` holds.
    fn changed_in_place(&mut self, target: &Expression<'_>, by_operator: bool) {
        let in_closure = self.shared.is_some();
        match target {
            Expression::Variable(Variable::Direct(dv)) => {
                if let Some(seed) = self.seed(bytes_to_str(dv.name)) {
                    seed.widened = true;
                    if by_operator {
                        seed.operator_steps += 1;
                    }
                }
            }
            Expression::Parenthesized(inner) => {
                self.changed_in_place(inner.expression, by_operator);
            }
            _ => {
                if let Some(name) = offset_root(target) {
                    // An offset write the walk of the function body sees
                    // and applies as it is.
                    if let Some(seed) = self.seed(name) {
                        if in_closure {
                            seed.widened = true;
                        } else {
                            seed.walked = true;
                        }
                    }
                    return;
                }
                let mut written = std::collections::HashSet::new();
                super::collect_assignment_target_vars(target, &mut written);
                for name in &written {
                    if let Some(seed) = self.seed(name) {
                        seed.widened = true;
                    }
                }
            }
        }
    }

    /// The closure `closure` shares the statics it takes by reference, so
    /// what it writes to them is written to the function's.
    fn closure(&mut self, closure: &'b Closure<'b>, walk: impl FnOnce(&mut Self)) {
        let Some(use_clause) = closure.use_clause.as_ref() else {
            return;
        };
        let shared: Vec<&'b str> = use_clause
            .variables
            .iter()
            .filter(|var| var.ampersand.is_some())
            .map(|var| bytes_to_str(var.variable.name))
            .filter(|name| self.is_tracked(name))
            .collect();
        if shared.is_empty() {
            return;
        }
        let outer = self.shared.replace(shared);
        let outer_returns =
            std::mem::replace(&mut self.returns_by_reference, closure.ampersand.is_some());
        walk(self);
        self.shared = outer;
        self.returns_by_reference = outer_returns;
    }
}

/// The variable a write to `target` lands in when it goes only through
/// offsets of it (`$cache[$key]`, `$tree[$a][]`).
fn offset_root<'b>(target: &Expression<'b>) -> Option<&'b str> {
    match target {
        Expression::ArrayAccess(access) => written_root(access.array),
        Expression::ArrayAppend(append) => written_root(append.array),
        Expression::Parenthesized(inner) => offset_root(inner.expression),
        _ => None,
    }
}

/// The variable `target` is, or is an offset of.
fn written_root<'b>(target: &Expression<'b>) -> Option<&'b str> {
    match target {
        Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
        _ => offset_root(target),
    }
}

/// Visits every expression of one function body for [`StaticWrites`],
/// leaving out the functions and classes declared inside it, whose
/// variables are their own, and the closures that do not share a static.
struct StaticWriteCollector;

impl<'b, 's, 'c> Walker<'b, 'b, StaticWrites<'b, 's, 'c>> for StaticWriteCollector {
    crate::ast_walk::iterative_binary_walk!('b, 'b, StaticWrites<'b, 's, 'c>);

    fn walk_closure(&self, closure: &'b Closure<'b>, writes: &mut StaticWrites<'b, 's, 'c>) {
        writes.closure(closure, |writes| self.walk_block(&closure.body, writes));
    }
    fn walk_arrow_function(&self, _: &'b ArrowFunction<'b>, _: &mut StaticWrites<'b, 's, 'c>) {}
    fn walk_function(&self, _: &'b Function<'b>, _: &mut StaticWrites<'b, 's, 'c>) {}
    fn walk_class(&self, _: &'b Class<'b>, _: &mut StaticWrites<'b, 's, 'c>) {}
    fn walk_interface(&self, _: &'b Interface<'b>, _: &mut StaticWrites<'b, 's, 'c>) {}
    fn walk_trait(&self, _: &'b Trait<'b>, _: &mut StaticWrites<'b, 's, 'c>) {}
    fn walk_enum(&self, _: &'b Enum<'b>, _: &mut StaticWrites<'b, 's, 'c>) {}
    fn walk_anonymous_class(&self, _: &'b AnonymousClass<'b>, _: &mut StaticWrites<'b, 's, 'c>) {}

    fn walk_in_expression(&self, expr: &'b Expression<'b>, writes: &mut StaticWrites<'b, 's, 'c>) {
        writes.expression(expr);
    }

    /// `foreach ($seen as &$value)` writes the static's elements through
    /// `$value`.
    fn walk_in_foreach(&self, foreach: &'b Foreach<'b>, writes: &mut StaticWrites<'b, 's, 'c>) {
        if let Expression::UnaryPrefix(prefix) = foreach.target.value()
            && matches!(prefix.operator, UnaryPrefixOperator::Reference(_))
            && let Some(name) = written_root(foreach.expression)
            && let Some(seed) = writes.seed(name)
        {
            seed.widened = true;
        }
    }

    /// `unset($cache[$key])` takes an offset out of the static.
    fn walk_in_unset(&self, unset: &'b Unset<'b>, writes: &mut StaticWrites<'b, 's, 'c>) {
        for value in unset.values.iter() {
            if offset_root(value).is_some() {
                writes.changed_in_place(value, false);
            }
        }
    }

    fn walk_in_return(&self, ret: &'b Return<'b>, writes: &mut StaticWrites<'b, 's, 'c>) {
        if !writes.returns_by_reference {
            return;
        }
        if let Some(Expression::Variable(Variable::Direct(dv))) = ret.value {
            writes.mark_unknown(bytes_to_str(dv.name));
        }
    }
}
