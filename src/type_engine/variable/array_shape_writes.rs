//! Array-shape writes: how a variable's tracked array type changes when
//! an element is assigned, pushed, unset, or `+`-merged into it.

use mago_syntax::cst::*;

use crate::atom::{atom, bytes_to_str, literal_bytes_to_str};
use crate::php_type::{
    KeyOrder, LiteralValue, PhpType, ShapeEntry, TypeKind, class_name_shape_key,
    is_decimal_int_array_key, runtime_shape_keys,
};
use crate::types::ResolvedType;

/// Walk a (possibly nested) `ArrayAccess` chain and return the base
/// subject's scope key and the ordered list of index expressions from
/// outermost to innermost.
///
/// For `$var['a']['b']['c']` returns `Some(("$var", [expr_a, expr_b, expr_c]))`.
/// A property path is as much a base as a variable is: `$this->arr['a']`
/// returns `Some(("$this->arr", [expr_a]))`.  Returns `None` for any other
/// base.
pub(super) fn extract_nested_array_access_chain<'a, 'b>(
    outermost: &'a ArrayAccess<'b>,
) -> Option<(String, Vec<&'a Expression<'b>>)> {
    let mut keys: Vec<&'a Expression<'b>> = Vec::new();
    keys.push(outermost.index);

    let mut current: &'a Expression<'b> = outermost.array;
    loop {
        match current {
            Expression::ArrayAccess(inner) => {
                keys.push(inner.index);
                current = inner.array;
            }
            Expression::Variable(Variable::Direct(dv)) => {
                // We collected keys innermost-first; reverse so the
                // outermost key (closest to the variable) comes first.
                keys.reverse();
                return Some((bytes_to_str(dv.name).to_string(), keys));
            }
            Expression::Access(Access::Property(_) | Access::StaticProperty(_)) => {
                let base =
                    crate::type_engine::type_ops::condition_facts::expr_to_subject_key(current)?;
                keys.reverse();
                return Some((base, keys));
            }
            _ => return None,
        }
    }
}

/// A single key segment in a (possibly nested) array write like
/// `$var['a'][$i]['b'] = …`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ArrayWriteKey {
    /// A string-literal key tracked as a shape entry, e.g. `['name']`.
    Shape(String),
    /// A dynamic (variable / expression / numeric) key tracked as a
    /// generic `array<K, V>` level. Carries the inferred key type.
    ///
    /// `slot` holds the index a written-out integer named, which lets a
    /// write update that positional slot of a tuple-style shape instead
    /// of collapsing the shape into the generic pair.
    ///
    /// `existing` says the key is one the array is known to have already
    /// (a `foreach` over it bound the key), so the write replaces an entry
    /// instead of possibly adding one.
    ///
    /// `built` says the entry is one an earlier write on the same path went
    /// through (`$rows[$id]['name'] = …` before `$rows[$id]['email'] = …`),
    /// so the write completes what that one started: the entries it leaves
    /// are the completed one, not the one half built beside it.
    Keyed {
        key_type: PhpType,
        slot: Option<usize>,
        existing: bool,
        built: bool,
    },
    /// A trailing `[]` append, as in `$var['a'][] = …`. Only ever the
    /// last segment of a chain.
    Append,
}

impl ArrayWriteKey {
    /// The key a literal segment names, as a shape spells it.
    pub(crate) fn literal(&self) -> Option<std::borrow::Cow<'_, str>> {
        match self {
            ArrayWriteKey::Shape(key) => Some(std::borrow::Cow::Borrowed(key)),
            ArrayWriteKey::Keyed {
                slot: Some(slot), ..
            } => Some(std::borrow::Cow::Owned(slot.to_string())),
            _ => None,
        }
    }
}

