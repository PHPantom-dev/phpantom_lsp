//! One pass over an expression, in the order PHP evaluates it.
//!
//! PHP assignments are expressions, so a write can sit anywhere a value
//! can: a condition (`if ($x = expr())`), a call receiver
//! (`($x = $map[$key])->truthy()`), an argument
//! (`is_object($token = $tokenizer->next())`), an array item
//! (`[$d++, $d]`).  Whatever is evaluated after the write reads what it
//! wrote, and whatever was evaluated before it read the value it replaced.
//! [`process_expr`] walks the expression once, threading the scope from
//! each sub-expression to the next, so each one sees the scope at its own
//! position:
//!
//! - Each node records the scope it runs on at its start (see
//!   [`record_node_scope`]), so a diagnostic lookup anywhere in the
//!   expression finds what was written and proved before that point.  A
//!   walk to the cursor keeps the scope of the innermost node holding the
//!   cursor instead (see [`CursorScope`]), which is what hover and
//!   completion read there.
//! - A call changes the scope where it runs, once its receiver and
//!   arguments have: the variables it writes through by-reference
//!   parameters, and what was known about an object it may have changed.
//! - A condition ([`process_condition`]) also hands back what each of its
//!   outcomes proves, as a [`Condition`].  The right operand of `&&` /
//!   `||` runs on the outcome of the left one that lets it run, and the
//!   arms of a ternary or `match` on the outcome that selects them.  The
//!   right operand of `??` and those arms run on their own copy of the
//!   scope, joined with the path where they did not run when they wrote.
//! - The expression's own type is still resolved once, by the caller,
//!   against the scope after the whole expression.  That answer is wrong
//!   for a sub-expression evaluated before a later write and for the old
//!   value `$d++` yields, so those are typed where they ran and recorded
//!   in [`ExprTypes`], which the resolver reads back.

use super::*;

use mago_span::HasSpan;
use mago_syntax::cst::unary::{UnaryPostfixOperator, UnaryPrefixOperator};

use crate::atom::bytes_to_str;
use crate::type_engine::variable::rhs_resolution::operator_value;
use crate::types::ResolvedType;

/// The types of sub-expressions recorded where they were evaluated, keyed
/// by span.  See [`VarResolutionCtx::expr_types`](crate::type_engine::resolver::VarResolutionCtx::expr_types).
///
/// Only an expression that writes partway through records anything, and
/// then only a handful of nodes, so a list beats a map.
#[derive(Default)]
pub(crate) struct ExprTypes(Vec<(u32, u32, Vec<ResolvedType>)>);

impl ExprTypes {
    /// The types recorded for `expr`, if any.
    pub(crate) fn get(&self, expr: &Expression<'_>) -> Option<&[ResolvedType]> {
        if self.0.is_empty() {
            return None;
        }
        let span = expr.span();
        self.0
            .iter()
            .find(|(start, end, _)| *start == span.start.offset && *end == span.end.offset)
            .map(|(_, _, types)| types.as_slice())
    }

    /// Record `types` for `expr`.  A node that resolved to nothing is left
    /// out, so the resolver works it out the ordinary way instead of
    /// reading a recorded blank.
    pub(super) fn insert(&mut self, expr: &Expression<'_>, types: Vec<ResolvedType>) {
        let span = expr.span();
        self.insert_spanned((span.start.offset, span.end.offset), types);
    }

    /// Add every type `other` recorded.
    pub(crate) fn extend(&mut self, other: ExprTypes) {
        self.0.extend(other.0);
    }

    /// [`Self::insert`] for a node whose span the caller already knows.
    fn insert_spanned(&mut self, (start, end): (u32, u32), types: Vec<ResolvedType>) {
        if types.is_empty() {
            return;
        }
        self.0.push((start, end, types));
    }
}

/// What processing one expression did.
#[derive(Clone, Copy, Default)]
pub(crate) struct ExprResult {
    /// The expression wrote to the scope somewhere inside it.
    pub(crate) wrote: bool,
}

/// Walk `expr` in evaluation order, applying the writes it makes to
/// `scope` and recording the scopes described in the module docs.
///
/// Returns the sub-expression types the caller should resolve the
/// expression's own value with (see [`resolve_rhs_with_types`]).
///
/// The outermost assignment of a *statement* is not this function's job:
/// `process_assignment_expr` owns that one, and knows about destructuring,
/// `@var` overrides, and indexed writes that this walk does not.
pub(crate) fn process_expr<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> ExprTypes {
    let mut walk = ExprWalk::default();
    walk.expr(expr, scope, ctx);
    walk.types
}

/// Evaluate what the write `target` runs to find the place it writes: the
/// keys of an element (`$a[$i++][f()] = …`), the object or class a member
/// is reached through (`$list[$i++]->total = …`), and a computed member
/// name (`$o->{$names[$i++]} = …`).  PHP does so before the value written,
/// leftmost first, so each reads what the ones before it wrote. A plain
/// variable is read only when the write lands, after the value, so it is
/// left for the write to resolve then.
///
/// Returns the values as they were where each ran, for the write to
/// resolve them with.
pub(crate) fn process_write_keys<'b>(
    target: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> ExprTypes {
    let mut walk = ExprWalk::default();
    walk.write_keys(target, scope, ctx);
    walk.types
}

/// The expressions the write `target` runs before the value it writes,
/// leftmost first (see [`process_write_keys`]).  Empty for a plain variable
/// and for a destructuring pattern, whose targets are found after the value.
fn evaluated_write_operands<'b>(target: &'b Expression<'b>) -> Vec<&'b Expression<'b>> {
    let mut operands: Vec<&'b Expression<'b>> = Vec::new();
    let mut current = target;
    loop {
        let (base, operand) = match current {
            Expression::ArrayAppend(append) => (append.array, None),
            Expression::ArrayAccess(access) => (access.array, Some(access.index)),
            Expression::Access(Access::Property(access)) => {
                (access.object, selector_expr(&access.property))
            }
            Expression::Access(Access::StaticProperty(access)) => {
                (access.class, variable_name_expr(&access.property))
            }
            Expression::Variable(variable) => {
                operands
                    .extend(variable_name_expr(variable).filter(|name| runs_before_write(name)));
                break;
            }
            Expression::Array(_) | Expression::LegacyArray(_) | Expression::List(_) => break,
            _ => {
                if runs_before_write(current) {
                    operands.push(current);
                }
                break;
            }
        };
        operands.extend(operand.filter(|operand| runs_before_write(operand)));
        current = base;
    }
    operands.reverse();
    operands
}

/// Whether evaluating `expr` as part of a write's target is a step of its
/// own, rather than a constant or a plain variable read as the write lands.
fn runs_before_write(expr: &Expression<'_>) -> bool {
    !matches!(
        expr,
        Expression::Literal(_) | Expression::Variable(Variable::Direct(_))
    ) && !names_class(expr)
}

/// Whether `expr`, the class of a static access or a `new`, is a name
/// rather than an expression PHP evaluates.
fn names_class(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Identifier(_)
            | Expression::Self_(_)
            | Expression::Static(_)
            | Expression::Parent(_)
    )
}

/// The expression that computes a member's name: `$o->{expr}`, `$o->${expr}`.
fn selector_expr<'b>(selector: &'b ClassLikeMemberSelector<'b>) -> Option<&'b Expression<'b>> {
    match selector {
        ClassLikeMemberSelector::Expression(selector) => Some(selector.expression),
        ClassLikeMemberSelector::Variable(variable) => variable_name_expr(variable),
        ClassLikeMemberSelector::Identifier(_) | ClassLikeMemberSelector::Missing(_) => None,
    }
}

