//! Joining the types a runtime expression's branches produce.
//!
//! A join keeps every alternative some branch can really produce and drops
//! only the ones another branch's type already takes in as a value set:
//! `1|int` joins to `int`, but `int|float` stays as it is, because the
//! subtype edge between those two is a parameter coercion rather than
//! value containment, and that is the difference from
//! [`PhpType::simplified`].

use std::borrow::Cow;

use super::normalize::{
    ShapeKeyIndex, equivalent_for_dedup, generalize_oversized_shapes, simplify_empty_string_union,
};
use super::*;

impl PhpType {
    /// Join alternatives that can be produced at runtime.
    ///
    /// This is intentionally separate from [`PhpType::simplified`], whose
    /// subtype lattice also models parameter coercions such as `int <: float`.
    /// A runtime expression may still produce either an int or a float, so
    /// those domains must remain distinct while true value-set subsets such
    /// as `1 <: int`, `1 <: numeric`, and `'x' <: scalar` are absorbed.
    pub(crate) fn join_runtime_value_types(members: Vec<PhpType>) -> PhpType {
        super::memo::joined_values(members, Self::join_runtime_values_afresh)
    }

    fn join_runtime_values_afresh(members: Vec<PhpType>) -> PhpType {
        fn flatten(member: PhpType, flattened: &mut Vec<PhpType>) {
            match member.kind() {
                TypeKind::Union(members) => {
                    for member in members.iter().cloned() {
                        flatten(member, flattened);
                    }
                }
                TypeKind::Nullable(inner) => {
                    flatten(inner.clone(), flattened);
                    flattened.push(PhpType::null());
                }
                _ => flattened.push(member),
            }
        }

        // The members of the benevolent unions joined in. Flattening sees
        // through the marker, so it is put back afterwards when nothing
        // else survives the join (see the end of this function).
        let benevolent: Vec<PhpType> = members
            .iter()
            .filter(|member| member.is_benevolent())
            .flat_map(|member| member.union_members().into_iter().cloned())
            .collect();
        let mut flattened = Vec::with_capacity(members.len());
        for member in members {
            flatten(member, &mut flattened);
        }
        if flattened.iter().any(PhpType::is_mixed) {
            return join_mixed_members(&flattened);
        }

        flattened.retain(|member| !member.is_never());
        share_list_keys(&mut flattened);
        dedup_types(&mut flattened);
        simplify_bool_union(&mut flattened);
        simplify_empty_string_union(&mut flattened);
        generalize_oversized_shapes(&mut flattened);

        // Branch joins are normally tiny. Pairwise containment keeps the
        // semantics explicit and handles equivalent aliases deterministically
        // without putting subtype policy into the global dedup key.
        //
        // A literal is only contained in an equal literal or in a wider
        // non-literal type, and `dedup_types` has already merged equal
        // literals, so two literals never need comparing. A `switch` that
        // assigns a different literal in every case joins hundreds of them,
        // and comparing every pair made each of those joins quadratic.
        forget_key_order_holding_unordered(&mut flattened);
        let non_literals: Vec<usize> = (0..flattened.len())
            .filter(|&index| flattened[index].as_literal().is_none())
            .collect();
        let shapes = ShapeKeyIndex::new(&flattened);
        let keep: Vec<bool> = (0..flattened.len())
            .map(|index| {
                let subsumed_by = |candidate: usize| {
                    index != candidate
                        && is_runtime_value_subtype(&flattened[index], &flattened[candidate])
                        && (candidate < index
                            || !is_runtime_value_subtype(&flattened[candidate], &flattened[index]))
                };
                if flattened[index].as_literal().is_some() {
                    !non_literals.iter().any(|&candidate| subsumed_by(candidate))
                } else if let Some(candidates) = shapes.candidates(&flattened[index]) {
                    !candidates.into_iter().any(subsumed_by)
                } else {
                    !(0..flattened.len()).any(subsumed_by)
                }
            })
            .collect();

        crate::util::retain_by_mask(&mut flattened, &keep);
        fold_generic_arrays(&mut flattened);

        if flattened.is_empty() {
            return PhpType::never();
        }
        // A join stays benevolent when every alternative left is one a
        // benevolent union joined in already holds, as in PHPStan's
        // `TypeCombinator::union()`: `array{a: 1}` joined with the
        // benevolent `array|int|float` adds nothing the `array` does not
        // cover, so the result is no more worth enforcing than before. One
        // alternative from outside it makes the whole union enforced again.
        let stays_benevolent = !benevolent.is_empty()
            && flattened.iter().all(|member| {
                benevolent
                    .iter()
                    .any(|held| member.equivalent(held) || is_runtime_value_subtype(member, held))
            });
        // Shapes stay apart as each branch produced them, rather than join
        // the way a branch join of a variable joins them. The values joined
        // here are often an array's elements, which a declared type spells
        // through `@phpstan-type` aliases that are never joined, and folding
        // two shapes whose entries differ in more than one way gives one
        // that holds arrays neither did, which no alias then accepts.
        let joined = PhpType::union(flattened);
        if stays_benevolent {
            PhpType::benevolent(joined)
        } else {
            joined
        }
    }
}

