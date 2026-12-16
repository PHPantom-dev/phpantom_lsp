//! The keys of an array: reading them off a shape, numbering its entries,
//! and the functions that answer with them (`array_keys()`,
//! `array_values()`, `array_key_first()`).

use crate::php_type::{LiteralValue, PhpType, ShapeEntry, TypeKind, canonical_int_key};

use super::{ArrayFuncArgs, generic_array_parts};

/// A single array shape's entries with every key spelled out, the
/// positional ones numbered the way PHP numbers them (one past the
/// largest integer key so far).
///
/// `None` for anything but a single shape: a union of shapes, a nullable
/// one, or a generic array has no one entry list to walk.
pub(in crate::type_engine) fn explicit_key_shape_entries(ty: &PhpType) -> Option<Vec<ShapeEntry>> {
    let TypeKind::ArrayShape(entries, _) = ty.kind() else {
        return None;
    };
    let mut next_index: i64 = 0;
    Some(
        entries
            .iter()
            .map(|entry| {
                let key = match &entry.key {
                    Some(key) => {
                        if let Some(n) = canonical_int_key(key) {
                            next_index = next_index.max(n + 1);
                        }
                        key.clone()
                    }
                    None => {
                        let key = next_index.to_string();
                        next_index += 1;
                        key
                    }
                };
                ShapeEntry {
                    key: Some(key),
                    ..entry.clone()
                }
            })
            .collect(),
    )
}

/// The positions of an array shape whose keys may come in any order (see
/// [`KeyOrder`]), as entries keyed `0, 1, 2, …`: any of the shape's
/// entries can sit at any of them, so each holds `value` of every entry.
/// The positions up to the number of required entries are filled, the
/// others may be.
///
/// A function that renumbers the keys only sees the values by position, so
/// it reads these in place of the entries.
pub(in crate::type_engine) fn position_slots(
    entries: &[ShapeEntry],
    value: impl Fn(&ShapeEntry) -> PhpType,
) -> Vec<ShapeEntry> {
    let required = entries.iter().filter(|entry| !entry.optional).count();
    let any = PhpType::join_runtime_value_types(entries.iter().map(value).collect());
    (0..entries.len())
        .map(|position| ShapeEntry {
            key: Some(position.to_string()),
            value_type: any.clone(),
            optional: position >= required,
        })
        .collect()
}

/// [`explicit_key_shape_entries`] as a function that renumbers every key
/// sees them: a shape whose keys may come in any order gives its
/// [`position_slots`].
pub(super) fn renumbered_shape_entries(ty: &PhpType) -> Option<Vec<ShapeEntry>> {
    let entries = explicit_key_shape_entries(ty)?;
    Some(if ty.has_unknown_key_order() {
        position_slots(&entries, |entry| entry.value_type.clone())
    } else {
        entries
    })
}

/// How many distinct keys a key union read off a shape may carry.
///
/// A literal array with more entries than this is a data table rather than
/// a set of cases a caller tells apart, and the union's pairwise absorption
/// is quadratic in its member count.
const MAX_KEY_ALTERNATIVES: usize = 32;

/// The keys of every alternative of an array-shape type, each as the
/// literal PHP stores it and paired with whether its entry is optional.
///
/// `None` unless every alternative is a single array shape whose keys can be
/// spelled as literals. A class-constant key other than `Foo::class` only
/// records the constant's name, not the value it stands for.
pub(super) fn shape_key_alternatives(ty: &PhpType) -> Option<Vec<Vec<(PhpType, bool)>>> {
    ty.union_members()
        .into_iter()
        .map(|member| {
            explicit_key_shape_entries(member)?
                .into_iter()
                .map(|entry| {
                    let literal = crate::php_type::shape_key_literal(entry.key.as_deref()?)?;
                    Some((literal, entry.optional))
                })
                .collect()
        })
        .collect()
}

