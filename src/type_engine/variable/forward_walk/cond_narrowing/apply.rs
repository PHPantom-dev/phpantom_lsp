//! The orchestrators that turn a condition expression into scope
//! narrowing, for the truthy branch and for its inverse.
//!
//! The extractors each sibling module owns answer what one check
//! proves; these run every extractor over one operand of a condition and
//! write the result into the scope.  [`Condition`] combines what the
//! operands of a logical chain prove.

use super::*;

use mago_syntax::cst::unary::UnaryPrefixOperator;

/// Where one subject's accumulated classes came from while walking a
/// condition's `&&` operands, which decides whether they are
/// alternatives or members of an intersection.
#[derive(Default)]
pub(super) struct Conjuncts {
    /// How many operands contributed a positive `instanceof` naming a
    /// single class.
    pub(super) operands: usize,
    /// At least one contributing operand was `is_a($x, C::class, true)` —
    /// a string alternative on the subject must survive the narrowing.
    pub(super) allow_string: bool,
    /// At least one contributing operand pinned the class exactly
    /// (`get_class($x) === C::class`), so a subclass of `C` does not pass.
    pub(super) exact: bool,
}

/// What a condition's `instanceof`-style checks concluded about one
/// subject, beyond the classes themselves.
#[derive(Default, Clone, Copy)]
pub(super) struct CheckShape {
    /// The classes describe one value that is all of them at once.
    pub(super) intersected: bool,
    /// A string alternative on the subject must survive the narrowing.
    pub(super) allow_string: bool,
    /// The classes are exact identities rather than subtype bounds.
    pub(super) exact: bool,
    /// The subject's current type is what an earlier conjunct of the same
    /// `&&` chain proved, so a class unrelated to it is one more thing the
    /// value is, not a replacement for it.
    pub(super) conjoined: bool,
}

impl Conjuncts {
    /// Whether the accumulated classes describe one value that is all of
    /// them at once.
    ///
    /// `$x instanceof A && $x instanceof B` proves both, so the value is
    /// `A&B`.  One operand on its own proves a single class, so it does
    /// not conclude an intersection.
    pub(super) fn is_intersection(&self) -> bool {
        self.operands > 1
    }
}

/// Narrow `scope` to where `condition` held.
///
/// The condition is split at its `&&` / `||` / `!` operators and each
/// operand narrows the scope the operands before it left (see
/// [`narrow_condition`]); this does not evaluate it, so a write inside it
/// is not applied.
pub(crate) fn apply_condition_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if let Split::Leaf(leaf) = split_condition(condition) {
        narrow_leaf_truthy(leaf, scope, ctx, &[]);
        return;
    }
    let narrowed = narrow_condition(condition, scope, ctx).truthy(ctx).clone();
    *scope = narrowed;
}

/// Narrow `scope` to where `condition` failed: the else branch of an `if`,
/// or the fall-through of a guard clause.  See [`apply_condition_narrowing`].
pub(crate) fn apply_condition_narrowing_inverse<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if let Split::Leaf(leaf) = split_condition(condition) {
        narrow_leaf_falsey(leaf, scope, ctx);
        return;
    }
    let narrowed = narrow_condition(condition, scope, ctx).falsey(ctx).clone();
    *scope = narrowed;
}

/// Narrow `scope` to where a condition with no `&&` / `||` at its root
/// held, and return the subjects it pinned to a definite class (see
/// [`Condition::or`]).
///
/// `conjoined` names the subjects an earlier conjunct of the same `&&`
/// chain pinned (see [`CheckShape::conjoined`]).
///
/// A `?->` chain the condition checks may have short-circuited to `null`
/// instead (see [`short_circuit_chains`]), so the world where it did is
/// narrowed too and joined in when the condition could hold there.
pub(crate) fn narrow_leaf_truthy<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    conjoined: &[String],
) -> Vec<String> {
    let overwritten = overwritten_subjects(condition, scope, ctx);
    if overwritten.is_empty() {
        return narrow_leaf_truthy_read(condition, scope, ctx, conjoined);
    }
    let entry = scope.clone();
    let mut pinned = narrow_leaf_truthy_read(condition, scope, ctx, conjoined);
    restore_overwritten(&overwritten, &entry, scope);
    pinned.retain(|key| !overwritten.contains(key));
    pinned
}

