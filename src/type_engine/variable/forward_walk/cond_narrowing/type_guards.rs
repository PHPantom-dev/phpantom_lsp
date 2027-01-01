use super::*;

/// Apply type-guard narrowing in the truthy branch.
///
/// When `is_object($var)` (or `is_array`, `is_string`, etc.) appears
/// in a condition, narrow the variable's type.  For `mixed` variables,
/// this replaces `mixed` with the guard's canonical type (e.g. `object`).
/// For union types, it filters to only the members that match the guard.
///
/// Handles compound `&&` conditions by decomposing them into individual
/// operands and applying each type guard found.  For example,
/// `is_object($data) && property_exists($data, 'error_link')` applies
/// the `is_object` guard to `$data`.
pub(crate) fn apply_type_guard_narrowing_truthy(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    apply_type_guard_on_operands(condition, scope, true, ctx);
}

/// Apply type-guard narrowing in the inverse (else) branch.
///
/// When `is_object($var)` appears in a condition, the else branch
/// knows the variable is NOT an object — filter out object-like
/// members from the union type.
pub(crate) fn apply_type_guard_narrowing_inverse(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    apply_type_guard_on_operands(condition, scope, false, ctx);
}

/// Shared implementation for truthy and inverse type-guard narrowing.
///
/// Decomposes `&&` chains into individual operands and applies each
/// type guard found.  When `truthy` is `true`, applies inclusion
/// narrowing (then-body); when `false`, applies exclusion (else-body).
pub(crate) fn apply_type_guard_on_operands(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    truthy: bool,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Decompose `&&` chains so that `is_object($x) && is_string($y)`
    // applies both guards.
    let mut operands = collect_and_chain_operands(condition);
    operands.retain(|operand| condition_facts::tests_function_result(operand));
    if operands.is_empty() {
        return;
    }
    // A subject the scope has no type for counts too: a guard on a value
    // read from an unknown source (a `stdClass` property, an untyped array
    // offset) is the only thing that says what it is, so it must not be
    // skipped for want of a prior type.
    let var_names = condition_subject_keys(condition, scope);
    for operand in &operands {
        for var_name in &var_names {
            if let Some((kind, negated)) =
                condition_facts::try_extract_type_guard(operand, var_name)
            {
                // When the guard is negated (e.g. `!is_object($x)`),
                // flip the inclusion/exclusion logic: the truthy branch
                // of a negated guard means the variable is NOT the
                // guarded type, and vice versa.
                let effective_truthy = if negated { !truthy } else { truthy };
                let splits_iterable = matches!(
                    kind,
                    condition_facts::TypeGuardKind::Array
                        | condition_facts::TypeGuardKind::Object
                        | condition_facts::TypeGuardKind::Countable
                );
                let mut results = splits_iterable
                    .then(|| {
                        split_iterable_alternatives(scope.get(var_name), |hint| {
                            ctx.resolved_types_for(hint)
                        })
                    })
                    .flatten()
                    .unwrap_or_else(|| scope.get(var_name).to_vec());
                if results.is_empty() {
                    // Nothing known about the subject.  A guard that
                    // holds still proves its type outright; one that
                    // fails rules that type out of whatever it could be.
                    let guarded = condition_facts::guard_kind_to_narrowed_type(kind);
                    if effective_truthy {
                        scope.set(var_name, vec![ResolvedType::from_type_string(guarded)]);
                    } else {
                        subtract_from_mixed_in_scope(var_name, &guarded, scope);
                    }
                    continue;
                }
                let null_passes =
                    effective_truthy == (kind == condition_facts::TypeGuardKind::Null);
                if !null_passes {
                    scope.prove_offset(var_name);
                }
                narrow_by_guard(&[kind], effective_truthy, &mut results, ctx);
                let native = narrow_native_bound(var_name, scope, ctx, |native| {
                    narrow_by_guard(&[kind], effective_truthy, native, ctx);
                });
                if results.is_empty() {
                    contradicted_by_guard(var_name, &[kind], effective_truthy, native, scope, ctx);
                } else {
                    scope.set_narrowed(var_name, results);
                }
            }
        }
    }
}

