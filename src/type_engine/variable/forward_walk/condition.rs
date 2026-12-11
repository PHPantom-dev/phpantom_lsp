//! What a condition proves for each of its outcomes, built from what its
//! operands prove.
//!
//! A condition is a tree of `&&`, `||` and `!` over leaves: comparisons,
//! `instanceof` checks, calls, bare values.  A leaf's narrowing comes from
//! the extractors in `cond_narrowing`, applied to the scope the leaf itself
//! was evaluated on.  The operators combine their operands' outcomes the
//! way PHP evaluates them:
//!
//! - `a && b`: `b` runs on `a`'s truthy scope, so the whole is truthy
//!   exactly when `b` is, and `b`'s truthy scope already carries what `a`
//!   proved.  It is falsey when either operand was.
//! - `a || b`: the mirror image.  `b` runs on `a`'s falsey scope.
//! - `!a`: `a`'s outcomes swapped.
//! - `c ? a : b`: `a` runs on `c`'s truthy scope and `b` on its falsey
//!   one, and the whole has the outcome of whichever arm ran.  The short
//!   `a ?: b` is truthy exactly when `a || b` is, and runs `b` on the same
//!   scope, so it is that.
//!
//! Composing per operand is what keeps a narrowing from an early operand
//! from being committed over a later operand's write to the same variable:
//! the truthy scope of `$x instanceof Foo && ($x = make())` is the one the
//! assignment left, not one `instanceof Foo` re-narrowed afterwards.
//!
//! Each outcome is worked out on first use and kept, since most consumers
//! need only one of them: the right operand of `&&` only ever reads its
//! left operand's truthy scope.

use std::cell::OnceCell;

use super::*;

use mago_syntax::cst::unary::UnaryPrefixOperator;

use crate::atom::{Atom, atom};
use crate::parser::unwrap_parens;
use crate::type_engine::type_ops::condition_facts;

/// What evaluating a condition proved, for each of its outcomes.
pub(crate) struct Condition<'b> {
    node: Node<'b>,
    /// The condition wrote to the scope somewhere inside it.
    pub(crate) wrote: bool,
    truthy: OnceCell<Truthy>,
    falsey: OnceCell<ScopeState>,
}

/// A condition's truthy scope, with the subjects it pinned to a definite
/// class along the way.
struct Truthy {
    scope: ScopeState,
    /// See [`Condition::pinned`].
    pinned: Vec<String>,
}

enum Node<'b> {
    /// A condition the narrowing extractors read as a whole, with the
    /// scope its evaluation left behind.
    Leaf {
        expr: &'b Expression<'b>,
        after: ScopeState,
        /// The subjects the conjuncts before this one pinned (see
        /// `narrow_leaf_truthy`).
        conjoined: Vec<String>,
    },
    /// `!a`.
    Not(Box<Condition<'b>>),
    /// `a && b`, where `b` ran on `a`'s truthy scope.
    And(Box<Condition<'b>>, Box<Condition<'b>>),
    /// `a || b`, where `b` ran on `a`'s falsey scope.
    Or {
        left: Box<Condition<'b>>,
        right: Box<Condition<'b>>,
        /// The scope the disjunction started from.
        base: ScopeState,
        /// The subjects the conjuncts before this disjunction pinned, which
        /// keep the type `base` gives them (see [`Condition::or`]).
        pinned: Vec<String>,
    },
    /// `selector ? then : else`, where `then` ran on `selector`'s truthy
    /// scope and `else` on its falsey one.
    Ternary {
        selector: Box<Condition<'b>>,
        then: Box<Condition<'b>>,
        r#else: Box<Condition<'b>>,
        /// As for [`Node::Or`], with the scope the selector started from
        /// as the base.
        pinned: Vec<String>,
    },
}

/// How a condition splits at its root.
pub(crate) enum Split<'b> {
    And(&'b Expression<'b>, &'b Expression<'b>),
    /// `a || b`, and the short ternary `a ?: b`.
    Or(&'b Expression<'b>, &'b Expression<'b>),
    /// `c ? a : b`: the selector and the two arms.
    Ternary(&'b Expression<'b>, &'b Expression<'b>, &'b Expression<'b>),
    /// A `!` over a logical chain or a ternary.
    Not(&'b Expression<'b>),
    /// Anything else, with the parentheses, `(bool)` casts and pairs of
    /// `!` that change nothing about its outcomes taken off.
    Leaf(&'b Expression<'b>),
}

