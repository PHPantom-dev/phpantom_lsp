//! The arrays `array_merge()`, `array_intersect_key()` and the
//! `array_replace()` family build from several arrays.

use crate::php_type::{KeyOrder, PhpType, ShapeEntry, TypeKind, canonical_int_key};

use super::{
    ArrayFuncArgs, SwappedArg, array_key_domain, explicit_key_shape_entries, generic_array_parts,
    literal_key_union, position_slots, shape_key_alternatives, shape_with_implicit_keys,
};

/// The type `array_merge` builds from its arguments.
///
/// PHP appends each argument in turn, so the values are the union of every
/// argument's. This is the whole point of the rule: `array_merge` is the
/// one member of the array family that concatenates rather than rearranges,
/// and reading only the first argument left the accumulator idiom
/// (`$out = []; … $out = array_merge($out, $more);`) permanently typed as
/// the empty array it started as.
///
/// An empty array shape adds neither a key nor a value and is skipped,
/// which is what lets `array_merge([], $items)` answer `list<Item>`.  Any
/// other argument that cannot be typed could contribute anything, so the
/// rule declines rather than claim a union that is missing a member.
///
/// The keys follow two different rules: an integer key is renumbered as the
/// entry is appended, while a string key is carried over (a later argument
/// overwriting an earlier one). So the result is a `list` exactly when
/// every argument promises integer keys, and keeps only the string half
/// when none of them does.
///
/// An argument that names just its value type (`array<T>`, `T[]`, bare
/// `array`) promises nothing about its keys, and neither can the result:
/// those merge to `array<V>`, the same open domain that went in. Spelling
/// the domain out as `int|string` instead would be the honest reading of
/// what PHP allows, but it collides with every consumer that reads the
/// implicit `int` of a `T[]`, and turns a `T[]` a signature accepts today
/// into an argument it rejects.
pub(super) fn array_merge_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if let Some(merged) = merge_shapes(args, true) {
        return Some(merged);
    }
    let int_ty = PhpType::int();
    let mut values: Vec<PhpType> = Vec::new();
    let mut keys: Vec<PhpType> = Vec::new();
    let mut open_keys = false;
    let mut index = 0;
    while args.has_arg(index) {
        let mut raw = args.arg_raw_type(index)?;
        // A spread passes each of its elements as an array to merge, and
        // any number of them, so it contributes what one element would.
        if args.is_spread(index) {
            raw = raw.iterable_element_type()?;
        }
        if raw.is_empty_array_shape() {
            index += 1;
            continue;
        }
        let container = raw.generalized_array();
        values.push(container.iterable_element_type()?);
        match array_key_domain(&container) {
            Some(key) => keys.push(key),
            None => open_keys = true,
        }
        index += 1;
    }

    // Every argument was an empty shape, so there is nothing to name.
    if values.is_empty() {
        return None;
    }
    let value = PhpType::join_runtime_value_types(values);
    if open_keys {
        return Some(PhpType::generic_array_val(value));
    }
    let key = PhpType::join_runtime_value_types(keys);
    if key.is_subtype_of(&int_ty) {
        return Some(PhpType::list(value));
    }
    Some(PhpType::generic_array(key, value))
}