/// [`narrow_leaf_truthy`] for a condition that leaves every subject it read
/// holding the value it read.
fn narrow_leaf_truthy_read<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    conjoined: &[String],
) -> Vec<String> {
    if let Some(pinned) = narrow_coalesced_comparison(condition, scope, ctx, true, conjoined) {
        return pinned;
    }
    let chains = short_circuit_chains(condition);
    if chains.is_empty() {
        return narrow_leaf_truthy_members_read(condition, scope, ctx, conjoined);
    }
    let entry = scope.clone();
    let mut pinned = narrow_leaf_truthy_members_read(condition, scope, ctx, conjoined);
    for chain in &chains {
        let Some(mut world) = short_circuit_world(chain, &entry, ctx) else {
            continue;
        };
        narrow_leaf_truthy_members_read(condition, &mut world, ctx, conjoined);
        // A subject pinned where the chain read its member is pinned after
        // the join only if the short-circuited world pinned it the same.
        if !world.unreachable {
            pinned.retain(|key| *key == chain.key || same_types(scope.get(key), world.get(key)));
        }
        join_short_circuit_world(chain, world, &entry, scope, ctx);
    }
    pinned
}

/// [`narrow_leaf_truthy`] where every `?->` chain the condition checks read
/// its member.
fn narrow_leaf_truthy_members_read<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    conjoined: &[String],
) -> Vec<String> {
    // `$x ?? false` (or `?? null`) is truthy exactly when `$x` is set and
    // truthy, so it proves what a bare `$x` would.
    if let Expression::Binary(binary) = unwrap_parens(condition)
        && matches!(binary.operator, BinaryOperator::NullCoalesce(_))
        && matches!(
            unwrap_parens(binary.rhs),
            Expression::Literal(Literal::False(_) | Literal::Null(_))
        )
    {
        return narrow_leaf_truthy(binary.lhs, scope, ctx, conjoined);
    }

    let entry_locals = scope.locals.clone();

    // Seed property access keys from conditions into the scope so that
    // narrowing functions can find and narrow them.
    seed_property_keys_into_scope(condition, scope, ctx);

    // `check() === true` proves what `check()` does.
    apply_bool_comparison_narrowing(condition, true, scope, ctx);

    let mut var_names = condition_subject_keys(condition, scope);
    // Expand a bare boolean standing for a check (`$isHtml` from
    // `$isHtml = $raw instanceof HtmlString`) into the check itself, and
    // make sure its subject is narrowed below even when the condition
    // never names it.
    let operands = [condition];
    let alias_extractions = [assertion_alias_extractions(condition, scope)];
    for subject in alias_extractions.iter().flatten().map(|a| &a.subject) {
        if !var_names.contains(subject) {
            var_names.push(subject.clone());
        }
    }

    let mut pinned = commit_chain_instanceof(
        &operands,
        &alias_extractions,
        &var_names,
        conjoined,
        scope,
        ctx,
    );

    // A key whose receiver could not be resolved when the keys were seeded
    // above may resolve once the check has narrowed something it reads
    // through, so it gets a second chance here.  The extraction runs again
    // over those keys alone: the subjects the first run committed are
    // already narrowed and must not be narrowed twice.
    let late_keys: Vec<String> = collect_condition_property_keys(condition)
        .into_iter()
        .filter(|key| !scope.contains(key))
        .collect();
    if !late_keys.is_empty() {
        for key in &late_keys {
            seed_synthetic_key_if_needed(key, scope, ctx);
        }
        let seeded: Vec<String> = late_keys
            .into_iter()
            .filter(|key| scope.contains(key))
            .collect();
        if !seeded.is_empty() {
            pinned.extend(commit_chain_instanceof(
                &operands,
                &alias_extractions,
                &seeded,
                conjoined,
                scope,
                ctx,
            ));
        }
    }

    // Type guard narrowing: `is_object($x)`, `is_array($x)`, etc.
    apply_type_guard_narrowing_truthy(condition, scope, ctx);
    apply_gettype_comparand_narrowing(condition, scope, ctx, true);
    apply_ctype_digit_narrowing(condition, scope, true);

    // A check on `$x->prop` discriminates a union of objects when only
    // some of them declare a `prop` that could have passed it.
    apply_property_discriminant_narrowing(condition, scope, ctx, true);

    // `is_subclass_of($x, Class::class)` /
    // `get_parent_class($x) === Class::class`.
    apply_subclass_check_narrowing(condition, scope, ctx, true);

    // `is_a($x, Class::class, true)` / `class_exists($x)` narrowing:
    // narrow a string-typed `$x` to `class-string<Class>` / `class-string`.
    apply_class_string_guard_narrowing(condition, scope, ctx, true);

    // Null narrowing: `if ($x !== null)` — remove null from scope.
    apply_null_narrowing_truthy(condition, scope, ctx);

    // A proof about a `?->` chain's value is a proof about its receivers.
    apply_nullsafe_receiver_narrowing(condition, scope, ctx, true);

    // @phpstan-assert-if-true / -if-false narrowing.
    apply_phpstan_assert_condition_narrowing(condition, scope, ctx, false);

    // in_array($var, $haystack, true) narrowing.
    apply_in_array_narrowing(condition, scope, ctx, false);
    apply_loose_in_array_narrowing(condition, scope, ctx, false);
    apply_in_array_haystack_narrowing(condition, scope, ctx, false);

    // `array_is_list($a)` / `array_search($x, $a) !== false` narrowing of `$a`.
    apply_array_check_narrowing(condition, scope, ctx, false);

    // property_exists($var, 'name') / method_exists($var, 'name') narrowing.
    apply_member_exists_narrowing(condition, scope, ctx, false);

    // array_key_exists('k', $arr) narrowing on an optional shape key.
    apply_array_key_exists_narrowing(condition, scope, ctx, false);

    // `isset($arr[$k])` / `array_key_exists($k, $arr)` narrowing of `$k`
    // to the keys the array holds.
    apply_key_domain_narrowing(condition, scope, ctx);

    // `if (preg_match(…, $matches))` — the body runs on a successful match,
    // so `$matches` has the keys the pattern describes.
    apply_preg_match_narrowing(condition, scope, ctx, true);

    // A proof about `$x['k']` is a proof about the entry `$x` holds there.
    write_offset_narrowing_into_shapes(condition, scope, ctx);

    // An impure call's result is not a fact past the evaluation that
    // produced it.
    super::super::receiver_mutation::forget_impure_call_results(condition, scope, ctx);

    // `($foo = $val) === null` proved for `$val` whatever it proved for
    // `$foo`.
    apply_assigned_source_narrowing(condition, scope, &entry_locals, ctx);

    // Whatever the passes above proved about one value's null, they
    // proved about every value whose null it stands for.  Last, so it
    // sees the narrowed state rather than the state on the way in.
    apply_non_null_implication_narrowing(scope, &entry_locals, ctx);

    pinned
}

