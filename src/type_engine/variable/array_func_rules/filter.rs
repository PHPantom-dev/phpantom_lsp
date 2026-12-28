//! The array `array_filter()` keeps, and what a type-check callback proves
//! about the values it accepts.

use crate::php_type::{PhpType, ShapeEntry, TypeKind, is_array_like_name};

use super::super::forward_walk::truthy_part_of_ranges;
use super::{ArrayFuncArgs, explicit_key_shape_entries, list_keys, shape_with_implicit_keys};

/// `array_filter` over an array shape (or a union of them), decided entry
/// by entry.
///
/// Each entry's value is split into what the filter keeps and whether it
/// can drop it: an entry nothing survives is removed, one the filter may
/// drop becomes optional, and one it always keeps stays as it was. Without
/// a callback the split is truthiness. With one it is what the callback
/// proves about the value (or key) it is handed, and whether it can return
/// a falsy or a truthy result for it; a callback that says nothing leaves
/// every entry as it was, made optional. A callback that may be any of
/// several type-check names gives one shape per alternative.
pub(super) fn filter_shape_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let input = args.arg_raw_type(0)?;
    let mut shapes: Vec<PhpType> = Vec::new();
    for member in input.union_members() {
        let entries = explicit_key_shape_entries(member)?;
        for shape in filter_one_shape(&entries, args)? {
            // Filtering keeps the keys where they were.
            let shape = shape.with_key_order(member.key_order());
            if !shapes.contains(&shape) {
                shapes.push(shape);
            }
        }
    }
    match shapes.len() {
        0 => None,
        1 => shapes.pop(),
        _ => Some(PhpType::union(shapes)),
    }
}

/// [`filter_shape_type`] for one shape, whose `entries` have their keys
/// spelled out.
fn filter_one_shape(entries: &[ShapeEntry], args: &dyn ArrayFuncArgs) -> Option<Vec<PhpType>> {
    if !args.has_arg(1) {
        return Some(vec![filtered_shape(entries, |_, value| {
            Some((
                truthy_part_of_ranges(value),
                args.falsy_part(value).is_some(),
            ))
        })?]);
    }
    let value_param = filter_value_param_index(args);
    let key_param = if args.has_arg(2) {
        filter_key_param_index(args)
    } else {
        None
    };
    if value_param.is_none() && key_param.is_none() {
        return None;
    }
    // A variable holding one of a few type-check names is a choice between
    // them, so each gives a shape of its own.
    if value_param == Some(0)
        && key_param.is_none()
        && let Some(guards) = callback_guard_names(args, 1)
    {
        let mut shapes: Vec<PhpType> = Vec::new();
        for guard in guards {
            let shape = filtered_shape(entries, |_, value| args.guard_split(&guard, value))?;
            if !shapes.contains(&shape) {
                shapes.push(shape);
            }
        }
        return Some(shapes);
    }
    let shape = filtered_shape(entries, |key, value| {
        let mut accepted = value.clone();
        let mut may_reject = true;
        if let Some(index) = value_param {
            let (kept, rejects) = filter_callback_split(args, index, value, key_param.is_none());
            let Some(kept) = kept else {
                return Some((None, true));
            };
            accepted = kept;
            may_reject = rejects;
        }
        if let Some(index) = key_param {
            let (kept, rejects) = filter_callback_split(args, index, key, value_param.is_none());
            if kept.is_none() {
                return Some((None, true));
            }
            // Either half proving the callback cannot fail is enough:
            // that proof holds whatever the other half is.
            may_reject = rejects && (value_param.is_none() || may_reject);
        }
        Some((Some(accepted), may_reject))
    })?;
    Some(vec![shape])
}