/// Let a shape that knows its key order forget it where that is all that
/// keeps it from holding a shape among `members` that does not know its
/// own, so the join can then drop the latter: `array{a: int, b: int}` from
/// a literal holds the PHPDoc `array{a: 1, b: 2}` once it no longer says
/// `a` comes first.
fn forget_key_order_holding_unordered(members: &mut [PhpType]) {
    if !members.iter().any(PhpType::has_unknown_key_order) {
        return;
    }
    for index in 0..members.len() {
        if !members[index].has_unknown_key_order() {
            continue;
        }
        for candidate in 0..members.len() {
            if candidate == index
                || members[candidate].has_unknown_key_order()
                || members[candidate].shape_parts().is_none()
            {
                continue;
            }
            // Whether the keys fit does not depend on their order, and asking
            // first spares building the shape for nearly every pair.
            if let (TypeKind::ArrayShape(entries, _), TypeKind::ArrayShape(wider, _)) =
                (members[index].kind(), members[candidate].kind())
                && keys_rule_out_nesting(entries, wider)
            {
                continue;
            }
            // Only the very same type counts as held by an unsealed shape
            // (see `is_runtime_value_subtype`), and forgetting the order
            // changes neither the values nor the tail.
            if let Some(wider) = members[candidate].as_unsealed_shape()
                && !members[index]
                    .as_unsealed_shape()
                    .is_some_and(|shape| same_values_and_tail(shape, wider))
            {
                continue;
            }
            let forgotten = members[candidate].with_key_order(KeyOrder::Unknown);
            if forgotten != members[candidate]
                && is_runtime_value_subtype(&members[index], &forgotten)
            {
                members[candidate] = forgotten;
            }
        }
    }
}

/// Whether two unsealed shapes list the same values in the same places and
/// say the same of the entries beyond them, whatever their keys are.
fn same_values_and_tail(a: &UnsealedShape, b: &UnsealedShape) -> bool {
    let (TypeKind::ArrayShape(a_entries, _), TypeKind::ArrayShape(b_entries, _)) =
        (a.shape.kind(), b.shape.kind())
    else {
        return false;
    };
    a.key == b.key
        && a.value == b.value
        && a_entries.len() == b_entries.len()
        && a_entries
            .iter()
            .zip(b_entries.iter())
            .all(|(a, b)| a.optional == b.optional && a.value_type == b.value_type)
}

