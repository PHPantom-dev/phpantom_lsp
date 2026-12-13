//! The array `array_column()` builds from rows that are arrays or objects.

use crate::php_type::{KeyOrder, PhpType, ShapeEntry, TypeKind, canonical_int_key};

use super::{
    ArrayFuncArgs, ObjectProperty, literal_array_key, position_slots, renumbered_list,
    shape_with_implicit_keys,
};

/// `array_column($array, $column_key, $index_key)` over rows that are
/// arrays or objects. Mirrors PHPStan's `ArrayColumnHelper`.
///
/// A constant shape of rows gives the shape `array_column()` builds: each
/// row's column in order, a row lacking it skipped, keyed by the row's index
/// column when that holds a literal key (a later row overwriting an earlier
/// one of the same key) and appended otherwise. Any other array gives a list
/// of the column's type, or an array keyed by the index column's.
///
/// `None` when a key argument is not a literal (or `null`) or a row is
/// neither an array nor an object of a class that can be loaded, which
/// leaves the stub's `array`.
pub(super) fn array_column_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    if (0..3).any(|i| args.is_spread(i) || args.is_named(i)) {
        return None;
    }
    let column = array_column_key_arg(args, 1)?;
    let index = if args.has_arg(2) {
        array_column_key_arg(args, 2)?
    } else {
        None
    };
    let input = args.arg_raw_type(0)?;
    if let TypeKind::ArrayShape(rows, order) = input.kind()
        && let Some(shape) =
            array_column_shape(args, rows, *order, column.as_deref(), index.as_deref())
    {
        return Some(shape);
    }
    if let Some(unsealed) = input.as_unsealed_shape()
        && let Some(shape) =
            array_column_unsealed(args, unsealed, column.as_deref(), index.as_deref())
    {
        return Some(shape);
    }
    if input.is_empty_array_shape() {
        return Some(PhpType::array_shape(Vec::new()));
    }
    let row = input.iterable_element_type()?;
    let (value, certain) = match row_offset(args, &row, column.as_deref())? {
        RowOffset::Never => return Some(PhpType::array_shape(Vec::new())),
        RowOffset::Certain(value) => (value, true),
        RowOffset::Maybe(value) => (value, false),
    };
    let non_empty = certain && input.is_provably_non_empty();
    let Some(index) = index else {
        let list = PhpType::list(value);
        return Some(if non_empty {
            list.non_empty_array_form()
        } else {
            list
        });
    };
    let normalize = super::super::array_shape_writes::normalize_array_key_type_keeping_literals;
    let key = match row_offset(args, &row, Some(&index))? {
        RowOffset::Never => PhpType::int(),
        RowOffset::Certain(key) => normalize(&key)?,
        // A row without the index column is appended, under an int key
        // that absorbs every literal int one.
        // A key nothing is known about is cast to some key.
        RowOffset::Maybe(key) if key.is_mixed() => PhpType::named(crate::atom::atom("array-key")),
        RowOffset::Maybe(key) => {
            // An array is no key: PHP 8 throws for one, so only the rows
            // holding something else leave a key behind, beside the int a
            // row without the column is appended under.
            let kept: Vec<PhpType> = key
                .union_members()
                .into_iter()
                .filter(|member| !member.is_array_like())
                .cloned()
                .collect();
            let key = if kept.is_empty() {
                PhpType::int()
            } else {
                normalize(&PhpType::union(kept))?
            };
            let mut members: Vec<PhpType> = key
                .union_members()
                .into_iter()
                .filter(|member| !member.is_int_literal() && !member.is_int())
                .cloned()
                .collect();
            members.push(PhpType::int());
            PhpType::union(members)
        }
    };
    // A literal key beside the `string` or `int` another row is keyed by
    // says nothing more.
    let array = PhpType::generic_array(PhpType::join_runtime_value_types(vec![key]), value);
    Some(if non_empty {
        array.non_empty_array_form()
    } else {
        array
    })
}

