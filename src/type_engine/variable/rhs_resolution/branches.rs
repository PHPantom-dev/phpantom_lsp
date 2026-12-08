//! Expressions whose value comes from one of several branches: the
//! ternary and the chains of them nested in each other's `else`, `??`
//! chains, and `match`.
//!
//! Each branch is resolved with the narrowing its condition establishes, as
//! an `if` body is, and the branches that can be reached are unioned.

use std::collections::HashMap;

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::atom::{atom, bytes_to_str};
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::type_resolution;
use crate::type_engine::variable::forward_walk::{self, condition_narrowing_overrides};
use crate::types::{ClassInfo, ResolvedType};

use super::{peel_type_transparent, resolve_rhs_expression};

/// Collapse only semantically redundant alternatives after joining control-flow
/// expression branches. Exact literal-only unions remain untouched.
fn simplify_branch_results(mut results: Vec<ResolvedType>) -> Vec<ResolvedType> {
    ResolvedType::join_generic_array_entries(&mut results);
    let mut results = ResolvedType::collapse_redundant_runtime_literals(results);
    // `mixed_absorbs_siblings: false` — a ternary/match arm that only
    // resolves to `mixed` (an unresolved call) must not erase a sibling
    // arm's real, narrower answer; see `drop_subsumed_entries`.
    ResolvedType::drop_subsumed_entries(&mut results, false);
    results
}

/// PHP's runtime truthiness for a ternary condition, when it is a literal
/// whose truthiness is knowable at parse time.
///
/// Returns `None` for anything that isn't a bare scalar literal (a variable,
/// a call, a comparison, ...), so the caller falls back to unioning both arms.
pub(crate) fn static_condition_truthiness(expr: &Expression) -> Option<bool> {
    match expr {
        Expression::Parenthesized(inner) => static_condition_truthiness(inner.expression),
        Expression::Literal(Literal::True(_)) => Some(true),
        Expression::Literal(Literal::False(_)) => Some(false),
        Expression::Literal(Literal::Null(_)) => Some(false),
        Expression::Literal(Literal::Integer(integer)) => integer.value.map(|value| value != 0),
        Expression::Literal(Literal::Float(float)) => Some(float.value.into_inner() != 0.0),
        Expression::Literal(Literal::String(string)) => string.value.and_then(|bytes| {
            std::str::from_utf8(bytes)
                .ok()
                .map(|value| !value.is_empty() && value != "0")
        }),
        _ => None,
    }
}

/// Resolve a `??` chain, unioning every operand that can still be
/// reached at runtime.
///
/// `??` is right-associative, so `$a ?? $b ?? $c` nests as
/// `$a ?? ($b ?? $c)`; the chain is walked down its right spine rather
/// than recursed into.  Each operand contributes its type with `null`
/// stripped (the next operand covers the null case), an operand that
/// resolves to nothing contributes `mixed` (at runtime it holds *some*
/// value), and an operand that cannot be null at all makes the rest of
/// the chain dead code.
pub(super) fn resolve_null_coalesce_chain<'b>(
    binary: &'b Binary<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let mut combined: Vec<ResolvedType> = Vec::new();
    let mut current = binary;
    let base_ctx = ctx;
    let mut operand_ctx: Option<VarResolutionCtx<'_>> = None;
    let mut carried: Option<HashMap<String, Vec<ResolvedType>>> = None;
    loop {
        let ctx = operand_ctx.as_ref().unwrap_or(base_ctx);
        let presence = operand_presence(current.lhs, ctx);
        let lhs_results = if presence == Presence::Unset {
            Vec::new()
        } else {
            resolve_rhs_expression(current.lhs, ctx)
        };
        // An operand that is certainly there and cannot hold `null` is what
        // the expression yields, and the rest of the chain never runs.
        let non_nullable = presence == Presence::Set
            && !lhs_results.is_empty()
            && lhs_results.iter().all(|rt| !may_hold_null(&rt.type_string));
        if presence == Presence::Unset
            || (lhs_results.is_empty() && operand_is_null_only(current.lhs, ctx))
        {
            // An operand that cannot exist here (a variable no path
            // assigned, a key the array's shape does not have, a read
            // through either) is `null` to `??`, not "could be anything".
            // It contributes nothing to the union, the same as a
            // resolved-but-stripped `null` a few lines down.
        } else if lhs_results.is_empty() {
            // A genuinely unresolvable operand. At runtime it could hold
            // any value, so represent it as `mixed` and keep unioning
            // the rest of the chain.
            ResolvedType::extend_unique(
                &mut combined,
                vec![ResolvedType::from_type_string(PhpType::mixed())],
            );
        } else if non_nullable {
            // The remaining operands are unreachable.
            ResolvedType::extend_unique(&mut combined, lhs_results);
            return simplify_branch_results(combined);
        } else {
            ResolvedType::extend_unique(&mut combined, strip_null_alternatives(lhs_results));
        }
        // An operand after a plain variable runs where that variable was
        // `null`, which the forward walker records at the operand's start
        // (inside `if ($a || $b)`, the `$b` of `$a ?? $b` is truthy).
        if matches!(
            peel_type_transparent(current.lhs),
            Expression::Variable(Variable::Direct(_))
        ) {
            let (own, impossible) =
                crate::type_engine::variable::forward_walk::condition_arm_narrowing(
                    current.lhs,
                    false,
                    ctx,
                );
            let mut next = base_ctx.with_cursor_offset(current.rhs.span().start.offset);
            if !impossible && !own.is_empty() {
                carried
                    .get_or_insert_with(|| base_ctx.match_arm_narrowing.clone())
                    .extend(own);
            }
            if let Some(overrides) = &carried {
                next = next.with_match_arm_narrowing(overrides.clone());
            }
            operand_ctx = Some(next);
        }
        let ctx = operand_ctx.as_ref().unwrap_or(base_ctx);
        match peel_type_transparent(current.rhs) {
            Expression::Binary(next) if next.operator.is_null_coalesce() => current = next,
            last => {
                if !branch_yields_no_value(last) {
                    ResolvedType::extend_unique(&mut combined, resolve_rhs_expression(last, ctx));
                }
                return simplify_branch_results(combined);
            }
        }
    }
}