/// The `instanceof`-style half of [`narrow_leaf_falsey`].
fn apply_condition_narrowing_inverse_single<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Seed property access keys from conditions into the scope so that
    // narrowing functions can find and narrow them.
    seed_property_keys_into_scope(condition, scope, ctx);

    let scope_resolver = scope.snapshot_resolver();
    let names = ctx.written_names();
    // A never-assigned subject counts too: after
    // `if (!$foobar instanceof Foobar) { break; }`, `$foobar` must be
    // `Foobar`.
    let mut var_names = condition_subject_keys(condition, scope);
    // A bare boolean standing for a check inverts along with the rest of
    // the condition: `if (!$isHtml) { return; }` leaves `$raw` narrowed
    // to `HtmlString` after the guard.
    let alias_extractions = assertion_alias_extractions(condition, scope);
    for a in &alias_extractions {
        if !var_names.contains(&a.subject) {
            var_names.push(a.subject.clone());
        }
    }
    for var_name in &var_names {
        // The inverse of a disjunction the condition names, or of one a
        // boolean stands for: neither leg held, so every class it lists
        // is excluded.
        let alias_or = alias_extractions
            .iter()
            .find(|a| a.subject == *var_name && !a.alternatives.is_empty());
        if let Some(alias) = alias_or.filter(|a| !a.extraction.negated) {
            let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
            exclude_classes_in_scope(var_name, &alias_classes(alias), false, &var_ctx, scope);
            continue;
        }
        // The inverse of `!$isNode`: the chain did hold, so the subject
        // is one of the classes it lists.
        if let Some(alias) = alias_or {
            let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
            let union =
                condition_facts::resolve_class_names_to_union(&alias_classes(alias), &var_ctx);
            if !union.is_empty() {
                commit_instanceof_narrowing(
                    var_name,
                    union.into_iter().map(ResolvedType::from_arc).collect(),
                    CheckShape::default(),
                    scope,
                    ctx,
                    &scope_resolver,
                );
            }
            continue;
        }

        if let Some(classes) =
            condition_facts::try_extract_compound_or_instanceof(condition, var_name, &names)
            && !classes.is_empty()
        {
            let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
            exclude_classes_in_scope(var_name, &classes, false, &var_ctx, scope);
            continue;
        }

        // `if (!$x instanceof $stmtClass) { continue; }` — the
        // fall-through proves the dynamic check held.
        if let Some((rhs, negated)) =
            condition_facts::try_extract_dynamic_instanceof(condition, var_name)
        {
            let targets = dynamic_instanceof_targets(rhs, scope, ctx);
            if !targets.is_empty() {
                let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
                if negated {
                    let mut narrowed = Vec::new();
                    for target in &targets {
                        let mut single = Vec::new();
                        ResolvedType::apply_narrowing(&mut single, |classes| {
                            condition_facts::apply_instanceof_inclusion(
                                target, false, &var_ctx, classes,
                            )
                        });
                        ResolvedType::extend_unique(&mut narrowed, single);
                    }
                    // An operand that names no loadable class proves
                    // nothing; committing an empty result would instead
                    // mark the subject unresolvable.
                    if !narrowed.is_empty() {
                        commit_instanceof_narrowing(
                            var_name,
                            narrowed,
                            CheckShape::default(),
                            scope,
                            ctx,
                            &scope_resolver,
                        );
                    }
                }
                // The value may name a subclass of the class its type
                // spells, so the check failing rules nothing out.
                continue;
            }
        }

        if let Some(extraction) =
            condition_facts::try_extract_instanceof_with_negation(condition, var_name, &names)
                .or_else(|| {
                    alias_extractions
                        .iter()
                        .find(|a| a.subject == *var_name)
                        .map(|a| a.extraction.clone())
                })
        {
            let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
            if extraction.negated {
                // Inverse of negated instanceof → positive instanceof,
                // which proves exactly what the truthy branch of the
                // un-negated check proves.  Resolve the asserted classes
                // on their own and hand them to the shared commit so the
                // existing union is *filtered* down to them rather than
                // extended with them.
                let mut narrowed = Vec::new();
                condition_facts::include_instance_of(
                    &extraction.class_type,
                    extraction.exact,
                    &var_ctx,
                    &mut narrowed,
                );
                if narrowed_to_unloadable_class(&narrowed) {
                    include_unloadable_class_in_scope(
                        var_name,
                        &extraction.class_type,
                        &var_ctx,
                        scope,
                    );
                    continue;
                }
                commit_instanceof_narrowing(
                    var_name,
                    narrowed,
                    CheckShape {
                        allow_string: extraction.allow_string,
                        exact: extraction.exact,
                        ..CheckShape::default()
                    },
                    scope,
                    ctx,
                    &scope_resolver,
                );
            } else {
                // Inverse of positive instanceof → exclusion.
                // Exclusion does NOT strip null (`!instanceof` is
                // true for null values).
                exclude_classes_in_scope(
                    var_name,
                    std::slice::from_ref(&extraction.class_type),
                    extraction.exact,
                    &var_ctx,
                    scope,
                );
            }
        }
    }

    // Inverse member-existence narrowing: after a guard clause like
    // `if (!property_exists($x, 'name')) { return; }`, the member is
    // known to exist.
    apply_member_exists_narrowing(condition, scope, ctx, true);

    // Inverse `array_key_exists` narrowing: after
    // `if (!array_key_exists('k', $arr)) { return; }` the key is present.
    apply_array_key_exists_narrowing(condition, scope, ctx, true);
    apply_array_check_narrowing(condition, scope, ctx, true);

    // A union of objects the check on `$x->prop` could only have failed
    // for some of.  Callers hand this one operand at a time, so the
    // `&&` / `||` decomposition is already done.
    apply_property_discriminant_narrowing(condition, scope, ctx, false);
}