/// What the filter callback at index 1 does with a `subject` its
/// `param_index`th parameter is handed: the part of it that can be kept
/// (`None` when none can) and whether it can be dropped.
///
/// `sole` says the callback is handed nothing else, so the result its
/// body gives with that parameter seeded decides the entry: one that is
/// always falsy keeps nothing, and one that is always truthy keeps it all.
/// A union is judged one member at a time, since `fn ($v) => $v !== null`
/// keeps the `string` of a `string|null` and drops the `null`.
fn filter_callback_split(
    args: &dyn ArrayFuncArgs,
    param_index: usize,
    subject: &PhpType,
    sole: bool,
) -> (Option<PhpType>, bool) {
    let mut kept: Vec<PhpType> = Vec::new();
    let mut may_reject = false;
    let members =
        crate::type_engine::type_ops::condition_facts::split_into_runtime_members(subject);
    for member in &members {
        let (member_kept, member_rejects) = filter_member_split(args, param_index, member, sole);
        may_reject |= member_rejects;
        if let Some(member_kept) = member_kept
            && !kept.contains(&member_kept)
        {
            kept.push(member_kept);
        }
    }
    let kept = match kept.len() {
        0 => return (None, true),
        _ if kept.len() == members.len() && kept.iter().zip(&members).all(|(a, b)| a == b) => {
            subject.clone()
        }
        _ => PhpType::join_runtime_value_types(kept),
    };
    (Some(kept), may_reject)
}

/// [`filter_callback_split`] for one runtime member of the subject.
fn filter_member_split(
    args: &dyn ArrayFuncArgs,
    param_index: usize,
    member: &PhpType,
    sole: bool,
) -> (Option<PhpType>, bool) {
    let mut accepted = member.clone();
    let mut may_reject = true;
    if let Some((kept, rejects)) = args.callback_assertion_split(1, param_index, member) {
        let Some(kept) = kept else {
            return (None, true);
        };
        accepted = kept;
        may_reject = rejects;
    }
    if sole
        && param_index == 0
        && let Some(result) = args.callback_inferred_return_type(1, std::slice::from_ref(member))
    {
        if result.truthy_type().is_none() {
            return (None, true);
        }
        if args.falsy_part(&result).is_none() {
            may_reject = false;
        }
    }
    let accepted = match args.callback_param_narrowing(1, param_index, &accepted, true) {
        Some(narrowed) if narrowed.is_never() => return (None, true),
        Some(narrowed) => {
            // What the callback rejects is gone from the kept part, so a
            // narrower kept part means it can reject.
            if !accepted.is_subtype_of(&narrowed) {
                return (Some(narrowed), true);
            }
            narrowed
        }
        None => accepted,
    };
    // Nothing the callback is handed can fail it, so it keeps the entry.
    if may_reject
        && args
            .callback_param_narrowing(1, param_index, &accepted, false)
            .is_some_and(|failing| failing.is_never())
    {
        may_reject = false;
    }
    (Some(accepted), may_reject)
}

/// Rebuild a filtered shape from `entries` (keys already explicit), given
/// how the filter splits one entry, handed its key and its value. `None`
/// when it cannot say.
fn filtered_shape(
    entries: &[ShapeEntry],
    split: impl Fn(&PhpType, &PhpType) -> Option<(Option<PhpType>, bool)>,
) -> Option<PhpType> {
    let mut kept = Vec::with_capacity(entries.len());
    for entry in entries {
        let key = entry
            .key
            .as_deref()
            .map(crate::php_type::shape_key_type)
            .unwrap_or_else(PhpType::int);
        let (accepted, may_reject) = split(&key, &entry.value_type)?;
        let Some(value_type) = accepted else {
            continue;
        };
        kept.push(ShapeEntry {
            key: entry.key.clone(),
            value_type,
            optional: entry.optional || may_reject,
        });
    }
    Some(shape_with_implicit_keys(kept))
}

/// The type-check functions the callback at `index` names: one for
/// `'is_int'`, several for a variable holding one of a few such strings.
/// `None` when any alternative is something else.
pub(super) fn callback_guard_names(args: &dyn ArrayFuncArgs, index: usize) -> Option<Vec<String>> {
    let callback = args.arg_raw_type(index)?;
    callback
        .union_members()
        .into_iter()
        .map(|member| {
            let content = member.as_literal()?.string_content()?;
            let name = content.trim_start_matches('\\');
            crate::type_engine::type_ops::condition_facts::type_guard_kind_from_name(name)?;
            Some(name.to_string())
        })
        .collect()
}