/// `array_intersect_key($array, ...$arrays)`: the entries of `$array` whose
/// key every other array also has.
///
/// A shape keeps each entry whose key the others may have, optional unless
/// every other is a shape that certainly has it. A generic array keeps its
/// values under the keys the arrays' key types share: none in common gives
/// `array{}`, and a list intersected with lists stays one. Only a single
/// array is returned unchanged, so a non-empty one may come back empty.
pub(super) fn array_intersect_key_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let mut arrays: Vec<(PhpType, bool)> = Vec::new();
    let mut index = 0;
    while args.has_arg(index) {
        if args.is_named(index) {
            return None;
        }
        let raw = args.arg_raw_type(index)?;
        if args.is_spread(index) {
            arrays.push((raw.iterable_element_type()?, true));
        } else {
            arrays.push((raw, false));
        }
        index += 1;
    }
    let ((first, _), others) = arrays.split_first()?;
    // A lone array, or the arrays one spread holds, keep the values and
    // key type of one of them.
    if others.is_empty() {
        return Some(first.clone());
    }
    if let TypeKind::ArrayShape(..) = first.kind() {
        return Some(shape_with_implicit_keys(intersected_shape_entries(
            first, others,
        )?));
    }
    // An unsealed shape keeps the entries it lists the same way, and the
    // entries beyond them under the keys every other array may also have.
    if let Some(unsealed) = first.as_unsealed_shape() {
        let kept = intersected_shape_entries(&unsealed.shape, others)?;
        let listed: Vec<PhpType> = explicit_key_shape_entries(&unsealed.shape)?
            .iter()
            .filter_map(|entry| crate::php_type::shape_key_literal(entry.key.as_deref()?))
            .collect();
        let mut tail = Some(unsealed.key.clone());
        for (other, spread) in others {
            let Some(key) = tail.take() else {
                break;
            };
            if other.is_empty_array_shape() {
                break;
            }
            let domain = match other.kind() {
                // A sealed shape holds no key beyond the ones it lists, and
                // the ones this shape lists are not among its tail's.
                TypeKind::ArrayShape(..) if !spread => {
                    let keys: Vec<PhpType> = explicit_key_shape_entries(other)?
                        .iter()
                        .filter_map(|entry| {
                            crate::php_type::shape_key_literal(entry.key.as_deref()?)
                        })
                        .filter(|key| !listed.contains(key))
                        .collect();
                    if keys.is_empty() {
                        break;
                    }
                    literal_key_union(keys).or_else(|| array_key_domain(&other.generalized_array()))
                }
                _ => array_key_domain(&other.generalized_array()),
            };
            tail = match domain.and_then(|domain| {
                super::super::array_shape_writes::normalize_array_key_type_keeping_literals(&domain)
            }) {
                Some(domain) => intersect_key_types(&key, &domain),
                None => Some(key),
            };
        }
        let Some(key) = tail else {
            return Some(shape_with_implicit_keys(kept));
        };
        // An entry that may be missing, under a key the tail may hold and
        // with a value the tail holds, says nothing the tail does not.
        let kept: Vec<ShapeEntry> = kept
            .into_iter()
            .filter(|entry| {
                let covered = entry
                    .key
                    .as_deref()
                    .and_then(crate::php_type::shape_key_literal)
                    .is_some_and(|literal| key.is_array_key() || literal.is_subtype_of(&key));
                !(entry.optional && covered && entry.value_type.is_subtype_of(&unsealed.value))
            })
            .collect();
        return Some(PhpType::unsealed_shape(
            shape_with_implicit_keys(kept),
            key,
            unsealed.value.clone(),
        ));
    }
    let container = first.generalized_array();
    let (form, _, value) = generic_array_parts(&container)?;
    let open_key = PhpType::union(vec![PhpType::int(), PhpType::string()]);
    let written_key = array_key_domain(&container);
    let mut key = written_key.clone().unwrap_or_else(|| open_key.clone());
    let mut all_lists = form.is_list();
    for (other, spread) in others {
        if other.is_empty_array_shape() {
            return Some(PhpType::array_shape(Vec::new()));
        }
        let generalized = other.generalized_array();
        all_lists &= generic_array_parts(&generalized).is_some_and(|(form, _, _)| form.is_list());
        // A shape's own keys, rather than the type they widen to.
        let domain = match other.kind() {
            TypeKind::ArrayShape(..) if !spread => {
                shape_key_alternatives(other).and_then(|alternatives| {
                    literal_key_union(alternatives.into_iter().flatten().map(|(key, _)| key))
                })
            }
            _ => array_key_domain(&generalized),
        };
        let Some(domain) = domain.and_then(|domain| {
            super::super::array_shape_writes::normalize_array_key_type_keeping_literals(&domain)
        }) else {
            continue;
        };
        key = match intersect_key_types(&key, &domain) {
            Some(key) => key,
            None => return Some(PhpType::array_shape(Vec::new())),
        };
    }
    if all_lists {
        return Some(PhpType::list(value));
    }
    // An array that never named its keys still does not, unless another
    // array narrowed them.
    if written_key.is_none() && key == open_key {
        return Some(PhpType::generic_array_val(value));
    }
    Some(PhpType::generic_array(key, value))
}

