use super::*;

/// Strip `null` from a subject that an identity comparison has matched
/// against a value that cannot be `null`.
///
/// `$a === $b` holding means both sides carried the same value, so a
/// nullable `$a` compared identical to a definitely-non-null `$b` holds
/// no null in that branch:
///
/// ```php
/// $name = $context->getName(); // ?string
/// if ($name === $node->name) {  // $node->name is string
///     takesString($name);       // string
/// }
/// ```
///
/// Only identity qualifies: `null == 0` and `null == false` are both
/// true, so a loose comparison proves nothing.
pub(super) fn apply_identity_comparison_null_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let mut compared: Vec<(&Expression<'_>, &Expression<'_>)> = Vec::new();
    collect_identity_comparisons(condition, truthy, &mut compared);

    for (subject, comparand) in compared {
        let Some(key) = expr_to_subject(subject) else {
            continue;
        };
        // The cheap half first: with no null to rule out there is
        // nothing to narrow, and resolving the comparand costs a full
        // type resolution.
        if !scope_value_is_nullable(&key, scope) || expr_accepts_null(comparand, scope, ctx) {
            continue;
        }
        strip_null_from_scope(&key, scope, ctx);
    }
}

/// Strip `null` from a subject an ordering comparison could not have
/// given this outcome while it held `null`.
///
/// PHP orders `null` against anything but a string by casting both sides
/// to `bool`, so `null > $x` is never true, `null < $x` holds exactly when
/// `$x` is truthy, and an object (always truthy) is always greater than
/// `null`:
///
/// ```php
/// $t = $ts !== null ? new DateTimeImmutable($ts) : null;
/// $last = $last > $t ? $last : $t; // the else arm never sees a null `$t`
/// ```
///
/// A comparand that may be a string is left alone: `null` is ordered
/// against a string as `''`, which compares lexically.
pub(super) fn apply_null_order_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    // The outcome of `null OP $x` when `$x` is truthy (`.0`) or falsy
    // (`.1`), with `null` on the left.
    let null_on_left = match bin.operator {
        BinaryOperator::GreaterThan(_) => (false, false),
        BinaryOperator::GreaterThanOrEqual(_) => (false, true),
        BinaryOperator::LessThan(_) => (true, false),
        BinaryOperator::LessThanOrEqual(_) => (true, true),
        _ => return,
    };
    // `$x OP null` is `null OP' $x` with the comparison mirrored.
    let null_on_right = match bin.operator {
        BinaryOperator::GreaterThan(_) => (true, false),
        BinaryOperator::GreaterThanOrEqual(_) => (true, true),
        BinaryOperator::LessThan(_) => (false, false),
        _ => (false, true),
    };
    let holds = truthy != negated;
    for (subject, comparand, outcomes) in [
        (bin.lhs, bin.rhs, null_on_left),
        (bin.rhs, bin.lhs, null_on_right),
    ] {
        let Some(key) = expr_to_subject(subject) else {
            continue;
        };
        // The cheap half first, as for identity: resolving the comparand
        // costs a full type resolution.
        if !scope
            .get(&key)
            .iter()
            .any(|rt| rt.type_string.has_null_member())
        {
            continue;
        }
        let outcome = if outcomes.0 == outcomes.1 {
            outcomes.0
        } else {
            match comparand_truthiness(comparand, scope, ctx) {
                Some(true) => outcomes.0,
                Some(false) => outcomes.1,
                None => continue,
            }
        };
        if outcome != holds {
            strip_null_from_scope(&key, scope, ctx);
        }
    }
}

