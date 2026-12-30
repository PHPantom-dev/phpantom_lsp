use super::*;

use crate::php_type::ShapeEntry;
use crate::type_engine::type_ops::conditional::refinements::is_value_refinement;

/// Extract the `(array, key, negated)` expressions of an
/// `array_key_exists($k, $arr)` check, unwrapping parentheses and a
/// leading `!`.
pub(super) fn array_key_exists_target<'b>(
    expr: &'b Expression<'b>,
) -> Option<(&'b Expression<'b>, &'b Expression<'b>, bool)> {
    match expr {
        Expression::Parenthesized(inner) => array_key_exists_target(inner.expression),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            array_key_exists_target(prefix.operand)
                .map(|(array, key, negated)| (array, key, !negated))
        }
        Expression::Call(Call::Function(call)) => {
            let Expression::Identifier(ident) = call.function else {
                return None;
            };
            let name = bytes_to_str(ident.value()).trim_start_matches('\\');
            if !name.eq_ignore_ascii_case("array_key_exists")
                && !name.eq_ignore_ascii_case("key_exists")
            {
                return None;
            }
            let mut args = call.argument_list.arguments.iter();
            let key = condition_facts::argument_value(args.next()?);
            let array = condition_facts::argument_value(args.next()?);
            Some((array, key, false))
        }
        _ => None,
    }
}

/// The array key `expr` is known to name, normalised the way PHP stores
/// it: a written `'k'` or `3`, or a variable whose type is one literal.
///
/// A decimal-integer string is the integer key PHP turns it into, so
/// `'1'` and `1` both name the key shapes record as `1`.
pub(super) fn constant_array_key(expr: &Expression<'_>, scope: &ScopeState) -> Option<String> {
    use mago_syntax::cst::Literal;
    match unwrap_parens(expr) {
        Expression::Literal(Literal::Integer(int)) => int.value.map(|v| v.to_string()),
        Expression::Literal(Literal::String(_)) => {
            condition_facts::string_literal_value(unwrap_parens(expr))
        }
        other => {
            let key = expr_to_subject(other)?;
            let types = scope.get(&key);
            if types.is_empty() {
                return None;
            }
            match ResolvedType::types_joined(types).as_literal()? {
                LiteralValue::Int(raw) => {
                    crate::php_type::is_decimal_int_array_key(raw).then(|| raw.to_string())
                }
                literal @ LiteralValue::String(_) => {
                    literal.string_content().map(|content| content.into_owned())
                }
                LiteralValue::Float(_) => None,
            }
        }
    }
}

/// Drop the shape alternatives a key-existence check rules out: the ones
/// that cannot hold the key when it is `present`, and the ones that
/// require it when it is not. `array_key_exists(4, $data)` on
/// `array{A, B}|array{A, B, C, D, E}` leaves only the second. A scalar
/// alternative goes either way, since only an array can be checked.
///
/// When every alternative goes, the branch cannot run and the variable
/// holds `never` there.
pub(super) fn drop_shapes_contradicting_key(
    base_var: &str,
    key_name: &str,
    present: bool,
    scope: &mut ScopeState,
) {
    let contradicts = |ty: &PhpType| {
        // Only an array can be asked (PHP 8 throws a `TypeError` for
        // anything else), so whichever way the check went, a scalar
        // alternative (`parse_url()`'s `false`) was not what it was handed.
        if ty.is_null()
            || ty.is_bool()
            || ty.is_true()
            || ty.is_false()
            || ty.is_int_subtype()
            || ty.is_float()
            || ty.is_string_subtype()
        {
            return true;
        }
        if ty.as_unsealed_shape().is_some() {
            return false;
        }
        let TypeKind::ArrayShape(entries, _) = ty.kind() else {
            return false;
        };
        let Some(keys) = crate::php_type::runtime_shape_keys(entries) else {
            return false;
        };
        match keys.iter().position(|key| key == key_name) {
            Some(index) => !present && !entries[index].optional,
            None => present,
        }
    };
    // `?array{…}` is one member that `union_members()` does not split, and
    // its `null` half contradicts the check the way a bare `null` does.
    let alternatives = |ty: &PhpType| -> Vec<PhpType> {
        ty.union_members()
            .into_iter()
            .flat_map(|member| match member.raw_kind() {
                TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
                _ => vec![member.clone()],
            })
            .collect()
    };
    let types = scope.get(base_var);
    if !types
        .iter()
        .any(|rt| alternatives(&rt.type_string).iter().any(contradicts))
    {
        return;
    }
    let narrowed: Vec<ResolvedType> = types
        .iter()
        .filter_map(|rt| {
            let members = alternatives(&rt.type_string);
            if !members.iter().any(contradicts) {
                return Some(rt.clone());
            }
            let kept: Vec<PhpType> = members
                .into_iter()
                .filter(|member| !contradicts(member))
                .collect();
            if kept.is_empty() {
                return None;
            }
            let mut rt = rt.clone();
            rt.type_string = PhpType::union(kept).with_benevolence_of(&rt.type_string);
            Some(rt)
        })
        .collect();
    // Every alternative contradicting the check leaves the branch nothing.
    if narrowed.is_empty() {
        mark_exhausted(base_var, scope);
    } else {
        scope.set(base_var, narrowed);
    }
}

/// Drop the sealed shapes in `base_var`'s union that an `isset()` on the
/// key `key_name` contradicts: when the key was `set` (present and not
/// `null`), a shape without it or holding only `null` there; when it was
/// not, a shape that requires it with a value that cannot be `null`.
///
/// This is what tells a union of shapes apart by which keys each has
/// (`array{a: string}|array{b: string}` checked with `isset($x['a'])`).
pub(crate) fn drop_shapes_settled_by_isset(
    base_var: &str,
    key_name: &str,
    set: bool,
    scope: &mut ScopeState,
) {
    let contradicts = |ty: &PhpType| {
        if ty.as_unsealed_shape().is_some() {
            return false;
        }
        let TypeKind::ArrayShape(entries, _) = ty.kind() else {
            return false;
        };
        let Some(keys) = crate::php_type::runtime_shape_keys(entries) else {
            return false;
        };
        match keys.iter().position(|key| key == key_name) {
            Some(index) if set => entries[index].value_type.is_null(),
            Some(index) => !entries[index].optional && !entries[index].value_type.accepts_null(),
            None => set,
        }
    };
    let types = scope.get(base_var);
    if !types
        .iter()
        .any(|rt| rt.type_string.union_members().into_iter().any(contradicts))
    {
        return;
    }
    let narrowed: Vec<ResolvedType> = types
        .iter()
        .filter_map(|rt| {
            let kept: Vec<PhpType> = rt
                .type_string
                .union_members()
                .into_iter()
                .filter(|member| !contradicts(member))
                .cloned()
                .collect();
            if kept.is_empty() {
                return None;
            }
            let mut rt = rt.clone();
            rt.type_string = PhpType::union(kept).with_benevolence_of(&rt.type_string);
            Some(rt)
        })
        .collect();
    if narrowed.is_empty() {
        mark_exhausted(base_var, scope);
    } else {
        scope.set(base_var, narrowed);
    }
}