/// Whether a `??` operand is there to be read, as opposed to being `null`
/// because it does not exist.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    /// Certainly exists: its value is what `??` sees.
    Set,
    /// May or may not exist.
    MaybeUnset,
    /// Certainly does not exist, so `??` reads it as `null`.
    Unset,
}

impl Presence {
    /// The presence of a read that needs `self` to exist and then finds
    /// `inner`.
    fn then(self, inner: Presence) -> Presence {
        match (self, inner) {
            (Presence::Unset, _) | (_, Presence::Unset) => Presence::Unset,
            (Presence::Set, Presence::Set) => Presence::Set,
            _ => Presence::MaybeUnset,
        }
    }

    /// The presence of a read that finds `self` on some alternatives and
    /// `other` on the rest.
    fn join(self, other: Presence) -> Presence {
        if self == other {
            self
        } else {
            Presence::MaybeUnset
        }
    }
}

/// Whether a `??` operand exists where it is read.
///
/// `??` tests existence as well as `null`ness, so its left side contributes
/// nothing when it is certainly missing and leaves the right side
/// unreachable only when it is certainly there.  A variable exists when
/// every path here assigned it, an offset when the array's shape requires
/// the key, and a property when every class the object can be declares it
/// (a magic or `@property` one goes through `__isset`).  A value that is
/// computed rather than looked up always exists.
fn operand_presence(expr: &Expression<'_>, ctx: &VarResolutionCtx<'_>) -> Presence {
    match peel_type_transparent(expr) {
        Expression::Variable(Variable::Direct(dv)) => {
            let name = bytes_to_str(dv.name);
            if name == "$this" {
                return Presence::Set;
            }
            if crate::diagnostics::helpers::SUPERGLOBALS.contains(&name) {
                return Presence::MaybeUnset;
            }
            let (Some(contains), Some(proofs)) = (ctx.scope_contains_resolver, ctx.scope_proofs)
            else {
                return Presence::MaybeUnset;
            };
            if !contains(name) {
                // A name the scope does not hold may still be typed from
                // elsewhere (an arrow function's parameter); only one that
                // resolves to nothing at all is undefined.
                if resolve_rhs_expression(expr, ctx).is_empty() {
                    Presence::Unset
                } else {
                    Presence::MaybeUnset
                }
            } else if proofs.maybe_undefined.contains_key(&atom(name)) {
                Presence::MaybeUnset
            } else {
                Presence::Set
            }
        }
        Expression::Variable(_) => Presence::MaybeUnset,
        Expression::ArrayAccess(access) => {
            let base = operand_presence(access.array, ctx);
            if base == Presence::Unset {
                return Presence::Unset;
            }
            let Some(key) = literal_offset_key(access.index) else {
                return Presence::MaybeUnset;
            };
            let held = resolve_rhs_expression(access.array, ctx);
            let found = held
                .iter()
                .flat_map(|rt| rt.type_string.union_members())
                .map(|member| offset_presence(member, &key))
                .reduce(Presence::join)
                .unwrap_or(Presence::MaybeUnset);
            base.then(found)
        }
        Expression::Access(Access::Property(access)) => {
            let base = operand_presence(access.object, ctx);
            if base != Presence::Set {
                return base.then(Presence::MaybeUnset);
            }
            let ClassLikeMemberSelector::Identifier(ident) = &access.property else {
                return Presence::MaybeUnset;
            };
            let name = bytes_to_str(ident.value);
            let held = resolve_rhs_expression(access.object, ctx);
            let declared = !held.is_empty()
                && held.iter().all(|rt| {
                    !may_hold_null(&rt.type_string)
                        && rt
                            .class_info
                            .as_deref()
                            .is_some_and(|cls| declares_property(cls, name, ctx))
                });
            if declared {
                Presence::Set
            } else {
                Presence::MaybeUnset
            }
        }
        Expression::Access(Access::NullSafeProperty(access)) => {
            operand_presence(access.object, ctx).then(Presence::MaybeUnset)
        }
        // A static property that is not declared is an error, not a miss.
        Expression::Access(Access::StaticProperty(access)) => match access.class {
            Expression::Variable(_) => operand_presence(access.class, ctx),
            _ => Presence::Set,
        },
        _ => Presence::Set,
    }
}