/// Narrow a subject ordered against a written `null` the way the loose
/// comparison it amounts to does.
///
/// Nothing is smaller than `null` (PHP orders it against a string as `''`
/// and against anything else as `false`), so `$x <= null` holds exactly when
/// `$x == null` does, and `$x > null` exactly when `$x != null` does. The
/// other two orderings always hold or never do, which says nothing a
/// subject can be narrowed by.
pub(super) fn apply_null_order_equality_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    let (subject, equal) = match bin.operator {
        BinaryOperator::LessThanOrEqual(_) if is_null_expr(bin.rhs) => (bin.lhs, true),
        BinaryOperator::GreaterThan(_) if is_null_expr(bin.rhs) => (bin.lhs, false),
        BinaryOperator::GreaterThanOrEqual(_) if is_null_expr(bin.lhs) => (bin.rhs, true),
        BinaryOperator::LessThan(_) if is_null_expr(bin.lhs) => (bin.rhs, false),
        _ => return,
    };
    let Some(key) = expr_to_subject(subject) else {
        return;
    };
    if equal == (truthy != negated) {
        seed_synthetic_key_if_needed(&key, scope, ctx);
        narrow_to_loosely_null_in_scope(&key, scope, ctx);
    } else {
        strip_null_from_subject(&key, scope, ctx);
    }
}

/// Whether every value `expr` can evaluate to is truthy (`Some(true)`) or
/// every one is falsy (`Some(false)`), for a comparand `null` is ordered
/// against by casting to `bool`.  `None` when that is undecided, unknown,
/// or the comparand may be a string (which orders `null` as `''`).
fn comparand_truthiness(
    expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<bool> {
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = build_var_ctx("", ctx, &scope_resolver);
    let ty = crate::type_engine::variable::resolution::resolve_arg_raw_type(expr, &var_ctx)?;
    let mut truthiness = None;
    for member in ty.union_members() {
        if member.is_mixed() || member.is_subtype_of(&PhpType::string()) {
            return None;
        }
        let member_truthiness = condition_facts::truthiness(member, ctx.file.class_loader)?;
        if truthiness.is_some_and(|t| t != member_truthiness) {
            return None;
        }
        truthiness = Some(member_truthiness);
    }
    truthiness
}

/// Whether the value `expr` evaluates to could be `null`.
///
/// An expression that resolves to nothing counts as nullable: an unknown
/// value is not a proof.
pub(super) fn expr_accepts_null(
    expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = build_var_ctx("", ctx, &scope_resolver);
    crate::type_engine::variable::resolution::resolve_arg_raw_type(expr, &var_ctx)
        .is_none_or(|ty| ty.accepts_null())
}

/// Narrow a subject compared identical to a comparand whose own resolved
/// type is a single literal value, the way `$x === 2` written inline
/// already narrows `$x` via [`apply_literal_identity_narrowing`] — except
/// here the literal is not written in the condition itself, it is what
/// the comparand's own type has already been narrowed to:
///
/// ```php
/// $a = 2;
/// $b = getPositiveInt(); // positive-int
/// assert($a === $b);
/// $b; // 2, not just positive-int
/// ```
///
/// Any other comparand narrows the subject to the values both types hold,
/// the way an assertion of the comparand's type would, since the two sides
/// carry the same value:
///
/// ```php
/// if ($c === array_filter($c, 'is_string', ARRAY_FILTER_USE_KEY)) {
///     $c; // array<string, mixed>
/// }
/// if ($callable === $object) {
///     $callable; // callable-object
/// }
/// ```
///
/// Where the two were proven to differ, the comparand's value is dropped
/// from the subject instead: `$c !== Foo::class` leaves the other class
/// names `$c` could hold.
///
/// A comparand written as a literal is left to
/// [`apply_literal_identity_narrowing`], which already handles it and
/// does not need a full type resolution to do so, and so are `null` and an
/// enum case, which have passes of their own.
pub(super) fn apply_identity_comparand_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let mut compared: Vec<(&Expression<'_>, &Expression<'_>)> = Vec::new();
    collect_identity_comparisons(condition, truthy, &mut compared);

    // Each comparand is read before either side narrows: the two sides of
    // one comparison narrow each other.
    let read: Vec<(String, Vec<ResolvedType>)> = compared
        .iter()
        .filter_map(|(subject, comparand)| {
            if literal_comparand_type(comparand).is_some() || is_null_expr(comparand) {
                return None;
            }
            let key = expr_to_subject(subject)?;
            let types = resolve_rhs_with_scope(comparand, scope, ctx);
            (!types.is_empty()).then_some((key, types))
        })
        .collect();
    if !read.is_empty() {
        let scope_resolver = scope.snapshot_resolver();
        for (key, comparand) in read {
            narrow_to_identical_comparand(&key, comparand, scope, ctx, &scope_resolver);
        }
    }

    // The branch where the two differed drops the comparand's one value
    // from the subject, as `$x !== 2` written inline does.
    let mut differed: Vec<(&Expression<'_>, &Expression<'_>)> = Vec::new();
    collect_comparisons(condition, truthy, false, &mut differed);
    for (subject, comparand) in differed {
        if literal_comparand_type(comparand).is_some() {
            continue;
        }
        let Some(key) = expr_to_subject(subject) else {
            continue;
        };
        let Some(literal) = single_literal_type(comparand, scope, ctx) else {
            continue;
        };
        let types = scope.get(&key).to_vec();
        if types.is_empty() {
            continue;
        }
        let kept: Vec<ResolvedType> = types
            .into_iter()
            .filter_map(|mut rt| {
                let without_class = strip_final_class_name_from_type(
                    &rt.type_string,
                    &literal,
                    ctx.file.class_loader,
                )?;
                rt.type_string = strip_literal_from_type(&without_class, &literal)?;
                Some(rt)
            })
            .collect();
        if kept.is_empty() {
            mark_exhausted_unless_missing(&key, scope);
        } else {
            scope.set(&key, kept);
            write_offset_into_enclosing_shapes(&key, scope, ctx);
        }
    }
}

