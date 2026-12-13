//! The arrays `array_slice()`, `array_reverse()` and `array_chunk()` cut
//! from their input.

use crate::php_type::{KeyOrder, LiteralValue, PhpType, ShapeEntry, TypeKind, canonical_int_key};

use super::{
    ArrayForm, ArrayFuncArgs, array_key_domain, explicit_key_shape_entries, generic_array_parts,
    list_keys, literal_key_union, position_slots, renumbered_list, renumbered_shape_entries,
    shape_with_implicit_keys,
};

/// `array_slice($array, $offset, $length, $preserve_keys)`.
///
/// A constant shape with a literal offset and length is sliced entry by
/// entry, following PHPStan's `ConstantArrayType::sliceArray()`: an optional
/// entry before the slice may push a later one into it, so entries near the
/// edges become optional. Anything else keeps the array's key and value
/// types, its int keys renumbered unless `$preserve_keys` is `true`, and
/// may come back empty.
///
/// `has_preserve_keys` says whether the fourth argument is `$preserve_keys`;
/// `array_splice()` takes its replacement there and always renumbers.
pub(super) fn array_slice_type(
    args: &dyn ArrayFuncArgs,
    has_preserve_keys: bool,
) -> Option<PhpType> {
    if (0..4).any(|i| args.is_spread(i) || args.is_named(i)) {
        return None;
    }
    let input = args.arg_raw_type(0)?;
    let literal = |index: usize| {
        args.arg_raw_type(index)
            .and_then(|t| t.as_literal().and_then(LiteralValue::parse_i64))
    };
    let offset = literal(1);
    let length = if args.has_arg(2) {
        match args.arg_raw_type(2) {
            Some(t) if t.is_null() => Some(None),
            _ => literal(2).map(Some),
        }
    } else {
        Some(None)
    };
    let preserve = has_preserve_keys && args.has_arg(3) && args.bool_literal(3) == Some(true);
    // A length that is at least one, whatever it is.
    let length_positive = args.has_arg(2)
        && args
            .arg_raw_type(2)
            .and_then(|t| crate::type_engine::type_ops::int_interval::IntInterval::of_int(&t))
            .is_some_and(|range| range.min.is_some_and(|min| min >= 1));
    if input.is_mixed() {
        return Some(PhpType::generic_array(PhpType::mixed(), PhpType::mixed()));
    }
    if length == Some(Some(0)) {
        return Some(PhpType::array_shape(Vec::new()));
    }
    if let (Some(offset), Some(length)) = (offset, length)
        && input
            .union_members()
            .iter()
            .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
    {
        let mut shapes: Vec<PhpType> = Vec::new();
        let mut sliced_all = true;
        for member in input.union_members() {
            match explicit_key_shape_entries(member).and_then(|entries| {
                if member.has_unknown_key_order() {
                    slice_unordered(entries, offset, length, preserve)
                } else {
                    slice_entries(entries, offset, length, preserve)
                }
            }) {
                Some(shape) if !shapes.contains(&shape) => shapes.push(shape),
                Some(_) => {}
                None => sliced_all = false,
            }
        }
        if sliced_all {
            return Some(PhpType::union(shapes));
        }
    }
    // A shape sliced where it cannot be told keeps its string keys, and its
    // int keys too when they are preserved.
    if let TypeKind::ArrayShape(entries, _) = input.kind() {
        let mut keys: Vec<PhpType> = Vec::new();
        for entry in explicit_key_shape_entries(&input)? {
            let key = crate::php_type::shape_key_literal(entry.key.as_deref()?)?;
            keys.push(if !preserve && key.is_int_literal() {
                PhpType::int()
            } else {
                key
            });
        }
        let values = PhpType::join_runtime_value_types(
            entries.iter().map(|e| e.value_type.clone()).collect(),
        );
        return Some(match literal_key_union(keys) {
            Some(key) => {
                PhpType::generic_array(PhpType::join_runtime_value_types(vec![key]), values)
            }
            None => PhpType::array_shape(Vec::new()),
        });
    }
    let mut results: Vec<PhpType> = Vec::new();
    for member in input.generalized_array().union_members() {
        let (form, key, value) = generic_array_parts(member).or_else(|| {
            let value = member.iterable_element_type()?;
            Some((ArrayForm::Array, array_key_domain(member), value))
        })?;
        // A slice from the start keeps the first entry when it takes any.
        let keeps_first = form.is_non_empty()
            && offset == Some(0)
            && (length_positive || length.is_some_and(|length| length.is_none_or(|n| n > 0)));
        // A list keeps its keys in sequence only from its start.
        let stays_list = form.is_list() && (!preserve || offset == Some(0));
        let result = if value.is_mixed() && key.is_none() && (stays_list || !form.is_list()) {
            let name = if stays_list {
                form.name(keeps_first)
            } else {
                ArrayForm::Array.name(keeps_first)
            };
            PhpType::named(crate::atom::atom(name))
        } else if stays_list {
            PhpType::generic(form.name(keeps_first), vec![value])
        } else if form.is_list() {
            PhpType::generic_array(list_keys(member), value)
        } else {
            let name = ArrayForm::Array.name(keeps_first);
            match key {
                // Renumbered int keys make a list.
                Some(key) if !preserve && key.is_subtype_of(&PhpType::int()) => {
                    PhpType::generic(ArrayForm::List.name(keeps_first), vec![value])
                }
                Some(key) => PhpType::generic(name, vec![key, value]),
                None => PhpType::generic(name, vec![value]),
            }
        };
        if !results.contains(&result) {
            results.push(result);
        }
    }
    // A slice of a bare array names no key or value type, so it already
    // holds whatever another alternative's slice came out as.
    let bare: Vec<PhpType> = results
        .iter()
        .filter(|result| matches!(result.kind(), TypeKind::Named(_)))
        .cloned()
        .collect();
    results.retain(|result| {
        matches!(result.kind(), TypeKind::Named(_))
            || !bare.iter().any(|bare| result.is_subtype_of(bare))
    });
    Some(PhpType::union(results))
}