/// Merge a nested array write with a mix of literal-string and dynamic
/// key segments into the base type.
///
/// Literal segments build/extend array shapes (like
/// [`merge_nested_shape_keys`]); dynamic segments build/extend generic
/// `array<K, V>` levels (like [`merge_keyed_type`]). For example,
/// merging `['data', $count, 'earnings']` with value `Decimal` into a
/// bare `array` produces:
///   `array{data: array<int, array{earnings: Decimal}>}`
///
/// A dynamic write onto an existing shape may land on any of its keys, so
/// the shape widens to the `array<K, V>` its entries and the written pair
/// describe together.
///
/// A trailing [`ArrayWriteKey::Append`] appends to the innermost level,
/// so `$rows[$id][] = $name` starting from `array{}` produces
/// `array<int, list<string>>`. Appending to a shape that tracks literal
/// keys adds the entry PHP's next free integer key would take.
///
/// `in_loop` says whether this write sits lexically inside a loop body.
/// The forward walker re-walks a loop body to a fixed point rather than
/// simulating its actual iteration count, so an append inside one runs an
/// unknowable number of times; `in_loop` keeps such an append widening
/// straight to the `list<T>`/`array<K, V>` it is building instead of
/// growing a tracked shape (or a pile of different-length shape variants)
/// by one entry per re-walk. Outside a loop the write runs exactly once,
/// so it keeps the shape's arity — see [`append_to_shape`].
///
/// `value_type` is stored as given, in a loop too: the loop's fixed-point
/// walk widens what grows from one pass to the next by comparing its passes.
pub(crate) fn merge_nested_array_write(
    base: &PhpType,
    keys: &[ArrayWriteKey],
    value_type: &PhpType,
    in_loop: bool,
) -> PhpType {
    // Every level a write descends through holds at least the entry the
    // write put there, so the result is non-empty even when the tracked
    // key/value pair says nothing about which keys those are. That is what
    // lets a later `foreach` over the array know its body runs, and so
    // keeps a `null` sentinel assigned ahead of that loop from surviving
    // it. A write on only some paths gives the promise back at the branch
    // join, where `array{} | non-empty-array<K, V>` widens to
    // `array<K, V>`.
    //
    // A union of shapes is one of them at runtime, and the write lands in
    // whichever it is. Merging it into the union as a whole found no shape
    // to update and fell back to the generic pair, which pooled every
    // slot's type into one: `$pair[3] = $x` on `list{A, B}|array{C, D}` read
    // back as `array<int, A|B|C|D|X>`. A write to an entry each alternative
    // already has keeps each the kind of array it is, so it lands in each
    // too. Any other write pools a union of generic arrays into one, but
    // an unsealed shape among them has entries no pooled pair can hold, so
    // a union holding one takes the write member by member as well.
    //
    // The shapes the write leaves join the way two paths' shapes do. A
    // write lands the same entry in each, so one that only lacked a key the
    // other holds folds into it (`array{b: 2}|array{a: 1, b: 2}` is
    // `array{a?: 1, b: 2}`), and a conditional append grows the type by an
    // optional entry rather than doubling it. Past the limit a branch join
    // folds its shapes at, these fold too: a write that leaves several
    // shapes in each alternative multiplies them with every statement.
    if let TypeKind::Union(members) = base.kind()
        && (members
            .iter()
            .all(|member| member.shape_entries().is_some())
            || members
                .iter()
                .all(|member| writes_existing_entry(member, keys))
            || (members.iter().all(PhpType::is_array_like)
                && members
                    .iter()
                    .any(|member| member.as_unsealed_shape().is_some())))
    {
        return PhpType::union_of_written_shapes(
            members
                .iter()
                .flat_map(|member| {
                    merge_nested_array_write(member, keys, value_type, in_loop)
                        .union_members()
                        .into_iter()
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .collect(),
            in_loop,
        );
    }
    // A write to an entry the array already has proves the array holds that
    // entry, so it is non-empty either way.
    keeping_next_index(
        base,
        merge_nested_array_write_inner(base, keys, value_type, in_loop),
    )
    .non_empty_array_form()
}

/// `written`, the shape a write or removal turned `base` into, still
/// handing its next `[]` append the index `base` would have: neither a
/// write past the keys it lists nor an `unset()` lowers it (see
/// [`TypeKind::NextIndexShape`]).
///
/// A shape that does not know the order of its keys does not learn it from
/// a write either.
fn keeping_next_index(base: &PhpType, written: PhpType) -> PhpType {
    let written = if base.has_unknown_key_order() {
        written.with_key_order(KeyOrder::Unknown)
    } else {
        written
    };
    match base.raw_kind() {
        TypeKind::NextIndexShape(_, next) => PhpType::with_next_index(written, *next),
        _ => written,
    }
}

/// The element type the generic array `base` holds once `value_type` is
/// written over one of its entries: the values its entries held, and the
/// one written.
///
/// The members are gathered the way [`merge_keyed_type_inner`] gathers
/// them, so a written member [`PhpType::equivalent`] to one the entries
/// already hold (a template and its own bound) does not join it twice.
fn element_after_overwrite(base: &PhpType, value_type: &PhpType) -> PhpType {
    let existing = base.iterable_element_type();
    let mut members: Vec<PhpType> = existing
        .iter()
        .flat_map(|element| element.union_members())
        .filter(|member| !member.is_empty())
        .cloned()
        .collect();
    for member in value_type.union_members() {
        if !member.is_empty() && !members.iter().any(|held| held.equivalent(member)) {
            members.push(member.clone());
        }
    }
    if members.is_empty() {
        return value_type.clone();
    }
    join_element_types(members, value_type, existing.as_ref())
}

/// Whether the first segment of `keys` writes an entry `base` already has,
/// keeping `base` the kind of array it is.
fn writes_existing_entry(base: &PhpType, keys: &[ArrayWriteKey]) -> bool {
    matches!(
        keys.first(),
        Some(ArrayWriteKey::Keyed { existing: true, .. })
    ) && with_element_type(base, &PhpType::mixed()).is_some()
}

fn merge_nested_array_write_inner(
    base: &PhpType,
    keys: &[ArrayWriteKey],
    value_type: &PhpType,
    in_loop: bool,
) -> PhpType {
    debug_assert!(!keys.is_empty());
    match &keys[0] {
        ArrayWriteKey::Shape(key) => {
            if keys.len() == 1 {
                merge_shape_key(base, key, value_type)
            } else {
                let inner_base = shape_slot_base(base, key);
                let inner_merged =
                    merge_nested_array_write(&inner_base, &keys[1..], value_type, in_loop);
                merge_shape_key(base, key, &inner_merged)
            }
        }
        ArrayWriteKey::Keyed {
            key_type,
            slot,
            existing,
            ..
        } => {
            // Writing an entry the array already has changes only what its
            // entries hold. The key type, and with it a list's promise, stay
            // as they were. An unsealed shape answers `kind()` with its
            // widened `array<K, V>`, which would drop the entries it lists,
            // so it takes the shape path below instead.
            if base.as_unsealed_shape().is_none() && writes_existing_entry(base, keys) {
                let element = if keys.len() == 1 {
                    element_after_overwrite(base, value_type)
                } else {
                    // The write changed one entry, so the others still hold
                    // what they held. An entry that was a shape is rewritten
                    // key by key, as PHPStan does; any other element joins
                    // the written one, and `mixed` already covers it. An
                    // entry an earlier write built is the one this write
                    // completes, which joining would keep half built.
                    let built = matches!(keys[0], ArrayWriteKey::Keyed { built: true, .. });
                    let old = base.iterable_element_type();
                    match old {
                        Some(old) if old.is_mixed() => old,
                        old => {
                            let written = merge_nested_array_write(
                                &keyed_slot_base(base),
                                &keys[1..],
                                value_type,
                                in_loop,
                            );
                            match old {
                                Some(old)
                                    if !built
                                        && !old.is_empty()
                                        && old.shape_entries().is_none() =>
                                {
                                    PhpType::join_runtime_value_types(vec![old, written])
                                }
                                _ => written,
                            }
                        }
                    }
                };
                if let Some(updated) = with_element_type(base, &element) {
                    return updated;
                }
            }
            // A written-out index into a shape that already has that slot,
            // positional or spelled out as an integer key, updates it in
            // place, keeping the shape's arity and the slots the write did
            // not name. Folding it into the generic pair instead would
            // union every slot's type together, so reading any one of them
            // back gives the union.
            if let Some(slot) = slot
                && let Some(entries) = base.shape_entries()
                && let Some(index) = integer_keyed_entry_index(entries, *slot)
                    .or_else(|| positional_entry_index(entries, *slot))
            {
                let inner_merged = if keys.len() == 1 {
                    value_type.clone()
                } else {
                    merge_nested_array_write(
                        &entries[index].value_type,
                        &keys[1..],
                        value_type,
                        in_loop,
                    )
                };
                let mut updated: Vec<ShapeEntry> = entries.to_vec();
                updated[index].value_type = inner_merged;
                updated[index].optional = false;
                crate::php_type::spell_sequential_keys_by_position(&mut updated);
                return PhpType::array_shape(updated);
            }
            // A written-out index the shape does not have yet adds that
            // slot, the same way a string key adds its entry, and `[]` is
            // no exception: the array PHP builds is exactly that shape.
            if let Some(slot) = slot
                && let TypeKind::ArrayShape(entries, _) = base.kind()
                && let Some(runtime_keys) = runtime_shape_keys(entries)
            {
                let slot_key = slot.to_string();
                if !runtime_keys.contains(&slot_key) {
                    let inner_merged = if keys.len() == 1 {
                        value_type.clone()
                    } else {
                        merge_nested_array_write(
                            &PhpType::array_shape(Vec::new()),
                            &keys[1..],
                            value_type,
                            in_loop,
                        )
                    };
                    if i64::try_from(*slot).ok() == base.next_free_index() {
                        return append_to_shape(base, entries, &inner_merged);
                    }
                    let mut updated: Vec<ShapeEntry> = entries.to_vec();
                    updated.push(ShapeEntry {
                        key: Some(slot_key),
                        value_type: inner_merged,
                        optional: false,
                    });
                    // Refilling the index an `unset()` emptied makes the keys
                    // run `0, 1, 2, …` again, though an append still lands
                    // past them.
                    crate::php_type::spell_sequential_keys_by_position(&mut updated);
                    return PhpType::array_shape(updated);
                }
            }
            if keys.len() == 1
                && *existing
                && let Some(updated) = write_existing_key_into_shape(base, key_type, value_type)
            {
                return updated;
            }
            if keys.len() == 1
                && let Some(updated) =
                    write_int_range_key_into_shape(base, key_type, value_type, in_loop)
            {
                return updated;
            }
            if keys.len() == 1
                && let Some(entries) = base.shape_entries()
                && let Some(updated) =
                    write_literal_keys_into_shape(entries, key_type, value_type, in_loop)
            {
                return updated;
            }
            if let Some(updated) =
                write_dynamic_key_into_shape(base, keys, key_type, value_type, in_loop)
            {
                return updated;
            }
            if keys.len() == 1 {
                return keyed_by_int_range(
                    merge_keyed_type_inner(base, key_type, value_type, true),
                    base,
                    key_type,
                );
            }
            // The write lands in one entry, which the key may name among the
            // ones the array holds or add, and the entries it does not name
            // hold what they held. A write into a generic array joins the
            // keys and values it already holds, so what it leaves in an
            // entry the array had takes in the others but for their being
            // empty, and replaces the element type the way PHPStan's does.
            // A shape entry holds the keys it lists and no others, so there
            // the element type is the joined three: an entry as it was, one
            // the write went through, and one it created from nothing.
            // Replacing it would make every entry hold the key the write
            // added below, and an entry the key creates hold the others too.
            let inner_base = keyed_slot_base(base);
            let inner_merged =
                merge_nested_array_write(&inner_base, &keys[1..], value_type, in_loop);
            let element = if inner_base.is_empty_array_shape()
                || inner_base.shape_entries().is_none()
            {
                inner_merged
            } else {
                let created = merge_nested_array_write(
                    &PhpType::array_shape(Vec::new()),
                    &keys[1..],
                    value_type,
                    in_loop,
                );
                PhpType::union_of_written_shapes(vec![inner_base, inner_merged, created], in_loop)
            };
            keyed_by_int_range(
                merge_keyed_type_inner(base, key_type, &element, false),
                base,
                key_type,
            )
        }
        ArrayWriteKey::Append => {
            debug_assert_eq!(keys.len(), 1, "`[]` is only valid as the last segment");
            // A shape that tracks literal keys keeps them, and the append
            // lands on the next free integer key beside them. Outside a
            // loop a purely positional shape keeps its arity the same way;
            // inside one it takes the general mutation treatment instead,
            // because the number of appends the walker sees is not the
            // number of times the statement actually runs.
            if let TypeKind::ArrayShape(entries, _) = base.kind()
                && (!in_loop || entries.iter().any(|entry| entry.key.is_some()))
            {
                return append_to_shape(base, entries, value_type);
            }
            merge_push_type(base, value_type)
        }
    }
}

/// Apply an `unset($var[key1][key2]…)` element removal to a (possibly
/// nested) array type.
///
/// `keys` holds the array-access keys from outermost to innermost, each
/// `Some(literal)` for a string-literal key or `None` for a dynamic one —
/// mirroring [`ArrayWriteKey::Shape`]/[`ArrayWriteKey::Keyed`] but without
/// carrying a value type, since removal needs no new one. The innermost
/// level applies [`PhpType::after_element_unset`]; outer levels reuse the
/// same auto-vivifying descent as [`merge_nested_array_write`] to find the
/// slot the removal lands in, then write the updated slot back.
pub(super) fn apply_nested_array_unset(base: &PhpType, keys: &[Option<String>]) -> PhpType {
    debug_assert!(!keys.is_empty());
    let key = keys[0].as_deref();
    if keys.len() == 1 {
        return base.after_element_unset(key);
    }
    // Removing an entry never creates the arrays above it, so a value of
    // unknown type stays unknown rather than becoming one built to hold
    // the path.  A truthy one may have lost its only entry.
    if base.is_mixed() || base.is_named("non-empty-mixed") {
        return PhpType::mixed();
    }
    // An `ArrayAccess` object is still that object once an entry it gives
    // access to is gone.
    if base.is_object_like() && !base.is_array_like() {
        return base.clone();
    }
    let inner_base = match key {
        Some(k) => shape_slot_base(base, k),
        None => keyed_slot_base(base),
    };
    let inner_updated = apply_nested_array_unset(&inner_base, &keys[1..]);
    match key {
        Some(k) => keeping_next_index(base, merge_shape_key(base, k, &inner_updated)),
        // Unsetting below an entry never creates one, so the outer array
        // keeps its keys (and with them a list's promise). Only the entry
        // the key names changes; the others hold what they held.
        None if let Some(updated) = with_element_type(
            base,
            &PhpType::join_runtime_value_types(vec![inner_base.clone(), inner_updated.clone()]),
        ) =>
        {
            updated
        }
        None => {
            let key_type = base
                .iterable_key_type()
                .unwrap_or_else(|| PhpType::union(vec![PhpType::int(), PhpType::string()]));
            merge_keyed_type(base, &key_type, &inner_updated)
        }
    }
}

/// `base` with each of its entries holding `element` instead, keeping the
/// kind of array it is (`list<T>`, `non-empty-array<K, T>`, `T[]`). `None`
/// for a shape, which tracks its entries one by one, or anything that is not
/// an array.
fn with_element_type(base: &PhpType, element: &PhpType) -> Option<PhpType> {
    match base.kind() {
        TypeKind::Array(_) => Some(PhpType::array_of(element.clone())),
        TypeKind::Generic(generic)
            if matches!(
                generic.name.as_str(),
                "array" | "non-empty-array" | "list" | "non-empty-list"
            ) && !generic.args.is_empty() =>
        {
            let mut args = generic.args.clone();
            *args.last_mut()? = element.clone();
            Some(PhpType::generic_atom(generic.name, args))
        }
        _ => None,
    }
}

/// `merged`, the array a write through `key_type` turned `base` into, keyed
/// by the integers `base`'s keys and the written one can be, the way PHPStan
/// keys it.
///
/// A list's keys are `int<0, max>`: a write under `$i + 2` past an index
/// the list holds adds a key in the same range, and one under
/// `count($list) - 5` a key no lower than `-4`. An array keyed by a range
/// keeps one the same way. A range takes in the integers it touches, and
/// keeps apart the ones it does not. `merged` is returned as it is when
/// `base`'s keys or the written key are not integers, when no range is
/// among them (a domain of literals is kept as literals), or when they
/// cover every integer.
fn keyed_by_int_range(merged: PhpType, base: &PhpType, key_type: &PhpType) -> PhpType {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    let int_intervals = |ty: &PhpType| -> Option<Vec<IntInterval>> {
        ty.union_members()
            .into_iter()
            .map(|member| {
                if matches!(member.kind(), TypeKind::Nullable(_)) {
                    return None;
                }
                IntInterval::of_int(member)
            })
            .collect()
    };
    let held = match base.kind() {
        TypeKind::Generic(generic)
            if generic.args.len() == 1
                && matches!(generic.name.as_str(), "list" | "non-empty-list") =>
        {
            vec![IntInterval {
                min: Some(0),
                max: None,
            }]
        }
        TypeKind::Generic(generic)
            if generic.args.len() == 2
                && matches!(generic.name.as_str(), "array" | "non-empty-array")
                && !generic.args[0].is_benevolent() =>
        {
            match int_intervals(&generic.args[0]) {
                Some(held) => held,
                None => return merged,
            }
        }
        _ => return merged,
    };
    let Some(mut intervals) = int_intervals(key_type) else {
        return merged;
    };
    intervals.extend(held);
    let is_range = |interval: &IntInterval| interval.min != interval.max || interval.min.is_none();
    if !intervals.iter().any(is_range) {
        return merged;
    }
    let keys = IntInterval::merged(intervals);
    if keys.contains(&IntInterval::UNBOUNDED) {
        return merged;
    }
    let keys = PhpType::union(keys.into_iter().map(IntInterval::into_type).collect());
    match merged.kind() {
        TypeKind::Generic(generic) if generic.args.len() == 2 => {
            PhpType::generic_atom(generic.name, vec![keys, generic.args[1].clone()])
        }
        _ => merged,
    }
}

/// Extend a tracked shape with the entry a `[]` append writes.
///
/// PHP hands an append the next free integer key, so the shape keeps every
/// key it already tracks and gains one more, holding on to the exact value
/// written the same way an array literal's own entries do — a shape is
/// only worth tracking at all because it is exact, and unlike a mutation
/// onto a generic `array<K, V>` pair this keeps the shape's arity rather
/// than folding into a wider domain. When an optional integer-keyed entry
/// leaves that index open, the append lands at each index it can take (see
/// [`append_past_optional_keys`]).
fn append_to_shape(base: &PhpType, entries: &[ShapeEntry], value_type: &PhpType) -> PhpType {
    let Some(index) = base.next_free_index() else {
        return append_past_optional_keys(base, entries, value_type)
            .unwrap_or_else(|| merge_keyed_type(base, &PhpType::int(), value_type));
    };
    // A positional entry is read back by counting the positional entries
    // before it, so it only spells the same key the append writes while no
    // explicit integer key has moved the index along.
    let positional_count = entries.iter().filter(|entry| entry.key.is_none()).count() as i64;
    let mut merged = entries.to_vec();
    merged.push(ShapeEntry {
        key: (index != positional_count).then(|| index.to_string()),
        value_type: value_type.clone(),
        optional: false,
    });
    let shape = PhpType::array_shape(merged);
    if base.is_list_shape() && index == positional_count {
        PhpType::as_list_shape(shape)
    } else {
        shape
    }
}

/// A `[]` append to a shape whose optional integer-keyed entries leave the
/// next free index open: one alternative per index the append can land on,
/// folded back into as few shapes as describe them. `array{0: A, 1?: B}`
/// gains `C` at `1` when the `B` entry is absent and at `2` when it is
/// there, which folds to `array{0: A, 1: B|C, 2?: C}`.
///
/// In each alternative the entries at or past the index it appends at are
/// absent, and the one just before it is present. A list holds every index
/// below its length, so there all the ones before it are.
fn append_past_optional_keys(
    base: &PhpType,
    entries: &[ShapeEntry],
    value_type: &PhpType,
) -> Option<PhpType> {
    let keys = runtime_shape_keys(entries)?;
    let int_keys: Vec<Option<i64>> = keys
        .iter()
        .map(|key| crate::php_type::canonical_int_key(key))
        .collect();
    let mut required_next: i64 = 0;
    for (entry, key) in entries.iter().zip(&int_keys) {
        if let Some(key) = key
            && !entry.optional
        {
            required_next = required_next.max(key.checked_add(1)?);
        }
    }
    let mut indexes = vec![required_next];
    for (entry, key) in entries.iter().zip(&int_keys) {
        if let Some(key) = key
            && entry.optional
        {
            let after = key.checked_add(1)?;
            if after > required_next {
                indexes.push(after);
            }
        }
    }
    indexes.sort_unstable();
    indexes.dedup();

    let list = base.is_list_shape();
    let alternatives = indexes
        .iter()
        .map(|&index| {
            let mut variant: Vec<ShapeEntry> = Vec::with_capacity(entries.len() + 1);
            for ((entry, key), int_key) in entries.iter().zip(&keys).zip(&int_keys) {
                match int_key {
                    Some(int_key) if *int_key >= index => {}
                    Some(int_key) => variant.push(ShapeEntry {
                        key: Some(key.clone()),
                        value_type: entry.value_type.clone(),
                        optional: entry.optional && !list && int_key + 1 != index,
                    }),
                    None => variant.push(entry.clone()),
                }
            }
            variant.push(ShapeEntry {
                key: Some(index.to_string()),
                value_type: value_type.clone(),
                optional: false,
            });
            // The leading entries that sit at `0, 1, 2, …` are spelled
            // positionally, the way an append to a shape with no optional
            // entry spells them. A branch join only keeps a positional shape
            // apart from `array{}` rather than making every entry optional.
            for (position, entry) in variant.iter_mut().enumerate() {
                if entry.optional
                    || entry
                        .key
                        .as_deref()
                        .and_then(crate::php_type::canonical_int_key)
                        != i64::try_from(position).ok()
                {
                    break;
                }
                entry.key = None;
            }
            let shape = PhpType::array_shape(variant);
            if list {
                PhpType::as_list_shape(shape)
            } else {
                shape
            }
        })
        .collect();
    Some(PhpType::fold_key_subset_shapes(alternatives))
}

/// The value a `[]` append whose value has no type stores, when the write
/// goes below `keys` (the segments before the trailing append) into `base`.
///
/// A level that already holds a generic array keeps its element type, so a
/// call the engine could not type does not widen a tracked `list<User>` to
/// `list<mixed>`. A level the write creates, or an empty one, holds
/// `mixed`. `None` leaves the write out: a level holding something else (a
/// shape with entries, or a value of unknown type) is better left as it was
/// than pinned to an entry of no known type.
pub(crate) fn untyped_append_value(base: &PhpType, keys: &[ArrayWriteKey]) -> Option<PhpType> {
    let mut level = base.clone();
    for key in keys {
        level = match key {
            ArrayWriteKey::Shape(key) => shape_slot_base(&level, key),
            ArrayWriteKey::Keyed { .. } => keyed_slot_base(&level),
            ArrayWriteKey::Append => return None,
        };
    }
    if level.is_empty_array_shape() {
        return Some(PhpType::mixed());
    }
    if level.shape_entries().is_some() {
        return None;
    }
    with_element_type(&level, &PhpType::mixed())?;
    level
        .iterable_element_type()
        .filter(|element| !element.is_empty() && !element.is_mixed())
        .or_else(|| (!keys.is_empty()).then(PhpType::mixed))
}

/// What the entry each dynamic key among the leading segments of `keys`
/// names holds once the write below `base` has gone through it, by the
/// position of the segment: `None` for a literal key, whose entry the shape
/// above it tracks already, and nothing for the segment the write ends on.
///
/// A dynamic key may name an entry the array holds or one the write
/// creates, so the entry is either of those once written, unless the key is
/// known to name an entry the array has.
pub(crate) fn written_through_entries(
    base: &PhpType,
    keys: &[ArrayWriteKey],
    value_type: &PhpType,
    in_loop: bool,
) -> Vec<Option<PhpType>> {
    let mut entries = Vec::new();
    let mut level = base.clone();
    for depth in 0..keys.len().saturating_sub(1) {
        let entry_before = match &keys[depth] {
            ArrayWriteKey::Shape(key) => {
                level = shape_slot_base(&level, key);
                entries.push(None);
                continue;
            }
            ArrayWriteKey::Keyed { existing, .. } => {
                let held = keyed_slot_base(&level);
                if *existing || held.is_empty_array_shape() {
                    held
                } else {
                    PhpType::union(vec![PhpType::array_shape(Vec::new()), held])
                }
            }
            ArrayWriteKey::Append => break,
        };
        entries.push(Some(merge_nested_array_write(
            &entry_before,
            &keys[depth + 1..],
            value_type,
            in_loop,
        )));
        level = entry_before;
    }
    entries
}

/// The type an inner write should build on for the shape entry `key`.
///
/// A missing entry auto-vivifies: PHP creates an empty array there, so an
/// empty shape (rather than an unconstrained `array`) is the honest
/// starting point — it lets the nested merge below build a precise type
/// instead of unioning against `mixed`.
fn shape_slot_base(base: &PhpType, key: &str) -> PhpType {
    if let Some(value) = base.shape_value_type(key) {
        return value.clone();
    }
    // An entry of a plain `array`, or one an unsealed shape does not list,
    // may already hold an array with keys of its own, so the inner write
    // builds on what the tail says it holds.
    if let Some(unsealed) = base.as_unsealed_shape() {
        return if unsealed.value.is_mixed() {
            PhpType::named(atom("array"))
        } else {
            keyed_slot_base(&PhpType::generic_array(
                unsealed.key.clone(),
                unsealed.value.clone(),
            ))
        };
    }
    if is_bare_array(base) {
        return PhpType::named(atom("array"));
    }
    // A base that tracks one value type for every key already describes
    // what sits under this one, tracked or not.
    if matches!(base.kind(), TypeKind::ArrayShape(..)) {
        return PhpType::array_shape(Vec::new());
    }
    keyed_slot_base(base)
}

/// The type an inner write should build on below a dynamic key segment.
///
/// Like [`shape_slot_base`], an unknown element type auto-vivifies to an
/// empty shape rather than an unconstrained `array`.
fn keyed_slot_base(base: &PhpType) -> PhpType {
    match base.iterable_element_type() {
        Some(elem) if !elem.is_empty() && !elem.is_mixed() => elem,
        _ => PhpType::array_shape(Vec::new()),
    }
}

/// Extract a string key from an array access index expression.
///
/// Returns `Some(key)` for string-literal keys like `'name'` or `"age"`.
/// Returns `None` for numeric keys, variable indices, and other
/// non-string-literal expressions — these are not tracked as shape
/// entries.
pub(super) fn extract_array_key_for_shape(index: &Expression<'_>) -> Option<String> {
    if let Expression::Literal(Literal::String(s)) = index {
        let key = match s.value {
            Some(bytes) => literal_bytes_to_str(bytes)?.to_string(),
            None => crate::text_scan::unquote_php_string(bytes_to_str(s.raw))
                .unwrap_or(bytes_to_str(s.raw))
                .to_string(),
        };
        // PHP casts canonical decimal-integer strings (including negatives)
        // to int keys. Keep non-canonical numeric-looking strings such as
        // `"08"`, `"+8"`, and `"1.5"` as exact shape keys.
        if is_decimal_int_array_key(&key) {
            return None;
        }
        Some(key)
    } else {
        None
    }
}

/// The key an index expression names, as [`PhpType::after_element_unset`]
/// takes it: a string key as written, an integer key (or a string PHP casts
/// to one) in decimal. `None` for a key that is not a literal.
pub(super) fn extract_unset_key(index: &Expression<'_>) -> Option<String> {
    crate::type_engine::type_ops::condition_facts::array_index_literal_key(index)
}

/// The key a write through an index resolved to `key_type` lands on, when
/// that type is a single literal: `Ok` holds a string key a shape tracks by
/// name, `Err` the integer index of a slot. A literal held in a variable
/// (`$k = 'c'; $a[$k] = …`) names its entry as surely as one written at
/// the write site.
pub(super) fn literal_write_key(key_type: &PhpType) -> Option<Result<String, usize>> {
    if let Some(class) = key_type.as_class_name_literal() {
        return Some(Ok(class_name_shape_key(class)));
    }
    match key_type.as_literal()? {
        LiteralValue::Int(raw) => raw.parse::<usize>().ok().map(Err),
        literal @ LiteralValue::String(_) => {
            let key = literal.string_content()?;
            if is_decimal_int_array_key(&key) {
                key.parse::<usize>().ok().map(Err)
            } else {
                Some(Ok(key.into_owned()))
            }
        }
        LiteralValue::Float(_) => None,
    }
}

/// A write through such an index updates or adds that slot of a shape
/// (`$tuple[1] = …`). On an array tracked as a key/value pair instead,
/// such as a declared `array<int, string>`, it folds into the pair.
pub(super) fn extract_array_write_index(index: &Expression<'_>) -> Option<usize> {
    if let Expression::Literal(Literal::Integer(int_lit)) = index {
        return int_lit.value.and_then(|v| usize::try_from(v).ok());
    }
    None
}

/// Whether `base` is a plain `array` that names neither its keys nor its
/// values.
///
/// It may hold any keys and values before a write, so it still does after
/// one: a write leaves it as it was.
fn is_bare_array(base: &PhpType) -> bool {
    base.as_unsealed_shape().is_none()
        && matches!(base.kind(), TypeKind::Named(name)
        if name.eq_ignore_ascii_case("array") || name.eq_ignore_ascii_case("non-empty-array"))
}

/// Merge a `(key, value_type)` pair into an existing `PhpType` to
/// produce an `ArrayShape`.
///
/// If `base` is already an `ArrayShape`, the key is added or updated.
/// Otherwise a new shape is created with just the given key.
///
/// Returns `PhpType::array_shape(entries)` with the merged entries.
fn merge_shape_key(base: &PhpType, key: &str, value_type: &PhpType) -> PhpType {
    // An unsealed shape keeps every entry it lists and the tail beside
    // them; only the written entry changes.
    if let Some(unsealed) = base.as_unsealed_shape() {
        let shape = merge_shape_key(&unsealed.shape, key, value_type);
        return PhpType::unsealed_shape(shape, unsealed.key.clone(), unsealed.value.clone());
    }
    // A plain `array` may hold any other key the caller put there, so the
    // written entry joins them as an unsealed shape: the entry can be read
    // back, and nothing claims it is the only one.
    if is_bare_array(base) {
        return PhpType::unsealed_shape(
            merge_shape_key(&PhpType::array_shape(Vec::new()), key, value_type),
            PhpType::named(atom("array-key")),
            PhpType::mixed(),
        );
    }
    // A base that tracks key and value types instead of individual keys
    // (`array<string, int>`, `list<User>`, `User[]`) still holds whatever
    // it held before the write, so the written entry sits beside those as
    // an unsealed shape, the way it does on a plain `array`. Folding it into
    // the tracked pair instead forgot the key, so a path that wrote it and
    // one where a check proved it held arrays no join brought together.
    if base.is_array_like()
        && !matches!(base.kind(), TypeKind::ArrayShape(..))
        && let Some(tail_key) = base.iterable_key_type()
    {
        let tail_key = if base.has_open_key_domain() {
            PhpType::named(atom("array-key"))
        } else {
            tail_key
        };
        let tail_value = base.iterable_element_type().unwrap_or_else(PhpType::mixed);
        return PhpType::unsealed_shape(
            merge_shape_key(&PhpType::array_shape(Vec::new()), key, value_type),
            tail_key,
            tail_value,
        );
    }

    let mut entries: Vec<ShapeEntry> = base
        .shape_entries()
        .map(<[ShapeEntry]>::to_vec)
        .unwrap_or_default();
    let written = ShapeEntry {
        key: Some(key.to_string()),
        value_type: value_type.clone(),
        optional: false,
    };
    // PHP keeps an overwritten key where it was; only a new key goes on
    // the end.
    match entries
        .iter_mut()
        .find(|entry| entry.key.as_deref() == Some(key))
    {
        Some(existing) => *existing = written,
        None => entries.push(written),
    }

    PhpType::array_shape(entries)
}

/// Write `value_type` through a key known to be one of a few literals into
/// a shape, or `None` when the key is not such a literal or the shape's keys
/// are not known.
///
/// The write lands on exactly one of the keys without saying which, so each
/// entry it may have hit holds either its old value or the new one; a single
/// literal is a write to that one entry.  Widening to `array<K, V>` instead
/// would lose every key, which is what a `$seen[$k] = true` after an
/// `isset($seen[$k])` check did.
///
/// A key the shape does not have yet is added. A write that runs once gives
/// one shape per key it may have written, each holding that entry for
/// certain. One in a loop body may have run for any number of those keys,
/// so each of them becomes an optional entry of a single shape, and so
/// does each key of a write whose shapes would spell out more than a join
/// keeps apart (see [`shapes_exceed_join_limit`]).
///
/// [`shapes_exceed_join_limit`]: crate::php_type::shapes_exceed_join_limit
fn write_literal_keys_into_shape(
    entries: &[ShapeEntry],
    key_type: &PhpType,
    value_type: &PhpType,
    in_loop: bool,
) -> Option<PhpType> {
    let written: Vec<String> = key_type
        .union_members()
        .iter()
        .map(|member| match member.as_literal() {
            _ if let Some(class) = member.as_class_name_literal() => {
                Some(class_name_shape_key(class))
            }
            None => None,
            Some(LiteralValue::Int(raw)) => is_decimal_int_array_key(raw).then(|| raw.to_string()),
            // A decimal-integer string names the same entry as the integer,
            // and shapes record both under the same spelling.
            Some(literal @ LiteralValue::String(_)) => {
                literal.string_content().map(std::borrow::Cow::into_owned)
            }
            Some(LiteralValue::Float(_)) => None,
        })
        .collect::<Option<_>>()?;
    let runtime_keys = runtime_shape_keys(entries)?;
    let single = written.len() == 1;
    if single && !runtime_keys.contains(&written[0]) {
        return None;
    }
    // One shape per key spells out the whole array once for each key. Past
    // what a join keeps apart, the next join would fold them into an array
    // that has forgotten every key, so the single shape below stands in.
    // The product is the least the shapes can hold, checked first so that a
    // key of very many literals builds nothing.
    if !in_loop
        && !written.iter().all(|key| runtime_keys.contains(key))
        && written.len().saturating_mul(entries.len()) <= crate::php_type::SHAPE_JOIN_VALUE_LIMIT
    {
        let alternatives: Vec<PhpType> = written
            .iter()
            .map(|key| write_one_literal_key(entries, &runtime_keys, key, value_type))
            .collect();
        if !crate::php_type::shapes_exceed_join_limit(&alternatives) {
            return Some(PhpType::union(alternatives));
        }
    }

    let mut updated: Vec<ShapeEntry> = entries
        .iter()
        .zip(&runtime_keys)
        .map(|(entry, key)| {
            let mut entry = entry.clone();
            if written.contains(key) {
                if single {
                    entry.value_type = value_type.clone();
                    entry.optional = false;
                } else {
                    entry.value_type = PhpType::join_runtime_value_types(vec![
                        entry.value_type.clone(),
                        value_type.clone(),
                    ]);
                }
            }
            entry
        })
        .collect();
    for key in written {
        if !runtime_keys.contains(&key) {
            updated.push(ShapeEntry {
                key: Some(key),
                value_type: value_type.clone(),
                optional: true,
            });
        }
    }
    Some(PhpType::array_shape(updated))
}

/// Write through a key the shape is known to have already, though not
/// which of its entries it names (`$a = [...$list, &$x]` binds `$x` to one
/// of `$a`'s entries), or `None` when `base` is no sealed shape. Each entry
/// the key may name holds what it held or what the write put there, and the
/// shape stays the kind it was, since the write adds no entry.
fn write_existing_key_into_shape(
    base: &PhpType,
    key_type: &PhpType,
    value_type: &PhpType,
) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, order) = base.kind() else {
        return None;
    };
    let runtime_keys = runtime_shape_keys(entries)?;
    let updated: Vec<ShapeEntry> = entries
        .iter()
        .zip(&runtime_keys)
        .map(|(entry, key)| {
            let mut entry = entry.clone();
            if key_may_name(key_type, key) {
                entry.value_type = PhpType::join_runtime_value_types(vec![
                    entry.value_type.clone(),
                    value_type.clone(),
                ]);
            }
            entry
        })
        .collect();
    Some(if base.is_list_shape() {
        PhpType::list_shape(updated)
    } else {
        PhpType::array_shape_ordered(updated, *order)
    })
}