/// The expression that computes a variable's name: `${expr}`, `$${expr}`.
fn variable_name_expr<'b>(variable: &'b Variable<'b>) -> Option<&'b Expression<'b>> {
    let mut variable = variable;
    loop {
        match variable {
            Variable::Direct(_) => return None,
            Variable::Indirect(indirect) => return Some(indirect.expression),
            Variable::Nested(nested) => variable = nested.variable,
        }
    }
}

/// [`process_expr`] for an expression statement, which throws the value of
/// `expr` away.
pub(crate) fn process_discarded_expr<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> ExprTypes {
    let mut discarded = expr;
    loop {
        discarded = match discarded {
            Expression::Parenthesized(inner) => inner.expression,
            Expression::UnaryPrefix(unary)
                if matches!(unary.operator, UnaryPrefixOperator::ErrorControl(_)) =>
            {
                unary.operand
            }
            _ => break,
        };
    }
    let mut walk = ExprWalk {
        discarded: Some(discarded),
        ..ExprWalk::default()
    };
    walk.expr(expr, scope, ctx);
    walk.types
}

/// [`process_expr`] for an expression whose value only decides where
/// control goes next, such as a `switch` label: returns whether it wrote to
/// `scope`.
pub(crate) fn process_expr_writes<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    ExprWalk::default().expr(expr, scope, ctx).wrote
}

/// Walk a condition in evaluation order, applying the writes it makes to
/// `scope`, and return what each of its outcomes proves.
///
/// `scope` is left holding what evaluating the condition left behind,
/// whichever way it came out; the [`Condition`] hands out the scope for
/// each outcome.
pub(crate) fn process_condition<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Condition<'b> {
    ExprWalk::default().cond(condition, scope, ctx, &[])
}

/// The state one [`process_expr`] call carries through the expression.
#[derive(Default)]
struct ExprWalk<'b> {
    types: ExprTypes,
    /// Write-free sub-expressions evaluated since the last write, outermost
    /// only, with their spans.  If a write follows, they read a scope the
    /// caller will not see, so they are typed against it before the write
    /// lands.
    pending: Vec<(&'b Expression<'b>, (u32, u32))>,
    /// Where the innermost fork's entries in `pending` start.  A write
    /// inside a fork only invalidates what the fork itself evaluated: the
    /// entries below were evaluated on the scope the fork was copied from,
    /// which the write does not touch.
    base: usize,
    /// The expression whose value the statement being walked throws away,
    /// when that is all the statement is (`require $path;`).
    discarded: Option<&'b Expression<'b>>,
}

impl<'b> ExprWalk<'b> {
    /// A long `->method()` chain recurses through here once per link,
    /// thousands of levels deep, so every byte of this frame is paid at
    /// every level.  The cases that hold values of their own (a copy of the
    /// scope, a resolved type) are `#[inline(never)]` helpers for that
    /// reason.
    fn expr(
        &mut self,
        expr: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        record_node_scope(expr.span().start.offset, scope);
        if let Some(cursor_scope) = ctx.cursor_scope {
            cursor_scope.reached(expr, scope, ctx.cursor_offset);
        }
        let result = match expr {
            Expression::Assignment(assignment) => self.assignment(expr, assignment, scope, ctx),
            Expression::Parenthesized(inner) => self.expr(inner.expression, scope, ctx),
            Expression::UnaryPrefix(prefix) => match prefix.operator {
                UnaryPrefixOperator::PreIncrement(_) => self.step(
                    expr,
                    prefix.operand,
                    IncrementDecrementKind::Increment,
                    true,
                    scope,
                    ctx,
                ),
                UnaryPrefixOperator::PreDecrement(_) => self.step(
                    expr,
                    prefix.operand,
                    IncrementDecrementKind::Decrement,
                    true,
                    scope,
                    ctx,
                ),
                // `if (!$x = expr())` parses as `!($x = expr())`.
                _ => self.expr(prefix.operand, scope, ctx),
            },
            Expression::UnaryPostfix(postfix) => {
                let step = match postfix.operator {
                    UnaryPostfixOperator::PostIncrement(_) => IncrementDecrementKind::Increment,
                    UnaryPostfixOperator::PostDecrement(_) => IncrementDecrementKind::Decrement,
                };
                self.step(expr, postfix.operand, step, false, scope, ctx)
            }
            Expression::Binary(bin) => match bin.operator {
                BinaryOperator::And(_)
                | BinaryOperator::LowAnd(_)
                | BinaryOperator::Or(_)
                | BinaryOperator::LowOr(_) => self.short_circuit_value(expr, scope, ctx),
                BinaryOperator::NullCoalesce(_) => self.coalesce(bin, scope, ctx),
                _ => self.operand_chain(bin, scope, ctx),
            },
            // The receiver of a member access or an offset read is evaluated
            // before the access: `($x = f())->prop`, `($x = $map[$k])[0]`.
            // A computed member name runs after the receiver.
            Expression::Access(Access::Property(pa)) => {
                let object = self.expr(pa.object, scope, ctx);
                object.or(self.optional(selector_expr(&pa.property), scope, ctx))
            }
            Expression::Access(Access::NullSafeProperty(pa)) => {
                let object = self.expr(pa.object, scope, ctx);
                match selector_expr(&pa.property) {
                    Some(name) => object.or(self.nullsafe_operands(
                        expr,
                        pa.object,
                        Some(name),
                        None,
                        scope,
                        ctx,
                    )),
                    None => object,
                }
            }
            Expression::Access(Access::StaticProperty(access)) => {
                let class = self.class_ref(access.class, scope, ctx);
                class.or(self.optional(variable_name_expr(&access.property), scope, ctx))
            }
            Expression::Access(Access::ClassConstant(access)) => {
                let class = self.class_ref(access.class, scope, ctx);
                match &access.constant {
                    ClassLikeConstantSelector::Expression(name) => {
                        class.or(self.expr(name.expression, scope, ctx))
                    }
                    _ => class,
                }
            }
            Expression::Variable(variable) => {
                self.optional(variable_name_expr(variable), scope, ctx)
            }
            Expression::ArrayAccess(aa) => {
                let array = self.expr(aa.array, scope, ctx);
                let index = self.expr(aa.index, scope, ctx);
                array.or(index)
            }
            Expression::Call(call) => {
                let evaluated = self.call(expr, call, scope, ctx);
                evaluated.or(self.effects(expr, scope, ctx))
            }
            Expression::Match(match_expr) => self.match_arms(expr, match_expr, scope, ctx),
            Expression::Conditional(conditional) => self.conditional(expr, conditional, scope, ctx),
            // A `throw` is an expression since PHP 8, and the value it throws
            // is built like any other.
            Expression::Throw(throw_expr) => self.expr(throw_expr.exception, scope, ctx),
            Expression::Instantiation(inst) => {
                let class = self.class_ref(inst.class, scope, ctx);
                match &inst.argument_list {
                    Some(args) => {
                        let evaluated = class.or(self.arguments(args, scope, ctx));
                        evaluated.or(self.effects(expr, scope, ctx))
                    }
                    None => class,
                }
            }
            Expression::AnonymousClass(class) => match &class.argument_list {
                Some(args) => self.partial_arguments(args, scope, ctx),
                None => ExprResult::default(),
            },
            Expression::PartialApplication(partial) => {
                self.partial_application(partial, scope, ctx)
            }
            Expression::Clone(clone) => self.expr(clone.object, scope, ctx),
            Expression::Pipe(pipe) => {
                let input = self.expr(pipe.input, scope, ctx);
                input.or(self.expr(pipe.callable, scope, ctx))
            }
            Expression::CompositeString(string) => self.string_parts(string, scope, ctx),
            Expression::Array(array) => self.elements(array.elements.iter(), scope, ctx),
            Expression::LegacyArray(array) => self.elements(array.elements.iter(), scope, ctx),
            Expression::Construct(construct) if let Some(path) = include_path_expr(construct) => {
                self.include(expr, path, scope, ctx)
            }
            Expression::Construct(construct) => self.construct(construct, scope, ctx),
            Expression::Yield(yield_expr) => self.yield_expr(yield_expr, scope, ctx),
            _ => ExprResult::default(),
        };
        self.done(expr, result);
        result
    }

