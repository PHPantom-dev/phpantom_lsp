//! The arrays `array_fill()`, `array_fill_keys()`, `array_combine()` and
//! `array_pad()` build from keys and values.

use crate::php_type::{KeyOrder, LiteralValue, PhpType, ShapeEntry, TypeKind, canonical_int_key};

use super::{
    ArrayFuncArgs, generic_array_parts, literal_array_key, position_slots, shape_with_implicit_keys,
};

/// `array_pad($array, $length, $value)`: the array with `$value` added as
/// needed, under new int keys. A length other than zero always leaves an
/// entry.
pub(super) fn array_pad_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let input = args.arg_raw_type(0)?;
    let pad = args.arg_raw_type(2)?;
    let (form, key, value) = generic_array_parts(&input.generalized_array())?;
    let non_zero = args.arg_raw_type(1).is_some_and(|length| {
        length
            .union_members()
            .into_iter()
            .all(|member| member.is_subtype_of(&PhpType::parse("positive-int|negative-int")))
    });
    let value = PhpType::join_runtime_value_types(vec![value, pad]);
    let non_empty = form.is_non_empty() || non_zero;
    if form.is_list() {
        return Some(PhpType::generic(form.name(non_empty), vec![value]));
    }
    let key = key.unwrap_or_else(|| PhpType::union(vec![PhpType::int(), PhpType::string()]));
    let key = PhpType::join_runtime_value_types(vec![key, PhpType::int()]);
    Some(PhpType::generic(form.name(non_empty), vec![key, value]))
}

/// How many alternative pairs of shapes `array_combine()` folds before it
/// falls back to the arrays' element types.
const MAX_COMBINED_SHAPES: usize = 16;

/// `array_combine($keys, $values)`: each value under the key at the same
/// position.
///
/// Two constant arrays give a shape for every pair of their alternatives
/// whose lengths agree; PHP throws a `ValueError` for any other pair, so
/// none agreeing gives `never`. Anything else gives an array keyed by what
/// `$keys` holds.
pub(super) fn array_combine_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let keys = args.arg_raw_type(0)?;
    let values = args.arg_raw_type(1)?;
    if keys.is_mixed() || values.is_mixed() {
        return Some(PhpType::array());
    }
    let shape_entries = |ty: &PhpType| -> Option<Vec<Vec<ShapeEntry>>> {
        ty.union_members()
            .into_iter()
            .map(|member| match member.kind() {
                TypeKind::ArrayShape(entries, order) if entries.iter().all(|e| !e.optional) => {
                    // The keys and values pair up by position.
                    Some(match order {
                        KeyOrder::Listed => entries.to_vec(),
                        KeyOrder::Unknown => {
                            position_slots(entries, |entry| entry.value_type.clone())
                        }
                    })
                }
                _ => None,
            })
            .collect()
    };
    if let (Some(key_shapes), Some(value_shapes)) = (shape_entries(&keys), shape_entries(&values))
        && key_shapes.len() * value_shapes.len() <= MAX_COMBINED_SHAPES
        && let Some(combined) = combine_shapes(&key_shapes, &value_shapes, args)
    {
        return Some(combined);
    }
    let key = fill_key_type(&keys.iterable_element_type()?, args)?;
    if key.is_never() {
        return None;
    }
    let value = values.iterable_element_type()?;
    let name = if keys.is_provably_non_empty() {
        "non-empty-array"
    } else {
        "array"
    };
    Some(PhpType::generic(name, vec![key, value]))
}

/// One shape per pair of key and value alternatives of the same length, or
/// `None` when a key cannot be read as one literal. A pair with a key that
/// cannot be converted to one (an object without `__toString()`) throws,
/// and contributes nothing.
fn combine_shapes(
    key_shapes: &[Vec<ShapeEntry>],
    value_shapes: &[Vec<ShapeEntry>],
    args: &dyn ArrayFuncArgs,
) -> Option<PhpType> {
    let mut results: Vec<PhpType> = Vec::new();
    for keys in key_shapes {
        'pairs: for values in value_shapes
            .iter()
            .filter(|values| values.len() == keys.len())
        {
            let mut combined: Vec<ShapeEntry> = Vec::new();
            for (key, value) in keys.iter().zip(values) {
                let key = fill_key_type(&key.value_type, args)?;
                if key.is_never() {
                    continue 'pairs;
                }
                let key = literal_array_key(&key)?;
                match combined.iter_mut().find(|e| e.key.as_deref() == Some(&key)) {
                    Some(existing) => existing.value_type = value.value_type.clone(),
                    None => combined.push(ShapeEntry {
                        key: Some(key),
                        value_type: value.value_type.clone(),
                        optional: false,
                    }),
                }
            }
            let shape = shape_with_implicit_keys(combined);
            if !results.contains(&shape) {
                results.push(shape);
            }
        }
    }
    Some(if results.is_empty() {
        PhpType::never()
    } else {
        PhpType::union(results)
    })
}

/// `array_fill_keys($keys, $value)`: `$value` under each of the keys.
///
/// A constant array of keys gives a shape, one per alternative of a union
/// of shapes, with a key optional when its entry is or when the entry may
/// hold one of several keys. A key that is not one literal (an object
/// whose `__toString()` returns a plain `string`) gives the generic array
/// keyed by what the keys convert to.
pub(super) fn array_fill_keys_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let keys = args.arg_raw_type(0)?;
    let value = args.arg_raw_type(1)?;
    if keys
        .union_members()
        .iter()
        .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
        && let Some(shapes) = keys
            .union_members()
            .into_iter()
            .map(|member| fill_keys_shape(member, &value, args))
            .collect::<Option<Vec<_>>>()
    {
        let mut unique: Vec<PhpType> = Vec::with_capacity(shapes.len());
        for shape in shapes {
            if !unique.contains(&shape) {
                unique.push(shape);
            }
        }
        return Some(PhpType::union(unique));
    }
    let (form, _, element) = generic_array_parts(&keys.generalized_array())?;
    let key = fill_key_type(&element, args)?;
    if key.is_never() {
        return None;
    }
    let name = if form.is_non_empty() || keys.is_provably_non_empty() {
        "non-empty-array"
    } else {
        "array"
    };
    Some(PhpType::generic(name, vec![key, value]))
}