/// Write through an integer key that is not just a few literals (`int`, or
/// a range such as `int<0, 2>`) into a sealed shape, or `None` when the key
/// or the shape is not of that kind.
///
/// A bounded range that only covers keys the shape has is the union of
/// those keys, so each entry it covers holds its old value or the new one.
/// A key that may fall outside the shape could add an entry anywhere, so
/// the shape becomes a `non-empty-array` of every key and value it may
/// hold, the way PHPStan generalizes it.
fn write_int_range_key_into_shape(
    base: &PhpType,
    key_type: &PhpType,
    value_type: &PhpType,
    in_loop: bool,
) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, _) = base.kind() else {
        return None;
    };
    if entries.is_empty() {
        return None;
    }
    let members = key_type.union_members();
    if !members
        .iter()
        .all(|member| !matches!(member.kind(), TypeKind::Nullable(_)) && member.is_int_subtype())
        || members.iter().all(|member| member.as_literal().is_some())
    {
        return None;
    }
    let runtime_keys = runtime_shape_keys(entries)?;

    // The literals each member stands for, while there are no more of them
    // than the shape has entries: a longer range must reach past them.
    let mut covered: Vec<i64> = Vec::new();
    let all_covered = members.iter().all(|member| match member.kind() {
        TypeKind::Literal(literal) => literal.parse_i64().is_some_and(|value| {
            covered.push(value);
            true
        }),
        TypeKind::IntRange(min, max) => {
            let (Ok(min), Ok(max)) = (min.parse::<i64>(), max.parse::<i64>()) else {
                return false;
            };
            if max < min || max.abs_diff(min) >= entries.len() as u64 {
                return false;
            }
            covered.extend(min..=max);
            true
        }
        _ => false,
    }) && covered
        .iter()
        .all(|value| runtime_keys.contains(&value.to_string()));
    if all_covered {
        let literals = PhpType::union(
            covered
                .iter()
                .map(|value| PhpType::literal_int(value.to_string()))
                .collect(),
        );
        return write_literal_keys_into_shape(entries, &literals, value_type, in_loop);
    }

    let key =
        PhpType::join_runtime_value_types(vec![shape_literal_key_type(base)?, key_type.clone()]);
    let value = PhpType::join_runtime_value_types(
        entries
            .iter()
            .map(|entry| entry.value_type.clone())
            .chain(std::iter::once(value_type.clone()))
            .collect(),
    );
    Some(PhpType::generic_atom(
        atom("non-empty-array"),
        vec![key, value],
    ))
}