/// Whether a `match (true)` arm failing on `condition` proves the condition
/// was falsy, so its inverse narrowing can be applied below the arm.
///
/// The arm compares with `===`, so it fails on every value except `true`.
/// That is the same as "falsy" only when `true` is the condition's sole
/// truthy value: `$count => …` failing says nothing about `$count`, and
/// treating it as falsy would narrow an `int` to `0` or a `?Foo` to `null`.
/// `resolve` is only called when the expression's shape does not already
/// settle the question.
pub(crate) fn match_true_condition_is_boolean(
    condition: &Expression<'_>,
    resolve: impl FnOnce() -> Vec<ResolvedType>,
) -> bool {
    match unwrap_parens(condition) {
        Expression::Binary(bin) if bin.operator.is_instanceof() || bin.operator.is_logical() => {
            return true;
        }
        Expression::UnaryPrefix(prefix)
            if prefix.operator.is_not()
                || matches!(
                    prefix.operator,
                    UnaryPrefixOperator::BoolCast(..) | UnaryPrefixOperator::BooleanCast(..)
                ) =>
        {
            return true;
        }
        Expression::Construct(Construct::Isset(_) | Construct::Empty(_)) => return true,
        _ => {}
    }
    let types = resolve();
    !types.is_empty()
        && types.iter().all(|resolved| {
            resolved
                .type_string
                .union_members()
                .into_iter()
                .all(|t| t.is_bool() || t.is_true() || t.is_false() || t.is_null())
        })
}