/// Mark one key of an array shape as present, leaving its value type
/// alone.
///
/// The sibling [`strip_null_from_array_shape_key`] also drops `null` from
/// the value, which is what `isset()` proves.  `array_key_exists` proves
/// only presence, so a shape entry declared `?T` stays `?T`.
pub(super) fn mark_array_shape_key_present(base_var: &str, key_name: &str, scope: &mut ScopeState) {
    // A list's keys run from `0` without a gap, so holding index `n` means
    // holding every index below it, and the list stays a list.
    if let Ok(index) = key_name.parse::<usize>() {
        let types = scope.get(base_var);
        if types.iter().any(|rt| holds_list_shape(&rt.type_string)) {
            let narrowed: Vec<ResolvedType> = types
                .iter()
                .map(|rt| ResolvedType {
                    type_string: require_list_prefix(&rt.type_string, index),
                    ..rt.clone()
                })
                .collect();
            scope.set(base_var, narrowed);
        }
    }
    rewrite_shape_key(base_var, key_name, scope, |entry| {
        Some(ShapeEntry {
            optional: false,
            ..entry.clone()
        })
    });
}

/// The most entries a list a check proved holds an index is spelled out
/// with. Holding index `n` lists every entry up to it, and past a few the
/// shape says little more than `non-empty-list` does.
const PROVEN_LIST_INDEX_LIMIT: usize = 8;

/// Record that `base_var` holds the key `key_name` on the alternatives that
/// do not list their keys one by one: `array<int, string>` becomes
/// `array{17: string, ...<int, string>}`, a list holding index `n` lists
/// the entries up to it, and an unsealed shape gains the entry its tail
/// supplies.
///
/// A shape that lists its keys is [`mark_array_shape_key_present`]'s. An
/// array whose key type cannot hold the key is left as it was.
pub(super) fn mark_key_present_on_open_arrays(
    base_var: &str,
    key_name: &str,
    scope: &mut ScopeState,
) {
    let types = scope.get(base_var);
    let mut changed = false;
    let narrowed: Vec<ResolvedType> = types
        .iter()
        .map(|rt| {
            let members = rt.type_string.union_members();
            let rewritten: Vec<PhpType> = members
                .iter()
                .map(|member| {
                    open_array_holding_key(member, key_name).unwrap_or_else(|| (*member).clone())
                })
                .collect();
            if rewritten.iter().zip(&members).all(|(new, old)| new == *old) {
                return rt.clone();
            }
            changed = true;
            ResolvedType {
                type_string: PhpType::union(rewritten).with_benevolence_of(&rt.type_string),
                ..rt.clone()
            }
        })
        .collect();
    if changed {
        scope.set(base_var, narrowed);
    }
}

/// `ty`, an array that does not list its keys, as one known to hold
/// `key_name`, or `None` when it is something else or cannot hold the key.
fn open_array_holding_key(ty: &PhpType, key_name: &str) -> Option<PhpType> {
    // `?array{…}` is one member that `union_members()` does not split, and
    // the shape inside it lists its keys.
    if let TypeKind::Nullable(inner) = ty.raw_kind() {
        return open_array_holding_key(inner, key_name).map(PhpType::nullable);
    }
    let index = key_name.parse::<usize>().ok();
    if let Some(unsealed) = ty.as_unsealed_shape() {
        let TypeKind::ArrayShape(entries, _) = unsealed.shape.kind() else {
            return None;
        };
        let keys = crate::php_type::runtime_shape_keys(entries)?;
        if keys.iter().any(|key| key == key_name) {
            return None;
        }
        let mut entries = entries.to_vec();
        if unsealed.shape.is_list_shape() {
            let index = index.filter(|index| *index < PROVEN_LIST_INDEX_LIMIT)?;
            entries.resize(
                index + 1,
                ShapeEntry {
                    key: None,
                    value_type: unsealed.value.clone(),
                    optional: false,
                },
            );
            for entry in &mut entries {
                entry.optional = false;
            }
            return Some(PhpType::unsealed_shape(
                PhpType::list_shape(entries),
                unsealed.key.clone(),
                unsealed.value.clone(),
            ));
        }
        if !key_type_holds(&unsealed.key, key_name) {
            return None;
        }
        entries.push(proven_entry(key_name, unsealed.value.clone()));
        return Some(PhpType::unsealed_shape(
            PhpType::array_shape(entries),
            unsealed.key.clone(),
            unsealed.value.clone(),
        ));
    }
    if !ty.is_array_like() || ty.shape_parts().is_some() || ty.is_named("iterable") {
        return None;
    }
    // A list tagged with the keys it holds already says which ones.
    if matches!(ty.raw_kind(), TypeKind::KeyedList(..)) {
        return None;
    }
    let value = ty.iterable_element_type().unwrap_or_else(PhpType::mixed);
    let is_list = match ty.kind() {
        TypeKind::Named(name) => crate::php_type::is_list_name(name),
        TypeKind::Generic(generic) => crate::php_type::is_list_name(&generic.name),
        _ => false,
    };
    if is_list {
        let index = index.filter(|index| *index < PROVEN_LIST_INDEX_LIMIT)?;
        let entries = (0..=index)
            .map(|_| ShapeEntry {
                key: None,
                value_type: value.clone(),
                optional: false,
            })
            .collect();
        return Some(PhpType::unsealed_shape(
            PhpType::list_shape(entries),
            PhpType::int(),
            value,
        ));
    }
    let key = if ty.has_open_key_domain() {
        PhpType::named(atom("array-key"))
    } else {
        ty.iterable_key_type()
            .unwrap_or_else(|| PhpType::named(atom("array-key")))
    };
    if !key_type_holds(&key, key_name) {
        return None;
    }
    Some(PhpType::unsealed_shape(
        PhpType::array_shape(vec![proven_entry(key_name, value.clone())]),
        key,
        value,
    ))
}

/// Whether an array keyed `key` can hold the key `key_name`.
fn key_type_holds(key: &PhpType, key_name: &str) -> bool {
    let literal = if crate::php_type::is_decimal_int_array_key(key_name) {
        PhpType::literal_int(key_name.to_string())
    } else {
        PhpType::literal_string_value(key_name)
    };
    key.is_mixed() || key.is_array_key() || literal.is_subtype_of(key)
}