    /// [`Self::expr`] for a part an expression may not have.
    fn optional(
        &mut self,
        expr: Option<&'b Expression<'b>>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        expr.map(|expr| self.expr(expr, scope, ctx))
            .unwrap_or_default()
    }

    /// The class of a static access or a `new`, which only runs when it is
    /// computed: `$classes[$i++]::$total`.
    fn class_ref(
        &mut self,
        class: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        self.optional(Some(class).filter(|class| !names_class(class)), scope, ctx)
    }

    /// Note that `expr` has been evaluated.  A write-free expression
    /// replaces the pending entries inside it: typing it as a whole types
    /// them too.
    fn done(&mut self, expr: &'b Expression<'b>, result: ExprResult) {
        if result.wrote || matches!(expr, Expression::Literal(_)) {
            return;
        }
        let span = expr.span();
        self.push_pending(expr, (span.start.offset, span.end.offset));
    }

    /// [`Self::done`] for a node whose span the caller already knows.
    fn done_spanned(&mut self, expr: &'b Expression<'b>, span: (u32, u32), result: ExprResult) {
        if result.wrote || matches!(expr, Expression::Literal(_)) {
            return;
        }
        self.push_pending(expr, span);
    }

    fn push_pending(&mut self, expr: &'b Expression<'b>, span: (u32, u32)) {
        self.drop_pending_within(span);
        self.pending.push((expr, span));
    }

    fn drop_pending_inside(&mut self, expr: &Expression<'_>) {
        let span = expr.span();
        self.drop_pending_within((span.start.offset, span.end.offset));
    }

    fn drop_pending_within(&mut self, (start, end): (u32, u32)) {
        while self.pending.len() > self.base
            && self
                .pending
                .last()
                .is_some_and(|(_, (inner_start, inner_end))| {
                    *inner_start >= start && *inner_end <= end
                })
        {
            self.pending.pop();
        }
    }

    /// `node` is about to change `scope`.  Whatever was evaluated before
    /// it is typed against the scope it actually read.
    fn write(&mut self, node: &Expression<'_>, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) {
        // What `node` evaluated on its way to the write is typed by the
        // write itself (the value it records), so it needs nothing of its own.
        self.drop_pending_inside(node);
        self.flush(scope, ctx);
    }

    /// Type every pending entry of the current fork against `scope`.
    fn flush(&mut self, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) {
        let ExprWalk {
            types,
            pending,
            base,
            ..
        } = self;
        for (expr, span) in pending.drain(*base..) {
            let resolved = resolve_rhs_with_types(expr, scope, ctx, Some(types));
            types.insert_spanned(span, resolved);
        }
    }

    /// Start walking a sub-expression that may not run, on its own copy of
    /// the scope.  Returns what [`Self::leave_fork`] restores.
    fn enter_fork(&mut self) -> usize {
        std::mem::replace(&mut self.base, self.pending.len())
    }

    /// Finish a fork started by [`Self::enter_fork`].  If it wrote, what it
    /// evaluated after its last write read `fork_scope`.
    ///
    /// The fork's owner then joins `fork_scope` into the scope the fork was
    /// copied from, and must [`Self::flush`] that scope first whenever the
    /// join can change it.
    fn leave_fork(
        &mut self,
        saved: usize,
        result: ExprResult,
        fork_scope: &ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) {
        if result.wrote {
            self.flush(fork_scope, ctx);
        }
        self.base = saved;
    }

    /// Walk `expr`, which may not run at all (the right operand of `??`, an
    /// arm of a ternary or `match`), on `fork`, its own copy of the scope.
    fn fork(
        &mut self,
        expr: &'b Expression<'b>,
        fork: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let saved = self.enter_fork();
        let result = self.expr(expr, fork, ctx);
        self.leave_fork(saved, result, fork, ctx);
        result
    }

    /// [`Self::fork`] for one arm of a ternary, whose scope only joins the
    /// one after it when the arm completes.  Returns whether the arm changed
    /// what the join sees: wrote, or never completes and so drops out.
    fn arm(
        &mut self,
        expr: &'b Expression<'b>,
        fork: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> bool {
        let exits = expression_exits(expr, fork, ctx);
        let wrote = self.fork(expr, fork, ctx).wrote;
        if exits {
            fork.unreachable = true;
        }
        wrote || exits
    }

    /// [`process_write_keys`] within this walk: what `target` runs is
    /// evaluated, and what ran before them typed against the scope it
    /// read, before anything the walk evaluates next can write.
    fn write_keys(
        &mut self,
        target: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut result = ExprResult::default();
        for operand in evaluated_write_operands(target) {
            result = result.or(self.expr(operand, scope, ctx));
        }
        self.flush(scope, ctx);
        result
    }

    /// Record the value an assignment yields, and the write it makes.
    #[inline(never)]
    fn assignment(
        &mut self,
        expr: &'b Expression<'b>,
        assignment: &'b Assignment<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        // The keys of an element written run first, then the assigned
        // value, which can itself assign: `if ($a = $b = expr())`,
        // `if ($a = ($b = f())->m())`.
        self.write_keys(assignment.lhs, scope, ctx);
        self.expr(assignment.rhs, scope, ctx);
        if let Some(name) = variable_variable_write_target(assignment.lhs) {
            self.write(expr, scope, ctx);
            widen_variable_variable_write(name, scope);
            record_scope_snapshot(expr.span().end.offset, scope);
            return ExprResult { wrote: true };
        }
        if assignment.operator.is_assign() {
            // A write inside an expression lands as the same write does as a
            // statement: `$a['k'] ?? ($a['k'] = 7)`, `f($this->x = new X())`.
            match assignment.lhs {
                Expression::Variable(Variable::Direct(dv)) => {
                    let value =
                        resolve_rhs_with_types(assignment.rhs, scope, ctx, Some(&self.types));
                    let native_bound = native_bound_of_value(assignment.rhs, &value, scope, ctx);
                    self.write(expr, scope, ctx);
                    // What was recorded against the old value (a check on
                    // it, a key read through it) no longer holds.
                    let name = bytes_to_str(dv.name);
                    scope.invalidate_dependent_keys(name);
                    scope.invalidate_proofs(name);
                    scope.detach_bound_elements(name);
                    record_assigned_value(name, assignment.rhs, value.clone(), scope);
                    scope.replace_native_bound(name, native_bound);
                    self.types.insert(expr, value);
                }
                Expression::ArrayAccess(array_access) => {
                    self.write(expr, scope, ctx);
                    process_array_key_assignment(
                        array_access,
                        assignment,
                        scope,
                        ctx,
                        Some(&self.types),
                    );
                }
                Expression::ArrayAppend(array_append) => {
                    self.write(expr, scope, ctx);
                    process_array_append(array_append, assignment, scope, ctx, Some(&self.types));
                }
                Expression::Access(
                    Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
                ) => {
                    self.write(expr, scope, ctx);
                    process_property_assignment(assignment, scope, ctx, Some(&self.types));
                }
                _ => {}
            }
        } else {
            // `??=`, `.=`, `+=`, … write their target here exactly as they
            // do from a statement, so the statement handler decides what
            // the target ends up holding.  Reading `??=` as "no assignment
            // happened" left the target on the type it had going in, which
            // for the `$x ??= …` idiom is the `null` the fallback exists
            // to replace.
            self.write(expr, scope, ctx);
            process_compound_assignment(assignment, scope, ctx, Some(&self.types));
            // An arithmetic or `.=` target already holds the result, and
            // re-applying the operator to it would count the write twice.
            if let Some(value) = compound_target_after_write(assignment, scope, ctx) {
                self.types.insert(expr, value);
            } else if let Expression::Variable(Variable::Direct(dv)) = assignment.lhs {
                self.types
                    .insert(expr, scope.get(bytes_to_str(dv.name)).to_vec());
            }
        }
        record_scope_snapshot(expr.span().end.offset, scope);
        // A cursor on the target asks about what was written there.
        if let Some(cursor_scope) = ctx.cursor_scope {
            cursor_scope.reached(assignment.lhs, scope, ctx.cursor_offset);
        }
        ExprResult { wrote: true }
    }

    /// A `yield` evaluates its key, then its value, and hands them out
    /// with the scope as it stands there, which a closure read for the
    /// generator it makes records.
    #[inline(never)]
    fn yield_expr(
        &mut self,
        yield_expr: &'b Yield<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let result = match yield_expr {
            Yield::Value(value) => value
                .value
                .map(|value| self.expr(value, scope, ctx))
                .unwrap_or_default(),
            Yield::Pair(pair) => {
                let key = self.expr(pair.key, scope, ctx);
                key.or(self.expr(pair.value, scope, ctx))
            }
            Yield::From(from) => self.expr(from.iterator, scope, ctx),
        };
        record_yield(yield_expr, scope, ctx);
        result
    }