/// Split `expr` at its root operator.
///
/// A `!` over a single check stays a leaf: the extractors recognise the
/// negated spelling in place, and routing it through the opposite polarity
/// would change which commit path it takes.
pub(crate) fn split_condition<'b>(expr: &'b Expression<'b>) -> Split<'b> {
    // `!(!$x)` says exactly what `$x` says.
    let expr = unwrap_parens(condition_facts::fold_negation_pairs(expr));
    if let Expression::UnaryPrefix(prefix) = expr
        && matches!(
            prefix.operator,
            UnaryPrefixOperator::BoolCast(..) | UnaryPrefixOperator::BooleanCast(..)
        )
    {
        return split_condition(prefix.operand);
    }
    if let Expression::Binary(bin) = expr {
        match bin.operator {
            BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => {
                return Split::And(bin.lhs, bin.rhs);
            }
            BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => {
                return Split::Or(bin.lhs, bin.rhs);
            }
            _ => {}
        }
    }
    if let Expression::Conditional(conditional) = expr {
        return match conditional.then {
            Some(then) => Split::Ternary(conditional.condition, then, conditional.r#else),
            None => Split::Or(conditional.condition, conditional.r#else),
        };
    }
    match negated_logical_chain(expr) {
        Some(chain) => Split::Not(chain),
        None => Split::Leaf(expr),
    }
}

/// Narrow `scope` by `condition` without evaluating it: what holds once it
/// was found truthy, or falsey.
///
/// For the positions that read a condition but are not where it runs: an
/// `assert()` argument, a guard proved by a stored boolean, a ternary arm
/// read by the resolver.  The forward walker evaluates the conditions it
/// meets with [`process_condition`], which also applies their writes.
pub(crate) fn narrow_condition<'b>(
    condition: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Condition<'b> {
    narrow_condition_pinned(condition, scope, ctx, &[])
}

fn narrow_condition_pinned<'b>(
    condition: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    pinned: &[String],
) -> Condition<'b> {
    // `&&` and `||` nest on their left, and generated code can chain
    // thousands of them, so the left spine is walked down in a loop and the
    // operators built back up, as `ExprWalk::cond` does.  Every operand on
    // the spine starts on the scope the whole condition started on, seeded
    // by the outermost `||` (whose paths include every inner one's).
    let mut spine: Vec<(&'b Expression<'b>, Option<ScopeState>)> = Vec::new();
    let mut scope = std::borrow::Cow::Borrowed(scope);
    let mut seeded = false;
    let mut node = condition;
    let first = loop {
        match split_condition(node) {
            Split::Leaf(leaf) => break Condition::leaf(leaf, scope.into_owned(), false, pinned),
            Split::Not(inner) => {
                break Condition::not(narrow_condition_pinned(inner, &scope, ctx, &[]));
            }
            Split::Ternary(selector, then, r#else) => {
                // Seeded before the arms split, for the reason `||` is.
                let mut base = scope.into_owned();
                seed_property_keys_into_scope(node, &mut base, ctx);
                let selector = narrow_condition_pinned(selector, &base, ctx, pinned);
                let then_pinned = with_pinned(pinned, selector.pinned(ctx));
                let then = narrow_condition_pinned(then, selector.truthy(ctx), ctx, &then_pinned);
                let r#else = narrow_condition_pinned(r#else, selector.falsey(ctx), ctx, pinned);
                break Condition::ternary(selector, then, r#else, pinned.to_vec());
            }
            Split::And(lhs, rhs) => {
                spine.push((rhs, None));
                node = lhs;
            }
            Split::Or(lhs, rhs) => {
                if !seeded {
                    seed_property_keys_into_scope(node, scope.to_mut(), ctx);
                    seeded = true;
                }
                spine.push((rhs, Some(scope.as_ref().clone())));
                node = lhs;
            }
        }
    };
    let mut condition = first;
    for (rhs, base) in spine.into_iter().rev() {
        condition = match base {
            None => {
                let inner_pinned = with_pinned(pinned, condition.pinned(ctx));
                let right = narrow_condition_pinned(rhs, condition.truthy(ctx), ctx, &inner_pinned);
                Condition::and(condition, right)
            }
            Some(base) => {
                let right = narrow_condition_pinned(rhs, condition.falsey(ctx), ctx, pinned);
                Condition::or(condition, right, base, pinned.to_vec())
            }
        };
    }
    condition
}