/// Narrow the subject at `key` to the values it shares with a comparand an
/// identity comparison proved it equal to, whose types are
/// `comparand_types`.
fn narrow_to_identical_comparand(
    key: &str,
    comparand_types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
) {
    seed_synthetic_key_if_needed(key, scope, ctx);
    let types = scope.get(key).to_vec();
    if types.is_empty() {
        return;
    }
    let comparand = ResolvedType::types_joined(&comparand_types);
    if let Some(literal) = as_single_literal(&comparand) {
        let admits = types.iter().any(|rt| {
            rt.type_string
                .union_members()
                .iter()
                .any(|member| literal.is_subtype_of(member))
        });
        if admits {
            scope.set(key, vec![ResolvedType::from_type_string(literal)]);
            write_offset_into_enclosing_shapes(key, scope, ctx);
        }
        return;
    }
    // Nothing to narrow: `$this` is never another value, an enum case has a
    // pass of its own, and a comparand that holds every value the subject
    // could (`mixed` among them) leaves it as it was.
    if key == "$this"
        || comparand.is_mixed()
        || comparand
            .union_members()
            .iter()
            .all(|member| member.as_enum_case().is_some())
        || ResolvedType::types_joined(&types).is_subtype_of(&comparand)
    {
        return;
    }
    // An instance of a class is what an `instanceof` check proves, and that
    // pass knows how to meet it with the classes the subject names (`A`
    // compared with an `I` is `A&I`). An entry carrying a class may still
    // list other alternatives beside it (`string|Expr`), which are no
    // instance of anything.
    let is_instance = |rt: &ResolvedType| {
        rt.class_info.is_some()
            && rt
                .type_string
                .union_members()
                .iter()
                .all(|member| member.is_object_like())
    };
    if comparand_types.iter().all(is_instance) {
        commit_instanceof_narrowing(
            key,
            comparand_types,
            CheckShape::default(),
            scope,
            ctx,
            scope_resolver,
        );
        write_offset_into_enclosing_shapes(key, scope, ctx);
        return;
    }
    // A class among other alternatives would be met with the subject's
    // classes as a union of the two rather than as both at once.
    if comparand_types.iter().any(|rt| rt.class_info.is_some())
        && types.iter().any(|rt| rt.class_info.is_some())
    {
        return;
    }
    // Only a comparand both types can hold narrows: one the subject
    // contradicts outright is left alone rather than read as a branch that
    // cannot run.
    let mut narrowed = types.clone();
    narrow_to_assertion(key, &mut narrowed, &comparand, false, ctx, scope_resolver);
    if !narrowed.is_empty() && resolved_types_differ(&narrowed, &types) {
        scope.set(key, narrowed);
        write_offset_into_enclosing_shapes(key, scope, ctx);
    }
}