/// Whether `subtype`'s produced values are a subset of `supertype`'s, so a
/// join of the two can drop `subtype` without losing an alternative.
///
/// Only scalar value domains take part; see [`is_runtime_scalar_value_domain`].
pub(crate) fn is_runtime_value_subtype(subtype: &PhpType, supertype: &PhpType) -> bool {
    // `kind()` reads an unsealed shape as the array it widens to, an exact
    // class name as the `class-string<T>` it is one of, and an enum case as
    // its enum, so any of them would take in the wider type it is read as
    // and drop it from a join.
    if supertype.as_unsealed_shape().is_some() || supertype.is_exact_value_marker() {
        return subtype == supertype;
    }
    // A template holds whatever its caller binds it to, which may be any
    // part of its bound or none of a given value: `5` beside a `T of int`
    // is a value `T` need not include.
    if supertype.as_template_param().is_some() {
        return subtype == supertype || subtype.is_never();
    }
    // `array{}` is the empty array, and every array type that does not
    // demand an entry has it as a member value.  That is real value
    // containment rather than the variance/coercion kind
    // [`is_runtime_scalar_value_domain`] rules out, so a branch that only
    // produced `[]` adds nothing beside a branch that produced an array of
    // the same family — which is what keeps the `[]` a loop or a by-ref
    // closure capture starts from out of the joined result.
    if subtype.is_empty_array_shape() && supertype.accepts_empty_array() {
        return true;
    }

    // A join compares flattened members, but a shape entry or an array's
    // value type can still hold a union: `array{int<min, -1>|int<1, max>}`
    // lies in `array<int>` because each of its values does.
    match subtype.kind() {
        TypeKind::Union(members) => {
            return members
                .iter()
                .all(|m| is_runtime_value_subtype(m, supertype));
        }
        TypeKind::Nullable(inner) => {
            return is_runtime_value_subtype(inner, supertype)
                && is_runtime_value_subtype(&PhpType::null(), supertype);
        }
        _ => {}
    }

    // `flatten` keeps a union supertype atomic when it is wrapped in a
    // marker (`Benevolent`'s failure branch has to survive on whatever
    // entry represents it — see `ResolvedType::types_joined`), so a
    // `Benevolent(int|float)` reaches here as one member rather than
    // decomposed into `int` and `float`.  A sibling that only duplicates
    // one of its members is still redundant, so check containment against
    // each member without decomposing (and so without disturbing) the
    // union itself.
    if let TypeKind::Union(members) = supertype.kind() {
        return members.iter().any(|m| is_runtime_value_subtype(subtype, m));
    }
    if let TypeKind::Nullable(inner) = supertype.kind() {
        return subtype.is_null() || is_runtime_value_subtype(subtype, inner);
    }

    // A value lies in `A&B` when it lies in each of them, so a literal
    // satisfying every accessory of `literal-string&non-falsy-string`
    // adds nothing beside it.
    if let TypeKind::Intersection(members) = supertype.kind() {
        return !members.is_empty() && members.iter().all(|m| is_runtime_value_subtype(subtype, m));
    }

    if let TypeKind::ArrayShape(entries, order) = subtype.kind() {
        return shape_values_contained_in(
            entries,
            subtype.is_list_shape(),
            subtype.is_non_empty_shape(),
            *order,
            supertype,
        );
    }
    if let (Some(sub), Some(sup)) = (generic_array_parts(subtype), generic_array_parts(supertype)) {
        return generic_array_contained_in(&sub, &sup);
    }

    if !is_runtime_scalar_value_domain(subtype) || !is_runtime_scalar_value_domain(supertype) {
        return false;
    }

    if let (TypeKind::Named(sub), TypeKind::Named(sup)) = (subtype.kind(), supertype.kind())
        && sub.eq_ignore_ascii_case("number")
        && sup.eq_ignore_ascii_case("number")
        && (sub == "number") != (sup == "number")
    {
        // Lowercase `number` is PHPantom's numeric pseudo-type, while another
        // casing may be a real class (for example `BcMath\Number`).
        return false;
    }

    // PHP accepts an int for a float parameter, but the runtime value remains
    // an int. This is the coercive edge that must not participate in a
    // produced-value join.
    if subtype.is_int_subtype() && supertype.is_float_subtype() {
        return false;
    }
    subtype.is_subtype_of(supertype)
}

/// An array type spelled by its key and value types rather than entry by
/// entry: `array<K, V>`, `list<V>`, `non-empty-array<K, V>`, `V[]`.
struct GenericArrayParts {
    list: bool,
    non_empty: bool,
    /// `None` when the spelling names no key type (`array<V>`, `V[]`).
    key: Option<PhpType>,
    value: PhpType,
}