/// What the filter callback at index 1 proves about the value its
/// `param_index`th parameter is handed.
///
/// An inline function or callable string is read directly; a variable
/// holding one of several type-check names keeps whatever any of them
/// accepts.
pub(super) fn filter_callback_narrowing(
    args: &dyn ArrayFuncArgs,
    param_index: usize,
    subject: &PhpType,
) -> Option<PhpType> {
    if let Some(narrowed) = args.callback_param_narrowing(1, param_index, subject, true) {
        return Some(narrowed);
    }
    if let Some((kept, _)) = args.callback_assertion_split(1, param_index, subject) {
        return Some(kept.unwrap_or_else(PhpType::never));
    }
    // A named function receives the entry as its first argument only.
    if param_index != 0 {
        return None;
    }
    let mut accepted: Vec<PhpType> = Vec::new();
    for guard in callback_guard_names(args, 1)? {
        if let Some(kept) = args.guard_split(&guard, subject)?.0 {
            accepted.push(kept);
        }
    }
    match accepted.len() {
        0 => Some(PhpType::never()),
        1 => accepted.pop(),
        _ => Some(PhpType::join_runtime_value_types(accepted)),
    }
}

/// The container `array_filter` hands back for an input of type `raw`.
///
/// The filter keeps the key of every entry it keeps, so the numbering of
/// a filtered `list` comes back with gaps: `array_filter([3, 4, 5], fn
/// ($v) => $v > 3)` starts at key 1, and reading `[0]` off it finds
/// nothing. The result is `array<int, T>`, which is what `array_values()`
/// exists to renumber. A filter may also drop every entry, so a
/// `non-empty-` refinement does not survive the call either.
///
/// Everything else is returned unchanged: an `array<string, T>` really
/// does keep its `string` keys.
pub(super) fn filtered_container(raw: &PhpType) -> PhpType {
    match raw.kind() {
        TypeKind::Generic(g) if crate::php_type::is_list_name(g.name.as_str()) => {
            match g.args.first() {
                // The kept entries keep their keys, which were the list's.
                Some(value) => PhpType::generic_array(list_keys(raw), value.clone()),
                None => PhpType::array(),
            }
        }
        TypeKind::Generic(g) if crate::php_type::is_non_empty_array_name(g.name.as_str()) => {
            PhpType::generic("array", g.args.clone())
        }
        TypeKind::Union(members) => {
            PhpType::union(members.iter().map(filtered_container).collect())
        }
        TypeKind::Nullable(inner) => PhpType::nullable(filtered_container(inner)),
        _ => raw.clone(),
    }
}

/// Rebuild an iterable type with its element narrowed to the members that
/// pass a truthiness test.
///
/// Returns `None` when the element type has no falsy member to remove (so
/// the caller keeps the type it already has) or when every member is falsy,
/// since `array<string, never>` is a worse answer than the original.
pub(super) fn filter_element_type(raw: &PhpType) -> Option<PhpType> {
    let element = raw.extract_value_type(false)?;
    let truthy = truthy_part_of_ranges(element)?;
    if truthy == *element {
        return None;
    }
    with_element_type(raw, truthy)
}

/// Rebuild an iterable type around a new element type, keeping the
/// container it already names.
pub(crate) fn with_element_type(raw: &PhpType, element: PhpType) -> Option<PhpType> {
    match raw.kind() {
        TypeKind::Array(_) => Some(PhpType::array_of(element)),
        TypeKind::Generic(g) if !g.args.is_empty() => {
            let mut args = g.args.clone();
            // Same `<TKey, TValue>` convention `extract_value_type` reads:
            // the value is the second argument when there are two or more,
            // and the lone argument otherwise (`list<V>`).
            let value_idx = if args.len() >= 2 { 1 } else { args.len() - 1 };
            args[value_idx] = element;
            Some(PhpType::generic_atom(g.name, args))
        }
        _ => None,
    }
}

/// Rebuild an `array_filter` result with what its callback proves about
/// the entries it keeps.
///
/// The callback is handed the value, the key, or both depending on the
/// mode argument, and each narrows the half it arrives in. Returns
/// `None` when neither is narrowed.
pub(super) fn filter_callback_type(raw: &PhpType, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let narrowed_value = filter_value_type(raw, args);
    if narrowed_value
        .as_ref()
        .is_some_and(PhpType::is_empty_array_shape)
    {
        return narrowed_value;
    }
    let base = narrowed_value.as_ref().unwrap_or(raw);
    filter_key_type(base, args).or(narrowed_value)
}