/// Write through a key the walker cannot name into a shape that lists
/// entries, sealed or not, or `None` when `base` is no such shape.
///
/// The key may be any of the listed ones or one beyond them, so each entry
/// holds what it held or what the write put there, and the written pair
/// goes in the unsealed tail next to them. Pooling everything into one
/// `array<K, V>` instead would let a read of one entry see what every other
/// entry held: `$a[$k]['p'] = true` on `array{x: int, y: array{}}` would
/// make `$a['y']` an `int` as well.
fn write_dynamic_key_into_shape(
    base: &PhpType,
    keys: &[ArrayWriteKey],
    key_type: &PhpType,
    value_type: &PhpType,
    in_loop: bool,
) -> Option<PhpType> {
    let parts = base.shape_parts()?;
    if parts.entries.is_empty() {
        return None;
    }
    let runtime_keys = runtime_shape_keys(parts.entries);
    let written_into = |slot_base: &PhpType| {
        if keys.len() == 1 {
            value_type.clone()
        } else {
            merge_nested_array_write(slot_base, &keys[1..], value_type, in_loop)
        }
    };
    let entries: Vec<ShapeEntry> = parts
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            // An entry the key cannot name (`'x'` under a `numeric-string`
            // key) keeps what it held.
            if let Some(keys) = &runtime_keys
                && !key_may_name(key_type, &keys[index])
            {
                return entry.clone();
            }
            let written = written_into(&entry.value_type);
            ShapeEntry {
                value_type: join_element_types(
                    vec![entry.value_type.clone(), written.clone()],
                    &written,
                    Some(&entry.value_type),
                ),
                ..entry.clone()
            }
        })
        .collect();
    let written_key = normalize_array_key_type(key_type)
        .filter(|key| !key.is_empty())
        .unwrap_or_else(|| PhpType::named(atom("array-key")));
    let (tail_key, tail_value) = match parts.tail {
        Some((key, value)) => {
            // An entry beyond the listed ones may already hold an array of
            // its own, which a nested write builds on.
            let slot_base = if value.is_mixed() {
                PhpType::named(atom("array"))
            } else {
                keyed_slot_base(&PhpType::generic_array(key.clone(), value.clone()))
            };
            let written = written_into(&slot_base);
            (
                PhpType::join_runtime_value_types(vec![key.clone(), written_key]),
                join_element_types(vec![value.clone(), written.clone()], &written, Some(value)),
            )
        }
        None => (written_key, written_into(&PhpType::array_shape(Vec::new()))),
    };
    Some(PhpType::unsealed_shape(
        PhpType::array_shape(entries),
        tail_key,
        tail_value,
    ))
}