impl GenericArrayParts {
    /// The type of every key the array may hold, when its spelling says: a
    /// list's keys are the non-negative ints.
    fn keys(&self) -> Option<PhpType> {
        match (&self.key, self.list) {
            (Some(key), _) => Some(key.clone()),
            (None, true) => Some(PhpType::int_range("0", "max")),
            (None, false) => None,
        }
    }
}

/// The type of every key a generic array may hold (`K` of `array<K, V>`, the
/// indexes of a list), or `None` when its spelling names no key type
/// (`array<V>`, `V[]`) or it is not a generic array at all.
pub(super) fn generic_array_keys(ty: &PhpType) -> Option<PhpType> {
    generic_array_parts(ty)?.keys()
}

fn generic_array_parts(ty: &PhpType) -> Option<GenericArrayParts> {
    let (name, key, value) = match ty.kind() {
        TypeKind::Array(value) => ("array", None, value.clone()),
        TypeKind::Generic(generic) => match generic.args.as_slice() {
            [value] => (generic.name.as_str(), None, value.clone()),
            [key, value] => (generic.name.as_str(), Some(key.clone()), value.clone()),
            _ => return None,
        },
        _ => return None,
    };
    let (list, non_empty) = with_keyword_lowercase(name, |lower| match lower {
        "array" => Some((false, false)),
        "non-empty-array" => Some((false, true)),
        "list" => Some((true, false)),
        "non-empty-list" => Some((true, true)),
        _ => None,
    })?;
    // A list's implicit keys are spelled out when they are known to be few.
    let key = key.or_else(|| ty.list_key_type().cloned());
    Some(GenericArrayParts {
        list,
        non_empty,
        key,
        value,
    })
}

/// One array type taking in every array the generic arrays `a` and `b`
/// describe, the way PHPStan joins array types that are not shapes: the
/// keys and values of both, a list only when both are lists, and non-empty
/// only when both are. `array<int, string>` and `non-empty-array<int, int>`
/// join to `array<int, int|string>`.
///
/// `None` unless both are spelled by their key and value types alone. A
/// shape keeps the entries it tracks, a list whose keys are counted keeps
/// the count, and a template keeps its name, so none of them is folded.
pub(crate) fn join_generic_arrays(a: &PhpType, b: &PhpType) -> Option<PhpType> {
    let a = foldable_generic_array(a)?;
    let b = foldable_generic_array(b)?;
    let non_empty = a.non_empty && b.non_empty;
    let keys = match (a.keys(), b.keys()) {
        (Some(a_key), Some(b_key)) => Some(PhpType::join_runtime_value_types(vec![a_key, b_key])),
        _ => None,
    };
    let value = PhpType::join_runtime_value_types(vec![a.value, b.value]);
    let joined = match keys {
        _ if a.list && b.list => PhpType::list(value),
        Some(keys) => PhpType::generic_array(keys, value),
        None => PhpType::generic_array_val(value),
    };
    Some(if non_empty {
        joined.non_empty_array_form()
    } else {
        joined
    })
}

/// The parts of `ty` when [`join_generic_arrays`] may fold it: an array
/// spelled by its key and value types, with nothing else known about it.
fn foldable_generic_array(ty: &PhpType) -> Option<GenericArrayParts> {
    if !matches!(ty.raw_kind(), TypeKind::Generic(_) | TypeKind::Array(_)) {
        return None;
    }
    generic_array_parts(ty)
}

/// Whether [`join_generic_arrays`] may fold `ty` into another array.
pub(crate) fn is_foldable_generic_array(ty: &PhpType) -> bool {
    foldable_generic_array(ty).is_some()
}

/// Fold every generic array among `members` into the first one, as
/// [`join_generic_arrays`] joins two of them, so a join holds one array
/// type however many paths wrote a different one.
fn fold_generic_arrays(members: &mut Vec<PhpType>) {
    let Some(first) = members.iter().position(is_foldable_generic_array) else {
        return;
    };
    let mut index = first + 1;
    while index < members.len() {
        match join_generic_arrays(&members[first], &members[index]) {
            Some(joined) => {
                members[first] = joined;
                members.remove(index);
            }
            None => index += 1,
        }
    }
}