/// `array_reverse($array, $preserve_keys)`: the entries in reverse order,
/// int keys renumbered unless `$preserve_keys` is `true`.
pub(super) fn array_reverse_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if (0..2).any(|i| args.is_spread(i) || args.is_named(i)) {
        return None;
    }
    let input = args.arg_raw_type(0)?;
    let preserve = args.bool_literal(1) == Some(true);
    if input.is_mixed() {
        return Some(PhpType::generic_array(PhpType::mixed(), PhpType::mixed()));
    }
    let members = input.union_members();
    if members
        .iter()
        .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
        && let Some(shapes) = members
            .iter()
            .map(|member| {
                let mut entries = explicit_key_shape_entries(member)?;
                if member.has_unknown_key_order() {
                    return reverse_unordered(entries, preserve);
                }
                entries.reverse();
                renumber_slice(entries, preserve)
            })
            .collect::<Option<Vec<_>>>()
    {
        let mut distinct: Vec<PhpType> = Vec::new();
        for shape in shapes {
            if !distinct.contains(&shape) {
                distinct.push(shape);
            }
        }
        return Some(PhpType::union(distinct));
    }
    // Renumbered int keys always make a list, even where optional entries
    // leave which value lands where open.
    if !preserve
        && members.iter().all(|member| {
            explicit_key_shape_entries(member).is_some_and(|entries| {
                entries
                    .iter()
                    .all(|e| e.key.as_deref().and_then(canonical_int_key).is_some())
            })
        })
    {
        let value = input.iterable_element_type()?;
        let list = PhpType::list(value);
        return Some(if input.is_provably_non_empty() {
            list.non_empty_array_form()
        } else {
            list
        });
    }
    let container = input.generalized_array();
    // A reversed list keeps its keys only with them counting down.
    if preserve
        && let Some((form, _, value)) = generic_array_parts(&container)
        && form.is_list()
    {
        let array = PhpType::generic_array(list_keys(&container), value);
        return Some(if form.is_non_empty() {
            array.non_empty_array_form()
        } else {
            array
        });
    }
    Some(container)
}

/// [`array_reverse_type`] of a shape that does not know the order of its
/// keys: the entries keep it unknown, and renumbered integer keys take the
/// values by position alone.
fn reverse_unordered(mut entries: Vec<ShapeEntry>, preserve: bool) -> Option<PhpType> {
    let renumbers = !preserve
        && entries
            .iter()
            .any(|entry| entry.key.as_deref().and_then(canonical_int_key).is_some());
    if renumbers && all_int_keyed(&entries) {
        return renumber_slice(
            position_slots(&entries, |entry| entry.value_type.clone()),
            false,
        );
    }
    if renumbers {
        let non_empty = entries.iter().any(|entry| !entry.optional);
        return renumbered_unordered_array(&entries, non_empty);
    }
    entries.reverse();
    Some(PhpType::unordered_array_shape(entries))
}