/// The key a literal offset (`['name']`, `[0]`) names, spelled the way a
/// shape entry's key is.
fn literal_offset_key(index: &Expression<'_>) -> Option<String> {
    match peel_type_transparent(index) {
        Expression::Literal(Literal::String(string)) => {
            string.value.map(|bytes| bytes_to_str(bytes).to_string())
        }
        Expression::Literal(Literal::Integer(integer)) => integer.value.map(|v| v.to_string()),
        _ => None,
    }
}

/// Whether reading `key` from a value of type `member` finds an entry.
fn offset_presence(member: &PhpType, key: &str) -> Presence {
    if member.is_null() {
        return Presence::Unset;
    }
    let Some(parts) = member.shape_parts() else {
        return Presence::MaybeUnset;
    };
    match member.shape_entry(key) {
        Some(entry) if !entry.optional => Presence::Set,
        None if parts.tail.is_none() => Presence::Unset,
        _ => Presence::MaybeUnset,
    }
}

/// Whether `class` declares a property `name` in code that is always
/// initialized: reading it never goes through `__get`/`__isset`, and it
/// starts out holding a value rather than uninitialized.  One with no
/// native type starts as its default (or `null`), one with a default as
/// that, and a promoted one as the constructor's argument.  A typed
/// property the constructor body assigns may still be read before it does.
fn declares_property(class: &ClassInfo, name: &str, ctx: &VarResolutionCtx<'_>) -> bool {
    use crate::types::PropertySource;
    // A synthetic owner (`object{…}`) lists what it may hold, not what it
    // declares.
    if class.name.starts_with("__") {
        return false;
    }
    let declared = |cls: &ClassInfo| {
        cls.properties.iter().find(|p| p.name == name).map(|p| {
            !p.is_virtual
                && !p.is_static
                && (p.native_type_hint.is_none()
                    || matches!(
                        p.source,
                        Some(
                            PropertySource::PromotedParameter
                                | PropertySource::DeclaredDefault { .. }
                        )
                    ))
        })
    };
    if let Some(found) = declared(class) {
        return found;
    }
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        class,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    declared(&merged).unwrap_or(false)
}

/// Whether a value of type `ty` may be `null`, counting the types that
/// say nothing about it (`mixed`, an unbounded template, `void`'s result).
fn may_hold_null(ty: &PhpType) -> bool {
    if let Some((_, bound)) = ty.as_template_param() {
        return may_hold_null(bound);
    }
    match ty.kind() {
        TypeKind::Nullable(_) | TypeKind::Conditional(_) | TypeKind::Raw(_) => true,
        TypeKind::Union(members) => members.iter().any(may_hold_null),
        TypeKind::Benevolent(inner) => may_hold_null(inner),
        TypeKind::Named(name) => {
            name.eq_ignore_ascii_case("null")
                || name.eq_ignore_ascii_case("mixed")
                || name.eq_ignore_ascii_case("void")
        }
        _ => false,
    }
}