/// The shape holding `entries` after `value_type` is written under `key`,
/// which the entries' `runtime_keys` may or may not already include.
fn write_one_literal_key(
    entries: &[ShapeEntry],
    runtime_keys: &[String],
    key: &str,
    value_type: &PhpType,
) -> PhpType {
    if let Some(index) = runtime_keys.iter().position(|existing| existing == key) {
        let mut updated = entries.to_vec();
        updated[index].value_type = value_type.clone();
        updated[index].optional = false;
        return PhpType::array_shape(updated);
    }
    if crate::php_type::canonical_int_key(key).is_some()
        && crate::php_type::canonical_int_key(key) == crate::php_type::next_append_index(entries)
    {
        return append_to_shape(&PhpType::array_shape(entries.to_vec()), entries, value_type);
    }
    let mut updated = entries.to_vec();
    updated.push(ShapeEntry {
        key: Some(key.to_string()),
        value_type: value_type.clone(),
        optional: false,
    });
    PhpType::array_shape(updated)
}

/// The position in `entries` of the entry whose explicit key is the
/// integer `index`.
fn integer_keyed_entry_index(entries: &[ShapeEntry], index: usize) -> Option<usize> {
    entries.iter().position(|entry| {
        entry
            .key
            .as_deref()
            .filter(|key| is_decimal_int_array_key(key))
            .and_then(|key| key.parse::<usize>().ok())
            == Some(index)
    })
}

/// The position in `entries` of the `index`th unkeyed entry.
fn positional_entry_index(entries: &[ShapeEntry], index: usize) -> Option<usize> {
    let mut positional = 0usize;
    for (slot, entry) in entries.iter().enumerate() {
        if entry.key.is_none() {
            if positional == index {
                return Some(slot);
            }
            positional += 1;
        }
    }
    None
}

/// One argument's worth of values an `array_push()`/`array_unshift()` call
/// adds.
pub(super) enum PushedValues {
    /// A single value, which the call certainly adds.
    One(PhpType),
    /// Any number of values of this type, none included: the spread of an
    /// array whose length is not known.
    Any(PhpType),
}

/// The array `array_push($base, …$values)` leaves behind.
///
/// Each value is the `$base[] = $value` append it stands for, so the result
/// is whatever that run of appends builds. `in_loop` is the flag
/// [`merge_nested_array_write`] takes.
pub(super) fn apply_array_push(base: &PhpType, values: &[PushedValues], in_loop: bool) -> PhpType {
    values.iter().fold(base.clone(), |acc, value| match value {
        PushedValues::One(value) => {
            merge_nested_array_write(&acc, &[ArrayWriteKey::Append], value, in_loop)
        }
        PushedValues::Any(value) => push_any_number(&acc, value),
    })
}

/// The array `array_unshift($base, …$values)` leaves behind.
///
/// A shape (or each shape of a union) whose new entries are all known is
/// rebuilt with them in front: the integer keys are renumbered from zero
/// past the new entries, and the string keys keep their place. Anything
/// less exact (a spread of unknown
/// length, an optional integer key that leaves the numbering open, or a
/// loop body the walker re-walks) folds the values into the element type,
/// which is what prepending and appending have in common.
pub(super) fn apply_array_unshift(
    base: &PhpType,
    values: &[PushedValues],
    in_loop: bool,
) -> PhpType {
    if values.is_empty() {
        return base.clone();
    }
    let members = base.union_members();
    if !in_loop
        && members.len() > 1
        && members
            .iter()
            .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
    {
        let shifted: Vec<PhpType> = members
            .iter()
            .map(|member| apply_array_unshift(member, values, in_loop))
            .collect();
        if shifted
            .iter()
            .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
        {
            return PhpType::union(shifted);
        }
    }
    if !in_loop
        && let TypeKind::ArrayShape(entries, _) = base.kind()
        && let Some(front) = values
            .iter()
            .map(|value| match value {
                PushedValues::One(value) => Some(value.clone()),
                PushedValues::Any(_) => None,
            })
            .collect::<Option<Vec<_>>>()
        && let Some(shifted) = unshift_into_shape(entries, front)
    {
        return if base.is_list_shape() {
            PhpType::as_list_shape(shifted)
        } else {
            shifted
        };
    }
    let widened = values.iter().fold(base.clone(), |acc, value| match value {
        PushedValues::One(value) | PushedValues::Any(value) => push_any_number(&acc, value),
    });
    if values
        .iter()
        .any(|value| matches!(value, PushedValues::One(_)))
    {
        widened.non_empty_array_form()
    } else {
        widened
    }
}

/// `entries` with `front` prepended as positional entries, or `None` when
/// an optional integer-keyed entry leaves the renumbered keys unknowable.
///
/// Only an optional integer key with another one after it does: the last
/// integer key is renumbered to the same index whether or not it is there.
fn unshift_into_shape(entries: &[ShapeEntry], front: Vec<PhpType>) -> Option<PhpType> {
    let is_integer_keyed =
        |entry: &ShapeEntry| entry.key.as_deref().is_none_or(is_decimal_int_array_key);
    let last_integer = entries.iter().rposition(is_integer_keyed);
    let mut index = front.len();
    let mut shifted: Vec<ShapeEntry> = front
        .into_iter()
        .map(|value_type| ShapeEntry {
            key: None,
            value_type,
            optional: false,
        })
        .collect();
    for (position, entry) in entries.iter().enumerate() {
        if !is_integer_keyed(entry) {
            shifted.push(entry.clone());
            continue;
        }
        if entry.optional {
            if Some(position) != last_integer {
                return None;
            }
            shifted.push(ShapeEntry {
                key: Some(index.to_string()),
                ..entry.clone()
            });
            continue;
        }
        // Every integer key is renumbered in order, so each one is the next
        // positional entry.
        shifted.push(ShapeEntry {
            key: None,
            ..entry.clone()
        });
        index += 1;
    }
    Some(PhpType::array_shape(shifted))
}