/// `pinned` with `more` added.
pub(crate) fn with_pinned(pinned: &[String], more: &[String]) -> Vec<String> {
    let mut all = pinned.to_vec();
    for subject in more {
        if !all.contains(subject) {
            all.push(subject.clone());
        }
    }
    all
}

impl<'b> Condition<'b> {
    /// A condition the extractors read whole, evaluated to `after`, with
    /// the subjects the conjuncts before it pinned.
    pub(crate) fn leaf(
        expr: &'b Expression<'b>,
        after: ScopeState,
        wrote: bool,
        conjoined: &[String],
    ) -> Self {
        Self::new(
            Node::Leaf {
                expr,
                after,
                conjoined: conjoined.to_vec(),
            },
            wrote,
        )
    }

    /// `!inner`.
    pub(crate) fn not(inner: Condition<'b>) -> Self {
        let wrote = inner.wrote;
        Self::new(Node::Not(Box::new(inner)), wrote)
    }

    /// `left && right`, where `right` was evaluated on `left`'s truthy
    /// scope.
    pub(crate) fn and(left: Condition<'b>, right: Condition<'b>) -> Self {
        let wrote = left.wrote || right.wrote;
        Self::new(Node::And(Box::new(left), Box::new(right)), wrote)
    }

    /// `left || right`, where `right` was evaluated on `left`'s falsey
    /// scope and `base` is the scope the disjunction started from.
    ///
    /// `pinned` names the subjects a conjunct before the disjunction
    /// narrowed to a definite class.  Those keep the type `base` gives
    /// them: `$b instanceof Generic && ($cls === Generic::class || $b
    /// instanceof Template)` proves `$b` is a `Generic`, and a leg naming an
    /// unrelated class replaces rather than intersects, so joining the legs
    /// would answer `Generic|Template` and lose what the conjunct
    /// established.
    pub(crate) fn or(
        left: Condition<'b>,
        right: Condition<'b>,
        base: ScopeState,
        pinned: Vec<String>,
    ) -> Self {
        let wrote = left.wrote || right.wrote;
        Self::new(
            Node::Or {
                left: Box::new(left),
                right: Box::new(right),
                base,
                pinned,
            },
            wrote,
        )
    }

    /// `selector ? then : r#else`, where `then` was evaluated on the
    /// selector's truthy scope and `r#else` on its falsey one.  `pinned`
    /// is as for [`Self::or`].
    pub(crate) fn ternary(
        selector: Condition<'b>,
        then: Condition<'b>,
        r#else: Condition<'b>,
        pinned: Vec<String>,
    ) -> Self {
        let wrote = selector.wrote || then.wrote || r#else.wrote;
        Self::new(
            Node::Ternary {
                selector: Box::new(selector),
                then: Box::new(then),
                r#else: Box::new(r#else),
                pinned,
            },
            wrote,
        )
    }

    fn new(node: Node<'b>, wrote: bool) -> Self {
        Self {
            node,
            wrote,
            truthy: OnceCell::new(),
            falsey: OnceCell::new(),
        }
    }

    /// The scope where the condition held.
    pub(crate) fn truthy(&self, ctx: &ForwardWalkCtx<'_>) -> &ScopeState {
        &self.truthy_outcome(ctx).scope
    }