/// Narrow `scope` to what the body of a `match (true)` arm with
/// `conditions` sees.
///
/// The body runs when any one of the arm's conditions is `true`, so it sees
/// what `a || b` proves rather than what `a && b` would: each condition
/// narrows its own copy of the scope, and the copies are joined.
pub(crate) fn apply_match_arm_narrowing<'b>(
    conditions: &[&'b Expression<'b>],
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if let [condition] = conditions {
        apply_condition_narrowing(condition, scope, ctx);
        return;
    }
    // Seeded before the legs split, as the `||` pass does, so that what a
    // leg concludes about a member path is checked against what the scope
    // already knew about it.
    for condition in conditions {
        seed_property_keys_into_scope(condition, scope, ctx);
    }
    apply_any_leg_narrowing(conditions, scope, ctx);
}

/// Narrow `scope` by one `match (true)` arm condition that was tested and
/// was not `true`.
///
/// That is what the conditions after it are evaluated under, and once every
/// condition of an arm has failed, what the arms below it run under: none
/// of the conditions held, so each inverse holds at once.
pub(crate) fn apply_failed_match_condition_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if match_true_condition_is_boolean(condition, || {
        super::super::resolve_rhs_with_scope(condition, scope, ctx)
    }) {
        apply_condition_narrowing_inverse(condition, scope, ctx);
    }
}

/// The variable overrides a condition establishes for one polarity, ready to
/// hand to [`VarResolutionCtx::with_match_arm_narrowing`].
///
/// This is how the expression resolvers (ternary arms, short-circuit
/// operands) get their narrowing: they run the *same* pipeline `if`/`else`
/// bodies use, over a scope seeded with just the subjects the condition
/// names, and keep whatever it changed. Every rule added to the pipeline
/// therefore reaches every expression position for free.
///
/// Returns an empty map when the condition narrows nothing, which callers
/// use to skip building a derived context at all.
pub(crate) fn condition_narrowing_overrides<'b>(
    condition: &'b Expression<'b>,
    truthy: bool,
    ctx: &VarResolutionCtx<'_>,
) -> HashMap<String, Vec<ResolvedType>> {
    condition_arm_narrowing(condition, truthy, ctx).0
}