/// A column or index key argument of `array_column()`: `Some(Some(keys))`
/// for a literal key or a union of them, `Some(None)` for `null`, and
/// `None` for anything that cannot be read.
fn array_column_key_arg(args: &dyn ArrayFuncArgs, index: usize) -> Option<Option<Vec<String>>> {
    let ty = args.arg_raw_type(index)?;
    if ty.is_null() {
        return Some(None);
    }
    ty.union_members()
        .into_iter()
        .map(literal_array_key)
        .collect::<Option<_>>()
        .map(Some)
}

/// What `array_column()` reads out of one row at a key.
enum RowOffset {
    /// No row has the key, so every row is skipped.
    Never,
    /// Every row has the key, holding this.
    Certain(PhpType),
    /// A row may lack the key; the ones that have it hold this.
    Maybe(PhpType),
}

/// The value a row of type `row` holds at any of `keys` (the whole row for
/// `None`), or `None` when the row is neither an array nor an object
/// [`ArrayFuncArgs::object_property`] can read.
fn row_offset(
    args: &dyn ArrayFuncArgs,
    row: &PhpType,
    keys: Option<&[String]>,
) -> Option<RowOffset> {
    let Some(keys) = keys else {
        return Some(RowOffset::Certain(row.clone()));
    };
    let mut values: Vec<PhpType> = Vec::new();
    let mut certain = true;
    for member in row.union_members() {
        for key in keys {
            match member.kind() {
                TypeKind::ArrayShape(..) => match member.shape_entry(key) {
                    Some(entry) => {
                        certain &= !entry.optional;
                        values.push(entry.value_type.clone());
                    }
                    None => certain = false,
                },
                _ if member.is_array_like() && !member.is_iterable() => {
                    certain = false;
                    values.push(
                        member
                            .iterable_element_type()
                            .unwrap_or_else(PhpType::mixed),
                    );
                }
                _ if member.is_object_like() => match args.object_property(member, key)? {
                    ObjectProperty::Readable(value) => values.push(value),
                    ObjectProperty::Missing => {}
                    // One row that may or may not have the property says
                    // nothing certain about any of them.
                    ObjectProperty::MaybeReadable(value) => return Some(RowOffset::Maybe(value)),
                    ObjectProperty::Unknown => return Some(RowOffset::Maybe(PhpType::mixed())),
                },
                _ => return None,
            }
        }
    }
    Some(match values.len() {
        0 => RowOffset::Never,
        _ if certain => RowOffset::Certain(PhpType::union(values)),
        _ => RowOffset::Maybe(PhpType::union(values)),
    })
}

/// [`array_column_type`] over a constant shape of `rows`, or `None` when a
/// row may or may not have the column, or its key cannot be told.
fn array_column_shape(
    args: &dyn ArrayFuncArgs,
    rows: &[ShapeEntry],
    order: KeyOrder,
    column: Option<&[String]>,
    index: Option<&[String]>,
) -> Option<PhpType> {
    let column_rows = column_entries(args, rows, order, column, index)?;
    if order == KeyOrder::Unknown {
        return Some(column_of_unordered_rows(
            column_rows.entries,
            &column_rows.appended,
            column_rows.indexed_by_int,
        ));
    }
    Some(shape_with_implicit_keys(column_rows.entries))
}

/// The entries `array_column()` builds out of the listed rows of a shape.
struct ColumnRows {
    entries: Vec<ShapeEntry>,
    /// Which of `entries` were appended rather than keyed by the index.
    appended: Vec<bool>,
    /// Whether a row is keyed by an integer index, which moves where the
    /// appended entries start.
    indexed_by_int: bool,
}