/// The shape `array_shift($base)` or `array_pop($base)` leaves behind.
///
/// `array_shift()` drops the first entry and renumbers the integer keys
/// from zero, leaving the string keys alone; `array_pop()` drops the last
/// entry and renumbers nothing. An empty shape has nothing to drop.
///
/// An optional entry at the removed end may be missing, in which case the
/// next one goes instead, so the result joins the shape left by each entry
/// that may be the one removed. `None` when `base` is not a single shape or
/// an optional integer key leaves how the rest are numbered unknown.
pub(super) fn apply_array_remove_end(base: &PhpType, from_front: bool) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, _) = base.kind() else {
        return None;
    };
    if entries.is_empty() {
        return Some(base.clone());
    }
    if base.has_unknown_key_order() {
        return remove_end_unordered(base, from_front);
    }
    // Each candidate removes entry `i`, with every entry between it and the
    // removed end absent. When every entry is optional, the array may also
    // have been empty, which the shortest candidate already covers.
    let candidates = if from_front {
        entries.iter().position(|entry| !entry.optional)
    } else {
        entries.iter().rev().position(|entry| !entry.optional)
    }
    .map_or(entries.len(), |required| required + 1);
    let mut rest: Option<PhpType> = None;
    for k in 0..candidates {
        let i = if from_front { k } else { entries.len() - 1 - k };
        let left = if from_front {
            unshift_into_shape(&entries[i + 1..], Vec::new())?
        } else {
            PhpType::array_shape(entries[..i].to_vec())
        };
        rest = Some(match rest {
            None => left,
            Some(acc) => acc.join_shapes(&left)?,
        });
    }
    let rest = rest?;
    Some(if base.is_list_shape() {
        PhpType::as_list_shape(rest)
    } else {
        rest
    })
}

/// [`apply_array_remove_end`] of a shape that does not know the order of
/// its keys, so the entry removed may be any of them.
///
/// `array_shift()` renumbers integer keys by position, which only the
/// values by position say then; a shape mixing them with string keys has
/// no shape to give.
fn remove_end_unordered(base: &PhpType, from_front: bool) -> Option<PhpType> {
    let entries = super::array_func_rules::explicit_key_shape_entries(base)?;
    let int_keyed = |entry: &ShapeEntry| entry.key.as_deref().is_some_and(is_decimal_int_array_key);
    if from_front && entries.iter().any(int_keyed) {
        if !entries.iter().all(int_keyed) {
            return None;
        }
        let slots =
            super::array_func_rules::position_slots(&entries, |entry| entry.value_type.clone());
        return apply_array_remove_end(&PhpType::array_shape(slots), true);
    }
    Some(PhpType::unordered_array_shape(
        entries
            .into_iter()
            .map(|entry| ShapeEntry {
                optional: true,
                ..entry
            })
            .collect(),
    ))
}

/// `base` after one entry was removed from an end, when the shape rewrite
/// in [`apply_array_remove_end`] cannot say which.
///
/// A shape becomes the container it describes, and a `non-empty-`
/// refinement goes, since the entry removed may have been the only one.
/// An empty array has no entry to remove and stays empty.
pub(super) fn after_unknown_removal(base: &PhpType) -> PhpType {
    let members = base
        .union_members()
        .into_iter()
        .map(|member| {
            if member.is_empty_array_shape() {
                return member.clone();
            }
            member
                .generalized_array()
                .widen_scalar_literals()
                .possibly_empty_array_form()
        })
        .collect();
    PhpType::join_runtime_value_types(members)
}

/// `base` after an unknown number of `$base[] = $value` appends, none
/// included. `value` is stored as given, literals included.
fn push_any_number(base: &PhpType, value: &PhpType) -> PhpType {
    let pushed = match base.kind() {
        TypeKind::ArrayShape(entries, _) if entries.iter().any(|entry| entry.key.is_some()) => {
            merge_keyed_type_inner(base, &PhpType::int(), value, true)
        }
        _ => merge_push_type(base, value),
    };
    if base.is_provably_non_empty() {
        pushed.non_empty_array_form()
    } else {
        pushed
    }
}

/// Merge a push element type into an existing `PhpType` to produce
/// a `Generic("list", …)` type.
///
/// If `base` already has a generic value type (e.g. `list<User>`),
/// the new type is unioned with it (e.g. `list<User|Admin>`).
/// Otherwise, produces `list<value_type>`.
///
/// Returns `PhpType::list(elem_type)` or
/// `PhpType::named("array")` when no element types are available.
///
/// `value_type` is stored as given, literals included; a caller writing
/// from a loop body widens it first.
pub(super) fn merge_push_type(base: &PhpType, value_type: &PhpType) -> PhpType {
    if is_bare_array(base) {
        return base.clone();
    }
    // A base that already holds string keys stays a keyed array: an append
    // adds an integer key beside them, it does not make the value a list.
    if base.is_array_like()
        && base
            .iterable_key_type()
            .is_some_and(|key| !key.is_subtype_of(&PhpType::int()))
    {
        return merge_keyed_type_inner(base, &PhpType::int(), value_type, true);
    }
    // Neither does one declared as an array rather than a list
    // (`array<int, T>`, `T[]`): its keys need not run `0, 1, 2, …`, and an
    // append leaves them as they were. One that names no key type may hold
    // any key at all.
    let declared_key = match base.kind() {
        TypeKind::Array(_) => Some(false),
        TypeKind::Generic(generic)
            if generic.name == "array" || generic.name == "non-empty-array" =>
        {
            Some(generic.args.len() > 1)
        }
        _ => None,
    };
    if let Some(declared_key) = declared_key {
        let key_type = if declared_key {
            PhpType::int()
        } else {
            PhpType::union(vec![PhpType::int(), PhpType::string()])
        };
        return merge_keyed_type_inner(base, &key_type, value_type, true);
    }

    let mut elem_types: Vec<PhpType> = Vec::new();

    // Extract existing element types from the base.
    let existing_elem = base.iterable_element_type();
    if let Some(existing_elem) = &existing_elem {
        for member in existing_elem.union_members() {
            if !member.is_empty() {
                elem_types.push(member.clone());
            }
        }
    }

    // Add new value type members (union-aware).
    for member in value_type.union_members() {
        if !member.is_empty() && !elem_types.iter().any(|e| e.equivalent(member)) {
            elem_types.push(member.clone());
        }
    }

    if elem_types.is_empty() {
        return PhpType::array();
    }

    let elem_type = join_element_types(elem_types, value_type, existing_elem.as_ref());

    PhpType::list(elem_type)
}

/// Join the member types collected for one of a container's positions
/// (element or key), keeping the benevolence marker the collection dropped.
///
/// Splitting a union into its members loses the marker sitting above them,
/// and a type that was lenient on its own has to stay lenient once it is
/// inside `list<…>` / `array<…, …>`: the position's comparison is the same
/// comparison a direct return makes, so a union nobody wrote down would
/// otherwise be enforced against every declared type the moment it is
/// collected into a container. That applies just as much to the key an
/// `Arg[]` hands out as to the value beside it. The marker only survives
/// while every contributing source carried it — a member the code did
/// spell out makes the whole position worth enforcing again.
fn join_element_types(
    members: Vec<PhpType>,
    incoming: &PhpType,
    existing: Option<&PhpType>,
) -> PhpType {
    let joined = PhpType::join_runtime_value_types(members);
    let existing_is_lenient = existing.is_none_or(|ty| ty.is_empty() || ty.is_benevolent());
    if incoming.is_benevolent() && existing_is_lenient {
        return PhpType::benevolent(joined);
    }
    joined
}

/// Merge a keyed element type into an existing `PhpType` to produce
/// a `Generic("array", …)` type.
///
/// Similar to [`merge_push_type`] but preserves the key type from the
/// index expression instead of assuming sequential integer keys.
///
/// When the base already has a generic value type (e.g.
/// `array<string, User>`), the new value type is unioned with it and
/// key types are unioned as well.
///
/// Returns `PhpType::generic_array(key, val)`,
/// `PhpType::generic_array_val(val)` when no key types are
/// available, or `PhpType::named("array")` when no element types
/// are available.
pub(super) fn merge_keyed_type(
    base: &PhpType,
    key_type: &PhpType,
    value_type: &PhpType,
) -> PhpType {
    merge_keyed_type_inner(base, key_type, &value_type.widen_scalar_literals(), true)
}