/// The union of `members`, or `None` when there are none or too many.
pub(super) fn literal_key_union(members: impl IntoIterator<Item = PhpType>) -> Option<PhpType> {
    let mut distinct: Vec<PhpType> = Vec::new();
    for member in members {
        if !distinct.contains(&member) {
            if distinct.len() == MAX_KEY_ALTERNATIVES {
                return None;
            }
            distinct.push(member);
        }
    }
    match distinct.len() {
        0 => None,
        1 => distinct.pop(),
        _ => Some(PhpType::union(distinct)),
    }
}

/// `array_keys()` of an array shape, keeping the literal keys.
///
/// Without a search value every key comes back in order, so a shape whose
/// entries are all present gives a shape of its keys. A search value keeps
/// only some of them, and an optional entry leaves the position of every
/// later key open, so either gives a list of the possible keys instead.
pub(super) fn shape_keys_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let input = args.arg_raw_type(0)?;
    let members = input.union_members();
    let alternatives = shape_key_alternatives(&input)?;
    let searched = args.has_arg(1);
    let mut results: Vec<PhpType> = Vec::new();
    for (member, keys) in members.iter().zip(alternatives) {
        let result = if keys.is_empty() {
            PhpType::array_shape(Vec::new())
        } else if !searched && member.has_unknown_key_order() {
            // Each position holds any of the keys.
            let any_key = literal_key_union(keys.iter().map(|(key, _)| key.clone()))?;
            let entries: Vec<ShapeEntry> = keys
                .iter()
                .map(|(_, optional)| ShapeEntry {
                    key: None,
                    value_type: any_key.clone(),
                    optional: *optional,
                })
                .collect();
            renumbered_list(&position_slots(&entries, |entry| entry.value_type.clone()))
        } else if !searched && keys.iter().all(|(_, optional)| !optional) {
            PhpType::array_shape(
                keys.into_iter()
                    .map(|(key, _)| ShapeEntry {
                        key: None,
                        value_type: key,
                        optional: false,
                    })
                    .collect(),
            )
        } else {
            PhpType::list(literal_key_union(keys.into_iter().map(|(key, _)| key))?)
        };
        if !results.contains(&result) {
            results.push(result);
        }
    }
    match results.len() {
        1 => results.pop(),
        _ => Some(PhpType::union(results)),
    }
}

/// `array_key_first()` (`first`) or `array_key_last()` of an array shape.
///
/// The answer is the key of the first entry from that end that is certainly
/// present, or of any optional entry before it. A shape whose entries may
/// all be missing may be empty, which answers `null`.
pub(super) fn shape_end_key_type(raw: &PhpType, first: bool) -> Option<PhpType> {
    let mut keys: Vec<PhpType> = Vec::new();
    let members = raw.union_members();
    for (member, mut alternative) in members.iter().zip(shape_key_alternatives(raw)?) {
        // Any key of a shape that does not know their order can be at
        // either end.
        let unordered = member.has_unknown_key_order();
        if !first {
            alternative.reverse();
        }
        let mut present = false;
        for (key, optional) in alternative {
            keys.push(key);
            if !optional {
                present = true;
                if !unordered {
                    break;
                }
            }
        }
        if !present {
            keys.push(PhpType::null());
        }
    }
    literal_key_union(keys)
}

/// The shape key a literal int or string is stored under, with a decimal
/// integer string cast to the integer the way PHP casts an array key.
pub(super) fn literal_array_key(ty: &PhpType) -> Option<String> {
    match ty.as_literal()? {
        literal @ LiteralValue::Int(_) => Some(literal.parse_i64()?.to_string()),
        literal @ LiteralValue::String(_) => {
            let content = literal.string_content()?;
            if let Some(n) = canonical_int_key(&content) {
                return Some(n.to_string());
            }
            // A key spelled like a class constant would be read back as one.
            (!content.contains("::")).then(|| content.into_owned())
        }
        LiteralValue::Float(_) => None,
    }
}