/// Whether every array `sub` describes is also one `sup` describes: its
/// keys and values fit, and it promises at least what `sup` promises about
/// being a list or non-empty.
fn generic_array_contained_in(sub: &GenericArrayParts, sup: &GenericArrayParts) -> bool {
    if (sup.list && !sub.list) || (sup.non_empty && !sub.non_empty) {
        return false;
    }
    let keys_fit = match (&sub.key, &sup.key) {
        (_, None) => true,
        (_, Some(sup_key)) if sup_key.is_mixed() || sup_key.is_array_key() => true,
        (None, Some(_)) => false,
        (Some(sub_key), Some(sup_key)) => {
            equivalent_for_dedup(sub_key, sup_key) || is_runtime_value_subtype(sub_key, sup_key)
        }
    };
    keys_fit
        && (sup.value.is_mixed()
            || equivalent_for_dedup(&sub.value, &sup.value)
            || is_runtime_value_subtype(&sub.value, &sup.value))
}

/// Whether every array an `array{…}` shape with `entries` describes is also
/// one `supertype` describes: a wider shape holding the same keys, or an
/// array whose key and value types take in every entry.
///
/// Entry values are compared with [`is_runtime_value_subtype`] itself, so
/// the same produced-value rules apply one level down: a shape holding an
/// `int` is covered by one holding `int|float`, but not by one holding only
/// `float`.
///
/// `is_list` and `non_empty` are the promises the shape makes beyond its
/// entries (`list{…}`, `non-empty-array{…}`).
pub(super) fn shape_values_contained_in(
    entries: &[ShapeEntry],
    is_list: bool,
    non_empty: bool,
    order: KeyOrder,
    supertype: &PhpType,
) -> bool {
    if let TypeKind::ArrayShape(wider, _) = supertype.kind()
        && keys_rule_out_nesting(entries, wider)
    {
        return false;
    }
    let non_empty = non_empty || entries.iter().any(|entry| !entry.optional);
    if supertype.is_non_empty_shape() && !non_empty {
        return false;
    }
    let value_fits = |value: &PhpType, wider: &PhpType| {
        wider.is_mixed()
            || equivalent_for_dedup(value, wider)
            || is_runtime_value_subtype(value, wider)
    };
    let Some(keys) = runtime_shape_key_spellings(entries) else {
        return false;
    };
    if keys.iter().any(|key| is_opaque_shape_key(key)) {
        return false;
    }
    let is_list = is_list || keys_run_as_list(entries, &keys, order);

    if let TypeKind::ArrayShape(wider, wider_order) = supertype.kind() {
        if supertype.is_list_shape() && !is_list {
            return false;
        }
        let Some(wider_keys) = runtime_shape_key_spellings(wider) else {
            return false;
        };
        let ordered = (*wider_order == KeyOrder::Listed).then_some(order == KeyOrder::Listed);
        // Every key the shape may hold is one the wider shape allows, with a
        // value it allows there, and the wider shape demands nothing the
        // shape may lack.
        return entry_positions(entries, &keys, wider, &wider_keys, ordered).is_some_and(
            |positions| {
                entries
                    .iter()
                    .zip(positions)
                    .all(|(entry, at)| value_fits(&entry.value_type, &wider[at].value_type))
            },
        );
    }

    let parts = match supertype.kind() {
        TypeKind::Named(name)
            if with_keyword_lowercase(name, |lower| matches!(lower, "array" | "list")) =>
        {
            GenericArrayParts {
                list: with_keyword_lowercase(name, |lower| lower == "list"),
                non_empty: false,
                key: None,
                value: PhpType::mixed(),
            }
        }
        _ => match generic_array_parts(supertype) {
            Some(parts) => parts,
            None => return false,
        },
    };
    let GenericArrayParts {
        list,
        non_empty: parts_non_empty,
        key: key_type,
        value: value_type,
    } = parts;
    if list && !is_list {
        return false;
    }
    if parts_non_empty && !non_empty {
        return false;
    }
    let key_fits = |key: &str| {
        match &key_type {
        None => true,
        Some(key_type) if key_type.is_mixed() || key_type.is_array_key() => true,
        Some(key_type) => key_type.union_members().iter().any(|member| {
            let base_fits = if is_decimal_int_array_key(key) {
                matches!(member.kind(), TypeKind::Named(n) if with_keyword_lowercase(n, |lower| matches!(lower, "int" | "integer")))
            } else {
                matches!(member.kind(), TypeKind::Named(n) if with_keyword_lowercase(n, |lower| lower == "string"))
            };
            // A key domain spelled out as literals or class names
            // (`array<'x'|class-string, V>`) holds the keys it names.
            base_fits
                || (is_runtime_scalar_value_domain(member)
                    && is_runtime_value_subtype(&shape_key_type(key), member))
        }),
    }
    };
    entries
        .iter()
        .zip(&keys)
        .all(|(entry, key)| key_fits(key) && value_fits(&entry.value_type, &value_type))
}