/// The required entry `key_name: value`.
fn proven_entry(key_name: &str, value: PhpType) -> ShapeEntry {
    ShapeEntry {
        key: Some(key_name.to_string()),
        value_type: value,
        optional: false,
    }
}

/// Whether `ty` is, or has among its alternatives, a list shape.
fn holds_list_shape(ty: &PhpType) -> bool {
    ty.union_members().iter().any(|m| {
        m.is_list_shape()
            || m.as_unsealed_shape()
                .is_some_and(|unsealed| unsealed.shape.is_list_shape())
    })
}

/// `ty` with every entry of a list shape up to `index` required.
fn require_list_prefix(ty: &PhpType, index: usize) -> PhpType {
    if let Some(unsealed) = ty.as_unsealed_shape() {
        let shape = require_list_prefix(&unsealed.shape, index);
        return PhpType::unsealed_shape(shape, unsealed.key.clone(), unsealed.value.clone());
    }
    match ty.kind() {
        TypeKind::Union(members) => PhpType::union(
            members
                .iter()
                .map(|m| require_list_prefix(m, index))
                .collect(),
        ),
        TypeKind::ArrayShape(entries, _) if ty.is_list_shape() => {
            let required: Vec<ShapeEntry> = entries
                .iter()
                .enumerate()
                .map(|(position, entry)| ShapeEntry {
                    optional: entry.optional && position > index,
                    ..entry.clone()
                })
                .collect();
            PhpType::list_shape(required)
        }
        _ => ty.clone(),
    }
}

/// Drop one optional key from an array shape, once the key is known to be
/// absent.
///
/// A key the shape requires is left alone: the check failing contradicts
/// the shape, which says nothing useful about which entry to keep.
pub(super) fn mark_array_shape_key_absent(base_var: &str, key_name: &str, scope: &mut ScopeState) {
    rewrite_shape_key(base_var, key_name, scope, |entry| {
        if entry.optional {
            None
        } else {
            Some(entry.clone())
        }
    });
    drop_key_literal_from_generic_arrays(base_var, key_name, scope);
}

/// Take the literal `key_name` out of the key type of every generic array
/// `base_var` may be, once the key is known to be missing:
/// `array<0|string, mixed>` without key `0` is `array<string, mixed>`.
fn drop_key_literal_from_generic_arrays(base_var: &str, key_name: &str, scope: &mut ScopeState) {
    fn rewrite(ty: &PhpType, key: &str) -> Option<PhpType> {
        match ty.kind() {
            TypeKind::Union(members) => {
                let rewritten: Vec<Option<PhpType>> =
                    members.iter().map(|member| rewrite(member, key)).collect();
                rewritten.iter().any(Option::is_some).then(|| {
                    PhpType::union(
                        rewritten
                            .into_iter()
                            .zip(members.iter())
                            .map(|(new, old)| new.unwrap_or_else(|| old.clone()))
                            .collect(),
                    )
                })
            }
            TypeKind::Nullable(inner) => rewrite(inner, key).map(PhpType::nullable),
            _ => ty.without_key_literal(key),
        }
    }
    let types = scope.get(base_var);
    if !types
        .iter()
        .any(|rt| rewrite(&rt.type_string, key_name).is_some())
    {
        return;
    }
    let narrowed: Vec<ResolvedType> = types
        .iter()
        .map(|rt| {
            let mut rt = rt.clone();
            if let Some(ty) = rewrite(&rt.type_string, key_name) {
                rt.type_string = ty;
            }
            rt
        })
        .collect();
    scope.set(base_var, narrowed);
}

/// Drop one optional key from an array shape once `isset()` on it failed
/// and its value cannot be `null`: the entry was missing, not `null`.
pub(super) fn drop_shape_key_isset_rejected(
    base_var: &str,
    key_name: &str,
    scope: &mut ScopeState,
) {
    rewrite_shape_key(base_var, key_name, scope, |entry| {
        if entry.optional && certainly_not_null(&entry.value_type) {
            None
        } else {
            Some(entry.clone())
        }
    });
}

/// Whether no value of `ty` is `null`, counting the types that say nothing
/// about it (`mixed`, a template whose bound allows it) as allowing it.
pub(super) fn certainly_not_null(ty: &PhpType) -> bool {
    if let Some((_, bound)) = ty.as_template_param() {
        return certainly_not_null(bound);
    }
    match ty.kind() {
        TypeKind::Union(members) => members.iter().all(certainly_not_null),
        TypeKind::Benevolent(inner) => certainly_not_null(inner),
        TypeKind::Nullable(_) | TypeKind::Conditional(_) | TypeKind::Raw(_) => false,
        TypeKind::Named(name) => !matches!(
            name.to_ascii_lowercase().as_str(),
            "null" | "mixed" | "void"
        ),
        _ => !ty.accepts_null(),
    }
}

/// Carry what a condition proved about an offset (`$x["k"]`) into the
/// entry the array's shape holds for it.
///
/// `is_int($x['k'])` narrows the offset's own key, but a read of `$x` still
/// showed the entry's old type: the offset and the shape it lives in were
/// two records of one value, and only one of them was told.  Only a proof
/// the entry's type admits is written, so a check the shape contradicts
/// leaves the shape to say so.
pub(super) fn write_offset_narrowing_into_shapes(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    for key in collect_condition_property_keys(condition) {
        write_offset_into_enclosing_shapes(&key, scope, ctx);
    }
}

/// [`write_offset_key_into_shapes`] for the offset `key` (`$a["k"]["j"]`)
/// and every offset it is read through (`$a["k"]`), innermost first, so a
/// proof about an entry nested in an array's entries reaches the array
/// itself. Each enclosing array is brought into the scope first, which a
/// property holding it is not until something reads it.
pub(crate) fn write_offset_into_enclosing_shapes(
    key: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut element = key;
    while let Some((outer, _)) = condition_facts::split_trailing_bracket(element) {
        seed_synthetic_key_if_needed(outer, scope, ctx);
        // An offset of `null` reads `null`, so an entry proven not to be
        // `null` was read from something that is not `null` either.
        let types = scope.get(element);
        if !types.is_empty() && !types.iter().any(|rt| rt.type_string.accepts_null()) {
            strip_null_from_scope(outer, scope, ctx);
        }
        write_offset_key_into_shapes(element, scope);
        element = outer;
    }
}