    /// `++` / `--`: the operand holds the stepped value from here on, and
    /// the expression yields the new value (prefix) or the old one
    /// (postfix).
    #[inline(never)]
    fn step(
        &mut self,
        expr: &'b Expression<'b>,
        operand: &'b Expression<'b>,
        step: IncrementDecrementKind,
        prefix: bool,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        // What finds an element runs first; the element itself is read where
        // the step lands, through the plain-variable keys as they are then.
        let operand_result = if matches!(operand, Expression::ArrayAccess(_)) {
            self.write_keys(operand, scope, ctx)
        } else {
            self.expr(operand, scope, ctx)
        };
        let Expression::Variable(Variable::Direct(dv)) = operand else {
            return self
                .step_element_or_member(expr, operand, step, prefix, scope, ctx)
                .unwrap_or(operand_result);
        };
        let name = bytes_to_str(dv.name);
        // The variable holds a new value, so what was recorded against
        // reads that use it (`$tokens[$i]`) describes the old one.
        scope.invalidate_dependent_keys(name);
        scope.invalidate_proofs(name);
        let old = scope.get(name).to_vec();
        if old.is_empty() {
            return operand_result;
        }
        let current = ResolvedType::types_joined(&old);
        let stepped = type_after_increment_decrement(&current, step);
        self.write(expr, scope, ctx);
        if stepped != current {
            scope.set(name, operator_value(stepped, ctx.current_class, &ctx.file));
        }
        let value = if prefix {
            scope.get(name).to_vec()
        } else {
            old
        };
        self.types.insert(expr, value);
        record_scope_snapshot(expr.span().end.offset, scope);
        ExprResult { wrote: true }
    }

    /// `$a['k']++` or `$this->p--`: the stepped value is written back into
    /// the element or property. `None` when `operand` is neither, or its
    /// current type is unknown.
    #[inline(never)]
    fn step_element_or_member(
        &mut self,
        expr: &'b Expression<'b>,
        operand: &'b Expression<'b>,
        step: IncrementDecrementKind,
        prefix: bool,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> Option<ExprResult> {
        if !matches!(
            operand,
            Expression::ArrayAccess(_)
                | Expression::Access(
                    Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_)
                )
        ) {
            return None;
        }
        let old = resolve_rhs_with_types(operand, scope, ctx, Some(&self.types));
        if old.is_empty() {
            return None;
        }
        let stepped = type_after_increment_decrement(&ResolvedType::types_joined(&old), step);
        self.write(expr, scope, ctx);
        let value = if prefix {
            operator_value(stepped.clone(), ctx.current_class, &ctx.file)
        } else {
            old
        };
        write_back_element_or_member(operand, stepped, scope, ctx, Some(&self.types));
        self.types.insert(expr, value);
        record_scope_snapshot(expr.span().end.offset, scope);
        Some(ExprResult { wrote: true })
    }

    /// An operator that evaluates both of its operands, in order:
    /// `"a" . $b`, `$n + 1`, `$x === $y`.
    ///
    /// These are left-associative, so `"a" . "b" . "c"` nests on the left,
    /// and generated code can chain thousands of them.  Walk the left spine
    /// in a loop instead of a frame per operator.  Entering each operator
    /// below `bin` in turn, before its first operand, is what recursing
    /// into each did: nothing runs in between.
    #[inline(never)]
    fn operand_chain(
        &mut self,
        bin: &'b Binary<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut spine: Vec<(&'b Expression<'b>, &'b Binary<'b>)> = Vec::new();
        let mut leftmost = bin.lhs;
        while let Expression::Binary(inner) = leftmost
            && evaluates_both_operands(&inner.operator)
        {
            spine.push((leftmost, inner));
            leftmost = inner.lhs;
        }
        // Every operator in the spine starts where its first operand does.
        let start = leftmost.span().start.offset;
        for (node, _) in &spine {
            record_node_scope(start, scope);
            if let Some(cursor_scope) = ctx.cursor_scope {
                let (start, end) = span_from(node, start);
                cursor_scope.reached_span(start, end, scope, ctx.cursor_offset);
            }
        }
        let mut result = self.expr(leftmost, scope, ctx);
        for (node, inner) in spine.into_iter().rev() {
            result = result.or(self.expr(inner.rhs, scope, ctx));
            self.done_spanned(node, span_from(node, start), result);
        }
        result.or(self.expr(bin.rhs, scope, ctx))
    }

    /// A `&&` / `||` whose value is used rather than tested: its operands
    /// still short-circuit, so it is walked as the condition it is.
    ///
    /// Kept out of line so the [`Condition`] it builds is not part of every
    /// [`Self::expr`] frame.
    #[inline(never)]
    fn short_circuit_value(
        &mut self,
        expr: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let (and, lhs, rhs) = match split_condition(expr) {
            Split::And(lhs, rhs) => (true, lhs, rhs),
            Split::Or(lhs, rhs) => (false, lhs, rhs),
            _ => (false, expr, expr),
        };
        if std::ptr::eq(lhs, rhs) || !expression_exits(rhs, scope, ctx) {
            return ExprResult {
                wrote: self.cond(expr, scope, ctx, &[]).wrote,
            };
        }
        // `$x || throw …`, `!$x && exit()`: the right operand never
        // completes, so whatever runs past the expression saw the left one
        // decide it.
        let left = self.cond(lhs, scope, ctx, &[]);
        let (mut ran, decided) = if and {
            (left.truthy(ctx).clone(), left.falsey(ctx))
        } else {
            (left.falsey(ctx).clone(), left.truthy(ctx))
        };
        let decided = decided.clone();
        self.fork(rhs, &mut ran, ctx);
        self.flush(scope, ctx);
        *scope = decided;
        ExprResult { wrote: true }
    }