/// `entries`, all int-keyed, renumbered from zero in order.
///
/// With every entry there this is the same shape keyed `0, 1, 2, …`. An
/// optional entry leaves which value lands at each later position open:
/// position `k` holds any entry that has at most `k` required entries
/// before it, and is there for certain only when more than `k` entries are
/// required.
pub(super) fn renumbered_list(entries: &[ShapeEntry]) -> PhpType {
    if entries.iter().all(|e| !e.optional) {
        return PhpType::array_shape(
            entries
                .iter()
                .map(|e| ShapeEntry {
                    key: None,
                    value_type: e.value_type.clone(),
                    optional: false,
                })
                .collect(),
        );
    }
    let mut required_before = Vec::with_capacity(entries.len());
    let mut required = 0;
    for entry in entries {
        required_before.push(required);
        required += usize::from(!entry.optional);
    }
    let positions = (0..entries.len()).map(|k| {
        let candidates: Vec<PhpType> = (k..entries.len())
            .filter(|&j| required_before[j] <= k)
            .map(|j| entries[j].value_type.clone())
            .collect();
        ShapeEntry {
            key: Some(k.to_string()),
            value_type: PhpType::union(candidates),
            optional: required <= k,
        }
    });
    PhpType::list_shape(positions.collect())
}

/// `array_keys($array)` (`keys`) or `array_values($array)` of a generic
/// array: a list of its keys or values, non-empty when the array is. A
/// list's keys count up from zero.
pub(super) fn keys_or_values_list(args: &dyn ArrayFuncArgs, keys: bool) -> Option<PhpType> {
    if args.is_spread(0) || args.is_named(0) {
        return None;
    }
    let input = args.arg_raw_type(0)?;
    let (form, key, value) = generic_array_parts(&input)?;
    let element = if keys {
        if form.is_list() {
            list_keys(&input)
        } else {
            match key {
                // `array-key` already names what a key can be.
                Some(key) if key.is_array_key() => key,
                Some(key) => {
                    super::super::array_shape_writes::normalize_array_key_type_keeping_literals(
                        &key,
                    )?
                }
                None => return None,
            }
        }
    } else {
        value
    };
    // A bare `list` stays bare; PHPStan spells the values of a bare `array`
    // out as `list<mixed>`.
    let list = if element.is_mixed() && form.is_list() && matches!(input.kind(), TypeKind::Named(_))
    {
        PhpType::named(crate::atom::atom("list"))
    } else {
        PhpType::list(element)
    };
    Some(if form.is_non_empty() {
        list.non_empty_array_form()
    } else {
        list
    })
}

/// `array_values()` of a shape, or a union of shapes: each one's entries
/// renumbered from zero, a position after an optional entry taking every
/// value that can land there.
pub(super) fn shape_values_list(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if args.is_spread(0) || args.is_named(0) {
        return None;
    }
    let input = args.arg_raw_type(0)?;
    let lists = input
        .union_members()
        .iter()
        .map(|member| renumbered_shape_entries(member).map(|entries| renumbered_list(&entries)))
        .collect::<Option<Vec<_>>>()?;
    Some(PhpType::union(lists))
}

/// The keys of a list: `0, 1, 2, …`, as far as it is known to reach.
pub(super) fn list_keys(list: &PhpType) -> PhpType {
    list.list_key_type()
        .cloned()
        .unwrap_or_else(|| PhpType::int_range("0", "max"))
}

/// An array shape over `entries`, written positionally when they are the
/// required `0, 1, 2, …` a positional shape stands for.
pub(super) fn shape_with_implicit_keys(mut entries: Vec<ShapeEntry>) -> PhpType {
    let sequential = entries.iter().enumerate().all(|(i, entry)| {
        !entry.optional && entry.key.as_deref().and_then(canonical_int_key) == Some(i as i64)
    });
    if sequential {
        for entry in &mut entries {
            entry.key = None;
        }
    }
    PhpType::array_shape(entries)
}

/// The key type an array-like carries, as a domain a caller may report
/// verbatim.
///
/// [`PhpType::iterable_key_type`] answers `int` for the shapes that name
/// only a value type (`array<T>`, `T[]`, bare `array`), which is the useful
/// guess for iteration but an over-claim for anything reporting a key back
/// to the user. Those come back as `None` here so the caller can decline
/// rather than invent an `int` the argument never promised.
pub(crate) fn array_key_domain(ty: &PhpType) -> Option<PhpType> {
    (!ty.has_open_key_domain())
        .then(|| ty.iterable_key_type())
        .flatten()
}