/// Write what a check found in the entry `key` reads into the shapes that
/// hold it, where it contradicts what a docblock declares for the entry.
///
/// Unlike a refinement, the value found is none the declared entry allows,
/// so it replaces the entry in every shape rather than ruling shapes out.
pub(crate) fn correct_entry_in_shapes(key: &str, scope: &mut ScopeState, ctx: &ForwardWalkCtx<'_>) {
    let mut element = key;
    while let Some((outer, segment)) = condition_facts::split_trailing_bracket(element) {
        let Some(literal) = segment
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
        else {
            return;
        };
        seed_synthetic_key_if_needed(outer, scope, ctx);
        let found = ResolvedType::types_joined(scope.get(element));
        rewrite_shape_key(outer, literal, scope, |entry| {
            Some(ShapeEntry {
                value_type: found.clone(),
                optional: false,
                ..entry.clone()
            })
        });
        element = outer;
    }
}

/// [`write_offset_narrowing_into_shapes`] for one offset key
/// (`$x["k"]`), whatever narrowed it.
///
/// A union of shapes that the entry tells apart (the tagged-union idiom
/// `array{type: 'a', …}|array{type: 'b', …}`) also loses every member whose
/// entry cannot hold the narrowed value, so the branch sees only the
/// shapes the check left possible.
fn write_offset_key_into_shapes(key: &str, scope: &mut ScopeState) {
    let Some((base, segment)) = condition_facts::split_trailing_bracket(key) else {
        return;
    };
    let types = scope.get(key);
    if types.is_empty() || !scope.contains(base) {
        return;
    }
    let narrowed = ResolvedType::types_joined(types);
    let Some(literal) = segment
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        // An offset named by an expression (`$x[$i]`) is one of the
        // entries, so only a shape none of whose entries can hold the
        // value is ruled out, and no single entry can be rewritten.
        discard_shapes_excluding(base, None, &narrowed, scope);
        return;
    };
    discard_shapes_excluding(base, Some(literal), &narrowed, scope);

    let is_refinement = |entry: &ShapeEntry| {
        entry.value_type != narrowed && narrowed.is_subtype_of(&entry.value_type)
    };
    // Reading a missing key gives `null`, so a proof that rules `null` out
    // (`is_int($x['k'])`) also proves the key is there.
    let proves_present = |entry: &ShapeEntry| {
        entry.optional && !narrowed.accepts_null() && narrowed.is_subtype_of(&entry.value_type)
    };
    let refines_an_entry = scope.get(base).iter().any(|rt| {
        rt.type_string.union_members().into_iter().any(|shape| {
            shape_entry_at(shape, literal).is_some_and(|e| is_refinement(e) || proves_present(e))
        })
    });
    if !refines_an_entry {
        return;
    }
    rewrite_shape_key(base, literal, scope, |entry| {
        let mut entry = entry.clone();
        if proves_present(&entry) {
            entry.optional = false;
        }
        if is_refinement(&entry) {
            entry.value_type = narrowed.clone();
        }
        Some(entry)
    });
}

/// Drop the shapes in `base_var`'s union whose entry under `key` cannot
/// hold any value of `narrowed`. With no `key` (an offset named by an
/// expression), a shape is dropped only when no entry it may hold can.
///
/// Only scalars and objects are decided, on both sides: values of different
/// scalar kinds never meet, no object is a scalar, and whether a literal
/// fits a scalar type is exact, while two class or template types can share
/// values neither names (and two string refinements can overlap without
/// either containing the other).  A proof every member contradicts leaves
/// the union alone, since the branch that sees it cannot run.
fn discard_shapes_excluding(
    base_var: &str,
    key: Option<&str>,
    narrowed: &PhpType,
    scope: &mut ScopeState,
) {
    let proved: Vec<&PhpType> = narrowed.union_members();
    if !proved.iter().all(|m| ValueKind::of(m).is_some()) {
        return;
    }
    // Reading a key the array lacks gives `null`.
    let proves_null = proved.iter().any(|p| p.is_null());
    let excludes_value = |held: &PhpType| {
        let held = held.union_members();
        held.iter().all(|m| ValueKind::of(m).is_some())
            && proved
                .iter()
                .all(|p| held.iter().all(|h| values_are_disjoint(p, h)))
    };
    let excludes = |shape: &PhpType| match key {
        Some(key) => shape_entry_at(shape, key).is_some_and(|entry| {
            !(entry.optional && proves_null) && excludes_value(&entry.value_type)
        }),
        None => {
            let Some(parts) = shape.shape_parts() else {
                return false;
            };
            !proves_null
                && parts.tail.is_none_or(|(_, value)| excludes_value(value))
                && parts.entries.iter().all(|e| excludes_value(&e.value_type))
        }
    };

    let types = scope.get(base_var);
    let mut changed = false;
    let mut kept: Vec<ResolvedType> = Vec::with_capacity(types.len());
    for rt in types {
        let members = rt.type_string.union_members();
        let mut surviving: Vec<PhpType> = members
            .iter()
            .filter(|m| !excludes(m))
            .map(|m| (*m).clone())
            .collect();
        if surviving.len() == members.len() {
            kept.push(rt.clone());
            continue;
        }
        changed = true;
        if surviving.is_empty() {
            continue;
        }
        let type_string = if surviving.len() == 1 {
            surviving.swap_remove(0)
        } else {
            PhpType::union(surviving).with_benevolence_of(&rt.type_string)
        };
        kept.push(ResolvedType {
            type_string,
            ..rt.clone()
        });
    }
    if changed && !kept.is_empty() {
        scope.set(base_var, kept);
    }
}

/// The kind of value a type's values all are, when they are all one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueKind {
    Int,
    Float,
    String,
    Bool,
    Null,
    Object,
}

impl ValueKind {
    /// `None` for anything but a plain keyword, a literal, an integer
    /// range or an object type: a `class-string<Foo>` is a string, but
    /// whether a literal names that class is not something comparing the
    /// two can tell.
    fn of(ty: &PhpType) -> Option<ValueKind> {
        // `is_object_like()` takes any name it does not know as a class.
        if ty.is_mixed() || ty.is_named("non-empty-mixed") {
            return None;
        }
        if let TypeKind::Intersection(members) = ty.kind() {
            return members
                .iter()
                .any(|m| ValueKind::of(m) == Some(ValueKind::Object))
                .then_some(ValueKind::Object);
        }
        if !matches!(ty.kind(), TypeKind::Nullable(_)) && ty.is_object_like() {
            return Some(ValueKind::Object);
        }
        if !matches!(
            ty.kind(),
            TypeKind::Named(_) | TypeKind::Literal(_) | TypeKind::IntRange(..)
        ) {
            None
        } else if ty.is_null() {
            Some(ValueKind::Null)
        } else if ty.is_bool() || ty.is_true() || ty.is_false() {
            Some(ValueKind::Bool)
        } else if ty.is_int_subtype() {
            Some(ValueKind::Int)
        } else if ty.is_float_subtype() {
            Some(ValueKind::Float)
        } else if ty.is_string_subtype() {
            Some(ValueKind::String)
        } else {
            None
        }
    }
}