/// Where each of `entries` sits in `wider`, when `wider` allows every key
/// they may hold and requires none they may lack, and lists them in the
/// order `ordered` asks for.
///
/// `ordered` is `None` when `wider` does not know its key order, and says
/// otherwise whether `entries` know theirs (see [`keys_keep_order`]).
///
/// Settled before any value is compared, since most pairs of shapes differ
/// here and the values can be deep.
pub(super) fn entry_positions(
    entries: &[ShapeEntry],
    keys: &[Cow<'_, str>],
    wider: &[ShapeEntry],
    wider_keys: &[Cow<'_, str>],
    ordered: Option<bool>,
) -> Option<Vec<usize>> {
    let index = KeyPositions::new(wider_keys);
    let mut positions = Vec::with_capacity(entries.len());
    for (at, (entry, key)) in entries.iter().zip(keys).enumerate() {
        let position = index.find(key, at)?;
        if entry.optional && !wider[position].optional {
            return None;
        }
        positions.push(position);
    }
    if let Some(ordered) = ordered
        && !(if ordered {
            positions.is_sorted()
        } else {
            positions.len() < 2
        })
    {
        return None;
    }
    let index = KeyPositions::new(keys);
    wider
        .iter()
        .zip(wider_keys)
        .enumerate()
        .all(|(at, (entry, key))| entry.optional || index.find(key, at).is_some())
        .then_some(positions)
}

/// Whether a sealed shape with these entries, whose runtime keys are `keys`,
/// is a list whatever it holds: its keys run `0, 1, 2, …` in the order it
/// lists them, and an entry that may be absent is followed only by others
/// that may be. `array{int, string}` is one, as `[$a, $b]` is, without
/// being spelled `list{…}`.
fn keys_run_as_list(entries: &[ShapeEntry], keys: &[Cow<'_, str>], order: KeyOrder) -> bool {
    (order == KeyOrder::Listed || keys.len() < 2)
        && keys
            .iter()
            .enumerate()
            .all(|(index, key)| super::parse::canonical_int_key(key) == Some(index as i64))
        && entries
            .windows(2)
            .all(|pair| !pair[0].optional || pair[1].optional)
}

/// Whether a type is a scalar runtime value domain whose subtype edges describe
/// value-set containment rather than structural or parameter coercion.
///
/// Runtime branch joining must not apply the full subtype lattice to generic
/// arrays, callables, shapes, or other structured alternatives: their subtype
/// relations can be variance/coercion rules rather than proof that one branch's
/// produced values are redundant.
fn is_runtime_scalar_value_domain(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Literal(_)
        | TypeKind::IntRange(_, _)
        | TypeKind::ClassString(_)
        | TypeKind::InterfaceString(_) => true,
        TypeKind::Named(name) => {
            if name == "number" {
                return true;
            }
            with_keyword_lowercase(name, |lower| {
                matches!(
                    lower,
                    "int"
                        | "integer"
                        | int_refinement!()
                        | "float"
                        | "double"
                        | "real"
                        | "string"
                        | string_refinement!()
                        | "bool"
                        | "boolean"
                        | "true"
                        | "false"
                        | "null"
                        | "numeric"
                        | "scalar"
                        | "array-key"
                )
            })
        }
        // `lowercase-string&numeric-string` refines the same scalar each
        // member does.
        TypeKind::Intersection(members) => {
            !members.is_empty() && members.iter().all(is_runtime_scalar_value_domain)
        }
        _ => false,
    }
}
