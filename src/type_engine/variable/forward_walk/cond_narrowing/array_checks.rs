//! Narrowing from the array functions whose result says what their array
//! argument is: `array_is_list($a)` and `array_search($needle, $a)`.

use super::*;

/// What a check reads its array argument as.
#[derive(Clone, Copy)]
enum ArrayCheck {
    /// `array_is_list($a)`.
    IsList,
    /// `array_search($needle, $a)` finding the needle.
    Found,
}

/// Narrow the array an `array_is_list()` or `array_search()` condition
/// tests.
///
/// `inverted` is `false` for the branch the condition holds in and `true`
/// for the one where it failed.
pub(crate) fn apply_array_check_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inverted: bool,
) {
    // A failed `&&` proves no single operand false.
    let operands = collect_and_chain_operands(condition);
    if inverted && operands.len() > 1 {
        return;
    }
    for operand in operands {
        let Some((check, subject, holds)) = array_check_target(operand) else {
            continue;
        };
        let Some(key) = condition_facts::expr_to_subject_key(subject) else {
            continue;
        };
        seed_synthetic_key_if_needed(&key, scope, ctx);
        let holds = holds != inverted;
        let narrow: fn(&PhpType) -> Option<PhpType> = match (check, holds) {
            (ArrayCheck::IsList, true) => to_list,
            (ArrayCheck::IsList, false) => to_non_list,
            (ArrayCheck::Found, true) => to_searched_array,
            // Not finding the needle says nothing about the haystack.
            (ArrayCheck::Found, false) => continue,
        };
        narrow_subject(&key, scope, narrow);
    }
}