/// Whether two types [`ValueKind`] classifies share no value.
fn values_are_disjoint(a: &PhpType, b: &PhpType) -> bool {
    let kind = ValueKind::of(a);
    if kind != ValueKind::of(b) {
        return true;
    }
    if kind == Some(ValueKind::Object) {
        return false;
    }
    let exact =
        |t: &PhpType| t.as_literal().is_some() || t.is_true() || t.is_false() || t.is_null();
    match (exact(a), exact(b)) {
        (true, true) => a != b,
        (true, false) => !a.is_subtype_of(b),
        (false, true) => !b.is_subtype_of(a),
        (false, false) => false,
    }
}

/// The entry the shape `ty` holds under the runtime key `key`.
pub(crate) fn shape_entry_at<'t>(ty: &'t PhpType, key: &str) -> Option<&'t ShapeEntry> {
    // The entries an unsealed shape lists are as much its own as a sealed
    // shape's are.
    let entries = ty.shape_parts()?.entries;
    let runtime_keys = crate::php_type::runtime_shape_keys(entries)?;
    runtime_keys
        .iter()
        .position(|k| k == key)
        .map(|index| &entries[index])
}

/// Rewrite the entry an array shape holds under one runtime key, through
/// every nullable and union layer of the scope's type for `base_var`.
///
/// `rewrite` returning `None` drops the entry.
fn rewrite_shape_key(
    base_var: &str,
    key_name: &str,
    scope: &mut ScopeState,
    rewrite: impl Fn(&ShapeEntry) -> Option<ShapeEntry>,
) {
    let types = scope.get(base_var).to_vec();
    if types.is_empty() {
        return;
    }
    let narrowed: Vec<ResolvedType> = types
        .into_iter()
        .map(|mut rt| {
            rt.type_string = rewrite_shape_key_in(&rt.type_string, key_name, &rewrite);
            rt
        })
        .collect();
    scope.set(base_var, narrowed);
}

/// [`rewrite_shape_key`] over a type rather than a variable's.
pub(crate) fn rewrite_shape_key_in(
    ty: &PhpType,
    key: &str,
    rewrite: &impl Fn(&ShapeEntry) -> Option<ShapeEntry>,
) -> PhpType {
    // `kind()` reads an unsealed shape as the array it widens to, which
    // lists no entries to rewrite.
    if let Some(unsealed) = ty.as_unsealed_shape() {
        let shape = rewrite_shape_key_in(&unsealed.shape, key, rewrite);
        return PhpType::unsealed_shape(shape, unsealed.key.clone(), unsealed.value.clone());
    }
    match ty.kind() {
        TypeKind::ArrayShape(entries, _) => {
            // A positional entry occupies the index it was appended at, so
            // `array{1, 2?}` holds its optional entry under key `1`.
            let runtime_keys = crate::php_type::runtime_shape_keys(entries);
            let mut new_entries: Vec<ShapeEntry> = Vec::with_capacity(entries.len());
            let mut dropped = false;
            for (i, e) in entries.iter().enumerate() {
                let entry_key = match &runtime_keys {
                    Some(keys) => Some(keys[i].as_str()),
                    None => e.key.as_deref(),
                };
                if entry_key != Some(key) {
                    new_entries.push(e.clone());
                } else if let Some(replaced) = rewrite(e) {
                    new_entries.push(replaced);
                } else {
                    dropped = true;
                }
            }
            // Dropping an entry must not move the positional entries after
            // it to a different index, so every survivor keeps its key.
            if dropped && let Some(keys) = &runtime_keys {
                let mut kept = keys.iter().filter(|k| k.as_str() != key);
                for entry in &mut new_entries {
                    if let Some(k) = kept.next() {
                        entry.key.get_or_insert_with(|| k.clone());
                    }
                }
            }
            // An entry rewritten in place keeps a list a list.
            if ty.is_list_shape() && !dropped {
                PhpType::list_shape(new_entries)
            } else {
                PhpType::array_shape(new_entries)
            }
        }
        TypeKind::Nullable(inner) => PhpType::nullable(rewrite_shape_key_in(inner, key, rewrite)),
        TypeKind::Union(members) => PhpType::union(
            members
                .iter()
                .map(|m| rewrite_shape_key_in(m, key, rewrite))
                .collect(),
        )
        .with_benevolence_of(ty),
        other => other.clone().into(),
    }
}

/// Apply one `@phpstan-assert-if-true` / `-if-false` conclusion to the
/// scope entry for `target`.
///
/// `target` is a scope key rather than a plain variable name: an
/// assertion whose subject is written `$this->getClassReflection()`
/// resolves to a member path off the receiver, which the scope tracks
/// under its own key once it has been seeded.
///
/// A class-named assertion narrows through the `instanceof` machinery. A
/// scalar or pseudo-type one (`!null`, `string`, `array` — PHPUnit's
/// `assertIsString` and every `!null` promise) names no class at all, so
/// that machinery would exclude nothing and include nothing; those are
/// routed through the same type guards the matching `is_*()` check uses.
pub(super) fn apply_assertion_to_key(
    target: &str,
    asserted_type: &PhpType,
    should_exclude: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
) {
    seed_synthetic_key_if_needed(target, scope, ctx);
    // An exclusion rules the type out of a subject that could be anything,
    // which then says what it is not.
    if should_exclude && subtract_from_mixed_in_scope(target, asserted_type, scope) {
        return;
    }
    let mut results = scope.get(target).to_vec();
    if results.is_empty() {
        // A subject with no type yet takes the one the tag promises, the
        // way an `instanceof` gives an untyped variable its class.  An
        // exclusion of a subject not even known to be untyped has nothing
        // to rule out.
        if should_exclude {
            return;
        }
        if condition_facts::scalar_inclusion_guard_kind(asserted_type).is_some() {
            results.push(ResolvedType::from_type_string(asserted_type.clone()));
        } else if condition_facts::asserted_alternatives(asserted_type).len() > 1 {
            results = ctx.resolved_types_for(asserted_type.clone());
        } else {
            let var_ctx = build_var_ctx(target, ctx, scope_resolver);
            condition_facts::include_instance_of(asserted_type, false, &var_ctx, &mut results);
        }
        scope.set(target, results);
        write_offset_into_enclosing_shapes(target, scope, ctx);
        return;
    }

    let exhaustible = narrow_to_assertion(
        target,
        &mut results,
        asserted_type,
        should_exclude,
        ctx,
        scope_resolver,
    );
    let native = narrow_native_bound(target, scope, ctx, |native| {
        narrow_to_assertion(
            target,
            native,
            asserted_type,
            should_exclude,
            ctx,
            scope_resolver,
        );
    });
    let null_passes = should_exclude != asserted_type.accepts_null();
    if !null_passes {
        scope.prove_offset(target);
    }
    if !results.is_empty() {
        scope.set(target, results);
        write_offset_into_enclosing_shapes(target, scope, ctx);
    } else if exhaustible {
        match native {
            // An assertion that contradicts a type only a docblock declares
            // finds the docblock wrong, as a type guard does.
            Some(native) if !should_exclude || !null_passes => {
                contradict_docblock(target, native, scope, ctx);
            }
            _ if should_exclude && null_passes => {
                mark_exhausted_unless_missing(target, scope);
            }
            _ => mark_exhausted(target, scope),
        }
    }
}