/// The entries of the shape `shape` that `array_intersect_key()` keeps
/// against `others`: each one whose key every other array may have,
/// optional unless every other is a shape that certainly has it.
fn intersected_shape_entries(
    shape: &PhpType,
    others: &[(PhpType, bool)],
) -> Option<Vec<ShapeEntry>> {
    let entries = explicit_key_shape_entries(shape)?;
    let mut kept: Vec<ShapeEntry> = Vec::new();
    'entries: for mut entry in entries {
        let key = entry.key.as_deref()?;
        let key_type = crate::php_type::shape_key_literal(key)?;
        for (other, spread) in others {
            if other.is_empty_array_shape() {
                continue 'entries;
            }
            let is_shape = !spread && other.shape_parts().is_some();
            match other.shape_entry(key).filter(|_| is_shape) {
                Some(found) => entry.optional |= found.optional,
                // A sealed shape holds nothing it does not list.
                None if is_shape && other.as_unsealed_shape().is_none() => continue 'entries,
                None => {
                    let domain = array_key_domain(&other.generalized_array());
                    if domain.is_some_and(|d| !key_type.is_subtype_of(&d)) {
                        continue 'entries;
                    }
                    entry.optional = true;
                }
            }
        }
        kept.push(entry);
    }
    Some(kept)
}

/// The keys two key types share, member by member, or `None` when they
/// share none.
fn intersect_key_types(a: &PhpType, b: &PhpType) -> Option<PhpType> {
    let mut shared: Vec<PhpType> = Vec::new();
    for x in a.union_members() {
        for y in b.union_members() {
            let common = if y.is_subtype_of(x) {
                y
            } else if x.is_subtype_of(y) {
                x
            } else {
                continue;
            };
            if !shared.contains(common) {
                shared.push(common.clone());
            }
        }
    }
    (!shared.is_empty()).then(|| PhpType::join_runtime_value_types(shared))
}

/// `array_replace()`: every argument's entries, a later one replacing an
/// earlier one of the same key. Unlike `array_merge()` no key is
/// renumbered, so a list stays a list only when every argument is one.
pub(super) fn array_replace_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if let Some(replaced) = merge_shapes(args, false) {
        return Some(replaced);
    }
    if let Some(replaced) = replace_into_unsealed_shape(args) {
        return Some(replaced);
    }
    let mut values: Vec<PhpType> = Vec::new();
    let mut keys: Vec<PhpType> = Vec::new();
    let mut open_keys = false;
    let mut all_lists = true;
    let mut non_empty = false;
    let mut index = 0;
    while args.has_arg(index) {
        let mut raw = args.arg_raw_type(index)?;
        if args.is_spread(index) {
            raw = raw.iterable_element_type()?;
        } else {
            non_empty |= raw.is_provably_non_empty();
        }
        index += 1;
        if raw.is_empty_array_shape() {
            continue;
        }
        let container = raw.generalized_array();
        all_lists &= generic_array_parts(&container).is_some_and(|(form, _, _)| form.is_list());
        values.push(container.iterable_element_type()?);
        match array_key_domain(&container) {
            Some(key) => keys.push(key),
            None => open_keys = true,
        }
    }
    if values.is_empty() {
        return None;
    }
    let value = PhpType::join_runtime_value_types(values);
    let result = if all_lists {
        PhpType::list(value)
    } else if open_keys {
        PhpType::generic_array_val(value)
    } else {
        PhpType::generic_array(PhpType::join_runtime_value_types(keys), value)
    };
    Some(if non_empty {
        result.non_empty_array_form()
    } else {
        result
    })
}