/// [`ColumnRows`] of `rows` in `order`, or `None` where
/// [`array_column_shape`] gives up.
fn column_entries(
    args: &dyn ArrayFuncArgs,
    rows: &[ShapeEntry],
    order: KeyOrder,
    column: Option<&[String]>,
    index: Option<&[String]>,
) -> Option<ColumnRows> {
    let mut entries: Vec<ShapeEntry> = Vec::new();
    // Which of `entries` were appended rather than keyed by the index.
    let mut appended: Vec<bool> = Vec::new();
    let mut indexed_by_int = false;
    let mut next_index: i64 = 0;
    // An optional entry appended leaves the position of every later one open.
    let mut appended_optional = false;
    for row in rows {
        let value = match row_offset(args, &row.value_type, column)? {
            RowOffset::Never => continue,
            RowOffset::Certain(value) => value,
            RowOffset::Maybe(_) => return None,
        };
        let key = match index {
            None => None,
            Some(index) => match row_offset(args, &row.value_type, Some(index))? {
                RowOffset::Never => None,
                RowOffset::Certain(key) => Some(literal_array_key(&key)?),
                RowOffset::Maybe(_) => return None,
            },
        };
        let was_appended = key.is_none();
        let key = match key {
            Some(key) => {
                if let Some(n) = canonical_int_key(&key) {
                    next_index = next_index.max(n + 1);
                    indexed_by_int = true;
                }
                key
            }
            None => {
                // Rows in an order that is not known take their positions
                // by count alone (see `column_of_unordered_rows`).
                if appended_optional && order == KeyOrder::Listed {
                    return None;
                }
                appended_optional = row.optional;
                let key = next_index.to_string();
                next_index += 1;
                key
            }
        };
        match entries
            .iter_mut()
            .find(|entry| entry.key.as_deref() == Some(key.as_str()))
        {
            Some(entry) if !entry.optional && !row.optional => entry.value_type = value,
            Some(_) => return None,
            None => {
                entries.push(ShapeEntry {
                    key: Some(key),
                    value_type: value,
                    optional: row.optional,
                });
                appended.push(was_appended);
            }
        }
    }
    Some(ColumnRows {
        entries,
        appended,
        indexed_by_int,
    })
}

