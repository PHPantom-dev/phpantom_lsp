use super::*;

/// Apply `property_exists($var, 'name')` / `method_exists($var, 'name')`
/// narrowing to the scope.
///
/// In the branch where the guard holds, each class in the variable's
/// resolved union gains a virtual member of the guarded name (unknown
/// type), mirroring PHPStan's `object&hasProperty('name')` intersection.
/// Member access, completion, and hover inside the branch then treat the
/// member as present instead of reporting it unknown.
///
/// `inverted` is `false` for the truthy branch (a bare guard proves the
/// member exists) and `true` for the inverse path (else branch / after an
/// exiting guard clause), where the *negated* form proves it.
pub(crate) fn apply_member_exists_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inverted: bool,
) {
    let operands = collect_and_chain_operands(condition);
    let call_ran = !inverted || operands.len() == 1;
    for operand in operands {
        if !condition_facts::may_guard_member(operand) {
            continue;
        }
        let var_names = scope_keys_named_by(operand, scope);
        for var_name in &var_names {
            let Some((member, is_method, negated)) =
                condition_facts::try_extract_member_exists_guard(operand, var_name)
            else {
                continue;
            };
            // Whichever way the call went, it returned, so its subject was
            // an object or a class name. Past an `&&` chain's first operand
            // only the truthy branch knows the call ran.
            if call_ran && is_member_exists_call(operand) {
                narrow_to_member_check_domain(var_name, scope, ctx);
            }
            // Only the direction where the guard is known TRUE adds
            // information — "the member does not exist" removes nothing
            // we model.
            if negated != inverted {
                continue;
            }

            let accessory = if is_method {
                PhpType::has_method(atom(&member))
            } else {
                PhpType::has_property(atom(&member))
            };
            let mut results = scope.get(var_name).to_vec();
            let mut changed = false;
            for rt in &mut results {
                let Some(class_info) = &rt.class_info else {
                    // A plain `object` has no class to add the member to,
                    // so the proof goes on the type: `object&hasMethod(x)`.
                    if let Some(narrowed) = rt.type_string.with_member_accessory(&accessory) {
                        rt.type_string = narrowed;
                        changed = true;
                    }
                    continue;
                };
                // Skip when the member is already declared on the class
                // itself — nothing to add, and injecting an untyped
                // virtual member would shadow the declared type.  Only
                // own members are checked (resolving ancestors here
                // would be expensive); guarding a *statically declared
                // inherited* member with `property_exists` is rare, and
                // the cost is an unknown member type inside the branch,
                // never a false diagnostic.
                let already_present = if is_method {
                    class_info.get_method_ci(&member).is_some()
                } else {
                    class_info
                        .properties
                        .iter()
                        .any(|p| p.name.as_str() == member)
                };
                if already_present {
                    continue;
                }
                let mut narrowed = (**class_info).clone();
                if is_method {
                    narrowed
                        .methods
                        .push(Arc::new(MethodInfo::virtual_method(&member, None)));
                } else {
                    narrowed
                        .properties
                        .push(Arc::new(PropertyInfo::virtual_property(&member, None)));
                }
                rt.class_info = Some(Arc::new(narrowed));
                changed = true;
            }
            if changed {
                scope.set(var_name, results);
            }
        }
    }
}

/// Whether `expr`, under any parentheses and `!`, is a `method_exists()` or
/// `property_exists()` call rather than an `isset()` or `empty()` on a
/// property, which accepts any value.
fn is_member_exists_call(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Parenthesized(inner) => is_member_exists_call(inner.expression),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            is_member_exists_call(prefix.operand)
        }
        Expression::Call(Call::Function(_)) => true,
        _ => false,
    }
}

/// Narrow `var_name` to the values `method_exists()` and `property_exists()`
/// accept without a `TypeError`: an object or a string naming a class.
/// `mixed` becomes `object|string`, `scalar` and `array-key` become
/// `string`, and the alternatives no call could have been handed (`int`,
/// `null`, an array) drop out.
///
/// The `object|string` read out of `mixed` is benevolent: the alternatives
/// come from what the call accepts, not from anything the code declared, so
/// checking a value must not make it fit fewer parameters than the unchecked
/// `mixed` did. An `object|string` the code spelled out stays strict.
fn narrow_to_member_check_domain(var_name: &str, scope: &mut ScopeState, ctx: &ForwardWalkCtx<'_>) {
    fn domain(ty: &PhpType) -> Option<PhpType> {
        match ty.kind() {
            TypeKind::Union(members) => {
                let kept: Vec<PhpType> = members.iter().filter_map(domain).collect();
                (!kept.is_empty()).then(|| PhpType::union(kept).with_benevolence_of(ty))
            }
            TypeKind::Nullable(inner) => domain(inner),
            _ if ty.is_any_mixed() => Some(PhpType::benevolent(PhpType::union(vec![
                PhpType::object(),
                PhpType::string(),
            ]))),
            _ if ty.is_named("scalar") || ty.is_array_key() => Some(PhpType::string()),
            _ if ty.is_null()
                || ty.is_bool()
                || ty.is_true()
                || ty.is_false()
                || ty.is_int_subtype()
                || ty.is_float_subtype()
                || (ty.is_array_like() && !ty.is_named("iterable")) =>
            {
                None
            }
            _ => Some(ty.clone()),
        }
    }
    refine_in_scope(var_name, scope, ctx, |mut rt| {
        rt.type_string = domain(&rt.type_string)?;
        Some(rt)
    });
}