/// `array_replace()` over shapes mixed with generic arrays: the shapes'
/// keys survive, and the generic arrays' entries become the unsealed tail.
///
/// A generic array replacing after a shape may overwrite each entry whose
/// key it can hold, so that entry's value also takes the array's value
/// type. A shape replacing after a generic array overwrites outright.
/// `None` unless at least one required key survives, which leaves the
/// generic answer: a shape of nothing but optional keys says little the
/// tail does not.
fn replace_into_unsealed_shape(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let open_key = || PhpType::union(vec![PhpType::int(), PhpType::string()]);
    let may_hold = |key: &str, domain: &PhpType| {
        crate::php_type::shape_key_literal(key).is_some_and(|key| key.is_subtype_of(domain))
    };
    let mut entries: Vec<ShapeEntry> = Vec::new();
    let mut tail: Option<(PhpType, PhpType)> = None;
    let mut index = 0;
    while args.has_arg(index) {
        if args.is_spread(index) {
            return None;
        }
        let raw = args.arg_raw_type(index)?;
        index += 1;
        if raw.is_empty_array_shape() {
            continue;
        }
        let (shape, generic) = match raw.as_unsealed_shape() {
            Some(unsealed) => (
                Some(unsealed.shape.clone()),
                Some(PhpType::generic_array(
                    unsealed.key.clone(),
                    unsealed.value.clone(),
                )),
            ),
            None if matches!(raw.kind(), TypeKind::ArrayShape(..)) => (Some(raw), None),
            None => (None, Some(raw)),
        };
        // An unsealed shape's tail holds keys its entries do not, so it
        // goes in first and the entries replace over it.
        if let Some(generic) = generic {
            let container = generic.generalized_array();
            let (_, _, value) = generic_array_parts(&container)?;
            let key = array_key_domain(&container).unwrap_or_else(open_key);
            for entry in &mut entries {
                if entry.key.as_deref().is_some_and(|k| may_hold(k, &key)) {
                    entry.value_type = PhpType::join_runtime_value_types(vec![
                        entry.value_type.clone(),
                        value.clone(),
                    ]);
                }
            }
            tail = Some(match tail {
                Some((k, v)) => (
                    PhpType::join_runtime_value_types(vec![k, key]),
                    PhpType::join_runtime_value_types(vec![v, value]),
                ),
                None => (key, value),
            });
        }
        let Some(shape) = shape else {
            continue;
        };
        for entry in explicit_key_shape_entries(&shape)? {
            let key = entry.key.as_deref().unwrap_or_default();
            if let Some(existing) = entries
                .iter_mut()
                .find(|existing| existing.key.as_deref() == Some(key))
            {
                if entry.optional {
                    existing.value_type = PhpType::join_runtime_value_types(vec![
                        existing.value_type.clone(),
                        entry.value_type,
                    ]);
                } else {
                    existing.value_type = entry.value_type;
                    existing.optional = false;
                }
                continue;
            }
            // An optional entry may be missing, leaving whatever the tail
            // held under its key.
            let value_type = match &tail {
                Some((tail_key, tail_value)) if entry.optional && may_hold(key, tail_key) => {
                    PhpType::join_runtime_value_types(vec![
                        entry.value_type.clone(),
                        tail_value.clone(),
                    ])
                }
                _ => entry.value_type.clone(),
            };
            entries.push(ShapeEntry {
                value_type,
                ..entry
            });
        }
    }
    let (key, value) = tail?;
    if entries.iter().all(|entry| entry.optional) {
        return None;
    }
    Some(PhpType::unsealed_shape(
        shape_with_implicit_keys(entries),
        key,
        value,
    ))
}

/// `str_replace()`, `preg_replace()` and their relatives, over a subject
/// holding an array: each string replaced in, the array keeping its keys.
///
/// The subject may be a string or an array, so each alternative is
/// answered on its own. A string is replaced in the way the string rules
/// read it (folded, or refined by [`replace_refinement`]). A shape keeps its
/// keys, each optional for the `preg_` family, which drops an entry whose
/// replacement fails (and, for `preg_filter`, one the pattern does not
/// match). A generic array keeps its container. The `preg_` family's
/// string branch may also be `null` for a PCRE error.
///
/// `None` for a subject that is neither strings nor arrays, or a lone
/// string the string rules or the stub answer already.
///
/// [`replace_refinement`]: super::super::string_func_rules::replace_refinement
pub(super) fn replace_family_type(func_name: &str, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let name = func_name.trim_start_matches('\\').to_ascii_lowercase();
    // (subject, replacement, is the `preg_` family)
    let (subject_index, replacement_index, preg) = match name.as_str() {
        "str_replace" | "str_ireplace" => (2, Some(1), false),
        "preg_replace" => (2, Some(1), true),
        // Like PHPStan, `preg_filter()` is not refined by its replacement.
        "preg_filter" | "preg_replace_callback" => (2, None, true),
        "preg_replace_callback_array" => (1, None, true),
        _ => return None,
    };
    if (0..=subject_index).any(|index| args.is_spread(index) || args.is_named(index)) {
        return None;
    }
    let subject = args.arg_raw_type(subject_index)?;
    let replacement = replacement_index.and_then(|index| args.arg_raw_type(index));
    let replaced_string = |value: &PhpType| -> PhpType {
        let refined = if preg {
            super::super::string_func_rules::replace_refinement(value, replacement.as_ref())
        } else {
            let swapped = SwappedArg {
                args,
                index: subject_index,
                ty: value.clone(),
            };
            super::super::string_func_rules::string_func_return_type(func_name, &swapped)
        };
        refined.unwrap_or_else(PhpType::string)
    };
    let members = subject.union_members();
    if !members.iter().any(|member| member.is_array_like()) && !preg {
        return None;
    }
    let mut results: Vec<PhpType> = Vec::with_capacity(members.len() + 1);
    let mut may_fail = false;
    for member in members {
        let result = if member.is_string_subtype() {
            may_fail = preg;
            replaced_string(member)
        } else if let Some(entries) = explicit_key_shape_entries(member) {
            PhpType::array_shape(
                entries
                    .into_iter()
                    .map(|entry| ShapeEntry {
                        value_type: if entry.value_type.is_string_subtype() {
                            replaced_string(&entry.value_type)
                        } else {
                            PhpType::string()
                        },
                        optional: entry.optional || preg,
                        ..entry
                    })
                    .collect(),
            )
        } else if member.is_array_like() && !matches!(member.kind(), TypeKind::ArrayShape(..)) {
            let container = member.generalized_array();
            let (form, key, value) = generic_array_parts(&container)?;
            let value = if value.is_string_subtype() {
                replaced_string(&value)
            } else {
                PhpType::string()
            };
            // Like PHPStan, the container stays under the `preg_` family
            // too, though an entry whose replacement fails is dropped: the
            // failure is rare enough that losing the list would be noise.
            let name = form.name(form.is_non_empty());
            match key {
                Some(key) => PhpType::generic(name, vec![key, value]),
                None => PhpType::generic(name, vec![value]),
            }
        } else {
            return None;
        };
        if !results.contains(&result) {
            results.push(result);
        }
    }
    if may_fail {
        results.push(PhpType::null());
    }
    Some(PhpType::union(results))
}