/// Whether an empty-resolving `??` operand is a bare variable that was
/// never assigned on any path reaching this point, rather than one that
/// was assigned but whose type the resolver failed to work out.
///
/// `resolve_rhs_expression` returns an empty `Vec` for both: the forward
/// walker's `ScopeState` answers an unassigned name and an
/// assigned-but-unresolved one the same way through `scope_var_resolver`
/// (see `ScopeState::snapshot_resolver`).  `scope_contains_resolver` is
/// the one signal that tells them apart, so this only fires when it is
/// available; a caller without a forward-walker scope (e.g. the
/// backward-scan cold path) keeps the existing `mixed`-widening
/// behaviour.
fn operand_is_null_only(expr: &Expression<'_>, ctx: &VarResolutionCtx<'_>) -> bool {
    let Expression::Variable(Variable::Direct(dv)) = peel_type_transparent(expr) else {
        return false;
    };
    let Some(contains) = ctx.scope_contains_resolver else {
        return false;
    };
    !contains(bytes_to_str(dv.name))
}

/// Turn a branch that resolved to nothing into `mixed`.
///
/// A union built from branches must never come out narrower than the
/// truth. A branch the resolver could not type still holds *some* value
/// at runtime, so letting it vanish leaves the surviving branches
/// claiming to be the complete set of what the expression can hold, and
/// every consumer reads that as a confident answer: hover names one
/// value, completion offers its members, and a diagnostic that treats the
/// type as exhaustive contradicts the code.
///
/// Branches that produce no value at all (`throw`, `exit`, `die`) are the
/// exception. They never reach the union, so they widen nothing.
fn widen_unresolved_branch(expr: &Expression<'_>, results: Vec<ResolvedType>) -> Vec<ResolvedType> {
    if branch_yields_no_value(expr) {
        // A `throw` resolves to `never` on its own, which adds nothing here.
        return Vec::new();
    }
    if !results.is_empty() {
        return results;
    }
    vec![ResolvedType::from_type_string(PhpType::mixed())]
}

/// Whether a branch expression aborts instead of producing a value.
fn branch_yields_no_value(expr: &Expression<'_>) -> bool {
    matches!(
        peel_type_transparent(expr),
        Expression::Throw(_) | Expression::Construct(Construct::Exit(_) | Construct::Die(_))
    )
}

/// Drop `null` from each resolved alternative of a `??` operand.
///
/// Example: `?Foo ?? Bar` → `Foo|Bar`.  A bare `null` alternative is
/// dropped entirely; anything else (including `mixed`) passes through.
fn strip_null_alternatives(results: Vec<ResolvedType>) -> Vec<ResolvedType> {
    results
        .into_iter()
        .filter_map(|mut resolved| match resolved.type_string.non_null_type() {
            Some(non_null) => {
                resolved.type_string = non_null;
                Some(resolved)
            }
            None if resolved.type_string == PhpType::null() => None,
            None => Some(resolved),
        })
        .collect()
}

/// Keep only what can be truthy in each resolved alternative.
///
/// A short ternary (`$x ?: $default`) yields the condition's own value,
/// but only on the branch where that value was truthy, so `string|false`
/// contributes `string` and nothing more.  An alternative with no truthy
/// part at all (`false`, `null`) is dropped: reaching it is impossible.
fn truthy_alternatives(results: Vec<ResolvedType>) -> Vec<ResolvedType> {
    results
        .into_iter()
        .filter_map(|mut resolved| {
            resolved.type_string = resolved.type_string.truthy_type()?;
            Some(resolved)
        })
        .collect()
}