/// The single literal value `expr` resolves to, if its type admits only
/// one exact value: a literal int/float/string, or `true`/`false`.
///
/// A refined type like `positive-int` does not qualify on its own — only
/// a value narrowed down to one exact literal does, whether that
/// narrowing came from a literal assignment or from an earlier identity
/// check.
fn single_literal_type(
    expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let resolved = resolve_rhs_with_scope(expr, scope, ctx);
    let [rt] = resolved.as_slice() else {
        return None;
    };
    as_single_literal(&rt.type_string)
}

/// `ty` when it admits only one exact value: a literal int, float or
/// string, or `true`/`false`.
fn as_single_literal(ty: &PhpType) -> Option<PhpType> {
    let members = ty.union_members();
    let [ty] = members.as_slice() else {
        return None;
    };
    (ty.as_literal().is_some() || ty.is_true() || ty.is_false()).then(|| (*ty).clone())
}

/// Collect the `(subject, comparand)` pairs of every identity comparison
/// the condition proves held, in both operand orders.
///
/// Whichever side a caller cares about, the identity holding means both
/// sides carried the same value, so a proof about one is a proof about
/// the other.  `A === B` holding and `A !== B` failing are the same
/// proof, which is why the `truthy` flag flips for `!==`.
pub(super) fn collect_identity_comparisons<'b>(
    condition: &'b Expression<'b>,
    truthy: bool,
    out: &mut Vec<(&'b Expression<'b>, &'b Expression<'b>)>,
) {
    collect_comparisons(condition, truthy, true, out);
}

/// [`collect_identity_comparisons`] for the pairs the condition proves
/// identical when `identical` is set, and for the pairs it proves differed
/// otherwise.
fn collect_comparisons<'b>(
    condition: &'b Expression<'b>,
    truthy: bool,
    identical: bool,
    out: &mut Vec<(&'b Expression<'b>, &'b Expression<'b>)>,
) {
    match condition {
        Expression::Parenthesized(inner) => {
            collect_comparisons(inner.expression, truthy, identical, out);
        }
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            collect_comparisons(prefix.operand, !truthy, identical, out);
        }
        Expression::Binary(bin) => {
            // `A && B` proves both when true; `A || B` proves neither
            // operand held when false.
            let decomposes = match bin.operator {
                BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => truthy,
                BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => !truthy,
                _ => false,
            };
            if decomposes {
                collect_comparisons(bin.lhs, truthy, identical, out);
                collect_comparisons(bin.rhs, truthy, identical, out);
                return;
            }
            // Only identity qualifies: `null == false` and `null == 0` are
            // both true, so a loose comparison proves nothing.
            let holds = match bin.operator {
                BinaryOperator::Identical(_) => truthy == identical,
                BinaryOperator::NotIdentical(_) => truthy != identical,
                _ => false,
            };
            if holds {
                out.push((bin.lhs, bin.rhs));
                out.push((bin.rhs, bin.lhs));
            }
        }
        _ => {}
    }
}