/// Narrow the argument of `gettype($x) === $types` where `$types` is not
/// written as a literal but holds type names: where the comparison held,
/// `$x` is of one of the types they name.  Where it failed, a single name
/// rules its type out, while any one of several could have been the name
/// compared, which rules nothing out.
///
/// A comparand that may hold anything but a name `gettype()` returns for a
/// type a guard describes narrows nothing.
pub(crate) fn apply_gettype_comparand_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let Some((argument, comparand, negated)) =
        condition_facts::try_extract_gettype_comparand(condition)
    else {
        return;
    };
    let Some(key) = condition_facts::expr_to_subject_key(argument) else {
        return;
    };
    let held = truthy != negated;
    let mut kinds: Vec<condition_facts::TypeGuardKind> = Vec::new();
    for rt in resolve_rhs_with_scope(comparand, scope, ctx) {
        for member in rt.type_string.union_members() {
            let Some(name) = member.as_literal().and_then(|l| l.string_content()) else {
                return;
            };
            let Some(kind) = condition_facts::gettype_guard_kind(&name) else {
                return;
            };
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }
    if kinds.is_empty() || (!held && kinds.len() > 1) {
        return;
    }
    seed_synthetic_key_if_needed(&key, scope, ctx);
    let current = scope.get(&key).to_vec();
    if current.is_empty() {
        if held {
            let proven = kinds
                .iter()
                .map(|kind| {
                    ResolvedType::from_type_string(condition_facts::guard_kind_to_narrowed_type(
                        *kind,
                    ))
                })
                .collect();
            scope.set(&key, proven);
        }
        return;
    }
    let mut narrowed = current;
    narrow_by_guard(&kinds, held, &mut narrowed, ctx);
    let native = narrow_native_bound(&key, scope, ctx, |native| {
        narrow_by_guard(&kinds, held, native, ctx);
    });
    if narrowed.is_empty() {
        contradicted_by_guard(&key, &kinds, held, native, scope, ctx);
    } else {
        scope.set_narrowed(&key, narrowed);
    }
}

/// Narrow `types` to what a type guard leaves: the values of one of `kinds`,
/// or with `held` unset, everything but the one kind there is.
fn narrow_by_guard(
    kinds: &[condition_facts::TypeGuardKind],
    held: bool,
    types: &mut Vec<ResolvedType>,
    ctx: &ForwardWalkCtx<'_>,
) {
    let loader = Some(ctx.file.class_loader);
    match kinds {
        [kind] if held => condition_facts::apply_type_guard_inclusion(*kind, types, loader),
        [kind] => condition_facts::apply_type_guard_exclusion(*kind, types, loader),
        _ => {
            let whole = std::mem::take(types);
            for &kind in kinds {
                let mut part = whole.clone();
                condition_facts::apply_type_guard_inclusion(kind, &mut part, loader);
                ResolvedType::extend_unique(types, part);
            }
        }
    }
}

/// Write what a type guard leaves of `var_name` when it rules out every
/// type the variable could hold: it found one of `kinds`, or with `held`
/// unset, it did not find the one kind there is.
///
/// A type only a docblock declares can be wrong, and a guard that held says
/// what the value is instead, as `native`, what the guard leaves of what PHP
/// guarantees.  `!is_null()` says as much as `!== null` does.  Any other
/// guard that failed says only that the docblock is wrong, not what the
/// value is, so no type is left to give it.
fn contradicted_by_guard(
    var_name: &str,
    kinds: &[condition_facts::TypeGuardKind],
    held: bool,
    native: Option<Vec<ResolvedType>>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let of_null = kinds == [condition_facts::TypeGuardKind::Null];
    match native {
        Some(native) if held || of_null => contradict_docblock(var_name, native, scope, ctx),
        _ if !held && !of_null => {
            mark_exhausted_unless_missing(var_name, scope);
        }
        _ => mark_exhausted(var_name, scope),
    }
}