    /// Walk a condition, see [`process_condition`].
    ///
    /// `pinned` names the subjects the conjuncts before this condition
    /// pinned to a definite class (see [`Condition::or`]).
    fn cond(
        &mut self,
        expr: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
        pinned: &[String],
    ) -> Condition<'b> {
        // `&&` and `||` are left-associative, so `a && b && c` nests on the
        // left, and generated code can chain thousands of them.  Walk the
        // left spine down to its first operand in a loop, then build the
        // operators back up, instead of a frame per operator.  The left
        // operand of each starts on the scope the whole condition started
        // on, so entering them in turn is what recursing into each did.
        type SpineEntry<'b> = (
            &'b Expression<'b>,
            (u32, u32),
            &'b Expression<'b>,
            Option<ScopeState>,
        );
        let mut spine: Vec<SpineEntry<'b>> = Vec::new();
        let mut node = expr;
        let mut span = span_from(node, expr.span().start.offset);
        let mut seeded = false;
        let first = loop {
            record_node_scope(span.0, scope);
            if let Some(cursor_scope) = ctx.cursor_scope {
                cursor_scope.reached_span(span.0, span.1, scope, ctx.cursor_offset);
            }
            match split_condition(node) {
                Split::Leaf(leaf) => break self.leaf(leaf, scope, ctx, pinned),
                Split::Not(inner) => break Condition::not(self.cond(inner, scope, ctx, &[])),
                Split::Ternary(selector, then, r#else) => {
                    // Seeded before the arms split, for the reason `||` is.
                    seed_property_keys_into_scope(node, scope, ctx);
                    break self.ternary_cond(selector, then, r#else, scope, ctx, pinned);
                }
                Split::And(lhs, rhs) => {
                    spine.push((node, span, rhs, None));
                    span = left_operand_span(node, lhs, span.0);
                    node = lhs;
                }
                Split::Or(lhs, rhs) => {
                    // What a leg concludes about a member path is checked
                    // against what the scope already knew about it, so the
                    // paths every leg names are seeded before the legs split.
                    // The outermost `||` of the spine names every path an
                    // inner one does, and seeding skips a path already in
                    // scope, so seeding once is enough.
                    if !seeded {
                        seed_property_keys_into_scope(node, scope, ctx);
                        seeded = true;
                    }
                    spine.push((node, span, rhs, Some(scope.clone())));
                    span = left_operand_span(node, lhs, span.0);
                    node = lhs;
                }
            }
        };
        self.done_spanned(node, span, ExprResult { wrote: first.wrote });
        let mut condition = first;
        for (node, span, rhs, base) in spine.into_iter().rev() {
            let and = base.is_none();
            let right = self.short_circuit(and, &condition, rhs, scope, ctx, pinned);
            condition = match base {
                None => Condition::and(condition, right),
                Some(base) => Condition::or(condition, right, base, pinned.to_vec()),
            };
            self.done_spanned(
                node,
                span,
                ExprResult {
                    wrote: condition.wrote,
                },
            );
        }
        condition
    }

    /// A ternary tested as a condition, `selector ? then : r#else`: each
    /// arm runs as a condition on the outcome of the selector that picks
    /// it, and what an arm wrote joins the path the other arm took.
    #[inline(never)]
    fn ternary_cond(
        &mut self,
        selector: &'b Expression<'b>,
        then: &'b Expression<'b>,
        r#else: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
        pinned: &[String],
    ) -> Condition<'b> {
        let selector = self.cond(selector, scope, ctx, pinned);
        let then_pinned = with_pinned(pinned, selector.pinned(ctx));
        let mut then_scope = selector.truthy(ctx).clone();
        let then = self.cond_arm(then, &mut then_scope, ctx, &then_pinned);
        let mut else_scope = selector.falsey(ctx).clone();
        let r#else = self.cond_arm(r#else, &mut else_scope, ctx, pinned);
        if then.wrote || r#else.wrote {
            self.flush(scope, ctx);
            then_scope.merge_branch(&else_scope);
            *scope = then_scope;
        }
        Condition::ternary(selector, then, r#else, pinned.to_vec())
    }

    /// One arm of a ternary tested as a condition, walked on `path`, the
    /// outcome of the selector that picks it.
    fn cond_arm(
        &mut self,
        arm: &'b Expression<'b>,
        path: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
        pinned: &[String],
    ) -> Condition<'b> {
        let saved = self.enter_fork();
        let condition = self.cond(arm, path, ctx, pinned);
        self.leave_fork(
            saved,
            ExprResult {
                wrote: condition.wrote,
            },
            path,
            ctx,
        );
        condition
    }

    /// One operand of a condition that is not itself `&&`, `||` or `!`.
    fn leaf(
        &mut self,
        leaf: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
        pinned: &[String],
    ) -> Condition<'b> {
        let wrote = self.expr(leaf, scope, ctx).wrote;
        Condition::leaf(leaf, scope.clone(), wrote, pinned)
    }

    /// The right operand of `lhs && rhs` (`and`) or `lhs || rhs`, given
    /// what `lhs` proved: it runs only when the left one was truthy (`&&`)
    /// or falsy (`||`), so it runs on the scope the left one left in that
    /// outcome, and a lookup inside it sees both the narrowing and the
    /// writes: `if (($a = g()) && $a->bar())`.
    #[inline(never)]
    fn short_circuit(
        &mut self,
        and: bool,
        left: &Condition<'b>,
        rhs: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
        pinned: &[String],
    ) -> Condition<'b> {
        let (mut path, rhs_pinned) = if and {
            let rhs_pinned = with_pinned(pinned, left.pinned(ctx));
            (left.truthy(ctx).clone(), rhs_pinned)
        } else {
            (left.falsey(ctx).clone(), pinned.to_vec())
        };
        let saved = self.enter_fork();
        let right = self.cond(rhs, &mut path, ctx, &rhs_pinned);
        self.leave_fork(saved, ExprResult { wrote: right.wrote }, &path, ctx);
        if right.wrote {
            // The condition can stop before the right operand, so what it
            // wrote joins the path where it never ran, which is the one
            // where the left operand decided the outcome:
            // `$x !== null || ($x = '')` leaves `$x` a string either way.
            self.flush(scope, ctx);
            let skipped = if and {
                left.falsey(ctx)
            } else {
                left.truthy(ctx)
            };
            let mut joined = skipped.clone();
            joined.merge_branch(&path);
            retain_synthetic_keys_common_to_all(&mut joined, &[skipped, &path]);
            *scope = joined;
        }
        right
    }

    /// `$a ?? $b`: the right operand runs only when the left one is null.
    #[inline(never)]
    fn coalesce(
        &mut self,
        bin: &'b Binary<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut result = self.expr(bin.lhs, scope, ctx);
        let mut ran = scope.clone();
        let subject = expr_to_subject(bin.lhs);
        // A plain variable that was `null` is falsy, which may prove
        // something about the variables tested alongside it.  An offset or
        // a property may be missing instead, which its falsy narrowing
        // does not describe: the right side sees it as `isset()` failing
        // leaves it.
        // A variable that may be unset is `null` whatever its type says, so
        // a narrowing that finds no falsy value to keep proves nothing.
        if let Expression::Variable(Variable::Direct(dv)) = bin.lhs {
            let mut narrowed = ran.clone();
            narrow_leaf_falsey(bin.lhs, &mut narrowed, ctx);
            if !narrowed.unreachable {
                // Of the falsy values, only `null` gets the right side run.
                narrow_to_null_in_scope(bytes_to_str(dv.name), &mut narrowed);
                ran = narrowed;
            }
        } else if let Some(subject) = &subject {
            narrow_isset_failed(subject, &mut ran, ctx);
        }
        let rhs_exits = expression_exits(bin.rhs, &ran, ctx);
        if rhs_exits {
            // `$x ?? throw …`: a run that gets past the expression found the
            // left side set and not null.
            self.fork(bin.rhs, &mut ran, ctx);
            result.wrote = true;
            self.flush(scope, ctx);
            if let Some(subject) = &subject {
                strip_null_from_subject(subject, scope, ctx);
            }
        } else if self.fork(bin.rhs, &mut ran, ctx).wrote {
            result.wrote = true;
            self.flush(scope, ctx);
            // Where the right side did not run, the left side was set and
            // not null: `$a['k'] ?? ($a['k'] = 7)` leaves the key an `int`.
            if let Some(subject) = &subject {
                strip_null_from_subject(subject, scope, ctx);
            }
            scope.merge_branch(&ran);
        }
        // The right operand's scope was recorded inside it; what follows
        // the `??` reads the scope it left behind, not that fork.
        record_node_scope(bin.span().end.offset, scope);
        result
    }

    fn call(
        &mut self,
        expr: &'b Expression<'b>,
        call: &'b Call<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        // The callee, the receiver and a computed method name run before
        // the arguments do.
        let (callee, args) = match call {
            Call::Function(fc) => (self.expr(fc.function, scope, ctx), &fc.argument_list),
            Call::Method(mc) => {
                let receiver = self.expr(mc.object, scope, ctx);
                let name = self.optional(selector_expr(&mc.method), scope, ctx);
                (receiver.or(name), &mc.argument_list)
            }
            Call::NullSafeMethod(mc) => {
                let receiver = self.expr(mc.object, scope, ctx);
                let name = selector_expr(&mc.method);
                if name.is_none() && mc.argument_list.arguments.is_empty() {
                    return receiver;
                }
                let args = Some(&mc.argument_list);
                return receiver
                    .or(self.nullsafe_operands(expr, mc.object, name, args, scope, ctx));
            }
            Call::StaticMethod(sc) => {
                let class = self.class_ref(sc.class, scope, ctx);
                let name = self.optional(selector_expr(&sc.method), scope, ctx);
                (class.or(name), &sc.argument_list)
            }
        };
        callee.or(self.arguments(args, scope, ctx))
    }

    /// `f(...)`, `$o->m(...)`, `C::m(...)`: what names the callable runs
    /// where the closure is made, and so do the arguments it is given.
    #[inline(never)]
    fn partial_application(
        &mut self,
        partial: &'b PartialApplication<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let callee = match partial {
            PartialApplication::Function(partial) => self.expr(partial.function, scope, ctx),
            PartialApplication::Method(partial) => {
                let receiver = self.expr(partial.object, scope, ctx);
                receiver.or(self.optional(selector_expr(&partial.method), scope, ctx))
            }
            PartialApplication::StaticMethod(partial) => {
                let class = self.class_ref(partial.class, scope, ctx);
                class.or(self.optional(selector_expr(&partial.method), scope, ctx))
            }
        };
        callee.or(self.partial_arguments(partial.get_argument_list(), scope, ctx))
    }

    /// The parts of an interpolated string, in the order they are written.
    #[inline(never)]
    fn string_parts(
        &mut self,
        string: &'b CompositeString<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut result = ExprResult::default();
        for part in string.parts().iter() {
            let part = match part {
                StringPart::Literal(_) => continue,
                StringPart::Expression(part) => part,
                StringPart::BracedExpression(part) => part.expression,
            };
            result = result.or(self.expr(part, scope, ctx));
        }
        result
    }

    /// A language construct other than an include.
    #[inline(never)]
    fn construct(
        &mut self,
        construct: &'b Construct<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        match construct {
            Construct::Isset(isset) => {
                let mut values = isset.values.iter();
                let mut result = self.optional(values.next().copied(), scope, ctx);
                // `isset()` stops at the first value that is not set, so
                // the ones after it may not run.
                for value in values {
                    let mut ran = scope.clone();
                    if self.fork(value, &mut ran, ctx).wrote {
                        result.wrote = true;
                        self.flush(scope, ctx);
                        scope.merge_branch(&ran);
                    }
                }
                result
            }
            Construct::Empty(empty) => self.expr(empty.value, scope, ctx),
            Construct::Eval(eval) => self.expr(eval.value, scope, ctx),
            Construct::Print(print) => self.expr(print.value, scope, ctx),
            Construct::Exit(ExitConstruct { arguments, .. })
            | Construct::Die(DieConstruct { arguments, .. }) => match arguments {
                Some(args) => self.arguments(args, scope, ctx),
                None => ExprResult::default(),
            },
            Construct::Include(_)
            | Construct::IncludeOnce(_)
            | Construct::Require(_)
            | Construct::RequireOnce(_) => ExprResult::default(),
        }
    }

    /// What the call (or instantiation) `expr` changes besides producing
    /// its value, once its receiver and arguments have run: the variables
    /// it writes through by-reference parameters (see
    /// [`process_pass_by_ref`]), what was known about an object it changed
    /// (see [`process_call_effects`]), and the type a `@phpstan-self-out`
    /// method leaves its receiver with (see [`process_self_out_narrowing`])
    /// or a Doctrine query builder call leaves the builder's variable with
    /// (see [`process_dql_builder_call`]).
    #[inline(never)]
    fn effects(
        &mut self,
        expr: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut after = scope.clone();
        process_pass_by_ref(expr, &mut after, ctx);
        process_call_effects(expr, &mut after, ctx);
        process_self_out_narrowing(expr, &mut after, ctx);
        crate::doctrine::process_dql_builder_call(expr, &mut after, ctx);
        // A cursor on a variable the call introduces asks about what the
        // call left there: `$m` in `preg_match('/(a)/', $s, $m)`.  One that
        // already held a value is the value the call is handed: `$arr` in
        // `array_pop($arr)` is the array before the pop, and a call read
        // in place resolves its argument from there.
        if let Some(cursor_scope) = ctx.cursor_scope
            && let Some(written) = argument_at_cursor(expr, ctx.cursor_offset)
            && scope.get(written).is_empty()
            && !after.get(written).is_empty()
        {
            cursor_scope.record(&after);
        }
        let wrote = after.locals.differs_from(&scope.locals);
        if wrote {
            // The call's own value, and everything it read on the way, came
            // from the scope before it changed anything.
            self.done(expr, ExprResult::default());
            self.flush(scope, ctx);
        }
        *scope = after;
        ExprResult { wrote }
    }

    /// An `include`/`require`: the path is evaluated, then the included
    /// file's top level runs in this scope and leaves its variables here.
    #[inline(never)]
    fn include(
        &mut self,
        expr: &'b Expression<'b>,
        path: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let evaluated = self.expr(path, scope, ctx);
        let Some(locals) = include_locals(path, scope, ctx) else {
            // A file that cannot be followed may assign any local.  One whose
            // value is used (`$data = require $path;`) is read as a file that
            // returns a value, and one included once as a file of
            // declarations, so only a plain include run for its effects
            // (`include $template;`) forgets what the locals held.
            let runs_for_effects = matches!(
                expr,
                Expression::Construct(Construct::Include(_) | Construct::Require(_))
            ) && self.discarded.is_some_and(|d| std::ptr::eq(d, expr));
            if !runs_for_effects {
                return evaluated;
            }
            self.done(expr, ExprResult::default());
            self.flush(scope, ctx);
            widen_every_local(scope);
            record_scope_snapshot(expr.span().end.offset, scope);
            return ExprResult { wrote: true };
        };
        let Some(locals) = locals.filter(|locals| !locals.is_empty()) else {
            return evaluated;
        };
        // The include's own value, and the path it read, came from the
        // scope before the included file changed anything.
        self.done(expr, ExprResult::default());
        self.flush(scope, ctx);
        apply_include_locals(&locals, scope);
        record_scope_snapshot(expr.span().end.offset, scope);
        ExprResult { wrote: true }
    }

    /// The computed member name of a `?->` access and the arguments of a
    /// `?->` call run only when the receiver is not null, so they see it
    /// narrowed, and what they write is joined with the path where the
    /// access `expr` short-circuited and wrote nothing.
    #[inline(never)]
    fn nullsafe_operands(
        &mut self,
        expr: &'b Expression<'b>,
        object: &'b Expression<'b>,
        name: Option<&'b Expression<'b>>,
        args: Option<&'b ArgumentList<'b>>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut ran = scope.clone();
        narrow_nullsafe_call_receiver(object, &mut ran, ctx);
        let saved = self.enter_fork();
        let mut result = self.optional(name, &mut ran, ctx);
        if let Some(args) = args {
            result = result.or(self.arguments(args, &mut ran, ctx));
        }
        self.leave_fork(saved, result, &ran, ctx);
        if result.wrote {
            self.flush(scope, ctx);
        }
        let mut joined = scope.clone();
        joined.merge_branch(&ran);
        // A property receiver the scope did not hold is in `ran` only as
        // the call narrowed it, which says nothing of the path that
        // short-circuited.
        retain_synthetic_keys_common_to_all(&mut joined, &[scope, &ran]);
        *scope = joined;
        // What follows the access reads the receiver as it was.
        record_node_scope(expr.span().end.offset, scope);
        result
    }

    fn arguments(
        &mut self,
        args: &'b ArgumentList<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut result = ExprResult::default();
        for arg in args.arguments.iter() {
            result = result.or(self.expr(arg.value(), scope, ctx));
        }
        result
    }

    /// [`Self::arguments`] for a list that may leave placeholders open.
    fn partial_arguments(
        &mut self,
        args: &'b PartialArgumentList<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut result = ExprResult::default();
        for arg in args.arguments.iter() {
            let value = match arg {
                PartialArgument::Positional(arg) => arg.value,
                PartialArgument::Named(arg) => arg.value,
                PartialArgument::NamedPlaceholder(_)
                | PartialArgument::Placeholder(_)
                | PartialArgument::VariadicPlaceholder(_) => continue,
            };
            result = result.or(self.expr(value, scope, ctx));
        }
        result
    }

    fn elements(
        &mut self,
        elements: impl Iterator<Item = &'b ArrayElement<'b>>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let mut result = ExprResult::default();
        for element in elements {
            match element {
                // PHP reads a plain variable key only when it adds the
                // entry, after the value: `[$j => $j++]` lands on key 1.
                ArrayElement::KeyValue(kv)
                    if matches!(kv.key, Expression::Variable(Variable::Direct(_))) =>
                {
                    result = result.or(self.expr(kv.value, scope, ctx));
                    result = result.or(self.expr(kv.key, scope, ctx));
                }
                ArrayElement::KeyValue(kv) => {
                    result = result.or(self.expr(kv.key, scope, ctx));
                    result = result.or(self.expr(kv.value, scope, ctx));
                }
                ArrayElement::Value(v) => result = result.or(self.expr(v.value, scope, ctx)),
                ArrayElement::Variadic(v) => result = result.or(self.expr(v.value, scope, ctx)),
                ArrayElement::Missing(_) => {}
            }
        }
        result
    }

    /// Join the scopes the arms of a ternary or `match` left into `scope`,
    /// when one of them wrote.  Arms that did not write leave `scope` as the
    /// expression found it: joining what each arm proved would only widen
    /// the narrowing back to the type it started from.
    ///
    /// Either way, what follows the expression reads the joined scope rather
    /// than the last arm's narrowing.
    fn join_arms(
        &mut self,
        expr: &'b Expression<'b>,
        wrote: bool,
        arms: Vec<ScopeState>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) {
        if wrote {
            self.flush(scope, ctx);
            let mut arms = arms.into_iter();
            if let Some(mut joined) = arms.next() {
                for arm in arms {
                    joined.merge_branch(&arm);
                }
                *scope = joined;
            }
        }
        record_node_scope(expr.span().end.offset, scope);
    }

    /// Only one arm of a `match` runs, so each arm is walked against its
    /// own scope and the scopes are joined: an arm that does not run cannot
    /// leak a definite assignment.  A match with no matching arm throws
    /// `UnhandledMatchError` rather than falling through, so unlike a
    /// `switch` without `default` there is no "no arm ran" scope to fold
    /// into the join.
    ///
    /// An arm runs where the subject was identical to one of its
    /// conditions and to none of the conditions above it, so it sees what
    /// `subject === condition` proves in an `if`, and `default` runs once
    /// every condition failed, wherever it is written.  A `match (true)`
    /// arm runs where one of its conditions held instead, and reaching it
    /// means every condition above it was tested and was not `true`, so
    /// the inverse of each holds in its body, exactly as in an `elseif`
    /// chain.
    #[inline(never)]
    fn match_arms(
        &mut self,
        expr: &'b Expression<'b>,
        match_expr: &'b Match<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let subject = self.expr(match_expr.expression, scope, ctx);
        let test = if match_expr.expression.is_true() {
            ArmTest::True
        } else {
            ArmTest::Subject(match_expr.expression)
        };
        let mut failed = scope.clone();
        let mut default_arm = None;
        let mut wrote = false;
        let mut arms = Vec::with_capacity(match_expr.arms.len());
        for arm in match_expr.arms.iter() {
            match arm {
                MatchArm::Expression(expr_arm) => {
                    let conditions: Vec<&'b Expression<'b>> =
                        expr_arm.conditions.iter().copied().collect();
                    let (mut arm_scope, conditions_wrote) =
                        self.arm_conditions(&conditions, test, &mut failed, ctx);
                    wrote |= conditions_wrote;
                    wrote |= self.fork(expr_arm.expression, &mut arm_scope, ctx).wrote;
                    arms.push(arm_scope);
                }
                MatchArm::Default(def_arm) => default_arm = Some(def_arm.expression),
            }
        }
        if let Some(default_arm) = default_arm {
            wrote |= self.fork(default_arm, &mut failed, ctx).wrote;
            arms.push(failed);
        }
        self.join_arms(expr, wrote, arms, scope, ctx);
        ExprResult {
            wrote: subject.wrote || wrote,
        }
    }

    /// Walk the conditions of one `match` arm and return the scope its body
    /// runs on, and whether a condition wrote.
    ///
    /// A condition is evaluated only once every condition before it failed,
    /// so each one is walked on `failed`, which is then narrowed to where it
    /// failed as well.  The body runs where one of them matched.  When none
    /// of them wrote, each match narrows the scope the arm started from, as
    /// the legs of one `||` would; otherwise each narrows the scope its own
    /// evaluation left, which is the only one that holds its writes, and the
    /// body sees the join.
    #[inline(never)]
    fn arm_conditions(
        &mut self,
        conditions: &[&'b Expression<'b>],
        test: ArmTest<'b>,
        failed: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> (ScopeState, bool) {
        let start = failed.clone();
        let mut evaluated = Vec::with_capacity(conditions.len());
        let mut wrote = false;
        for condition in conditions {
            wrote |= self.fork(condition, failed, ctx).wrote;
            evaluated.push(failed.clone());
            test.narrow_failed(condition, failed, ctx);
        }
        if !wrote {
            let mut body = start;
            test.narrow_matched(conditions, &mut body, ctx);
            return (body, false);
        }
        let paths = evaluated
            .into_iter()
            .zip(conditions)
            .map(|(mut path, condition)| {
                test.narrow_matched(std::slice::from_ref(condition), &mut path, ctx);
                path
            });
        let body = ScopeState::join_all(paths.collect()).unwrap_or(start);
        (body, true)
    }

    /// Only one arm of a ternary runs; see [`Self::match_arms`].  Each runs
    /// where the condition came out its way: `$x instanceof Foo ? $x->foo()
    /// : null` reads a `Foo`, and so does the short `$x ?: …`'s value.
    #[inline(never)]
    fn conditional(
        &mut self,
        expr: &'b Expression<'b>,
        conditional: &'b Conditional<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) -> ExprResult {
        let condition = self.cond(conditional.condition, scope, ctx, &[]);
        let mut then_scope = condition.truthy(ctx).clone();
        let mut wrote = false;
        if let Some(then_expr) = conditional.then {
            wrote |= self.arm(then_expr, &mut then_scope, ctx);
        }
        let mut else_scope = condition.falsey(ctx).clone();
        wrote |= self.arm(conditional.r#else, &mut else_scope, ctx);
        self.join_arms(expr, wrote, vec![then_scope, else_scope], scope, ctx);
        ExprResult {
            wrote: condition.wrote || wrote,
        }
    }
}

impl ExprResult {
    fn or(self, other: ExprResult) -> ExprResult {
        ExprResult {
            wrote: self.wrote || other.wrote,
        }
    }
}

/// How the arms of a `match` test their conditions.
#[derive(Clone, Copy)]
enum ArmTest<'b> {
    /// `match ($subject)`: a condition matches when the subject is
    /// identical to it.
    Subject(&'b Expression<'b>),
    /// `match (true)`: a condition matches when it is `true`.
    True,
}