/// Rebuild an `array_filter` result with its element type narrowed to
/// what the callback asserts about the value it was handed.
///
/// Returns `None` unless the call runs in one of the two modes that pass
/// the value (the default and `ARRAY_FILTER_USE_BOTH`) and the callback
/// proves something the element type does not already say.
fn filter_value_type(raw: &PhpType, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let param_index = filter_value_param_index(args)?;
    let element = raw.extract_value_type(false)?;
    let narrowed = filter_callback_narrowing(args, param_index, element)?;
    // A callback that accepts none of the values keeps no entry.
    if narrowed.is_never() {
        return Some(PhpType::array_shape(Vec::new()));
    }
    // A callback that admits every value it could receive says nothing,
    // and the rebuilt union would only reorder the members.
    if element.is_subtype_of(&narrowed) {
        return None;
    }
    with_element_type(raw, narrowed)
}

/// Rebuild an `array_filter` result with its key type narrowed to what
/// the callback asserts about the key it was handed.
///
/// Returns `None` unless the call runs in one of the two modes that pass
/// the key (`ARRAY_FILTER_USE_KEY`, `ARRAY_FILTER_USE_BOTH`), the callback
/// proves something about it, and the input carries a key type the proof
/// can narrow.
fn filter_key_type(raw: &PhpType, args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let param_index = filter_key_param_index(args)?;
    // `array<string>` and `string[]` name a value type and say nothing about
    // their keys, so the callback narrows every key PHP permits. Reading the
    // `int` that iteration assumes for them would leave `is_string($k)` with
    // nothing to keep and drop the narrowing entirely.
    let key = if raw.has_open_key_domain() {
        PhpType::union(vec![PhpType::int(), PhpType::string()])
    } else {
        raw.iterable_key_type()?
    };
    let narrowed = filter_callback_narrowing(args, param_index, &key)?;
    if narrowed.is_never() {
        return Some(PhpType::array_shape(Vec::new()));
    }
    // A callback that admits every key it could receive (`is_int($k) ||
    // is_string($k)`) leaves nothing to say, and answering with the
    // rebuilt union would only reorder its members.
    if key.is_subtype_of(&narrowed) {
        return None;
    }
    let value = raw.extract_value_type(false)?.clone();
    // A filter can drop every entry, so the result is a plain `array`
    // whatever refinement (`non-empty-array`, `list`) the input carried.
    match raw.kind() {
        TypeKind::Array(_) => Some(PhpType::generic_array(narrowed, value)),
        TypeKind::Generic(g) if is_array_like_name(g.name.as_str()) => {
            Some(PhpType::generic_array(narrowed, value))
        }
        _ => None,
    }
}

/// Which of the callback's parameters receives the value, from
/// `array_filter`'s mode argument.
///
/// The default mode (spelled `ARRAY_FILTER_USE_VALUE` since PHP 8.6)
/// passes the value alone, and `ARRAY_FILTER_USE_BOTH` passes it ahead of
/// the key. `ARRAY_FILTER_USE_KEY` never shows the callback a value, and a
/// mode written as anything this cannot read might be that one.
fn filter_value_param_index(args: &dyn ArrayFuncArgs) -> Option<usize> {
    if !args.has_arg(2) {
        return Some(0);
    }
    match args.arg_atom_text(2)?.as_str() {
        "ARRAY_FILTER_USE_VALUE" | "ARRAY_FILTER_USE_BOTH" | "1" | "0" => Some(0),
        _ => None,
    }
}

/// Which of the callback's parameters receives the key, from
/// `array_filter`'s mode argument.
///
/// The default mode passes only the value, so the callback says nothing
/// about the keys and this returns `None`.
fn filter_key_param_index(args: &dyn ArrayFuncArgs) -> Option<usize> {
    match args.arg_atom_text(2)?.as_str() {
        "ARRAY_FILTER_USE_KEY" | "2" => Some(0),
        // `ARRAY_FILTER_USE_BOTH` passes the value first and the key
        // second.
        "ARRAY_FILTER_USE_BOTH" | "1" => Some(1),
        _ => None,
    }
}