/// Narrow `(int) $x` to `int<0, max>` where `ctype_digit($x)` held.
///
/// The fact is recorded under the cast's own key, so it lasts until `$x`
/// is written, the way any other narrowing of a cast does.
pub(crate) fn apply_ctype_digit_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    truthy: bool,
) {
    for operand in collect_and_chain_operands(condition) {
        let Some((cast_key, negated)) = condition_facts::try_extract_ctype_digit_int_cast(operand)
        else {
            continue;
        };
        if negated == truthy {
            continue;
        }
        let non_negative = PhpType::int_range("0", "max");
        let current = scope.get(&cast_key);
        let already_narrower = !current.is_empty()
            && current
                .iter()
                .all(|rt| rt.type_string.is_subtype_of(&non_negative));
        if !already_narrower {
            scope.set(
                &cast_key,
                vec![ResolvedType::from_type_string(non_negative)],
            );
        }
    }
}

/// Narrow a union of object types by a check on a property that only some
/// of its members could have passed.
///
/// `is_string($b->v)` on a `StrBox|IntBox` subject proves the value is a
/// `StrBox` when `IntBox::$v` is declared `int`: no `IntBox` reaches the
/// then-body.  An identity check against a literal (`$b->v === 'x'`)
/// discriminates the same way.  A member is only ever dropped when its
/// own declaration rules the check out, so a property whose type is
/// unknown, wide, or shared across the union leaves the subject alone.
pub(crate) fn apply_property_discriminant_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    // `&&` proves each of its operands where the body runs.  Its inverse
    // proves none of them on its own (`!(A && B)` leaves both open), so
    // the else branch only reads a condition that stands alone.
    let operands = if truthy {
        collect_and_chain_operands(condition)
    } else {
        vec![condition]
    };
    for operand in operands {
        if let Some(check) = extract_property_check(operand, truthy) {
            narrow_union_by_property_check(&check, scope, ctx);
        }
    }
}

/// Apply `is_a($x, Class::class, true)` / `class_exists($x)` (and the
/// other `*_exists()` forms) class-string narrowing.
///
/// When the guard's effective truth value is `true`, narrows string-like
/// (and `mixed`) entries in `$x`'s type to `class-string<Class>` (or
/// bare `class-string` for the generic `*_exists()` forms, which don't
/// name a specific class).  Negation is resolved by
/// `try_extract_class_string_guard`, so passing `truthy = false` here
/// from a guard-clause inverse correctly re-derives the truthy narrowing
/// for a negated condition (`if (!is_a(...)) { throw; }`).
///
/// Object-typed entries (with `class_info` set) are left untouched —
/// `is_a()`'s object side is already narrowed by the existing
/// instanceof-style handling, which operates independently on the
/// class-bearing entries.
pub(crate) fn apply_class_string_guard_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let mut operands = collect_and_chain_operands(condition);
    let stands_alone = operands.len() == 1;
    operands.retain(|operand| condition_facts::may_guard_class_string(operand));
    if operands.is_empty() {
        return;
    }
    let mut var_names: Vec<String> = scope_keys_named_by(condition, scope)
        .iter()
        .map(|k| k.to_string())
        .collect();
    for key in collect_condition_property_keys(condition) {
        if !var_names.contains(&key) {
            var_names.push(key);
        }
    }
    for operand in &operands {
        for var_name in &var_names {
            if let Some((target, negated, is_a)) =
                condition_facts::try_extract_class_string_guard(operand, var_name)
            {
                let effective_truthy = if negated { !truthy } else { truthy };
                if !effective_truthy {
                    // Every operand of a `&&` chain that held holds, but
                    // one operand of a failed chain may have held too.
                    if is_a
                        && (truthy || stands_alone)
                        && let Some(target) = &target
                    {
                        let fqn = ctx.written_names().resolve_class(target);
                        exclude_class_strings_below(var_name, &fqn, scope, ctx);
                    }
                    continue;
                }
                // A class nothing names still proves `$x` is an object or
                // the name of a class.
                if is_a && target.is_none() {
                    seed_synthetic_key_if_needed(var_name, scope, ctx);
                    if !scope.get(var_name).is_empty() {
                        narrow_to_subclass_of_some_class(var_name, true, scope);
                    }
                    continue;
                }
                let resolved_fqn = target
                    .as_deref()
                    .map(|name| ctx.written_names().resolve_class(name));
                let class_string_type = match &resolved_fqn {
                    Some(fqn) => PhpType::parse(&format!("class-string<{}>", fqn)),
                    None => PhpType::parse("class-string"),
                };
                narrow_string_half_to_class_string(
                    var_name,
                    &class_string_type,
                    resolved_fqn.as_deref(),
                    is_a,
                    scope,
                    ctx,
                );
            }
        }
    }
}