/// [`condition_narrowing_overrides`] plus whether the arm can run at all.
///
/// The flag is `true` when the condition rules out every value one of its
/// subjects could hold, which makes the arm dead code: the else of
/// `$acc === null ? seed($x) : $acc->merge($x)` on the run where `$acc` is
/// still exactly `null`. An arm that cannot run contributes no type, so a
/// caller that unions the arms must leave it out rather than fold in the
/// unresolvable receiver it would have had.
pub(crate) fn condition_arm_narrowing<'b>(
    condition: &'b Expression<'b>,
    truthy: bool,
    ctx: &VarResolutionCtx<'_>,
) -> (HashMap<String, Vec<ResolvedType>>, bool) {
    let Some(resolver) = ctx.scope_var_resolver else {
        return (HashMap::new(), false);
    };

    let mut subjects: Vec<String> = Vec::new();
    collect_condition_subject_vars(condition, &mut subjects);
    for key in collect_condition_property_keys(condition) {
        if !subjects.contains(&key) {
            subjects.push(key);
        }
    }
    if subjects.is_empty() {
        return (HashMap::new(), false);
    }

    let mut scope = ScopeState::new();
    // A condition that tests a boolean standing for an earlier check
    // (`$isFoo ? … : …`) names only the boolean, so the check's own
    // subject has to be seeded before there is anything to narrow.
    if let Some(proofs) = ctx.scope_proofs.filter(|p| !p.is_empty()) {
        scope.adopt_proofs(&proofs);
        let holders: Vec<Atom> = subjects.iter().map(|s| atom(s)).collect();
        for holder in &holders {
            proofs.subjects_of(holder, &mut subjects);
        }
    }
    if let Some(proofs) = ctx.scope_proofs {
        scope.native_bounds = proofs.native_bounds.clone();
    }
    for subject in &subjects {
        // An enclosing arm's narrowing is what the subject holds here.
        let types = match ctx.match_arm_narrowing.get(subject) {
            Some(narrowed) => narrowed.clone(),
            None => resolver(subject),
        };
        if !types.is_empty() {
            scope.set(subject, types);
        }
    }
    if scope.locals.is_empty() {
        return (HashMap::new(), false);
    }

    let seeded = scope.locals.clone();
    let flow = WalkFlow::default();
    let walk_ctx = ForwardWalkCtx::from_var_ctx(ctx, &flow);
    if truthy {
        apply_condition_narrowing(condition, &mut scope, &walk_ctx);
    } else {
        apply_condition_narrowing_inverse(condition, &mut scope, &walk_ctx);
    }
    // The holders were seeded above rather than narrowed by the condition,
    // so the pass that re-applies their proofs has to count every one of
    // them as new.
    apply_non_null_implication_narrowing(&mut scope, &Locals::default(), &walk_ctx);

    let impossible = scope.unreachable;
    let overrides = scope
        .locals
        .into_iter()
        .filter(|(name, types)| {
            !types.is_empty()
                && seeded
                    .get(name)
                    .is_none_or(|before| !same_types(before, types))
        })
        .map(|(name, types)| (name.to_string(), types))
        .collect();
    (overrides, impossible)
}

/// Narrow `scope` to where a condition with no `&&` / `||` at its root
/// failed.
///
/// [`Condition`] composes the operators, so every rule here sees the
/// operand it can actually match instead of the compound expression
/// wrapping it.
///
/// A `?->` chain is handled as in [`narrow_leaf_truthy`].
pub(crate) fn narrow_leaf_falsey<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let overwritten = overwritten_subjects(condition, scope, ctx);
    if overwritten.is_empty() {
        narrow_leaf_falsey_read(condition, scope, ctx);
        return;
    }
    let entry = scope.clone();
    narrow_leaf_falsey_read(condition, scope, ctx);
    restore_overwritten(&overwritten, &entry, scope);
}