/// [`array_column_type`] over an unsealed shape of rows: the listed rows
/// give the listed entries, and the rows its tail may hold give the tail.
///
/// The tail's rows may sit anywhere among the listed ones, so the listed
/// rows are read in an order that is not known, and where the tail's rows
/// are appended they may take any of the positions the listed rows are
/// appended at. `None` where the keys cannot be told: a row that may lack
/// the column or the index, a tail row keyed by an integer or by a key
/// that is not a literal, or an appended entry whose position an integer
/// index moves.
fn array_column_unsealed(
    args: &dyn ArrayFuncArgs,
    unsealed: &crate::php_type::UnsealedShape,
    column: Option<&[String]>,
    index: Option<&[String]>,
) -> Option<PhpType> {
    let TypeKind::ArrayShape(rows, order) = unsealed.shape.kind() else {
        return None;
    };
    let tail_value = match row_offset(args, &unsealed.value, column)? {
        // No row of the tail has the column, so it adds nothing.
        RowOffset::Never => return array_column_shape(args, rows, *order, column, index),
        RowOffset::Certain(value) => value,
        RowOffset::Maybe(_) => return None,
    };
    // The keys the tail's rows are stored under, `None` when appended.
    let tail_keys: Option<Vec<String>> = match index {
        None => None,
        Some(index) => match row_offset(args, &unsealed.value, Some(index))? {
            RowOffset::Never => None,
            RowOffset::Certain(key) => {
                let keys: Vec<String> = key
                    .union_members()
                    .into_iter()
                    .map(literal_array_key)
                    .collect::<Option<_>>()?;
                if keys.iter().any(|key| canonical_int_key(key).is_some()) {
                    return None;
                }
                Some(keys)
            }
            RowOffset::Maybe(_) => return None,
        },
    };
    // The tail of a list comes after the entries it lists.
    let ordered = unsealed.shape.is_list_shape();
    let ColumnRows {
        entries,
        appended,
        indexed_by_int,
    } = column_entries(
        args,
        rows,
        if ordered { *order } else { KeyOrder::Unknown },
        column,
        index,
    )?;
    let tail_appended = tail_keys.is_none();
    let all_appended = appended.iter().all(|appended| *appended);
    let mut entries = if ordered {
        entries
    } else {
        let (positional, keyed): (Vec<_>, Vec<_>) =
            entries.into_iter().zip(appended).partition(|(_, a)| *a);
        if indexed_by_int && (tail_appended || !positional.is_empty()) {
            return None;
        }
        let positional: Vec<ShapeEntry> = positional.into_iter().map(|(entry, _)| entry).collect();
        let mut entries: Vec<ShapeEntry> = keyed.into_iter().map(|(entry, _)| entry).collect();
        entries.extend(position_slots(&positional, |entry| {
            if tail_appended {
                PhpType::join_runtime_value_types(vec![
                    entry.value_type.clone(),
                    tail_value.clone(),
                ])
            } else {
                entry.value_type.clone()
            }
        }));
        entries
    };
    let listed = |entries: Vec<ShapeEntry>| {
        if all_appended || ordered {
            shape_with_implicit_keys(entries)
        } else {
            PhpType::unordered_array_shape(entries)
        }
    };
    let Some(mut tail_keys) = tail_keys else {
        let shape = if all_appended {
            if entries.iter().all(|entry| !entry.optional) {
                for entry in &mut entries {
                    entry.key = None;
                }
            }
            PhpType::list_shape(entries)
        } else {
            listed(entries)
        };
        return Some(PhpType::unsealed_shape(shape, PhpType::int(), tail_value));
    };
    // A tail row may overwrite a listed entry under the same key, which
    // then needs no place in the tail.
    for entry in &mut entries {
        if let Some(key) = entry.key.as_deref()
            && let Some(at) = tail_keys.iter().position(|tail| tail == key)
        {
            tail_keys.swap_remove(at);
            entry.value_type = PhpType::join_runtime_value_types(vec![
                entry.value_type.clone(),
                tail_value.clone(),
            ]);
        }
    }
    let shape = listed(entries);
    if tail_keys.is_empty() {
        return Some(shape);
    }
    let tail_key = PhpType::union(
        tail_keys
            .iter()
            .filter_map(|key| crate::php_type::shape_key_literal(key))
            .collect(),
    );
    Some(PhpType::unsealed_shape(shape, tail_key, tail_value))
}

/// [`array_column_shape`] of rows that come in an order that is not known.
///
/// A row keyed by its index keeps its key, and the rows appended take the
/// positions after the others in an order that is not known either, so
/// each of them holds any of their values. Where an integer index sets
/// where the appended keys start, which depends on the rows before them,
/// only the keys and values the array can hold are known.
fn column_of_unordered_rows(
    entries: Vec<ShapeEntry>,
    appended: &[bool],
    indexed_by_int: bool,
) -> PhpType {
    let (positional, keyed): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .zip(appended)
        .partition(|(_, appended)| **appended);
    let positional: Vec<ShapeEntry> = positional.into_iter().map(|(entry, _)| entry).collect();
    let keyed: Vec<ShapeEntry> = keyed.into_iter().map(|(entry, _)| entry).collect();
    if indexed_by_int && !positional.is_empty() {
        let mut keys: Vec<PhpType> = vec![PhpType::int()];
        keys.extend(
            keyed
                .iter()
                .filter_map(|entry| crate::php_type::shape_key_literal(entry.key.as_deref()?))
                .filter(|key| !key.is_int_literal()),
        );
        let all = keyed.iter().chain(&positional);
        let array = PhpType::generic_array(
            PhpType::join_runtime_value_types(keys),
            PhpType::join_runtime_value_types(all.clone().map(|e| e.value_type.clone()).collect()),
        );
        return if all.into_iter().any(|entry| !entry.optional) {
            array.non_empty_array_form()
        } else {
            array
        };
    }
    let slots = position_slots(&positional, |entry| entry.value_type.clone());
    if keyed.is_empty() {
        return renumbered_list(&slots);
    }
    let mut entries = keyed;
    entries.extend(slots);
    PhpType::unordered_array_shape(entries)
}