/// `array_chunk($array, $length, $preserve_keys)`: the array in pieces of
/// `$length` entries, each piece non-empty, renumbered from zero unless
/// `$preserve_keys` asks for the original keys.
///
/// A constant shape with a literal length is cut piece by piece (see
/// [`chunk_shape`]).
pub(super) fn array_chunk_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if (0..3).any(|i| args.is_spread(i) || args.is_named(i)) {
        return None;
    }
    let input = args.arg_raw_type(0)?;
    let preserve = args.bool_literal(2) == Some(true);
    // Each length the argument may be, when it is one of a few: a literal,
    // a union of literals, or a short range.
    const MAX_SIZES: usize = 4;
    let sizes: Option<Vec<i64>> = args.arg_raw_type(1).and_then(|t| {
        let mut sizes = Vec::new();
        for member in t.union_members() {
            if let TypeKind::IntRange(min, max) = member.kind() {
                let (min, max) = (min.parse::<i64>().ok()?, max.parse::<i64>().ok()?);
                if min < 1 || max < min || max - min >= MAX_SIZES as i64 {
                    return None;
                }
                sizes.extend(min..=max);
            } else {
                sizes.push(
                    member
                        .as_literal()
                        .and_then(LiteralValue::parse_i64)
                        .filter(|&n| n >= 1)?,
                );
            }
            if sizes.len() > MAX_SIZES {
                return None;
            }
        }
        Some(sizes)
    });
    let members = input.union_members();
    if let Some(sizes) = sizes
        && members
            .iter()
            .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
        && let Some(shapes) = members
            .iter()
            .flat_map(|member| {
                sizes
                    .iter()
                    .map(|&size| chunk_shape(member, size, preserve))
            })
            .collect::<Option<Vec<_>>>()
    {
        // A length whose pieces another length's shape already describes
        // adds nothing beside it.
        return Some(PhpType::join_runtime_value_types(shapes));
    }
    let bare = matches!(input.kind(), TypeKind::Named(_));
    let container = input.generalized_array();
    let (form, key, value) = generic_array_parts(&container).or_else(|| {
        // A union of arrays chunks into pieces of any of their entries.
        let value = container.iterable_element_type()?;
        let key = array_key_domain(&container);
        Some((ArrayForm::Array, key, value))
    })?;
    let chunk = if bare {
        PhpType::named(crate::atom::atom(if preserve {
            "non-empty-array"
        } else {
            "non-empty-list"
        }))
    } else if preserve {
        // A list's later pieces keep the positions their entries had, so
        // only the first one starts at `0`.
        let key = if form.is_list() {
            Some(PhpType::int_range("0", "max"))
        } else {
            key
        };
        PhpType::generic("non-empty-array", key.into_iter().chain([value]).collect())
    } else {
        PhpType::generic("non-empty-list", vec![value])
    };
    let outer = PhpType::list(chunk);
    Some(if input.is_provably_non_empty() {
        outer.non_empty_array_form()
    } else {
        outer
    })
}

/// [`array_chunk_type`] of one shape by a literal `size`, cut by position.
///
/// An entry lands at position `t` of the array PHP builds when exactly `t`
/// of the entries before it are there, so it can land anywhere from the
/// number of required entries before it up to its own index. The array has
/// at least as many entries as are required, so a piece starting below that
/// count is always there and a later one is optional. A piece never comes
/// out empty: its first position is filled whenever the piece exists, and
/// a piece only one entry can land in holds that entry.
fn chunk_shape(input: &PhpType, size: i64, preserve: bool) -> Option<PhpType> {
    let entries = if preserve {
        explicit_key_shape_entries(input)?
    } else {
        renumbered_shape_entries(input)?
    };
    let size = usize::try_from(size).ok().filter(|&size| size >= 1)?;
    let count = entries.len();
    if preserve && input.has_unknown_key_order() {
        return Some(chunk_unordered_keeping_keys(&entries, size));
    }
    let mut required_before = Vec::with_capacity(count);
    let mut required = 0;
    for entry in &entries {
        required_before.push(required);
        required += usize::from(!entry.optional);
    }
    let mut chunks: Vec<ShapeEntry> = Vec::new();
    let mut start = 0;
    while start < count {
        let end = start.saturating_add(size);
        let chunk = if preserve {
            // Each entry that can land in the piece, under its own key.
            let candidates: Vec<usize> = (start..count)
                .filter(|&j| required_before[j] < end)
                .collect();
            let only = candidates.len() == 1;
            let piece = candidates
                .iter()
                .map(|&j| ShapeEntry {
                    optional: !only
                        && (entries[j].optional || required_before[j] < start || j >= end),
                    ..entries[j].clone()
                })
                .collect();
            shape_with_implicit_keys(piece)
        } else {
            let positions = (start..end.min(count)).map(|t| ShapeEntry {
                key: Some((t - start).to_string()),
                value_type: PhpType::union(
                    (t..count)
                        .filter(|&j| required_before[j] <= t)
                        .map(|j| entries[j].value_type.clone())
                        .collect(),
                ),
                optional: t != start && t >= required,
            });
            let piece: Vec<ShapeEntry> = positions.collect();
            if piece.iter().any(|entry| entry.optional) {
                PhpType::list_shape(piece)
            } else {
                shape_with_implicit_keys(piece)
            }
        };
        chunks.push(ShapeEntry {
            key: Some(chunks.len().to_string()),
            value_type: chunk,
            optional: start >= required,
        });
        start = end;
    }
    Some(shape_with_implicit_keys(chunks))
}