/// The check `expr` makes, the array it makes it on, and whether `expr`
/// being true means the check passed.
fn array_check_target<'b>(
    expr: &'b Expression<'b>,
) -> Option<(ArrayCheck, &'b Expression<'b>, bool)> {
    match unwrap_parens(expr) {
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            array_check_target(prefix.operand)
                .map(|(check, subject, holds)| (check, subject, !holds))
        }
        // `array_search(…) !== false` is the success test written out; a
        // bare truthy result is too (a key `0` also fails it, but only
        // after the needle was found).
        Expression::Binary(bin) => {
            let identical = match bin.operator {
                BinaryOperator::Identical(_) => true,
                BinaryOperator::NotIdentical(_) => false,
                _ => return None,
            };
            let is_false = |e: &Expression<'_>| {
                matches!(unwrap_parens(e), Expression::Literal(Literal::False(_)))
            };
            let call = if is_false(bin.rhs) {
                bin.lhs
            } else if is_false(bin.lhs) {
                bin.rhs
            } else {
                return None;
            };
            match array_check_target(call)? {
                (ArrayCheck::Found, subject, true) => {
                    Some((ArrayCheck::Found, subject, !identical))
                }
                _ => None,
            }
        }
        Expression::Call(Call::Function(call)) => {
            let Expression::Identifier(ident) = call.function else {
                return None;
            };
            let name = bytes_to_str(ident.value()).trim_start_matches('\\');
            let mut args = call.argument_list.arguments.iter();
            if name.eq_ignore_ascii_case("array_is_list") {
                let subject = condition_facts::argument_value(args.next()?);
                Some((ArrayCheck::IsList, subject, true))
            } else if name.eq_ignore_ascii_case("array_search") {
                args.next()?;
                let subject = condition_facts::argument_value(args.next()?);
                Some((ArrayCheck::Found, subject, true))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Narrow each type `key` holds with `narrow`.  A subject with no type yet
/// takes what `narrow` makes of `mixed`.
fn narrow_subject(key: &str, scope: &mut ScopeState, narrow: fn(&PhpType) -> Option<PhpType>) {
    let types = scope.get(key);
    if types.is_empty() {
        if let Some(narrowed) = narrow(&PhpType::mixed()).filter(|t| *t != PhpType::mixed()) {
            scope.set(key, vec![ResolvedType::from_type_string(narrowed)]);
        }
        return;
    }
    let narrowed: Vec<ResolvedType> = types
        .iter()
        .filter_map(|rt| {
            let ty = narrow(&rt.type_string)?;
            if ty == rt.type_string {
                return Some(rt.clone());
            }
            Some(ResolvedType {
                type_string: ty,
                ..rt.clone()
            })
        })
        .collect();
    if narrowed.is_empty() {
        mark_exhausted(key, scope);
    } else {
        scope.set(key, narrowed);
    }
}

/// Apply `narrow` to each member of a union, dropping the members it
/// rules out.
fn per_member(ty: &PhpType, narrow: fn(&PhpType) -> Option<PhpType>) -> Option<PhpType> {
    match ty.kind() {
        TypeKind::Union(members) => {
            let kept: Vec<PhpType> = members.iter().filter_map(narrow).collect();
            (!kept.is_empty()).then(|| PhpType::union(kept))
        }
        TypeKind::Nullable(inner) => narrow(inner),
        _ => narrow(ty),
    }
}

/// What a value `array_is_list()` accepted can be: the lists among the
/// arrays `ty` holds.  Anything else it is handed throws.
fn to_list(ty: &PhpType) -> Option<PhpType> {
    if matches!(ty.kind(), TypeKind::Union(_) | TypeKind::Nullable(_)) {
        return per_member(ty, to_list);
    }
    if ty.is_mixed() {
        return Some(PhpType::list(PhpType::mixed()));
    }
    if !ty.is_array_like() {
        return None;
    }
    if ty.is_list_shape() || ty.as_unsealed_shape().is_some() {
        return Some(ty.clone());
    }
    match ty.kind() {
        TypeKind::ArrayShape(entries, order) => {
            // A key that is not an integer cannot be in a list: a list
            // leaves an optional one out, and has no room for a required one.
            let keys = crate::php_type::runtime_shape_keys(entries)?;
            if keys.iter().all(|key| key.parse::<i64>().is_ok()) {
                return Some(ty.clone());
            }
            let mut kept = Vec::with_capacity(entries.len());
            for (entry, key) in entries.iter().zip(&keys) {
                if key.parse::<i64>().is_ok() {
                    kept.push(entry.clone());
                } else if !entry.optional {
                    return None;
                }
            }
            Some(PhpType::array_shape_ordered(kept, *order))
        }
        TypeKind::Array(value) => Some(PhpType::list(value.clone())),
        TypeKind::Named(name) => Some(match name.to_ascii_lowercase().as_str() {
            "non-empty-array" => PhpType::generic("non-empty-list", vec![PhpType::mixed()]),
            "array" => PhpType::list(PhpType::mixed()),
            _ => ty.clone(),
        }),
        TypeKind::Generic(generic) => {
            let value = ty.extract_value_type(false)?.clone();
            Some(match generic.name.to_ascii_lowercase().as_str() {
                "non-empty-array" => PhpType::generic("non-empty-list", vec![value]),
                "array" => PhpType::list(value),
                _ => ty.clone(),
            })
        }
        _ => Some(ty.clone()),
    }
}

/// What a value `array_is_list()` rejected can be: an array that is not a
/// list, so not empty either, since the empty array is one.
fn to_non_list(ty: &PhpType) -> Option<PhpType> {
    if matches!(ty.kind(), TypeKind::Union(_) | TypeKind::Nullable(_)) {
        return per_member(ty, to_non_list);
    }
    if let Some(left) = ty.mixed_without(&PhpType::named(atom("list"))) {
        return Some(left);
    }
    if !ty.is_array_like() {
        return Some(ty.clone());
    }
    if ty.is_list_shape() {
        return None;
    }
    match ty.kind() {
        TypeKind::Named(name) if matches!(name.as_str(), "list" | "non-empty-list") => None,
        TypeKind::Generic(generic)
            if matches!(generic.name.as_str(), "list" | "non-empty-list") =>
        {
            None
        }
        TypeKind::ArrayShape(entries, _) if entries.is_empty() => None,
        // A shape whose keys are required and run `0, 1, 2, …` is a list.
        TypeKind::ArrayShape(entries, order) => {
            let keys = crate::php_type::runtime_shape_keys(entries);
            let is_list = entries.iter().all(|entry| !entry.optional)
                && keys.as_ref().is_some_and(|keys| {
                    keys.iter()
                        .enumerate()
                        .all(|(i, key)| *key == i.to_string())
                });
            if is_list {
                return None;
            }
            // Only a key no list can have makes it not one.  When a single
            // optional entry has such a key and the others are required and
            // run `0, 1, 2, …` without it, that entry is the one making it
            // not a list, so it is there.  (An optional integer entry could
            // break the run too: `array{1: int}` is no list.)
            if let Some(keys) = keys {
                let breaking: Vec<usize> = keys
                    .iter()
                    .enumerate()
                    .filter(|(_, key)| key.parse::<i64>().is_err())
                    .map(|(i, _)| i)
                    .collect();
                if let [only] = breaking[..]
                    && entries[only].optional
                    && entries
                        .iter()
                        .enumerate()
                        .all(|(i, entry)| i == only || !entry.optional)
                    && keys
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != only)
                        .enumerate()
                        .all(|(position, (_, key))| *key == position.to_string())
                {
                    let mut entries = entries.to_vec();
                    entries[only].optional = false;
                    return Some(PhpType::array_shape_ordered(entries, *order));
                }
            }
            Some(ty.clone())
        }
        _ => Some(ty.non_empty_array_form()),
    }
}

/// What a haystack `array_search()` found the needle in can be: a
/// non-empty array.  Anything else it is handed throws.
fn to_searched_array(ty: &PhpType) -> Option<PhpType> {
    if matches!(ty.kind(), TypeKind::Union(_) | TypeKind::Nullable(_)) {
        return per_member(ty, to_searched_array);
    }
    if ty.is_mixed() {
        return Some(PhpType::named(atom("non-empty-array")));
    }
    if !ty.is_array_like() {
        return None;
    }
    match ty.kind() {
        TypeKind::ArrayShape(entries, _) if entries.is_empty() => None,
        _ => Some(ty.non_empty_array_form()),
    }
}