/// Resolve a ternary, or a chain of ternaries nested in each other's
/// `else` branch (`$a ? 1 : ($b ? 2 : ($c ? 3 : 4))`), to the union of
/// the branches that are reachable.
///
/// Each branch is resolved with the cursor positioned inside it so that
/// instanceof / guard narrowing from the condition applies to variable
/// and property subjects within the branch.  Without this,
/// `$x instanceof Foo ? $x->m() : null` would resolve `$x->m()` against
/// the un-narrowed type, the then branch would fail, and the whole
/// ternary would collapse to the else branch instead of unioning both.
///
/// A condition whose PHP truthiness is statically known (`true`,
/// `false`, `0`, `''`, …) makes one branch unreachable, and the dead
/// branch must not widen the result into a union.  PHPStan prunes the
/// same way.
///
/// A condition that rules out every value one of its subjects holds prunes
/// the same way even though its truthiness is not a constant:
/// `$acc === null ? seed() : $acc->merge()` cannot take its else arm while
/// `$acc` is still exactly `null`, so folding that arm's unresolvable
/// receiver into the union would erase the seed the then arm produces.
pub(super) fn resolve_conditional_chain<'b>(
    conditional: &'b Conditional<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let mut skipped_impossible = false;
    let results = resolve_conditional_arms(conditional, ctx, true, &mut skipped_impossible);
    // Pruning must never be the reason the whole ternary has no type: when
    // every arm that was left looked impossible, the narrowing that said so
    // was the less trustworthy of the two answers.
    if results.is_empty() && skipped_impossible {
        return resolve_conditional_arms(conditional, ctx, false, &mut false);
    }
    results
}