/// `array_merge` over arguments that are all array shapes, entry by entry.
///
/// A string key overwrites the entry an earlier argument gave it, in that
/// entry's position, and an integer key is appended under the next index.
/// An optional string key may or may not overwrite, so the value joins
/// both; an optional integer entry leaves every later index uncertain, and
/// the rule declines, as it does for any argument that is not a shape.
///
/// A spread of a shape whose entries are all present passes each entry as
/// an argument of its own. An argument that may be one of several shapes is
/// merged as the single shape they join into, a key only some of them have
/// becoming optional.
///
/// Without `renumber` (`array_replace`), an integer key overwrites the way
/// a string key does.
fn merge_shapes(args: &dyn ArrayFuncArgs, renumber: bool) -> Option<PhpType> {
    let mut arrays: Vec<PhpType> = Vec::new();
    let mut index = 0;
    while args.has_arg(index) {
        let raw = args.arg_raw_type(index)?;
        if !args.is_spread(index) {
            arrays.push(raw);
        } else {
            let TypeKind::ArrayShape(entries, _) = raw.kind() else {
                return None;
            };
            if entries.iter().any(|entry| entry.optional) {
                return None;
            }
            arrays.extend(entries.iter().map(|entry| entry.value_type.clone()));
        }
        index += 1;
    }

    let mut merged: Vec<ShapeEntry> = Vec::new();
    let mut next_index: i64 = 0;
    let mut unordered = false;
    for array in arrays {
        let array = match array.kind() {
            TypeKind::Union(members) => {
                let (first, rest) = members.split_first()?;
                rest.iter()
                    .try_fold(first.clone(), |joined, member| joined.join_shapes(member))?
            }
            _ => array,
        };
        let mut entries = explicit_key_shape_entries(&array)?;
        if array.has_unknown_key_order() {
            // Renumbered, the integer keys say no more than the positions
            // they land at do, which are not known.
            let (mut int_keyed, string_keyed): (Vec<ShapeEntry>, Vec<ShapeEntry>) = entries
                .into_iter()
                .partition(|entry| entry.key.as_deref().and_then(canonical_int_key).is_some());
            if renumber {
                int_keyed = position_slots(&int_keyed, |entry| entry.value_type.clone());
            }
            unordered |= !renumber || !string_keyed.is_empty();
            entries = string_keyed;
            entries.extend(int_keyed);
        }
        for entry in entries {
            let key = entry.key.as_deref().unwrap_or_default();
            if renumber && canonical_int_key(key).is_some() {
                if entry.optional {
                    return None;
                }
                merged.push(ShapeEntry {
                    key: Some(next_index.to_string()),
                    ..entry
                });
                next_index += 1;
            } else if let Some(existing) = merged
                .iter_mut()
                .find(|existing| existing.key.as_deref() == Some(key))
            {
                if entry.optional {
                    existing.value_type = PhpType::join_runtime_value_types(vec![
                        existing.value_type.clone(),
                        entry.value_type,
                    ]);
                } else {
                    existing.value_type = entry.value_type;
                    existing.optional = false;
                }
            } else {
                merged.push(entry);
            }
        }
    }
    let shape = shape_with_implicit_keys(merged);
    Some(if unordered {
        shape.with_key_order(KeyOrder::Unknown)
    } else {
        shape
    })
}