/// [`merge_keyed_type`], but storing `value_type` as given, literals
/// included. With `union_values` false the written value replaces the
/// base's value type instead of joining it. The keys still join either way.
fn merge_keyed_type_inner(
    base: &PhpType,
    key_type: &PhpType,
    value_type: &PhpType,
    union_values: bool,
) -> PhpType {
    if is_bare_array(base) {
        return base.clone();
    }
    // Normalizing rebuilds a key through `kind()`, which sees straight
    // through the benevolence marker, so the leniency decision below reads
    // the types as they arrived rather than as they normalize.
    // `T[]` and `array<T>` leave their key domain open; the `int` that
    // iterating them answers is a guess a write must not refine.
    //
    // A shape's own keys are literals. They widen to their base type when
    // the shape becomes `array<K, V>`, except under a write through a key
    // such as `class-string`, which the widened `string` would swallow
    // whole: `'x'|class-string` keeps both what was there and what was
    // written.
    let non_numeric_write = !key_type.is_empty()
        && key_type
            .union_members()
            .iter()
            .all(|member| is_non_numeric_string_domain(member));
    // So does a write through a range of integers (a counter), which the
    // positions of a list shape, widened to `int`, would swallow whole:
    // `$a[$i] = …` over `array{'x'}` writes keys `int<0, max>`.
    let int_range_write = !key_type.is_empty()
        && key_type
            .union_members()
            .iter()
            .all(|member| member.is_int_subtype() && member.as_literal().is_none());
    let existing_key = non_numeric_write
        .then(|| shape_literal_key_type(base))
        .flatten()
        .or_else(|| {
            int_range_write
                .then(|| member_literal_key_type(base))
                .flatten()
        })
        .or_else(|| {
            base.iterable_key_type().map(|key| {
                if base.has_open_key_domain() {
                    PhpType::named(atom("array-key"))
                } else {
                    key
                }
            })
        });
    // A key domain spelled out as literals (`array<'a'|'b', V>`) is kept
    // as literals, so a write under one of them leaves it as it was and one
    // under a new literal adds just that key. Any other domain is already
    // as wide as the literal's base type, which it absorbs anyway.
    let keep_literals = existing_key.as_ref().is_some_and(|key| {
        key.union_members()
            .iter()
            .any(|member| member.as_literal().is_some())
    });
    let normalized_key = normalize_key_type(key_type, keep_literals)
        .unwrap_or_else(|| PhpType::union(vec![PhpType::int(), PhpType::string()]));

    // Collect existing key types from the base.
    let mut key_types: Vec<PhpType> = Vec::new();
    if let Some(normalized_existing) = existing_key
        .as_ref()
        .and_then(|key| normalize_key_type(key, keep_literals))
        .filter(|key| !key.is_empty())
    {
        for member in normalized_existing.union_members() {
            if !key_types.iter().any(|e| e.equivalent(member)) {
                key_types.push(member.clone());
            }
        }
    }
    let existing_key_count = key_types.len();
    // Add new key type members.
    for member in normalized_key.union_members() {
        if !member.is_empty() && !key_types.iter().any(|e| e.equivalent(member)) {
            key_types.push(member.clone());
        }
    }
    // A write under a key the domain already covers leaves the domain as it
    // was, `array-key` and benevolence included: writing `$a['x']` into a
    // `string[]` says nothing new about which keys the array holds.
    let key_unchanged = existing_key_count > 0 && key_types.len() == existing_key_count;

    // Collect existing value types from the base.
    let mut elem_types: Vec<PhpType> = Vec::new();
    let existing_elem = base.iterable_element_type().filter(|_| union_values);
    if let Some(existing_elem) = &existing_elem {
        for member in existing_elem.union_members() {
            if !member.is_empty() {
                elem_types.push(member.clone());
            }
        }
    }
    // Add new value type members.
    for member in value_type.union_members() {
        if !member.is_empty() && !elem_types.iter().any(|e| e.equivalent(member)) {
            elem_types.push(member.clone());
        }
    }

    if elem_types.is_empty() {
        return PhpType::array();
    }

    let val_type = join_element_types(elem_types, value_type, existing_elem.as_ref());

    if key_types.is_empty() {
        // No key type information — use a single-param generic.
        PhpType::generic_array_val(val_type)
    } else if key_unchanged
        && let Some(existing_key) = existing_key
            .as_ref()
            .filter(|k| k.is_array_key() || k.is_benevolent())
    {
        PhpType::generic_array(existing_key.clone(), val_type)
    } else {
        let k_type = join_element_types(key_types, key_type, existing_key.as_ref());
        PhpType::generic_array(k_type, val_type)
    }
}

/// How many pairs of shapes an array `+` of two unions works out one by one.
const MAX_ARRAY_PLUS_PAIRS: usize = 16;

/// Merge the operands of an array `+` / `+=`.
///
/// PHP's array union keeps every key already present on the left and adds
/// only the keys the right side contributes. Two tracked shapes therefore
/// merge into a single shape; anything looser keeps whatever key/value
/// information both sides carry instead of collapsing to a bare `array`.
pub(super) fn merge_array_plus(lhs: &PhpType, rhs: &PhpType) -> PhpType {
    // Each pair of shapes the operands may be unions into its own shape.
    let lhs_members = lhs.union_members();
    let rhs_members = rhs.union_members();
    if (lhs_members.len() > 1 || rhs_members.len() > 1)
        && lhs_members.len() * rhs_members.len() <= MAX_ARRAY_PLUS_PAIRS
        && lhs_members
            .iter()
            .chain(&rhs_members)
            .all(|member| matches!(member.kind(), TypeKind::ArrayShape(..)))
    {
        let mut results: Vec<PhpType> = Vec::with_capacity(lhs_members.len() * rhs_members.len());
        for l in &lhs_members {
            for r in &rhs_members {
                let merged = merge_array_plus(l, r);
                if !results.contains(&merged) {
                    results.push(merged);
                }
            }
        }
        return PhpType::union(results);
    }
    // A shape with an array of unknown length added after it keeps its own
    // entries, and the other array may fill in any key it lacks.
    if let TypeKind::ArrayShape(lhs_entries, _) = lhs.kind()
        && !lhs_entries.is_empty()
        && !matches!(rhs.kind(), TypeKind::ArrayShape(..))
        && rhs.as_unsealed_shape().is_none()
        && let Some(rhs_value) = rhs.iterable_element_type().filter(|v| !v.is_empty())
        && let Some(rhs_key) = rhs.iterable_key_type()
    {
        let entries: Vec<ShapeEntry> = lhs_entries
            .iter()
            .map(|entry| {
                if entry.optional {
                    ShapeEntry {
                        value_type: PhpType::union(vec![
                            entry.value_type.clone(),
                            rhs_value.clone(),
                        ]),
                        ..entry.clone()
                    }
                } else {
                    entry.clone()
                }
            })
            .collect();
        return PhpType::unsealed_shape(PhpType::array_shape(entries), rhs_key, rhs_value);
    }
    if let (TypeKind::ArrayShape(lhs_entries, _), TypeKind::ArrayShape(rhs_entries, _)) =
        (lhs.kind(), rhs.kind())
        && let Some(lhs_keys) = runtime_shape_keys(lhs_entries)
        && let Some(rhs_keys) = runtime_shape_keys(rhs_entries)
    {
        // Two positional shapes union index by index, so their entries stay
        // positional. Once either side spells a key out, the entries behind
        // it no longer sit at their own index.
        let all_positional = lhs_entries
            .iter()
            .chain(rhs_entries)
            .all(|entry| entry.key.is_none());
        let mut entries: Vec<ShapeEntry> = Vec::with_capacity(lhs_entries.len());
        for (entry, key) in lhs_entries.iter().zip(&lhs_keys) {
            let rhs_match = rhs_keys
                .iter()
                .position(|other| other == key)
                .map(|index| &rhs_entries[index])
                .filter(|_| entry.optional);
            match rhs_match {
                // An optional left key may be absent at runtime, in which
                // case the right side's value for it wins.
                Some(other) => entries.push(ShapeEntry {
                    key: entry.key.clone(),
                    value_type: PhpType::union(vec![
                        entry.value_type.clone(),
                        other.value_type.clone(),
                    ]),
                    optional: other.optional,
                }),
                None => entries.push(entry.clone()),
            }
        }
        for (entry, key) in rhs_entries.iter().zip(&rhs_keys) {
            if lhs_keys.contains(key) {
                continue;
            }
            entries.push(ShapeEntry {
                key: entry
                    .key
                    .clone()
                    .or_else(|| (!all_positional).then(|| key.clone())),
                ..entry.clone()
            });
        }
        let merged = PhpType::array_shape(entries);
        return if all_positional && lhs.is_list_shape() && rhs.is_list_shape() {
            PhpType::as_list_shape(merged)
        } else {
            merged
        };
    }

    // Adding nothing leaves the left side as it was.
    if rhs.is_empty_array_shape() && lhs.iterable_element_type().is_some() {
        return lhs.clone();
    }

    let Some(rhs_value) = rhs.iterable_element_type().filter(|v| !v.is_empty()) else {
        return PhpType::array();
    };
    // A shape's keys are known by value, and stay so where the left side's
    // are too: `array<'a'|'b', int>` gains the one key `c` from `['c' => 1]`.
    let rhs_key = member_literal_key_type(rhs)
        .or_else(|| rhs.iterable_key_type())
        .unwrap_or_else(|| PhpType::union(vec![PhpType::int(), PhpType::string()]));
    merge_keyed_type(lhs, &rhs_key, &rhs_value)
}

/// Infer the source type of an array-access index expression from what the
/// shared RHS resolver made of it.
///
/// [`merge_keyed_type`] performs collection-boundary normalization exactly
/// once. Returning the exact source type here preserves distinctions such as a
/// known non-numeric string versus a broad `string`.
///
/// The caller resolves the index rather than this function, so that an index
/// PHP only builds by computing it (`$m[$line + 1]`) goes through the same
/// path an assignment's RHS does. Falling back to `int|string` for anything
/// the narrower expression resolver cannot answer is what widened an
/// all-integer key domain to the full `array-key`.
pub(super) fn infer_array_key_type(index: &Expression<'_>, resolved: &[ResolvedType]) -> PhpType {
    // Fast path: literal values.
    if let Expression::Literal(Literal::Integer(int_lit)) = index {
        return match int_lit.value {
            Some(value) => PhpType::literal_int(value.to_string()),
            None => PhpType::int(),
        };
    }

    if !resolved.is_empty() {
        let joined = ResolvedType::types_joined(resolved);
        if !joined.is_mixed() {
            return cast_array_key(&joined).into_owned();
        }
    }

    // Benevolent for the same reason an unknown foreach key is: this
    // `int|string` is PHP's whole key domain standing in for a type nobody
    // measured, so the array it keys must not be held to both branches.
    PhpType::benevolent(PhpType::union(vec![PhpType::int(), PhpType::string()]))
}

/// The type of the key PHP stores for an index of type `ty`, when one of
/// its alternatives is a value PHP casts: `$a[true]` is key `1`, `$a[2.7]`
/// key `2` and `$a[null]` key `''`. Any other type comes back as it is.
pub(super) fn cast_array_key(ty: &PhpType) -> std::borrow::Cow<'_, PhpType> {
    use std::borrow::Cow;
    let is_cast = |member: &PhpType| {
        member.is_null()
            || member.is_bool()
            || member.is_true()
            || member.is_false()
            || matches!(member.as_literal(), Some(LiteralValue::Float(_)))
    };
    let casts =
        matches!(ty.kind(), TypeKind::Nullable(_)) || ty.union_members().into_iter().any(is_cast);
    if !casts {
        return Cow::Borrowed(ty);
    }
    match normalize_array_key_type_keeping_literals(ty) {
        // The `''` a `null` is stored as is one of the strings beside it.
        Some(cast) => Cow::Owned(PhpType::join_runtime_value_types(
            cast.union_members().into_iter().cloned().collect(),
        )),
        None => Cow::Borrowed(ty),
    }
}

/// Whether a key of type `key_type` may name the entry stored under the
/// literal key `key`.
pub(crate) fn key_may_name(key_type: &PhpType, key: &str) -> bool {
    let stored = if crate::php_type::canonical_int_key(key).is_some() {
        PhpType::literal_int(key)
    } else {
        PhpType::literal_string_value(key)
    };
    keys_may_coincide(key_type, &stored)
}