/// [`narrow_leaf_falsey`] for a condition that leaves every subject it read
/// holding the value it read.
fn narrow_leaf_falsey_read<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if narrow_coalesced_comparison(condition, scope, ctx, false, &[]).is_some() {
        return;
    }
    let chains = short_circuit_chains(condition);
    if chains.is_empty() {
        narrow_leaf_falsey_members_read(condition, scope, ctx);
        return;
    }
    let entry = scope.clone();
    narrow_leaf_falsey_members_read(condition, scope, ctx);
    for chain in &chains {
        let Some(mut world) = short_circuit_world(chain, &entry, ctx) else {
            continue;
        };
        narrow_leaf_falsey_members_read(condition, &mut world, ctx);
        join_short_circuit_world(chain, world, &entry, scope, ctx);
    }
}

/// [`narrow_leaf_falsey`] where every `?->` chain the condition checks read
/// its member.
fn narrow_leaf_falsey_members_read<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let entry_locals = scope.locals.clone();

    apply_condition_narrowing_inverse_single(condition, scope, ctx);

    // `check() === true` failing proves what `!check()` does.
    apply_bool_comparison_narrowing(condition, false, scope, ctx);

    // Inverse type guard narrowing: `if (is_object($x))` in else → exclude object.
    apply_type_guard_narrowing_inverse(condition, scope, ctx);
    apply_gettype_comparand_narrowing(condition, scope, ctx, false);
    apply_ctype_digit_narrowing(condition, scope, false);

    // `if (!is_subclass_of($x, Class::class)) { return; }` → after it,
    // `$x` is a `Class` or the name of one.
    apply_subclass_check_narrowing(condition, scope, ctx, false);

    // Inverse class-string guard narrowing: `if (!is_a($x, Class::class, true))`
    // guard clause → after it, `$x` is a class-string of `Class`.
    apply_class_string_guard_narrowing(condition, scope, ctx, false);

    // Inverse null narrowing: `if ($x === null)` after guard → remove null.
    apply_null_narrowing_inverse(condition, scope, ctx);

    // A proof about a `?->` chain's value is a proof about its receivers.
    apply_nullsafe_receiver_narrowing(condition, scope, ctx, false);

    // Inverse @phpstan-assert-if-true / -if-false narrowing.
    apply_phpstan_assert_condition_narrowing(condition, scope, ctx, true);

    // Inverse in_array narrowing: exclude the element type in the else branch.
    apply_in_array_narrowing(condition, scope, ctx, true);
    apply_loose_in_array_narrowing(condition, scope, ctx, true);
    apply_in_array_haystack_narrowing(condition, scope, ctx, true);

    // Inverse `preg_match` narrowing: the else branch (and the fall-through of
    // an `if (!preg_match(…, $matches)) { return; }` guard) knows the opposite
    // outcome of the one the condition tests for.
    apply_preg_match_narrowing(condition, scope, ctx, false);

    write_offset_narrowing_into_shapes(condition, scope, ctx);

    super::super::receiver_mutation::forget_impure_call_results(condition, scope, ctx);

    apply_assigned_source_narrowing(condition, scope, &entry_locals, ctx);

    // Whatever the passes above proved about one value's null, they
    // proved about every value whose null it stands for.  Last, so it
    // sees the narrowed state rather than the state on the way in.
    apply_non_null_implication_narrowing(scope, &entry_locals, ctx);
}

/// Build a [`VarResolutionCtx`] from a variable name and forward-walk context.
///
/// Shared helper used by the narrowing functions in this module to avoid
/// repeating the struct construction at every call site.  It carries no
/// scope proofs: the callers use it to resolve the class names a check
/// mentions, which is a question about declarations rather than about
/// what the values flowing through the scope have been proven to be.
pub(crate) fn build_var_ctx<'a>(
    var_name: &'a str,
    ctx: &'a ForwardWalkCtx<'_>,
    scope_resolver: &'a dyn Fn(&str) -> Vec<ResolvedType>,
) -> VarResolutionCtx<'a> {
    VarResolutionCtx {
        loaders: ctx.loaders,
        resolved_class_cache: ctx.resolved_class_cache,
        enclosing_return_type: ctx.enclosing_return_type.clone(),
        top_level_scope: ctx.top_level_scope.clone(),
        scope_var_resolver: Some(scope_resolver),
        ..VarResolutionCtx::new(var_name, ctx.file, ctx.current_class, ctx.cursor_offset)
    }
}