/// Carry a proof about one value's null back to every value whose null it
/// stands for: the receivers a `?->` chain would have short-circuited on,
/// and the variables a branch wrote alongside it.
///
/// Runs after the condition's own narrowing has landed, so what it reads
/// is the guarded state: a holder that is no longer nullable is one the
/// condition ruled the null out of, whichever shape the guard was written
/// in (`instanceof`, `!== null`, a bare truthy test, an assertion helper).
///
/// `entry` is the scope's variable map from before the condition was
/// applied. A trigger reads nothing but its holder's value, so only a
/// holder the condition changed can have started to meet one; looking up
/// just those keeps a condition from testing every proof the scope has
/// accumulated.
pub(super) fn apply_non_null_implication_narrowing(
    scope: &mut ScopeState,
    entry: &Locals,
    ctx: &ForwardWalkCtx<'_>,
) {
    if scope.non_null_implications.is_empty() && scope.implied_narrowings.is_empty() {
        return;
    }
    let mut changed: Vec<Atom> = Vec::new();
    let _ = scope.locals.diff::<()>(entry, |key, now, _| {
        if now.is_some() {
            changed.push(*key);
        }
        std::ops::ControlFlow::Continue(())
    });

    let proven: Vec<Atom> = changed
        .iter()
        .filter(|holder| !scope_value_is_nullable(holder, scope))
        .filter_map(|holder| scope.non_null_implications.get(holder))
        .flat_map(|implieds| implieds.iter().copied())
        .collect();
    for implied in proven {
        seed_synthetic_key_if_needed(&implied, scope, ctx);
        strip_null_from_scope(&implied, scope, ctx);
    }

    let proven: Vec<(Atom, Vec<ResolvedType>)> = changed
        .iter()
        .filter_map(|holder| Some((holder, scope.implied_narrowings.get(holder)?)))
        .flat_map(|(holder, proofs)| {
            proofs
                .iter()
                .filter(|proof| trigger_holds(proof, holder, scope))
                .map(|proof| (proof.key, proof.types.clone()))
        })
        .collect();
    // An array goes before its offsets: once it is the shape the branch left,
    // an offset that shape already spells out needs no entry of its own. An
    // array filled one key at a time under the same condition holds a proof
    // per key, and giving each its entry at every test of the condition would
    // read every key off the array again.
    let (offsets, values): (Vec<_>, Vec<_>) = proven
        .into_iter()
        .partition(|(key, _)| key.as_str().ends_with(']'));
    for (key, types) in values {
        apply_recorded(key, types, scope, ctx);
    }
    let offsets: Vec<_> = {
        let mut arrays: std::collections::HashMap<&str, PinnedOffsets<'_>> = Default::default();
        offsets
            .iter()
            .filter(|(key, types)| {
                let Some((array, _)) = condition_facts::split_trailing_bracket(key.as_str()) else {
                    return true;
                };
                scope.locals.contains_key(key)
                    || types.iter().any(|rt| rt.class_info.is_some())
                    || !arrays
                        .entry(array)
                        .or_insert_with(|| PinnedOffsets::of_types(scope.get(array)))
                        .pins(array, key, types)
            })
            .cloned()
            .collect()
    };
    for (key, types) in offsets {
        apply_recorded(key, types, scope, ctx);
    }
}

/// Narrow `key` to `types`, what a proof that holds says it is, as far as
/// that adds to what the scope knows.
fn apply_recorded(
    key: Atom,
    types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    seed_synthetic_key_if_needed(&key, scope, ctx);
    if recorded_narrows_current(&types, scope.get(&key), ctx) {
        // The check that left only falsy values there ruled the others out
        // of what PHP guarantees too.
        let held = ResolvedType::types_joined(&types);
        if held.truthy_type().is_none() {
            pin_native_bound(&key, scope, &held);
        }
        scope.set(&key, types);
    } else if let Some(met) = meet_recorded_arrays(&types, scope.get(&key), ctx) {
        scope.set(&key, met);
    }
}

/// What is left of the arrays `current` describes once the value is known
/// to be one of `recorded` as well, when neither holds the other: a key a
/// later check proved (`array{1: mixed, ...}`) meets the key and value types
/// the branch that ran left (`non-empty-array<int<0, max>|string, mixed>`).
///
/// `None` unless every alternative on both sides is an array and the meet
/// leaves something that differs from `current`.
fn meet_recorded_arrays(
    recorded: &[ResolvedType],
    current: &[ResolvedType],
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    use crate::type_engine::type_ops::conditional::{
        meet_arrays, meet_shapes, meet_unsealed_shape,
    };
    let is_array = |ty: &PhpType| ty.is_array_like() && !ty.is_named("iterable");
    if current.is_empty() || recorded.iter().any(|rt| rt.class_info.is_some()) {
        return None;
    }
    let recorded = ResolvedType::types_joined(recorded);
    let recorded = recorded.union_members();
    if !recorded.iter().all(|r| is_array(r)) {
        return None;
    }
    let loader = ctx.file.class_loader;
    let mut met: Vec<PhpType> = Vec::new();
    for rt in current {
        if rt.class_info.is_some() {
            return None;
        }
        for member in rt.type_string.union_members() {
            if !is_array(member) {
                return None;
            }
            for r in &recorded {
                let shared = meet_unsealed_shape(member, r, loader)
                    .or_else(|| meet_shapes(member, r, loader))
                    .or_else(|| meet_arrays(member, r, loader))
                    .unwrap_or_else(|| Some(member.clone()));
                if let Some(shared) = shared
                    && !met.contains(&shared)
                {
                    met.push(shared);
                }
            }
        }
    }
    // Nothing shared would be a path that cannot run, which a proof read
    // off a join is not trusted to decide.
    if met.is_empty() {
        return None;
    }
    let met = PhpType::union(met);
    if met == ResolvedType::types_joined(current) {
        return None;
    }
    Some(vec![ResolvedType::from_type_string(met)])
}