/// [`array_slice_type`] over the entries of a shape that does not know the
/// order of its keys, so which of them the slice takes is not known either.
///
/// Renumbered integer keys take the values by position alone. Otherwise a
/// slice that may leave an entry out may leave out any of them, and the
/// integer keys it renumbers land at positions that are not known.
fn slice_unordered(
    entries: Vec<ShapeEntry>,
    offset: i64,
    length: Option<i64>,
    preserve: bool,
) -> Option<PhpType> {
    let int_keyed = all_int_keyed(&entries);
    if int_keyed && !preserve {
        return slice_entries(
            position_slots(&entries, |entry| entry.value_type.clone()),
            offset,
            length,
            preserve,
        );
    }
    // The positions the slice takes say how many entries it holds.
    let sliced = slice_entries(
        position_slots(&entries, |entry| entry.value_type.clone()),
        offset,
        length,
        true,
    )?;
    let taken = sliced.shape_entries()?;
    if taken.is_empty() {
        return Some(PhpType::array_shape(Vec::new()));
    }
    let required = |entries: &[ShapeEntry]| entries.iter().filter(|entry| !entry.optional).count();
    let takes_all = taken.len() == entries.len() && required(taken) == required(&entries);
    if takes_all {
        return renumber_slice(entries, preserve)
            .map(|shape| shape.with_key_order(KeyOrder::Unknown));
    }
    let renumbers = !preserve
        && entries
            .iter()
            .any(|entry| entry.key.as_deref().and_then(canonical_int_key).is_some());
    let entries: Vec<ShapeEntry> = entries
        .into_iter()
        .map(|entry| ShapeEntry {
            optional: true,
            ..entry
        })
        .collect();
    if renumbers {
        return renumbered_unordered_array(&entries, false);
    }
    Some(PhpType::unordered_array_shape(entries))
}

/// [`chunk_shape`] keeping the keys of a shape that does not know their
/// order: each piece may hold any of the entries, and is there for certain
/// when it starts below the number of required entries.
fn chunk_unordered_keeping_keys(entries: &[ShapeEntry], size: usize) -> PhpType {
    let count = entries.len();
    let required = entries.iter().filter(|entry| !entry.optional).count();
    let piece = if size >= count {
        PhpType::unordered_array_shape(entries.to_vec())
    } else {
        PhpType::non_empty_shape(PhpType::unordered_array_shape(
            entries
                .iter()
                .map(|entry| ShapeEntry {
                    optional: true,
                    ..entry.clone()
                })
                .collect(),
        ))
    };
    let chunks = (0..count)
        .step_by(size)
        .enumerate()
        .map(|(index, start)| ShapeEntry {
            key: Some(index.to_string()),
            value_type: piece.clone(),
            optional: start >= required,
        })
        .collect();
    shape_with_implicit_keys(chunks)
}