/// Narrow `results`, the types of the subject at `target`, to what an
/// assertion of `asserted_type` (ruled out when `should_exclude`) leaves.
///
/// Returns whether an empty outcome is a proof that nothing survived,
/// rather than a check the machinery could not apply.
///
/// A positive assertion of a union (`?Dog`, `Dog|int`) holds when the value
/// is any one of its alternatives, so each alternative narrows a copy of
/// the subject on its own and the outcomes join: `Dog|Cat|null` asserted
/// `?Dog` keeps the `Dog` and the `null`. An alternative the subject could
/// never hold contributes nothing, since narrowing to it alone would
/// replace the subject with it: a `Dog` asserted `string|null` (PHPUnit's
/// `assertSame($row['k'] ?? null, $dog)`) must not become `null`. A union
/// of string and int refinements is the exception, refined member-wise
/// below.
pub(crate) fn narrow_to_assertion(
    target: &str,
    results: &mut Vec<ResolvedType>,
    asserted_type: &PhpType,
    should_exclude: bool,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
) -> bool {
    if should_exclude {
        for rt in results.iter_mut() {
            if let Some(left) = rt.type_string.mixed_without(asserted_type) {
                rt.replace_type(left);
            }
        }
    }
    if !should_exclude && !is_scalar_refinement(asserted_type) {
        let alternatives = condition_facts::asserted_alternatives(asserted_type);
        if alternatives.len() > 1 {
            // Any value at all satisfies a union that admits `mixed`.
            if alternatives.iter().any(PhpType::is_mixed) {
                return false;
            }
            let held: Vec<&PhpType> = alternatives
                .iter()
                .filter(|alternative| {
                    let alternative = [ResolvedType::from_type_string((*alternative).clone())];
                    !types_are_disjoint(results, &alternative)
                })
                .collect();
            // An assertion the subject contradicts outright describes a path
            // that never runs, where the subject holds nothing.
            if held.is_empty() {
                results.clear();
                return true;
            }
            let mut kept: Vec<ResolvedType> = Vec::new();
            let mut exhaustible = true;
            for alternative in held {
                let mut narrowed = results.clone();
                exhaustible &= narrow_to_assertion(
                    target,
                    &mut narrowed,
                    alternative,
                    false,
                    ctx,
                    scope_resolver,
                );
                for rt in narrowed {
                    ResolvedType::push_unique(&mut kept, rt);
                }
            }
            *results = kept;
            return exhaustible;
        }
    }

    if condition_facts::is_array_refinement(asserted_type) {
        refine_array_members(results, asserted_type, should_exclude, ctx);
        return true;
    }

    // Only a check that names no class proves nothing survived it.  A
    // class exclusion ignores type arguments, so ruling out
    // `ReflectionClass<Picture>` empties a `ReflectionClass<object>` the
    // check never contradicted, and a class inclusion comes back empty
    // when the loader cannot find the class.
    let mut exhaustible = false;
    // A literal or `class-string` that refines a string or int is left to
    // the member-wise refinement below, which keeps `class-string` itself
    // rather than widening it to `string`.
    let guard_kind = if should_exclude || is_scalar_refinement(asserted_type) {
        condition_facts::scalar_assert_guard_kind(asserted_type)
    } else {
        condition_facts::scalar_inclusion_guard_kind(asserted_type)
    };
    if let Some(kind) = guard_kind {
        exhaustible = true;
        if should_exclude {
            condition_facts::apply_type_guard_exclusion(kind, results, Some(ctx.file.class_loader));
        } else {
            condition_facts::apply_type_guard_inclusion(kind, results, Some(ctx.file.class_loader));
            condition_facts::narrow_to_asserted_value(asserted_type, results);
        }
    } else if should_exclude && (asserted_type.is_false() || asserted_type.is_true()) {
        // `!false` names neither a class nor a guard: it drops the one
        // value, and a `bool` keeps the other.
        exhaustible = true;
        let (ruled_out, remaining): (fn(&PhpType) -> bool, _) = if asserted_type.is_false() {
            (PhpType::is_false, PhpType::true_())
        } else {
            (PhpType::is_true, PhpType::false_())
        };
        results.retain_mut(|rt| {
            let members = rt.type_string.union_members();
            let mut kept: Vec<PhpType> = Vec::with_capacity(members.len());
            let mut changed = false;
            for member in members {
                // A `?bool` member holds `null` too, so only bare keywords
                // are split here.
                let named = matches!(member.kind(), TypeKind::Named(_));
                if named && ruled_out(member) {
                    changed = true;
                } else if named && member.is_bool() {
                    changed = true;
                    kept.push(remaining.clone());
                } else {
                    kept.push(member.clone());
                }
            }
            if !changed {
                return true;
            }
            match kept.len() {
                0 => false,
                1 => {
                    rt.replace_type(kept.into_iter().next().unwrap_or_else(PhpType::mixed));
                    true
                }
                _ => {
                    rt.replace_type(PhpType::union(kept));
                    true
                }
            }
        });
    } else if should_exclude && matches!(asserted_type.kind(), TypeKind::Union(_)) {
        // Ruling out a union rules out every member, so each one narrows on
        // its own.  That is what lets `!=null|''` (Laravel's `filled()`)
        // strip the null: the whole union names no class, so handing it to
        // the class machinery below resolved nothing and narrowed nothing.
        //
        // Only exclusion decomposes this way.  Narrowing *to* each member in
        // turn would leave the subject as the last member alone rather than
        // the union, so an included union stays whole.
        let var_ctx = build_var_ctx(target, ctx, scope_resolver);
        for member in asserted_type.union_members() {
            if let Some(kind) = condition_facts::scalar_assert_guard_kind(member) {
                condition_facts::apply_type_guard_exclusion(
                    kind,
                    results,
                    Some(ctx.file.class_loader),
                );
            } else {
                condition_facts::exclude_instance_of(member, false, &var_ctx, results);
            }
        }
    } else if !should_exclude && is_scalar_refinement(asserted_type) {
        // `@phpstan-assert class-string $name` on a `string` names no class
        // to narrow to: it refines the scalar the subject already holds.
        //
        // An asserted union refines each member by every alternative on its
        // own: an `int` asserted `positive-int|string` is a `positive-int`,
        // though it is not inside the union and the union is not inside it.
        exhaustible = true;
        let alternatives = asserted_type.union_members();
        let refine = |member: &PhpType, alternative: &PhpType| {
            if member.is_subtype_of(alternative) {
                Some(member.clone())
            } else if member.is_mixed() || alternative.is_subtype_of(member) {
                Some(alternative.clone())
            } else if member.is_named_ci("non-empty-mixed") {
                // Any truthy value: a `non-empty-string` it turns out to be
                // is not `'0'`, and one it cannot be (`''`) drops out.
                truthy_part(alternative)
            } else if is_value_refinement(member) && is_value_refinement(alternative) {
                // Neither refinement implies the other, but they overlap: a
                // `lowercase-string` asserted `non-falsy-string` is both.
                let parts = member
                    .intersection_members()
                    .into_iter()
                    .chain(alternative.intersection_members())
                    .cloned()
                    .collect();
                Some(PhpType::intersection(parts).simplified())
            } else {
                None
            }
        };
        results.retain_mut(|rt| {
            let mut kept: Vec<PhpType> = Vec::new();
            for member in rt.type_string.union_members() {
                // A member inside the whole union is kept as it is, rather
                // than once for each alternative it falls under.
                if member.is_subtype_of(asserted_type) {
                    if !kept.contains(member) {
                        kept.push(member.clone());
                    }
                    continue;
                }
                for alternative in &alternatives {
                    if let Some(refined) = refine(member, alternative)
                        && !kept.contains(&refined)
                    {
                        kept.push(refined);
                    }
                }
            }
            match kept.len() {
                0 => false,
                1 => {
                    rt.replace_type(kept.into_iter().next().unwrap_or_else(PhpType::mixed));
                    true
                }
                _ => {
                    rt.replace_type(PhpType::union(kept));
                    true
                }
            }
        });
    } else {
        let var_ctx = build_var_ctx(target, ctx, scope_resolver);
        if should_exclude {
            condition_facts::exclude_instance_of(asserted_type, false, &var_ctx, results);
        } else {
            // A subject no instance of the asserted class could be (two
            // unrelated classes, one of them final) holds nothing on the
            // path the assertion describes.
            let checked = condition_facts::resolve_narrowing_target(asserted_type, &var_ctx);
            if checked.len() == 1
                && condition_facts::instance_check_rules_out_all(
                    results,
                    checked.iter().map(|c| &**c),
                    false,
                    ctx.file.class_loader,
                )
            {
                results.clear();
                return true;
            }
            // A class that cannot be loaded is still a name to narrow to.
            if checked.is_empty() {
                condition_facts::include_instance_of(asserted_type, false, &var_ctx, results);
                return exhaustible;
            }
            // A class the subject's one class does not implement is kept
            // beside it, which is the value being both: `Mapping` asserted
            // `ManyToMany` is `Mapping&ManyToMany`, not a choice of the two.
            let before = results.len();
            ResolvedType::apply_narrowing(results, |classes| {
                condition_facts::apply_instanceof_inclusion(asserted_type, false, &var_ctx, classes)
            });
            if before <= 1 && results.len() > before {
                ResolvedType::tag_as_intersection(results);
            }
            narrow_type_arguments(asserted_type, results, ctx);
        }
    }
    exhaustible
}