/// Whether a key of type `a` and a key of type `b` may name the same entry,
/// once PHP has cast each to the key it stores. A type that is no key PHP
/// can store as it is (`mixed`, an object) may name any entry.
pub(crate) fn keys_may_coincide(a: &PhpType, b: &PhpType) -> bool {
    let (Some(a), Some(b)) = (stored_key_alternatives(a), stored_key_alternatives(b)) else {
        return true;
    };
    a.iter()
        .any(|x| b.iter().any(|y| stored_keys_may_coincide(x, y)))
}

/// The keys PHP stores a key of type `ty` as. Unlike
/// [`normalize_array_key_type_keeping_literals`], an integer or a string
/// keeps every refinement (`int<0, 5>`, `numeric-string`), since which
/// entries it can name depends on them.
fn stored_key_alternatives(ty: &PhpType) -> Option<Vec<PhpType>> {
    let mut out = Vec::new();
    for member in ty.union_members() {
        if !matches!(member.kind(), TypeKind::Nullable(_))
            && (member.is_int_subtype()
                || (member.as_literal().is_none() && member.is_string_subtype()))
        {
            out.push(member.clone());
        } else {
            let normalized = normalize_array_key_type_keeping_literals(member)?;
            out.extend(normalized.union_members().into_iter().cloned());
        }
    }
    Some(out)
}

/// Whether two stored key alternatives may be the same key. A string that
/// is not a literal may spell a decimal integer, which PHP stores as the
/// integer, and a class name may be any string that names a class, which
/// the key a shape lists (`'x'`) may do.
fn stored_keys_may_coincide(x: &PhpType, y: &PhpType) -> bool {
    let spells_int = |ty: &PhpType| {
        ty.as_literal().is_none() && ty.is_string_subtype() && !is_non_numeric_string_domain(ty)
    };
    if (x.is_int_subtype() && spells_int(y)) || (y.is_int_subtype() && spells_int(x)) {
        return true;
    }
    if (is_non_numeric_string_domain(x) && y.is_string_subtype())
        || (is_non_numeric_string_domain(y) && x.is_string_subtype())
    {
        return true;
    }
    !crate::php_type::values_disjoint(x, y)
}

/// Whether `ty` is a string type none of whose values is a decimal integer,
/// such as a class name, so PHP keeps every one of them as a string key.
fn is_non_numeric_string_domain(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::ClassString(_) | TypeKind::InterfaceString(_) => true,
        TypeKind::Named(name) => matches!(
            name.to_ascii_lowercase().as_str(),
            "class-string"
                | "interface-string"
                | "trait-string"
                | "enum-string"
                | "callable-string"
        ),
        TypeKind::Generic(generic) => matches!(
            generic.name.to_ascii_lowercase().as_str(),
            "class-string" | "interface-string"
        ),
        _ => false,
    }
}

/// The keys of a shape as the literals they are, `Foo::class` keys as
/// `class-string<Foo>`, or `None` when a key is not known by its value.
fn shape_literal_key_type(base: &PhpType) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, _) = base.kind() else {
        return None;
    };
    let keys = runtime_shape_keys(entries)?;
    if keys.is_empty()
        || keys
            .iter()
            .any(|key| crate::php_type::is_opaque_shape_key(key))
    {
        return None;
    }
    Some(PhpType::union(
        keys.iter()
            .map(|key| crate::php_type::shape_key_type(key))
            .collect(),
    ))
}

/// The keys of `base`, each shape among its alternatives contributing the
/// literal keys it lists (see [`shape_literal_key_type`]), or `None` when an
/// alternative is not an array with keys to read.  An empty array has none
/// to contribute.
fn member_literal_key_type(base: &PhpType) -> Option<PhpType> {
    let mut keys = Vec::new();
    for member in base.union_members() {
        if member.is_empty_array_shape() {
            continue;
        }
        let key = if matches!(member.kind(), TypeKind::ArrayShape(..)) {
            shape_literal_key_type(member)?
        } else if member.has_open_key_domain() {
            return None;
        } else {
            member.iterable_key_type()?
        };
        keys.push(key);
    }
    (!keys.is_empty()).then(|| PhpType::union(keys))
}

/// Normalize every possible runtime array-key branch to `int` or `string`.
///
/// PHP truncates float keys and coerces bool keys to int, while null becomes
/// the empty string key. Literal and refined scalar types must not escape
/// into `array<K, V>` payloads.
pub(super) fn normalize_array_key_type(ty: &PhpType) -> Option<PhpType> {
    normalize_key_type(ty, false)
}

/// [`normalize_array_key_type`], keeping an integer or string literal as
/// the literal key it names.
pub(crate) fn normalize_array_key_type_keeping_literals(ty: &PhpType) -> Option<PhpType> {
    normalize_key_type(ty, true)
}

/// [`normalize_array_key_type`], but with `keep_literals` an integer or
/// string literal stays the literal key it names, a decimal-integer string
/// becoming the integer PHP stores it as.
fn normalize_key_type(ty: &PhpType, keep_literals: bool) -> Option<PhpType> {
    fn is_kept_key_refinement(ty: &PhpType) -> bool {
        match ty.kind() {
            TypeKind::Named(name) => matches!(
                name.to_ascii_lowercase().as_str(),
                "non-empty-string"
                    | "non-falsy-string"
                    | "truthy-string"
                    | "lowercase-string"
                    | "non-empty-lowercase-string"
                    | "uppercase-string"
                    | "non-empty-uppercase-string"
            ),
            TypeKind::Intersection(members) => members.iter().all(is_kept_key_refinement),
            _ => false,
        }
    }

    fn collect(ty: &PhpType, keep_literals: bool, normalized: &mut Vec<PhpType>) -> bool {
        // A template bounded by keys PHP stores unchanged (`TKey of
        // array-key`) is a key as it is, and stays the template.
        if let Some((_, bound)) = ty.as_template_param()
            && bound.union_members().into_iter().all(|member| {
                member.is_array_key()
                    || (member.is_int_subtype() && member.as_literal().is_none())
                    || member.is_named_ci("string")
            })
        {
            push_unique(normalized, ty.clone());
            return true;
        }
        match ty.kind() {
            TypeKind::Union(members) => members
                .iter()
                .all(|member| collect(member, keep_literals, normalized)),
            TypeKind::Nullable(inner) => {
                if !collect(inner, keep_literals, normalized) {
                    return false;
                }
                // PHP converts the nullable branch to the empty string key.
                collect(&PhpType::null(), keep_literals, normalized)
            }
            _ if ty.is_null() => {
                push_unique(
                    normalized,
                    if keep_literals {
                        PhpType::literal_string_value("")
                    } else {
                        PhpType::string()
                    },
                );
                true
            }
            // `true` and `false` are stored as `1` and `0`.
            _ if keep_literals && (ty.is_bool() || ty.is_true() || ty.is_false()) => {
                if !ty.is_true() {
                    push_unique(normalized, PhpType::literal_int("0"));
                }
                if !ty.is_false() {
                    push_unique(normalized, PhpType::literal_int("1"));
                }
                true
            }
            TypeKind::Literal(value) if matches!(&**value, LiteralValue::String(_)) => {
                let content = value.string_content().unwrap_or_default();
                let decimal = is_decimal_int_array_key(&content);
                push_unique(
                    normalized,
                    match (keep_literals, decimal) {
                        (true, true) => PhpType::literal_int(content.as_ref()),
                        (true, false) => ty.clone(),
                        (false, true) => PhpType::int(),
                        (false, false) => PhpType::string(),
                    },
                );
                true
            }
            TypeKind::Literal(value)
                if keep_literals && matches!(&**value, LiteralValue::Int(_)) =>
            {
                push_unique(normalized, ty.clone());
                true
            }
            // A float key is truncated toward zero.
            TypeKind::Literal(value)
                if keep_literals
                    && let LiteralValue::Float(raw) = &**value
                    && let Ok(float) = raw.replace('_', "").parse::<f64>()
                    && float.is_finite()
                    && float.abs() < i64::MAX as f64 =>
            {
                push_unique(
                    normalized,
                    PhpType::literal_int((float.trunc() as i64).to_string()),
                );
                true
            }
            _ if ty.is_array_key() => {
                push_unique(normalized, PhpType::int());
                push_unique(normalized, PhpType::string());
                true
            }
            // An integer is stored as the key it is, so a range of them
            // (`int<0, max>`, a counter) bounds the keys as well.
            _ if ty.is_int_subtype() && ty.as_literal().is_none() => {
                push_unique(normalized, ty.clone());
                true
            }
            _ if ty.is_int_coercible_key() => {
                push_unique(normalized, PhpType::int());
                true
            }
            // A class, interface, or callable name can never be a decimal
            // integer, so PHP stores it as the string it is and the refined
            // type is already a valid key.
            _ if is_non_numeric_string_domain(ty) => {
                push_unique(normalized, ty.clone());
                true
            }
            // A decimal-integer string is stored as the integer it spells,
            // any other numeric string as itself.
            _ if ty.is_named_ci("numeric-string") || ty.is_named_ci("non-empty-numeric-string") => {
                push_unique(normalized, PhpType::int());
                push_unique(normalized, ty.clone());
                true
            }
            // A string's case and emptiness survive its use as a key, so
            // `$map[strtolower($name)]` keys a `lowercase-string` map.
            // Like PHPStan, this sets aside the decimal-integer string
            // (`"123"` is lower-case too) that PHP would store as an int.
            _ if is_kept_key_refinement(ty) => {
                push_unique(normalized, ty.clone());
                true
            }
            _ if ty.is_string_subtype() => {
                // Only a *literal* decimal-integer string is known to become
                // an int key (handled above).  A broad string keeps `string`,
                // because widening it to `int|string` would mismatch every
                // `array<string, T>` the value is declared against.
                push_unique(normalized, PhpType::string());
                true
            }
            _ => false,
        }
    }

    fn push_unique(types: &mut Vec<PhpType>, member: PhpType) {
        if !types.iter().any(|existing| existing == &member) {
            types.push(member);
        }
    }

    let mut normalized = Vec::new();
    if !collect(ty, keep_literals, &mut normalized) || normalized.is_empty() {
        return None;
    }
    match normalized.len() {
        1 => normalized.into_iter().next(),
        _ => Some(PhpType::union(normalized)),
    }
}

#[cfg(test)]
#[path = "array_shape_writes_tests.rs"]
mod tests;