fn fill_keys_shape(keys: &PhpType, value: &PhpType, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, _) = keys.kind() else {
        return None;
    };
    let mut filled: Vec<ShapeEntry> = Vec::new();
    for entry in entries.iter() {
        let members = entry.value_type.union_members();
        let optional = entry.optional || members.len() > 1;
        for member in members {
            let key = fill_key_type(member, args)?;
            // A key that cannot be converted throws; when it is the only
            // thing the entry can hold, so does the whole call.
            if key.is_never() {
                if !optional {
                    return Some(PhpType::never());
                }
                continue;
            }
            let key = literal_array_key(&key)?;
            match filled.iter_mut().find(|e| e.key.as_deref() == Some(&key)) {
                Some(existing) => existing.optional &= optional,
                None => filled.push(ShapeEntry {
                    key: Some(key),
                    value_type: value.clone(),
                    optional,
                }),
            }
        }
    }
    Some(shape_with_implicit_keys(filled))
}

/// The key `array_fill_keys()` stores a value of type `ty` under: an int
/// as itself, anything else as the string it converts to, which PHP then
/// stores as an int when it is a decimal integer, and an object as what
/// its `__toString()` returns. `never` when no member can be converted,
/// `None` for a type whose string form cannot be told.
fn fill_key_type(ty: &PhpType, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let members: Vec<PhpType> = ty
        .union_members()
        .into_iter()
        .map(|member| {
            if member.is_int_subtype() {
                return Some(vec![member.clone()]);
            }
            if member.is_true() {
                return Some(vec![PhpType::literal_int("1")]);
            }
            if member.is_false() || member.is_null() {
                return Some(vec![PhpType::literal_string_value("")]);
            }
            if member.is_bool() {
                return Some(vec![
                    PhpType::literal_string_value(""),
                    PhpType::literal_int("1"),
                ]);
            }
            if let Some(value) = member.as_literal().and_then(|l| l.parse_f64()) {
                // Small values print the same in Rust as in PHP; larger
                // ones switch to PHP's exponent form.
                if !value.is_finite() || value.abs() >= 1e15 {
                    return None;
                }
                let text = format!("{value}");
                return Some(vec![match canonical_int_key(&text) {
                    Some(n) => PhpType::literal_int(n.to_string()),
                    None => PhpType::literal_string_value(text),
                }]);
            }
            if member.is_float_subtype() {
                return Some(vec![
                    crate::type_engine::type_ops::int_interval::float_string_form(),
                ]);
            }
            if member.is_string_subtype() {
                return super::super::array_shape_writes::normalize_array_key_type_keeping_literals(
                    member,
                )
                .map(|key| vec![key]);
            }
            let converted = args.object_string_conversion(member)?;
            if converted.is_never() {
                return Some(Vec::new());
            }
            super::super::array_shape_writes::normalize_array_key_type_keeping_literals(&converted)
                .map(|key| vec![key])
        })
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();
    if members.is_empty() {
        return Some(PhpType::never());
    }
    Some(PhpType::join_runtime_value_types(members))
}

/// How many entries a literal `array_fill()` builds into a shape; a longer
/// one is a table, typed as a list of the value.
const MAX_FILLED_ENTRIES: i64 = 64;

/// `array_fill($start, $count, $value)`: `$count` copies of `$value`, so
/// the entries are exactly the value's type, written-out value included.
/// Counting from `0` makes it a list, and a `$count` that cannot be `0`
/// leaves it non-empty.
pub(super) fn array_fill_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    if (0..3).any(|index| args.is_spread(index) || args.is_named(index)) {
        return None;
    }
    let value = args.arg_raw_type(2)?;
    let start = args
        .arg_raw_type(0)
        .and_then(|start| start.as_literal().and_then(LiteralValue::parse_i64));
    // A literal start and count give the shape itself, its keys counting
    // up from the start (from a negative one too, since PHP 8).
    if let Some(start) = start
        && let Some(count) = args
            .arg_raw_type(1)
            .and_then(|count| count.as_literal().and_then(LiteralValue::parse_i64))
    {
        // PHP throws when a key would pass `PHP_INT_MAX`.
        if count > 0 && start.checked_add(count - 1).is_none() {
            return Some(PhpType::never());
        }
        if (0..=MAX_FILLED_ENTRIES).contains(&count) {
            let entries = (0..count)
                .map(|i| ShapeEntry {
                    key: Some((start + i).to_string()),
                    value_type: value.clone(),
                    optional: false,
                })
                .collect();
            return Some(shape_with_implicit_keys(entries));
        }
    }
    let count = args
        .arg_raw_type(1)
        .and_then(|count| IntInterval::of_int(&count));
    // PHP 8 throws on a negative count.
    if count.is_some_and(|count| count.max.is_some_and(|max| max < 0)) {
        return Some(PhpType::never());
    }
    let from_zero = start == Some(0);
    let filled = if from_zero {
        PhpType::list(value)
    } else {
        PhpType::generic_array(PhpType::int(), value)
    };
    let non_empty = count.is_some_and(|count| count.min.is_some_and(|min| min >= 1));
    Some(if non_empty {
        filled.non_empty_array_form()
    } else {
        filled
    })
}