/// Whether `ty` is a narrower form of `string` or `int` (`class-string`,
/// `non-empty-string`, `positive-int`, a literal), which an assertion
/// applies by refining the subject's scalar rather than naming a class.
fn is_scalar_refinement(ty: &PhpType) -> bool {
    let string = PhpType::string();
    let int = PhpType::int();
    ty != &string
        && ty != &int
        && ty
            .union_members()
            .iter()
            .all(|member| member.is_subtype_of(&string) || member.is_subtype_of(&int))
}

/// Apply an assertion of a refined array type to the subject's members.
///
/// Inclusion keeps the arrays and replaces any the assertion is narrower
/// than with the asserted type: `array<mixed>` asserted `list<string>` is
/// a `list<string>`, and `array<int>` asserted `non-empty-array` is a
/// `non-empty-array<int>`.  Exclusion drops only the members wholly inside
/// the asserted type, since a value outside `list<string>` can still be
/// some other array.
///
/// An asserted `iterable<…>` keeps the subject's `Traversable` members as
/// well, and narrows the entries of its arrays and iterables to the ones
/// it promises: `array<object>` asserted `iterable<stdClass>` is an
/// `array<stdClass>`.
fn refine_array_members(
    results: &mut Vec<ResolvedType>,
    asserted: &PhpType,
    exclude: bool,
    ctx: &ForwardWalkCtx<'_>,
) {
    let is_array = |ty: &PhpType| {
        condition_facts::scalar_assert_guard_kind(ty) == Some(condition_facts::TypeGuardKind::Array)
    };
    // The array an asserted `iterable<…>` admits, which an array member
    // meets entry by entry.  Its keys are the iterable's, where it names
    // keys an array can have.
    let iterable_entries = (!is_array(asserted)).then(|| {
        let value = asserted
            .iterable_element_type()
            .unwrap_or_else(PhpType::mixed);
        let key = asserted.iterable_key_type().filter(|key| !key.is_mixed());
        (key, value)
    });
    let asserted_array = iterable_entries.as_ref().map(|(key, value)| match key {
        Some(key) => PhpType::generic_array(key.clone(), value.clone()),
        None => PhpType::generic_array_val(value.clone()),
    });
    // Ruling out an array type that holds `[]` rules `[]` out with it, so
    // what is left of an array has an entry: an `array<mixed>` that is not
    // a `string[]` is a `non-empty-array<mixed>`.
    let rules_out_empty = exclude && PhpType::array_shape(Vec::new()).is_subtype_of(asserted);
    let entries_of = |ty: &PhpType| {
        [ResolvedType::from_type_string(
            ty.iterable_element_type().unwrap_or_else(PhpType::mixed),
        )]
    };
    let asserted_entries = entries_of(asserted);
    let had_types = !results.is_empty();
    results.retain_mut(|rt| {
        let kept: Vec<PhpType> = rt
            .type_string
            .union_members()
            .into_iter()
            .filter_map(|member| {
                // Read as the arrays they widen to, an unsealed shape and a
                // generic array would each hold the other.
                if !exclude
                    && let Some(shared) =
                        crate::type_engine::type_ops::conditional::meet_unsealed_shape(
                            member,
                            asserted,
                            ctx.file.class_loader,
                        )
                {
                    return shared;
                }
                let inside = member.is_subtype_of(asserted);
                if exclude {
                    if inside {
                        return None;
                    }
                    // An array whose entries the asserted type could never
                    // hold shares only `[]` with it, and is left whole the
                    // way PHPStan leaves it: tags that split a value by its
                    // element type (`-if-true string[]` beside `-if-false
                    // int[]`) say nothing about the empty array.
                    let shares_entries =
                        || !types_are_disjoint(&entries_of(member), &asserted_entries);
                    return Some(if rules_out_empty && is_array(member) && shares_entries() {
                        member.non_empty_array_form()
                    } else {
                        member.clone()
                    });
                }
                if inside {
                    return Some(member.clone());
                }
                // An `iterable` meets an array through its array half,
                // entry by entry: `iterable<Reader>` that is an
                // `array<Writer>` holds `Reader&Writer`, not just `Writer`.
                if is_array(asserted)
                    && let Some(split) = member.split_iterable()
                    && let Some(met) = split.union_members().into_iter().find_map(|half| {
                        crate::type_engine::type_ops::conditional::meet_arrays(
                            half,
                            asserted,
                            ctx.file.class_loader,
                        )
                        .flatten()
                    })
                {
                    return Some(met);
                }
                if member.is_mixed() || asserted.is_subtype_of(member) {
                    Some(asserted.clone())
                } else if is_array(member) {
                    // Two arrays that overlap without either containing the
                    // other hold the values both allow, entry by entry for
                    // two shapes.  Arrays whose overlap is not spelled that
                    // way (a shape against a generic array) keep the
                    // subject's own type.
                    use crate::type_engine::type_ops::conditional::{meet_arrays, meet_shapes};
                    let loader = ctx.file.class_loader;
                    let asserted = asserted_array.as_ref().unwrap_or(asserted);
                    Some(
                        meet_arrays(member, asserted, loader)
                            .or_else(|| meet_shapes(member, asserted, loader))
                            .flatten()
                            .unwrap_or_else(|| member.clone()),
                    )
                } else if let Some((key, value)) = &iterable_entries
                    && condition_facts::guard_outcome_possible(
                        member,
                        condition_facts::TypeGuardKind::Iterable,
                        true,
                        Some(ctx.file.class_loader),
                    )
                {
                    Some(meet_iterable(member, key.as_ref(), value, ctx))
                } else {
                    None
                }
            })
            .collect();
        if kept.is_empty() {
            return false;
        }
        let mut kept = kept;
        kept.dedup();
        rt.replace_type(if kept.len() == 1 {
            kept.pop().unwrap_or_else(PhpType::mixed)
        } else {
            PhpType::union(kept)
        });
        true
    });
    // An inclusion every member contradicts trusts the check over the
    // static type, the way the `is_array()` guard does.
    if !exclude && had_types && results.is_empty() {
        results.push(ResolvedType::from_type_string(asserted.clone()));
    }
}