/// Whether the scope now shows the holder to have taken the branch that
/// recorded `proof`.
///
/// A [`ProofTrigger::NonNull`] asks only that the holder's `null` is gone,
/// which is what a `!== null` test below the join establishes. A
/// [`ProofTrigger::Within`] asks that every type the holder can still be
/// is one the branch's own value could have been — the join only recorded
/// the proof because a holder inside that value cannot have come down the
/// other path. A [`ProofTrigger::Outside`] is the complement: nothing the
/// holder can still be is a value the *other* path left, so that path is
/// the one that did not run.
fn trigger_holds(proof: &ImpliedNarrowing, holder: &Atom, scope: &ScopeState) -> bool {
    let held = scope.get(holder);
    match &proof.trigger {
        ProofTrigger::NonNull => !scope_value_is_nullable(holder, scope),
        ProofTrigger::Within(trigger) => {
            !held.is_empty()
                && held.iter().all(|current| {
                    trigger
                        .iter()
                        .any(|want| current.type_string.is_subtype_of(&want.type_string))
                })
        }
        // Conservatively: two classes only count as contradicting each
        // other when the loader has been consulted, which
        // `types_are_disjoint` declines to guess at.  An `A` that is not
        // *spelled* `B` may still be one.
        ProofTrigger::Outside(trigger) => types_are_disjoint(held, trigger),
    }
}

/// Whether a recorded proof still refines what the scope knows.
///
/// The proof describes the value the key held on the branch that ran, so
/// it can only ever add to what is known — never replace it.  A guard
/// closer to the read has already narrowed further (the `&&` chain that
/// re-proves `$node->dim instanceof FuncCall` right where it is used),
/// and overwriting that with the coarser branch type would lose the more
/// specific answer.  An entry with no type is the one exception: unknown
/// is the top of the lattice, so anything recorded is narrower.
///
/// Which is also why a recorded `mixed` refines nothing.  It sits at the
/// same top of the lattice a missing entry does, so a branch that left the
/// key `mixed` beside a class the scope also holds says nothing the scope
/// does not already say — and applying it would drop that class, which is
/// the half every member lookup needs.
fn recorded_narrows_current(
    recorded: &[ResolvedType],
    current: &[ResolvedType],
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    if recorded.iter().any(|r| r.type_string.is_mixed()) {
        return false;
    }
    if current.is_empty() {
        return true;
    }
    let within = |narrow: &ResolvedType, wide: &ResolvedType| {
        if narrow.type_string == wide.type_string
            || narrow.type_string.is_subtype_of(&wide.type_string)
        {
            return true;
        }
        match (
            narrow.type_string.unwrap_nullable().class_name(),
            wide.type_string.unwrap_nullable().class_name(),
        ) {
            (Some(child), Some(parent)) => {
                crate::class_lookup::is_subclass_of(child, parent, ctx.file.class_loader)
            }
            _ => false,
        }
    };
    let identical = recorded
        .iter()
        .all(|r| current.iter().any(|c| c.type_string == r.type_string))
        && current
            .iter()
            .all(|c| recorded.iter().any(|r| r.type_string == c.type_string));
    !identical
        && recorded
            .iter()
            .all(|r| current.iter().any(|c| within(r, c)))
}

/// Whether the scope's entry for `key` still admits `null`.
///
/// An entry with no types admits everything, so it counts as nullable:
/// an unknown value is not a proof.
pub(super) fn scope_value_is_nullable(key: &str, scope: &ScopeState) -> bool {
    let types = scope.get(key);
    types.is_empty() || types.iter().any(|rt| rt.type_string.has_null_member())
}