/// [`array_slice_type`] over one shape's entries, keys spelled out. `None`
/// when renumbering after an optional entry leaves a key uncertain.
pub(super) fn slice_entries(
    mut entries: Vec<ShapeEntry>,
    mut offset: i64,
    length: Option<i64>,
    preserve: bool,
) -> Option<PhpType> {
    let count = entries.len() as i64;
    if count == 0 {
        return Some(PhpType::array_shape(Vec::new()));
    }
    let mut length = length.unwrap_or(count);
    // A negative offset or length cannot reach past the array's start.
    if count + offset <= 0 {
        offset = 0;
    }
    if count + length <= 0 {
        length = 0;
    }
    if length == 0 || (offset < 0 && length < 0 && offset - length >= 0) {
        return Some(PhpType::array_shape(Vec::new()));
    }
    if length < 0 {
        // Drop the last entries; each optional one dropped may have been
        // standing in for an earlier entry, which becomes optional.
        let new_len = (count + length) as usize;
        let mut removed_optional = entries[new_len..].iter().filter(|e| e.optional).count();
        entries.truncate(new_len);
        for entry in entries.iter_mut().rev() {
            if removed_optional == 0 {
                break;
            }
            if !entry.optional {
                entry.optional = true;
                removed_optional -= 1;
            }
        }
        return slice_entries(entries, offset, None, preserve);
    }
    if offset < 0 {
        // Slice the reversed entries from the left, then turn them back.
        let back = -offset;
        let reversed_length = length.min(back);
        entries.reverse();
        let sliced = slice_entries(entries, back - reversed_length, Some(reversed_length), true)?;
        let mut sliced = explicit_key_shape_entries(&sliced)?;
        sliced.reverse();
        return renumber_slice(sliced, preserve);
    }
    if offset > 0 {
        let skip = (offset as usize).min(entries.len());
        let mut ignored_optional = entries[..skip].iter().filter(|e| e.optional).count();
        let mut rest: Vec<ShapeEntry> = entries.split_off(skip);
        for entry in &mut rest {
            if ignored_optional == 0 {
                break;
            }
            if !entry.optional {
                entry.optional = true;
                ignored_optional -= 1;
            }
        }
        return slice_entries(rest, 0, Some(length), preserve);
    }
    let count = entries.len() as i64;
    let mut sliced: Vec<ShapeEntry> = Vec::new();
    let mut required = 0;
    let mut has_optional = false;
    for (i, mut entry) in entries.into_iter().enumerate() {
        if required >= length {
            break;
        }
        if entry.optional {
            has_optional = true;
        } else {
            required += 1;
        }
        let last = required >= length || i as i64 + 1 >= count;
        if last && length < count && has_optional {
            entry.optional = true;
        }
        sliced.push(entry);
    }
    renumber_slice(sliced, preserve)
}

/// A sliced shape with its int keys renumbered from zero, unless kept.
/// `None` when an optional int-keyed entry leaves a later key uncertain.
fn renumber_slice(entries: Vec<ShapeEntry>, preserve: bool) -> Option<PhpType> {
    if preserve {
        return Some(shape_with_implicit_keys(entries));
    }
    if entries
        .iter()
        .all(|e| e.key.as_deref().and_then(canonical_int_key).is_some())
    {
        return Some(renumbered_list(&entries));
    }
    let mut next = 0;
    let mut renumbered = Vec::with_capacity(entries.len());
    let mut uncertain = false;
    for mut entry in entries {
        if entry.key.as_deref().and_then(canonical_int_key).is_some() {
            if uncertain {
                return None;
            }
            entry.key = Some(next.to_string());
            next += 1;
            uncertain |= entry.optional;
        }
        renumbered.push(entry);
    }
    Some(shape_with_implicit_keys(renumbered))
}

/// Whether every entry of `entries` has an integer key.
fn all_int_keyed(entries: &[ShapeEntry]) -> bool {
    entries
        .iter()
        .all(|entry| entry.key.as_deref().and_then(canonical_int_key).is_some())
}

/// A shape whose keys may come in any order with its integer keys
/// renumbered: the string keys stay, and the integer ones become `0, 1, …`
/// in an order that is not known, so the array is only known by the keys
/// and values it can hold. `non_empty` says it holds an entry.
fn renumbered_unordered_array(entries: &[ShapeEntry], non_empty: bool) -> Option<PhpType> {
    let mut keys: Vec<PhpType> = Vec::new();
    let mut int_keys = 0usize;
    for entry in entries {
        let key = crate::php_type::shape_key_literal(entry.key.as_deref()?)?;
        if key.is_int_literal() {
            keys.push(PhpType::literal_int(int_keys.to_string()));
            int_keys += 1;
        } else {
            keys.push(key);
        }
    }
    let key = literal_key_union(keys)?;
    let value = PhpType::join_runtime_value_types(
        entries
            .iter()
            .map(|entry| entry.value_type.clone())
            .collect(),
    );
    let array = PhpType::generic_array(PhpType::join_runtime_value_types(vec![key]), value);
    Some(if non_empty {
        array.non_empty_array_form()
    } else {
        array
    })
}