impl<'b> ArmTest<'b> {
    /// Narrow `scope` to where one of `conditions` matched.
    fn narrow_matched(
        self,
        conditions: &[&'b Expression<'b>],
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) {
        match self {
            ArmTest::Subject(subject) => {
                apply_subject_match_narrowing(subject, conditions, true, scope, ctx);
            }
            ArmTest::True => apply_match_arm_narrowing(conditions, scope, ctx),
        }
    }

    /// Narrow `scope` to where `condition` was tested and did not match.
    fn narrow_failed(
        self,
        condition: &'b Expression<'b>,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) {
        match self {
            ArmTest::Subject(subject) => {
                apply_subject_mismatch_narrowing(
                    subject,
                    std::slice::from_ref(&condition),
                    true,
                    scope,
                    ctx,
                );
            }
            ArmTest::True => apply_failed_match_condition_narrowing(condition, scope, ctx),
        }
    }
}

/// Narrow `scope` to what the body of `arm` runs under, for walks that
/// reach into one arm without walking the `match` around it (the closures
/// an arm holds): every condition of the arms tested before it failed, and
/// then one of its own matched.  `default` is tested last, wherever it is
/// written.  See [`ForwardWalker::match_arms`].
pub(crate) fn apply_match_arm_body_narrowing<'b>(
    match_expr: &'b Match<'b>,
    arm: &'b MatchArm<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let test = if match_expr.expression.is_true() {
        ArmTest::True
    } else {
        ArmTest::Subject(match_expr.expression)
    };
    for earlier in match_expr.arms.iter() {
        if std::ptr::eq(earlier, arm) {
            break;
        }
        if let MatchArm::Expression(expr_arm) = earlier {
            for condition in expr_arm.conditions.iter() {
                test.narrow_failed(condition, scope, ctx);
            }
        }
    }
    if let MatchArm::Expression(expr_arm) = arm {
        let conditions: Vec<&'b Expression<'b>> = expr_arm.conditions.iter().copied().collect();
        test.narrow_matched(&conditions, scope, ctx);
    } else {
        let after = match_expr
            .arms
            .iter()
            .skip_while(|earlier| !std::ptr::eq(*earlier, arm));
        for later in after {
            if let MatchArm::Expression(expr_arm) = later {
                for condition in expr_arm.conditions.iter() {
                    test.narrow_failed(condition, scope, ctx);
                }
            }
        }
    }
}