/// What is left of `member`, an iterable that is not an array, once it is
/// known to hold values of `value` (under keys of `key`, where the
/// assertion names them).
///
/// An `iterable<…>` holds what both allow.  A `Traversable` class keeps its
/// own type, whose arguments say what it holds only through the class's
/// templates.
fn meet_iterable(
    member: &PhpType,
    key: Option<&PhpType>,
    value: &PhpType,
    ctx: &ForwardWalkCtx<'_>,
) -> PhpType {
    let is_iterable = matches!(
        member.kind(),
        TypeKind::Generic(generic) if generic.name.eq_ignore_ascii_case("iterable")
    );
    if !is_iterable {
        return member.clone();
    }
    use crate::type_engine::type_ops::conditional::meet_values;
    let loader = ctx.file.class_loader;
    let meet = |own: Option<PhpType>, asserted: Option<&PhpType>| match (own, asserted) {
        (Some(own), Some(asserted)) => {
            Some(meet_values(&own, asserted, loader).unwrap_or_else(|| asserted.clone()))
        }
        (own, asserted) => own.or_else(|| asserted.cloned()),
    };
    let value = meet(member.iterable_element_type(), Some(value)).unwrap_or_else(PhpType::mixed);
    let args = match meet(member.iterable_key_type(), key) {
        Some(key) => vec![key, value],
        None => vec![value],
    };
    PhpType::generic("iterable", args)
}

/// Give entries of the asserted class the type arguments the assertion
/// names, where those are narrower than the entry's own.
///
/// A class-level check keeps an entry that is already the asserted class,
/// so `ReflectionClass<object>` stayed as it was under an assertion that
/// it is a `ReflectionClass<Picture>`.  The arguments are the part the
/// assertion adds, and an argument it names that does not fit inside the
/// entry's leaves the entry alone.
fn narrow_type_arguments(
    asserted_type: &PhpType,
    results: &mut [ResolvedType],
    ctx: &ForwardWalkCtx<'_>,
) {
    let TypeKind::Generic(asserted) = asserted_type.kind() else {
        return;
    };
    let mut replacement: Option<Vec<ResolvedType>> = None;
    for rt in results.iter_mut() {
        let Some(class) = rt.class_info.as_ref() else {
            continue;
        };
        if !class
            .fqn()
            .eq_ignore_ascii_case(asserted.name.trim_start_matches('\\'))
        {
            continue;
        }
        let narrower = match rt.type_string.kind() {
            // The bare class an `instanceof` narrowed to (`Ok` out of a
            // `Result<int, string>`) says nothing about its arguments.
            TypeKind::Named(_) => true,
            TypeKind::Generic(current) => {
                current.args.len() == asserted.args.len()
                    && asserted
                        .args
                        .iter()
                        .zip(&current.args)
                        .all(|(a, c)| {
                            c.is_mixed()
                                || c.is_object()
                                || a.is_subtype_of(c)
                                // `BackedEnum` within `UnitEnum` takes the
                                // class hierarchy to see.
                                || crate::type_engine::type_ops::conditional::condition_holds_for_type(
                                    a,
                                    c,
                                    ctx.file.class_loader,
                                ) == Some(true)
                        })
                    && asserted.args != current.args
            }
            _ => false,
        };
        if !narrower {
            continue;
        }
        let replaced =
            replacement.get_or_insert_with(|| ctx.resolved_types_for(asserted_type.clone()));
        if let Some(first) = replaced.first() {
            *rt = first.clone();
        }
    }
}