/// Drop every `class-string<C>` alternative of `var_name` whose `C` is
/// `fqn` or a class below it: `is_a($x, Foo::class, true)` failing proves
/// `$x` names no such class.
fn exclude_class_strings_below(
    var_name: &str,
    fqn: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let below = |member: &PhpType| {
        member
            .unwrap_class_string_inner()
            .and_then(PhpType::class_name)
            .is_some_and(|name| {
                crate::class_lookup::is_subtype_of_names(name, fqn, ctx.file.class_loader)
            })
    };
    let types = scope.get(var_name);
    if !types
        .iter()
        .any(|rt| rt.type_string.union_members().into_iter().any(below))
    {
        return;
    }
    let kept: Vec<ResolvedType> = types
        .iter()
        .filter_map(|rt| {
            let members: Vec<PhpType> = rt
                .type_string
                .union_members()
                .into_iter()
                .filter(|m| !below(m))
                .cloned()
                .collect();
            match members.len() {
                0 => None,
                _ if rt.class_info.as_ref().is_some_and(|c| {
                    crate::class_lookup::is_subtype_of_names(&c.fqn(), fqn, ctx.file.class_loader)
                }) && rt.type_string.is_subtype_of(&PhpType::string()) =>
                {
                    Some(ResolvedType::from_type_string(PhpType::union(members)))
                }
                _ => {
                    let mut rt = rt.clone();
                    rt.type_string = PhpType::union(members);
                    Some(rt)
                }
            }
        })
        .collect();
    if kept.is_empty() {
        mark_exhausted(var_name, scope);
    } else {
        scope.set(var_name, kept);
    }
}