    /// The scope where the condition failed.
    pub(crate) fn falsey(&self, ctx: &ForwardWalkCtx<'_>) -> &ScopeState {
        // An `&&` is falsey when its left operand was, so a long `&&` chain
        // would recurse once per operator: work the left spine out deepest
        // first instead, so each level finds its left operand's answer kept.
        if self.falsey.get().is_none() {
            let mut spine = Vec::new();
            let mut node = self;
            while let Node::And(left, _) = &node.node
                && left.falsey.get().is_none()
            {
                spine.push(&**left);
                node = left;
            }
            for condition in spine.into_iter().rev() {
                condition.falsey(ctx);
            }
        }
        self.falsey.get_or_init(|| match &self.node {
            Node::Leaf { expr, after, .. } => {
                let mut scope = after.clone();
                narrow_leaf_falsey(expr, &mut scope, ctx);
                scope.unreachable |= constant_condition_value(expr, ctx) == Some(true);
                scope
            }
            Node::Not(inner) => inner.truthy(ctx).clone(),
            Node::And(left, right) => join_outcomes(left.falsey(ctx), right.falsey(ctx)),
            Node::Or { right, .. } => right.falsey(ctx).clone(),
            // An arm written as `true` is never the one that failed.
            Node::Ternary { then, r#else, .. } => {
                match (then.literal_value(ctx), r#else.literal_value(ctx)) {
                    (Some(true), Some(true)) => unreachable_outcome(then.falsey(ctx)),
                    (Some(true), _) => r#else.falsey(ctx).clone(),
                    (_, Some(true)) => then.falsey(ctx).clone(),
                    _ => join_outcomes(then.falsey(ctx), r#else.falsey(ctx)),
                }
            }
        })
    }

    /// The value a condition that is just a `true` or `false` literal
    /// always has.
    fn literal_value(&self, ctx: &ForwardWalkCtx<'_>) -> Option<bool> {
        match &self.node {
            Node::Leaf { expr, .. } => constant_condition_value(expr, ctx),
            _ => None,
        }
    }

    /// The subjects the truthy outcome narrowed to a definite class by a
    /// positive `instanceof`-style check, which a disjunction further
    /// along an `&&` chain must not widen back (see [`Self::or`]).
    pub(crate) fn pinned(&self, ctx: &ForwardWalkCtx<'_>) -> &[String] {
        &self.truthy_outcome(ctx).pinned
    }

    fn truthy_outcome(&self, ctx: &ForwardWalkCtx<'_>) -> &Truthy {
        // Both `&&` and `||` read their left operand's truthy outcome; see
        // `falsey` for why the left spine is worked out first.
        if self.truthy.get().is_none() {
            let mut spine = Vec::new();
            let mut node = self;
            while let Node::And(left, _) | Node::Or { left, .. } = &node.node
                && left.truthy.get().is_none()
            {
                spine.push(&**left);
                node = left;
            }
            for condition in spine.into_iter().rev() {
                condition.truthy_outcome(ctx);
            }
        }
        self.truthy.get_or_init(|| match &self.node {
            Node::Leaf {
                expr,
                after,
                conjoined,
            } => {
                let mut scope = after.clone();
                let pinned = narrow_leaf_truthy(expr, &mut scope, ctx, conjoined);
                scope.unreachable |= constant_condition_value(expr, ctx) == Some(false);
                Truthy { scope, pinned }
            }
            Node::Not(inner) => Truthy {
                scope: inner.falsey(ctx).clone(),
                pinned: Vec::new(),
            },
            Node::And(left, right) => Truthy {
                scope: right.truthy(ctx).clone(),
                pinned: with_pinned(left.pinned(ctx), right.pinned(ctx)),
            },
            Node::Or {
                left,
                right,
                base,
                pinned,
            } => Truthy {
                scope: join_legs(left, right, base, pinned, ctx),
                pinned: Vec::new(),
            },
            // An arm written as `false` is never the one that held:
            // `$b ? is_int($x) : false` holds only where `$b` and the
            // check both did.
            Node::Ternary {
                selector,
                then,
                r#else,
                pinned,
            } => Truthy {
                scope: match (then.literal_value(ctx), r#else.literal_value(ctx)) {
                    (Some(false), Some(false)) => unreachable_outcome(then.truthy(ctx)),
                    (Some(false), _) => r#else.truthy(ctx).clone(),
                    (_, Some(false)) => then.truthy(ctx).clone(),
                    _ => join_legs(then, r#else, selector.narrowing_base(), pinned, ctx),
                },
                pinned: Vec::new(),
            },
        })
    }

    /// The scope a leg's narrowing started from, which is what a leg's
    /// answer is checked against when the legs of a disjunction are joined.
    fn narrowing_base(&self) -> &ScopeState {
        self.first_leaf().1
    }

    /// The entries the operands after the first one wrote, which the
    /// scope the first one left ([`Self::narrowing_base`]) does not
    /// describe: `$value` in `$flag && ($value = 'default')`.
    fn later_writes(&self, ctx: &ForwardWalkCtx<'_>, out: &mut Vec<Atom>) {
        // Down the left spine in a loop, as `first_leaf` goes.
        let mut node = self;
        while node.wrote {
            match &node.node {
                Node::Leaf { .. } => return,
                Node::Not(inner) => node = inner,
                Node::And(left, right) => {
                    right.writes_since(left.truthy(ctx), ctx, out);
                    node = left;
                }
                Node::Or { left, right, .. } => {
                    right.writes_since(left.falsey(ctx), ctx, out);
                    node = left;
                }
                Node::Ternary {
                    selector,
                    then,
                    r#else,
                    ..
                } => {
                    then.writes_since(selector.truthy(ctx), ctx, out);
                    r#else.writes_since(selector.falsey(ctx), ctx, out);
                    node = selector;
                }
            }
        }
    }

    /// The entries this condition wrote, having started on `entry`.
    fn writes_since(&self, entry: &ScopeState, ctx: &ForwardWalkCtx<'_>, out: &mut Vec<Atom>) {
        if !self.wrote {
            return;
        }
        // Evaluating a leaf only writes: what it proves is narrowed on a
        // copy of the scope it left.
        let _ = self
            .narrowing_base()
            .locals
            .diff::<()>(&entry.locals, |name, _, _| {
                out.push(*name);
                std::ops::ControlFlow::Continue(())
            });
        self.later_writes(ctx, out);
    }

    /// The operand evaluated first, and the scope it left.
    fn first_leaf(&self) -> (&'b Expression<'b>, &ScopeState) {
        let mut node = self;
        loop {
            match &node.node {
                Node::Leaf { expr, after, .. } => return (expr, after),
                Node::Not(inner) => node = inner,
                Node::And(left, _) => node = left,
                Node::Or { left, .. } => node = left,
                Node::Ternary { selector, .. } => node = selector,
            }
        }
    }
}

/// A long `&&`/`||` chain nests a boxed operand per operator down its left
/// spine, so the drop the compiler writes would recurse once per operator.
/// Instead, every operand that has operands of its own is detached into a
/// list, leaving a leaf in its place, and the list is dropped one node at a
/// time.
impl Drop for Condition<'_> {
    fn drop(&mut self) {
        if self
            .node
            .operands()
            .all(|operand| matches!(operand.node, Node::Leaf { .. }))
        {
            return;
        }
        // The stand-in leaves are never read, so any expression will do.
        let filler = self.first_leaf().0;
        let mut detached = Vec::new();
        self.node.detach_operands(filler, &mut detached);
        while let Some(mut node) = detached.pop() {
            node.detach_operands(filler, &mut detached);
        }
    }
}

impl<'b> Node<'b> {
    /// The conditions this one is built from.
    fn operands(&mut self) -> impl Iterator<Item = &mut Condition<'b>> {
        let operands: [Option<&mut Box<Condition<'b>>>; 3] = match self {
            Node::Leaf { .. } => [None, None, None],
            Node::Not(inner) => [Some(inner), None, None],
            Node::And(left, right) | Node::Or { left, right, .. } => {
                [Some(left), Some(right), None]
            }
            Node::Ternary {
                selector,
                then,
                r#else,
                ..
            } => [Some(selector), Some(then), Some(r#else)],
        };
        operands.into_iter().flatten().map(|operand| &mut **operand)
    }

    /// Move the operands that have operands of their own into `detached`,
    /// leaving a leaf on `filler` in their place.
    fn detach_operands(&mut self, filler: &'b Expression<'b>, detached: &mut Vec<Node<'b>>) {
        for operand in self.operands() {
            if matches!(operand.node, Node::Leaf { .. }) {
                continue;
            }
            let stand_in = Node::Leaf {
                expr: filler,
                after: ScopeState::new(),
                conjoined: Vec::new(),
            };
            detached.push(std::mem::replace(&mut operand.node, stand_in));
        }
    }
}

/// `scope` marked as an outcome no run can have.
fn unreachable_outcome(scope: &ScopeState) -> ScopeState {
    let mut scope = scope.clone();
    scope.unreachable = true;
    scope
}

/// The scope where either of two outcomes happened.
///
/// A synthetic key only one of them established is not a fact about the
/// join: the other says nothing about it, so the declared type still
/// stands.  Without this, `!($n === 'self' && $s->isInClass())` left
/// `$s->getClassReflection()` narrowed to the `null` that one alternative
/// implies, and a sibling `elseif` that proves the opposite could no longer
/// widen it back.
fn join_outcomes(a: &ScopeState, b: &ScopeState) -> ScopeState {
    let mut joined = a.clone();
    joined.merge_branch(b);
    retain_synthetic_keys_common_to_all(&mut joined, &[a, b]);
    joined
}

/// The truthy scope of `left || right`: the join of the scopes each leg
/// held in.
///
/// Going through the join is what records which leg proved what, so a
/// check further down that rules the other leg out recovers the surviving
/// leg's conclusions:
///
/// ```php
/// if ($n->keyVar === null || ($n->keyVar instanceof Variable && is_string($n->keyVar->name))) {
///     $name = $n->keyVar instanceof Variable ? $n->keyVar->name : null;   // string|null
/// }
/// ```
fn join_legs(
    left: &Condition<'_>,
    right: &Condition<'_>,
    base: &ScopeState,
    pinned: &[String],
    ctx: &ForwardWalkCtx<'_>,
) -> ScopeState {
    let mut legs = [left.truthy(ctx).clone(), right.truthy(ctx).clone()];
    for (leg, condition) in legs.iter_mut().zip([left, right]) {
        let mut written = Vec::new();
        condition.later_writes(ctx, &mut written);
        drop_leg_answers_the_base_rules_out(leg, condition.narrowing_base(), &written);
    }
    let [first, second] = &legs;
    let mut joined = join_outcomes(first, second);
    for subject in pinned {
        let key = atom(subject);
        if let Some(types) = base.locals.get(&key) {
            joined.locals.insert(key, types.clone());
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use mago_syntax::cst::Statement;

    use super::*;
    use crate::test_fixtures::{make_class, no_loader};
    use crate::type_engine::resolver::FileCtx;

    /// A generated `&&`/`||` chain is built, evaluated and dropped without a
    /// stack frame per operator, on a stack far smaller than a recursive
    /// walk of it needs.
    #[test]
    fn long_logical_chains_do_not_recurse_per_operator() {
        const OPERANDS: usize = 20_000;
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                for operator in [" && ", " || "] {
                    let content = format!("<?php ({});", vec!["$v"; OPERANDS].join(operator));
                    let arena = mago_allocator::LocalArena::new();
                    let file = mago_database::file::FileId::new(b"chain.php");
                    let program =
                        mago_syntax::parser::parse_file_content(&arena, file, content.as_bytes());
                    let Some(Statement::Expression(statement)) = program.statements.iter().nth(1)
                    else {
                        panic!("expected an expression statement");
                    };
                    let class = make_class("Chain");
                    let loader: &crate::class_lookup::ResolvedClassLoader = &no_loader;
                    let ctx = ForwardWalkCtx::new(
                        FileCtx::new(
                            &content,
                            &[],
                            loader,
                            crate::test_fixtures::fqn_source_loader(loader),
                        ),
                        &class,
                        content.len() as u32,
                        Box::leak(Box::default()),
                    );
                    let narrowed = narrow_condition(statement.expression, &ScopeState::new(), &ctx);
                    narrowed.truthy(&ctx);
                    narrowed.falsey(&ctx);
                    drop(narrowed);
                    let mut scope = ScopeState::new();
                    let walked = process_condition(statement.expression, &mut scope, &ctx);
                    walked.truthy(&ctx);
                    walked.falsey(&ctx);
                }
            })
            .expect("spawn small-stack thread")
            .join()
            .expect("narrowing a long chain panicked");
    }
}