/// Whether the operator always evaluates both of its operands, unlike the
/// short-circuiting `&&`, `||` and `??`.
fn evaluates_both_operands(operator: &BinaryOperator<'_>) -> bool {
    !matches!(
        operator,
        BinaryOperator::And(_)
            | BinaryOperator::LowAnd(_)
            | BinaryOperator::Or(_)
            | BinaryOperator::LowOr(_)
            | BinaryOperator::NullCoalesce(_)
    )
}

/// The span of `expr`, given where it starts.
///
/// `Binary::span` finds an operator's start by walking down its left edge,
/// so asking every operator of a long left-nested chain for its span is
/// quadratic.  Every operator in the chain's spine starts where the chain
/// does, so a walk down the spine knows the start and passes it in.  A
/// chain of short ternaries (`$a ?: $b ?: $c`) nests on the left the same
/// way.
fn span_from(expr: &Expression<'_>, start: u32) -> (u32, u32) {
    let end = match expr {
        Expression::Binary(bin) => bin.rhs.span().end.offset,
        Expression::Conditional(conditional) => conditional.r#else.span().end.offset,
        _ => expr.span().end.offset,
    };
    (start, end)
}

/// The span of `lhs`, the left operand of the condition `node` that
/// starts at `start`.  When `node` is the operator itself, rather than the
/// operator wrapped in parentheses or a cast, the two start together.
fn left_operand_span(node: &Expression<'_>, lhs: &Expression<'_>, start: u32) -> (u32, u32) {
    let start = match node {
        Expression::Binary(bin) if std::ptr::eq(bin.lhs, lhs) => start,
        Expression::Conditional(conditional) if std::ptr::eq(conditional.condition, lhs) => start,
        _ => lhs.span().start.offset,
    };
    span_from(lhs, start)
}

/// The variable passed directly as an argument of the call (or
/// instantiation) `expr` that holds the cursor, if any.
fn argument_at_cursor<'b>(expr: &'b Expression<'b>, cursor: u32) -> Option<&'b str> {
    let args = match expr {
        Expression::Call(Call::Function(call)) => &call.argument_list,
        Expression::Call(Call::Method(call)) => &call.argument_list,
        Expression::Call(Call::NullSafeMethod(call)) => &call.argument_list,
        Expression::Call(Call::StaticMethod(call)) => &call.argument_list,
        Expression::Instantiation(inst) => inst.argument_list.as_ref()?,
        _ => return None,
    };
    args.arguments.iter().find_map(|arg| match arg.value() {
        Expression::Variable(Variable::Direct(dv)) => {
            let span = dv.span();
            (span.start.offset <= cursor && cursor <= span.end.offset)
                .then(|| bytes_to_str(dv.name))
        }
        _ => None,
    })
}