/// Collect the expressions `condition` proves are not `null` under the
/// given polarity.
///
/// Callers filter the result for the shapes they can act on, so a bare
/// truthy test contributes its whole subject rather than nothing.
pub(super) fn collect_proven_non_null_exprs<'b>(
    condition: &'b Expression<'b>,
    truthy: bool,
    out: &mut Vec<&'b Expression<'b>>,
) {
    match condition {
        Expression::Parenthesized(inner) => {
            collect_proven_non_null_exprs(inner.expression, truthy, out);
        }
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            collect_proven_non_null_exprs(prefix.operand, !truthy, out);
        }
        Expression::Binary(bin) => {
            // `A && B` proves both when true; `A || B` proves neither
            // operand held when false.  Either way each operand carries
            // the parent's polarity.
            let decomposes = match bin.operator {
                BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => truthy,
                BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => !truthy,
                _ => false,
            };
            if decomposes {
                collect_proven_non_null_exprs(bin.lhs, truthy, out);
                collect_proven_non_null_exprs(bin.rhs, truthy, out);
                return;
            }

            // Only an object is an instance of anything.
            if matches!(bin.operator, BinaryOperator::Instanceof(_)) {
                if truthy {
                    out.push(bin.lhs);
                }
                return;
            }

            // `null > $x` is false for every `$x` (as `''`, `null` is no
            // greater than any string either), so the greater side of a
            // strict ordering that held is not null.  `<=` failing is the
            // same proof.  The non-strict directions prove nothing:
            // `null >= 0` and `null < 1` are both true.
            let greater = match bin.operator {
                BinaryOperator::GreaterThan(_) if truthy => Some(bin.lhs),
                BinaryOperator::LessThan(_) if truthy => Some(bin.rhs),
                BinaryOperator::LessThanOrEqual(_) if !truthy => Some(bin.lhs),
                BinaryOperator::GreaterThanOrEqual(_) if !truthy => Some(bin.rhs),
                _ => None,
            };
            if let Some(greater) = greater {
                out.push(greater);
                return;
            }

            let inequality = matches!(
                bin.operator,
                BinaryOperator::NotIdentical(_) | BinaryOperator::NotEqual(_)
            );
            let equality = matches!(
                bin.operator,
                BinaryOperator::Identical(_) | BinaryOperator::Equal(_)
            );
            if !inequality && !equality {
                return;
            }

            // `$x !== null` proves non-null when true, `$x === null` when
            // false.
            let proves_non_null = if inequality { truthy } else { !truthy };
            if is_null_expr(bin.rhs) {
                if proves_non_null {
                    out.push(bin.lhs);
                }
                return;
            }
            if is_null_expr(bin.lhs) {
                if proves_non_null {
                    out.push(bin.rhs);
                }
                return;
            }

            // A match against a value that is not null proves the other
            // side is not null either.  Only identity qualifies: `null ==
            // false` and `null == 0` are both true, so a loose comparison
            // against a falsy value proves nothing.
            if matches!(bin.operator, BinaryOperator::Identical(_)) && truthy {
                if exact_value_of_expr(bin.rhs).is_some_and(|(v, _)| v != ExactValue::Null) {
                    out.push(bin.lhs);
                }
                if exact_value_of_expr(bin.lhs).is_some_and(|(v, _)| v != ExactValue::Null) {
                    out.push(bin.rhs);
                }
            }
        }
        // A bare truthy test: anything truthy is non-null.
        _ if truthy => out.push(condition),
        _ => {}
    }
}

/// Strip `null` from `var_name` when the constant it was proven identical
/// to cannot be null.
///
/// Identity is only ever true between two values of the same type, so a
/// constant that holds no null leaves none in the subject. A constant
/// that does — `const NONE = null;`, or one whose type we cannot read —
/// proves nothing and is left alone.
pub(super) fn strip_null_by_constant_identity(
    var_name: &str,
    constant: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if scope.get(var_name).is_empty() {
        seed_synthetic_key_if_needed(var_name, scope, ctx);
        if scope.get(var_name).is_empty() {
            return;
        }
    }
    let constant_types = super::assignment::resolve_rhs_with_scope(constant, scope, ctx);
    if constant_types.is_empty() {
        return;
    }
    if constant_types
        .iter()
        .any(|rt| rt.type_string.accepts_null())
    {
        return;
    }
    strip_null_from_scope(var_name, scope, ctx);
}