/// Narrow the string half of what `var_name` could hold (the `string` of an
/// `int|string`, an `array-key` or a `mixed`) to `class_string_type`, the
/// class names a guard proved it holds.
///
/// `checked_fqn` is the class the guard names, when it names exactly one.
/// `accepts_objects` says an object passes the guard too (`is_a()`), so
/// object-typed entries (with `class_info` set) are left to the
/// instanceof-style handling. The `*_exists()` guards only pass a name.
pub(super) fn narrow_string_half_to_class_string(
    var_name: &str,
    class_string_type: &PhpType,
    checked_fqn: Option<&str>,
    accepts_objects: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Seed compound subject keys (`$arr['class']`, `$obj->prop`)
    // so a class-string guard on an array-index or property
    // subject narrows just like one on a plain variable.  An
    // untyped array index seeds as `mixed`, which the loop below
    // narrows to `class-string<Class>`.
    seed_synthetic_key_if_needed(var_name, scope, ctx);
    let mut results = scope.get(var_name).to_vec();
    if results.is_empty() {
        return;
    }
    let mut changed = false;
    for rt in results.iter_mut() {
        // A `class-string<Foo>` entry carries `Foo` for `new $x` to read,
        // but is still a name; an object entry is narrowed elsewhere.
        let only_names = rt.type_string.is_subtype_of(&PhpType::string());
        if accepts_objects && rt.class_info.is_some() && !only_names {
            continue;
        }
        // Whatever shares the entry with a string (`int`, `null`) is no
        // class name.  Dropping it first lets the checks below see a name
        // that is already more specific than the guard's result.
        if !only_names {
            let Some(strings) = rt.type_string.string_half() else {
                continue;
            };
            *rt = ResolvedType::from_type_string(strings);
            changed = true;
        }
        // Never widen a type that is already at least as
        // specific as the guard's result. The generic
        // `*_exists()` forms narrow to bare `class-string`; a
        // variable already typed `class-string<Foo>` must keep
        // its type argument rather than be downgraded (a bare
        // `class-string` is a supertype, so `new $var` could no
        // longer recover the concrete class).
        if rt.type_string.is_subtype_of(class_string_type)
            || checked_fqn.is_some_and(|fqn| names_only_subclasses_of(&rt.type_string, fqn, ctx))
            || (checked_fqn.is_none() && is_string_literal_union(&rt.type_string))
        {
            continue;
        }
        // A template stays the template it is, bound by the class the
        // check proved: `class-string<T of A|B>` that names a subclass
        // of `B` is a `class-string<T of B>`, which still satisfies a
        // `@return T`.
        if let Some(fqn) = checked_fqn
            && let TypeKind::ClassString(Some(inner)) = rt.type_string.raw_kind()
            && let Some((template, _)) = inner.as_template_param()
        {
            rt.type_string = PhpType::class_string(Some(PhpType::template_param(
                template,
                PhpType::named(atom(fqn.strip_prefix('\\').unwrap_or(fqn))),
            )));
            changed = true;
            continue;
        }
        // The called class (`static::class`) may be any
        // subclass, so a check against an unrelated class
        // proves it is both rather than replacing it.
        if let Some(fqn) = checked_fqn
            && let TypeKind::ClassString(Some(inner)) = rt.type_string.kind()
            && matches!(inner.kind(), TypeKind::StaticType(..))
        {
            rt.type_string = PhpType::class_string(Some(PhpType::intersection(vec![
                PhpType::named(atom(fqn.strip_prefix('\\').unwrap_or(fqn))),
                inner.clone(),
            ])));
            changed = true;
            continue;
        }
        *rt = ResolvedType::from_type_string(class_string_type.clone());
        changed = true;
    }
    // An alternative in an entry of its own (the `int` one branch assigned)
    // is ruled out the same way, as long as a name is left.
    let is_name = |rt: &ResolvedType| rt.type_string.is_subtype_of(&PhpType::string());
    if results.len() > 1 && results.iter().any(is_name) {
        let before = results.len();
        results.retain(|rt| {
            is_name(rt)
                || match rt.class_info {
                    Some(_) => accepts_objects,
                    None => !crate::types::never_an_object(&rt.type_string),
                }
        });
        changed |= results.len() != before;
    }
    if changed {
        scope.set_narrowed(var_name, results);
    }
}

/// Whether every alternative of `ty` is a string literal.
///
/// A generic `*_exists()` guard proves only that the name is declared.
/// The literal already says which name it is, so it is more precise than
/// the bare `class-string` the guard would put in its place.
fn is_string_literal_union(ty: &PhpType) -> bool {
    ty.union_members().iter().all(|member| {
        member
            .as_literal()
            .and_then(LiteralValue::string_content)
            .is_some()
    })
}

/// Whether every alternative of `ty` is a class name already known to be
/// `fqn` or below it: a `class-string<Bar>`, or a literal naming `Bar`,
/// when `Bar extends Foo` and the check is against `Foo`.
///
/// The structural subtype test cannot see a class hierarchy, so without
/// this the guard replaced `class-string<Bar>` with the wider
/// `class-string<Foo>` it had just proved.
fn names_only_subclasses_of(ty: &PhpType, fqn: &str, ctx: &ForwardWalkCtx<'_>) -> bool {
    ty.union_members().iter().all(|member| {
        let named = match member.kind() {
            TypeKind::ClassString(Some(inner)) => inner.class_name().map(str::to_string),
            _ => member
                .as_literal()
                .and_then(LiteralValue::string_content)
                .map(|name| name.into_owned()),
        };
        named.is_some_and(|name| {
            crate::class_lookup::is_subtype_of_names(&name, fqn, ctx.file.class_loader)
        })
    })
}