fn resolve_conditional_arms<'b>(
    conditional: &'b Conditional<'b>,
    ctx: &VarResolutionCtx<'_>,
    prune_impossible: bool,
    skipped_impossible: &mut bool,
) -> Vec<ResolvedType> {
    let mut combined: Vec<ResolvedType> = Vec::new();
    let mut current = conditional;
    // Narrowing carried down the else spine: reaching link N means every
    // earlier condition was false, so their inverse specifications all hold.
    let mut carried = ctx.match_arm_narrowing.clone();
    loop {
        // A short ternary (`$a ?: $b`) reuses the condition as its then
        // branch.
        let is_short = current.then.is_none();
        let then_expr = current.then.unwrap_or(current.condition);
        let truthiness = static_condition_truthiness(current.condition);
        if truthiness != Some(false) {
            let then_ctx = ctx.with_cursor_offset(then_expr.span().start.offset);
            // The then arm only runs when the condition held, so it sees the
            // condition's positive narrowing — the same specification an
            // `if` body gets.
            let (then_ctx, impossible) =
                with_arm_narrowing(&then_ctx, &carried, current.condition, true);
            if impossible && prune_impossible {
                *skipped_impossible = true;
            } else {
                let then_results = resolve_rhs_expression(then_expr, &then_ctx);
                let then_results = widen_unresolved_branch(then_expr, then_results);
                // The short form yields the condition's value, and reaching it
                // means the condition was truthy, so its falsy members are not
                // part of the result.
                let then_results = if is_short {
                    truthy_alternatives(then_results)
                } else {
                    then_results
                };
                ResolvedType::extend_unique(&mut combined, then_results);
            }
        }
        if truthiness == Some(true) {
            return simplify_branch_results(combined);
        }
        match peel_type_transparent(current.r#else) {
            Expression::Conditional(next) => {
                merge_arm_narrowing(&mut carried, current.condition, false, ctx);
                current = next;
            }
            _ => {
                let else_ctx = ctx.with_cursor_offset(current.r#else.span().start.offset);
                // Reaching the else arm proves the condition was false, so it
                // sees the inverse narrowing.
                let (else_ctx, impossible) =
                    with_arm_narrowing(&else_ctx, &carried, current.condition, false);
                if impossible && prune_impossible {
                    *skipped_impossible = true;
                } else {
                    let else_results = resolve_rhs_expression(current.r#else, &else_ctx);
                    ResolvedType::extend_unique(
                        &mut combined,
                        widen_unresolved_branch(current.r#else, else_results),
                    );
                }
                return simplify_branch_results(combined);
            }
        }
    }
}

/// Derive a context whose variable lookups see `condition`'s narrowing for
/// the given polarity, layered on top of `carried`, and say whether the
/// polarity is possible at all.
///
/// The condition's own specification wins over `carried`: it is evaluated
/// against the same declared types and is the more specific of the two.
fn with_arm_narrowing<'a>(
    ctx: &VarResolutionCtx<'a>,
    carried: &HashMap<String, Vec<ResolvedType>>,
    condition: &Expression<'_>,
    truthy: bool,
) -> (VarResolutionCtx<'a>, bool) {
    let mut overrides = carried.clone();
    let (own, impossible) =
        crate::type_engine::variable::forward_walk::condition_arm_narrowing(condition, truthy, ctx);
    overrides.extend(own);
    (ctx.with_match_arm_narrowing(overrides), impossible)
}

/// Fold `condition`'s narrowing for one polarity into an override map.
fn merge_arm_narrowing(
    overrides: &mut HashMap<String, Vec<ResolvedType>>,
    condition: &Expression<'_>,
    truthy: bool,
    ctx: &VarResolutionCtx<'_>,
) {
    for (name, types) in crate::type_engine::variable::forward_walk::condition_narrowing_overrides(
        condition, truthy, ctx,
    ) {
        overrides.insert(name, types);
    }
}

/// Resolve a `match` to the union of the arms that can be reached, each
/// resolved with the narrowing its conditions establish.
pub(super) fn resolve_match_expression(
    match_expr: &Match<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // Two subject shapes carry narrowing information: `match (true)`
    // with `instanceof` conditions, and `match ($x::class)` with
    // `Foo::class` conditions.
    let subject_var = crate::type_engine::type_ops::condition_facts::match_class_subject_var(
        match_expr.expression,
    );
    let is_true_subject = match_expr.expression.is_true();
    let mut combined = Vec::new();
    // Reaching an arm means every arm above it was tested and
    // failed, so the inverse of their conditions holds in its body
    // — the proof a ternary chain carries down its `else` spine,
    // and what makes `default => $x` see the `$x === null` arm.
    let mut carried: HashMap<String, Vec<ResolvedType>> = HashMap::new();
    // `default` runs only once every other arm failed, wherever it is
    // written, so it is resolved last.
    let (default_arms, expression_arms): (Vec<_>, Vec<_>) = match_expr
        .arms
        .iter()
        .partition(|arm| matches!(arm, MatchArm::Default(_)));
    // A subject that is one of a few scalar values decides the arms whose
    // conditions are such values too: `match (1) { 1 => …, 2 => … }`
    // takes the first and never the second.
    let subject_values = (!is_true_subject)
        .then(|| exact_scalars(&resolve_rhs_expression(match_expr.expression, ctx)))
        .flatten();
    let mut ruled_out_arm = false;
    for arm in expression_arms.into_iter().chain(default_arms) {
        if let (Some(subject), MatchArm::Expression(expr_arm)) = (&subject_values, arm) {
            match arm_matches(subject, expr_arm, ctx) {
                Some(false) => {
                    ruled_out_arm = true;
                    continue;
                }
                Some(true) => {
                    let arm_results = resolve_rhs_expression(expr_arm.expression, ctx);
                    ResolvedType::extend_unique(
                        &mut combined,
                        widen_unresolved_branch(expr_arm.expression, arm_results),
                    );
                    break;
                }
                None => {}
            }
        }
        // Narrowed variable types, so that the arm expression
        // resolves against the narrowed class.
        let mut overrides = carried.clone();
        if let MatchArm::Expression(expr_arm) = arm {
            // The arm's own conditions describe its body more
            // precisely than the carried inverses, so they win.  The
            // shared pipeline needs the forward walker's scope to seed
            // the subjects; where there is none the `instanceof` and
            // `::class` extractor is all we get.
            if is_true_subject || subject_var.is_some() {
                overrides.extend(extract_match_arm_narrowings(expr_arm, subject_var, ctx));
            }
            overrides.extend(any_condition_narrowings(expr_arm, |condition| {
                if is_true_subject {
                    condition_narrowing_overrides(condition, true, ctx)
                } else {
                    let comparison =
                        forward_walk::subject_comparison(match_expr.expression, condition, true);
                    condition_narrowing_overrides(&comparison, true, ctx)
                }
            }));
        }
        // The arm is resolved with the cursor inside it, as a
        // ternary's branches are: a lookup that has no scope to read
        // walks to the cursor, and the walk applies the narrowing
        // the arm runs under there.
        let arm_expr = arm.expression();
        let mut arm_ctx = ctx.with_cursor_offset(arm_expr.span().start.offset);
        if !overrides.is_empty() {
            arm_ctx.match_arm_narrowing = overrides;
        }
        let arm_results = resolve_rhs_expression(arm_expr, &arm_ctx);
        ResolvedType::extend_unique(
            &mut combined,
            widen_unresolved_branch(arm_expr, arm_results),
        );
        if let MatchArm::Expression(expr_arm) = arm {
            // Every condition of this arm failed for the arms below it,
            // so all of their inverses hold together, on top of what the
            // arms above already proved.
            for condition in expr_arm.conditions.iter() {
                let comparison;
                let failed = if is_true_subject {
                    if !forward_walk::match_true_condition_is_boolean(condition, || {
                        resolve_rhs_expression(condition, ctx)
                    }) {
                        continue;
                    }
                    condition
                } else {
                    comparison =
                        forward_walk::subject_comparison(match_expr.expression, condition, true);
                    &comparison
                };
                let carried_ctx =
                    (!carried.is_empty()).then(|| ctx.with_match_arm_narrowing(carried.clone()));
                carried.extend(condition_narrowing_overrides(
                    failed,
                    false,
                    carried_ctx.as_ref().unwrap_or(ctx),
                ));
            }
        }
    }
    // No arm can be taken, so the `match` throws `UnhandledMatchError`.
    if combined.is_empty() && ruled_out_arm {
        return vec![ResolvedType::from_type_string(PhpType::never())];
    }
    simplify_branch_results(combined)
}

/// The scalar values `types` is exactly, when it names only `int`, `string`,
/// `bool` or `null` values.
fn exact_scalars(types: &[ResolvedType]) -> Option<Vec<PhpType>> {
    let mut values = Vec::new();
    for rt in types {
        for member in rt.type_string.union_members() {
            let exact = member.is_null()
                || member.is_true()
                || member.is_false()
                || member.as_literal().is_some_and(|literal| {
                    !matches!(literal, crate::php_type::LiteralValue::Float(_))
                });
            if !exact {
                return None;
            }
            if !values.contains(member) {
                values.push(member.clone());
            }
        }
    }
    (!values.is_empty()).then_some(values)
}

/// Whether a `match` arm is taken for a subject that is one of `subject`:
/// `Some(true)` when the subject is a single value one of the conditions
/// is, `Some(false)` when every condition is a value the subject is not,
/// and `None` when that is not known.
fn arm_matches(
    subject: &[PhpType],
    arm: &MatchExpressionArm<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<bool> {
    let mut all_differ = true;
    for condition in arm.conditions.iter() {
        let values = exact_scalars(&resolve_rhs_expression(condition, ctx))?;
        if let ([one], [value]) = (subject, values.as_slice())
            && one == value
        {
            return Some(true);
        }
        all_differ &= values.iter().all(|value| !subject.contains(value));
    }
    all_differ.then_some(false)
}

// ── Match-arm narrowing override ────────────────────────────────────
//
// When resolving the RHS of a `match(true)` arm like:
//
//   match (true) {
//       $model instanceof Customer => $model->country,
//       …
//   }
//
// the arm expression `$model->country` must resolve `$model` as
// `Customer`, not its declared parameter type `?Model`.  The normal
// variable resolution pipeline doesn't know about the match-arm
// condition, so we propagate narrowings via the `match_arm_narrowing`
// field on `VarResolutionCtx`.  When entering a `match(true)` arm
// body, a new context is created with the narrowed types; callers in
// `resolve_rhs_method_call_inner` and `resolve_rhs_property_access`
// consult `ctx.match_arm_narrowing` when the object is a bare variable.

/// Extract instanceof narrowings from a `match(true)` arm's conditions.
///
/// A condition like `$var instanceof ClassName` maps `"$var"` → the
/// resolved `ClassInfo` for `ClassName`.  The arm runs when any one of its
/// conditions holds, so a variable is narrowed only when every condition
/// names it, to the union of the classes they name: `$p instanceof Cat,
/// $p instanceof Dog` narrows `$p` to `Cat|Dog`, while `$p instanceof Cat,
/// $q instanceof Dog` narrows neither.
fn extract_match_arm_narrowings(
    expr_arm: &MatchExpressionArm<'_>,
    subject_var: Option<&str>,
    ctx: &VarResolutionCtx<'_>,
) -> HashMap<String, Vec<ResolvedType>> {
    let mut narrowed: Option<(String, Vec<ResolvedType>)> = None;
    let names = ctx.written_names();
    for condition in expr_arm.conditions.iter() {
        // `match ($x::class) { Foo::class, Bar::class => … }` — each
        // condition names one class the subject may be, so the arm body
        // sees the union of them.
        let pair = match subject_var {
            Some(var) => {
                crate::type_engine::type_ops::condition_facts::class_match_condition_class(
                    condition, &names,
                )
                .map(|ty| (var.to_owned(), ty))
            }
            None => extract_instanceof_pair(condition, &names),
        };
        // A condition that says nothing this one can read about the
        // variable the others narrow lets the arm run whatever it holds.
        let Some((var_name, class_type)) = pair else {
            return HashMap::new();
        };
        if narrowed.as_ref().is_some_and(|(name, _)| *name != var_name) {
            return HashMap::new();
        }
        let resolved = type_resolution::type_hint_to_classes_typed(
            &class_type,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        if resolved.is_empty() {
            return HashMap::new();
        }
        let results = ResolvedType::from_classes_with_hint(resolved, class_type);
        match &mut narrowed {
            Some((_, existing)) => ResolvedType::extend_unique(existing, results),
            None => narrowed = Some((var_name, results)),
        }
    }
    narrowed.into_iter().collect()
}

/// The narrowing a `match` arm's conditions establish for its body, given
/// what `narrow` reads from one condition.
///
/// This runs the same condition pipeline an `if` body gets, so every rule
/// in it (`!== null`, type guards, assertions, …) reaches a match arm, not
/// just the `instanceof` shape [`extract_match_arm_narrowings`] knows.
///
/// An arm runs when *any* of its conditions matched, so a fact only holds
/// inside the body when every condition proves it: the per-condition maps
/// are intersected by subject and unioned by type.
fn any_condition_narrowings<'c>(
    expr_arm: &'c MatchExpressionArm<'c>,
    narrow: impl Fn(&'c Expression<'c>) -> HashMap<String, Vec<ResolvedType>>,
) -> HashMap<String, Vec<ResolvedType>> {
    let mut conditions = expr_arm.conditions.iter();
    let Some(first) = conditions.next() else {
        return HashMap::new();
    };
    let mut merged = narrow(first);
    for condition in conditions {
        if merged.is_empty() {
            break;
        }
        let next = narrow(condition);
        merged.retain(|name, types| match next.get(name) {
            Some(other) => {
                ResolvedType::extend_unique(types, other.clone());
                true
            }
            None => false,
        });
    }
    merged
}

/// Extract `($var_name, ClassName)` from `$var instanceof ClassName`.
fn extract_instanceof_pair(
    expr: &Expression<'_>,
    names: &crate::type_engine::resolver::WrittenNames<'_>,
) -> Option<(String, PhpType)> {
    let expr = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    if let Expression::Binary(bin) = expr
        && bin.operator.is_instanceof()
    {
        // LHS: the variable
        let var_name = match bin.lhs {
            Expression::Variable(Variable::Direct(dv)) => bytes_to_str(dv.name).to_string(),
            _ => return None,
        };
        // RHS: the class name
        let class_type = match bin.rhs {
            Expression::Identifier(ident) => names.class_type(bytes_to_str(ident.value())),
            Expression::Self_(_) => PhpType::named(atom("self")),
            Expression::Static(_) => PhpType::named(atom("static")),
            Expression::Parent(_) => PhpType::named(atom("parent")),
            _ => return None,
        };
        Some((var_name, class_type))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_simplification_keeps_nested_mixed_alternatives() {
        let nested_mixed = PhpType::union(vec![
            PhpType::mixed(),
            PhpType::named(atom("CompletionFallback")),
        ]);
        let results = vec![
            ResolvedType::from_type_string(nested_mixed.clone()),
            ResolvedType::from_type_string(PhpType::literal_string_raw("'tag'")),
        ];

        let simplified = simplify_branch_results(results);
        assert_eq!(simplified.len(), 2);
        assert_eq!(simplified[0].type_string, nested_mixed);
        assert_eq!(
            simplified[1].type_string,
            PhpType::literal_string_raw("'tag'")
        );
    }

    #[test]
    fn branch_simplification_preserves_class_metadata_while_absorbing_scalar_literal() {
        let class = crate::test_fixtures::make_class("Example");
        let results = vec![
            ResolvedType::from_class(class),
            ResolvedType::from_type_string(PhpType::literal_string_raw("'fixed'")),
            ResolvedType::from_type_string(PhpType::string()),
        ];

        let simplified = simplify_branch_results(results);
        assert_eq!(simplified.len(), 2);
        assert!(simplified.iter().any(|result| result.class_info.is_some()));
        assert!(simplified.iter().any(|result| {
            result.class_info.is_none() && result.type_string == PhpType::string()
        }));
    }
}
