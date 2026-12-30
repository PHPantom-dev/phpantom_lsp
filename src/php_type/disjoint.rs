//! Whether two types can describe a common value.

use super::*;

/// Whether no single value could be described by both `x` and `y`.
///
/// Deliberately conservative: a pair only counts when neither member is a
/// subtype of the other and they are not both objects (a class the loader
/// would have to be consulted about is left overlapping rather than guessed
/// at). Two different cases of an enum are the exception, since no value is
/// two cases at once, and so are an int and a float, which PHP accepts for
/// one another without either being the other.
///
/// A union is compared member by member: `1|2` and `2|3` are neither a
/// subtype of the other, yet both hold `2`.
pub(crate) fn values_disjoint(x: &PhpType, y: &PhpType) -> bool {
    disjoint(x, y, Arrays::ByValue)
}

/// Whether `x` takes in no value of `y`, the way PHPStan's
/// `x.isSuperTypeOf(y)` answering `no` says: [`values_disjoint`], except
/// for how two arrays compare.
///
/// Two arrays whose entries rule each other out count as apart even when
/// both may be empty. `array<string, string>` and `array<string, int>`
/// share only `[]`, which is no reason to read a value of one as a value of
/// the other, and neither do `array<int, string>` and `array<string,
/// string>`, whose keys do.
///
/// A shape takes in another that holds keys of its own beside the ones it
/// lists, so it is apart from one only when that one lacks a key it
/// requires, or holds under a key both list a value it does not take in
/// there. That makes the answer depend on which of the two is asked:
/// `array{a: 1}` takes in `array{a: 1, b: 2}`, which takes in no
/// `array{a: 1}`.
pub(crate) fn values_apart(x: &PhpType, y: &PhpType) -> bool {
    disjoint(x, y, Arrays::AsPhpStan)
}

/// How two arrays are compared.
#[derive(Clone, Copy)]
enum Arrays {
    /// By the values both describe ([`values_disjoint`]).
    ByValue,
    /// The way PHPStan reads the second as a value of the first
    /// ([`values_apart`]).
    AsPhpStan,
}

fn disjoint(x: &PhpType, y: &PhpType, arrays: Arrays) -> bool {
    // Two literals share a value only when they are the same one. A union
    // of tagged shapes compares its tags pairwise, so this is the common
    // case, and the subtype checks below would answer it far more slowly.
    if let (TypeKind::Literal(_), TypeKind::Literal(_)) = (x.raw_kind(), y.raw_kind()) {
        return !x.equivalent(y);
    }
    // `mixed~T` shares every value with another `mixed`, and with anything
    // else but the values of `T`.
    for (subtracted, other) in [(x, y), (y, x)] {
        if let Some(removed) = subtracted.subtracted_part() {
            return !other.is_mixed() && other.is_subtype_of(removed);
        }
    }
    // Each alternative of one is compared with each of the other, the same
    // way round as the two came: two shapes may answer differently the
    // other way.
    match (x.kind(), y.kind()) {
        (TypeKind::Union(members), _) => members.iter().all(|m| disjoint(m, y, arrays)),
        (TypeKind::Nullable(inner), _) => {
            disjoint(inner, y, arrays) && disjoint(&PhpType::null(), y, arrays)
        }
        (_, TypeKind::Union(members)) => members.iter().all(|m| disjoint(x, m, arrays)),
        (_, TypeKind::Nullable(inner)) => {
            disjoint(x, inner, arrays) && disjoint(x, &PhpType::null(), arrays)
        }
        _ if is_array_value(x) && is_array_value(y) => arrays_disjoint(x, y, arrays),
        _ => match (x.as_enum_case(), y.as_enum_case()) {
            (Some(x_case), Some(y_case)) => x_case != y_case,
            _ if (x.is_int_subtype() && y.is_float_subtype())
                || (x.is_float_subtype() && y.is_int_subtype()) =>
            {
                true
            }
            _ => {
                !x.is_subtype_of(y)
                    && !y.is_subtype_of(x)
                    && !(x.is_object_like() && y.is_object_like())
                    && !holds_truthy_value_of(x, y)
                    && !holds_truthy_value_of(y, x)
            }
        },
    }
}

/// Whether `mixed` is a `non-empty-mixed`, which holds every truthy value,
/// and `other` has one. A `string` is neither inside it nor around it.
fn holds_truthy_value_of(mixed: &PhpType, other: &PhpType) -> bool {
    mixed.is_named_ci("non-empty-mixed") && other.truthy_type().is_some()
}

/// Whether two shapes both require an entry under a key they spell the
/// same way, holding a different literal in each, which no array does at
/// once. A union of tagged shapes is compared pair by pair, and this
/// answers each pair without working out whether one shape nests in the
/// other.
fn tags_differ(x: &PhpType, y: &PhpType) -> bool {
    let (Some(x_entries), Some(y_entries)) = (x.shape_entries(), y.shape_entries()) else {
        return false;
    };
    let tag = |entry: &ShapeEntry| {
        !entry.optional
            && entry.key.is_some()
            && matches!(entry.value_type.raw_kind(), TypeKind::Literal(_))
    };
    x_entries.iter().filter(|entry| tag(entry)).any(|x_entry| {
        y_entries.iter().any(|y_entry| {
            tag(y_entry)
                && y_entry.key == x_entry.key
                && !y_entry.value_type.equivalent(&x_entry.value_type)
        })
    })
}

/// An array type, as opposed to `iterable`, which objects satisfy too.
fn is_array_value(ty: &PhpType) -> bool {
    let name = match ty.kind() {
        TypeKind::Named(name) => name,
        TypeKind::Generic(generic) => &generic.name,
        _ => return ty.is_array_like(),
    };
    ty.is_array_like() && !name.eq_ignore_ascii_case("iterable")
}

/// Subtyping alone would call `non-empty-array<int, 1|2>` and
/// `non-empty-array<int, 2|3>` disjoint, though both hold `[2]`, and
/// would compare every pair of members of two element unions to say
/// so. Two arrays that can both be empty share `[]`. Otherwise a value
/// they share holds an entry, and that entry's value is one both
/// element types describe, so they are disjoint when those are.
/// Shapes keep the subtyping rule, which is what tells two tagged
/// shapes (`array{kind: 'a'}`, `array{kind: 'b'}`) apart, unless they are
/// read the way PHPStan reads them ([`shape_takes_in_none`]).
fn arrays_disjoint(x: &PhpType, y: &PhpType, arrays: Arrays) -> bool {
    match arrays {
        Arrays::ByValue if !x.is_provably_non_empty() && !y.is_provably_non_empty() => {
            return false;
        }
        Arrays::ByValue if x.is_empty_array_shape() || y.is_empty_array_shape() => {
            return true;
        }
        Arrays::AsPhpStan if x.is_empty_array_shape() => return y.is_provably_non_empty(),
        Arrays::AsPhpStan if y.is_empty_array_shape() => return x.is_provably_non_empty(),
        _ => {}
    }
    if let (TypeKind::ArrayShape(x_entries, _), TypeKind::ArrayShape(y_entries, _)) =
        (x.kind(), y.kind())
    {
        let sealed = || !x.is_subtype_of(y) && !y.is_subtype_of(x);
        return match arrays {
            Arrays::ByValue => tags_differ(x, y) || sealed(),
            Arrays::AsPhpStan => shape_takes_in_none(x_entries, y_entries).unwrap_or_else(sealed),
        };
    }
    match (x.iterable_element_type(), y.iterable_element_type()) {
        (Some(x_values), Some(y_values)) if disjoint(&x_values, &y_values, arrays) => true,
        _ => matches!(arrays, Arrays::AsPhpStan) && keys_apart(x, y),
    }
}

/// Whether the keys two arrays may hold rule each other out, as those of
/// `array<int, V>` and `array<string, V>` do, or those of a list and a
/// shape of named keys. PHPStan reads no array of one as an array of the
/// other then, whatever their values are.
fn keys_apart(x: &PhpType, y: &PhpType) -> bool {
    match (known_keys(x), known_keys(y)) {
        (Some(x_keys), Some(y_keys)) => disjoint(&x_keys, &y_keys, Arrays::AsPhpStan),
        _ => false,
    }
}

/// The type of every key an array may hold, when its spelling says: the
/// keys a shape lists, the key type of an `array<K, V>`, the indexes of a
/// list. `None` for an array that names no key type (`array`, `V[]`), and
/// for a shape holding a key only known by its spelling.
fn known_keys(ty: &PhpType) -> Option<PhpType> {
    let TypeKind::ArrayShape(entries, _) = ty.kind() else {
        return super::runtime_join::generic_array_keys(ty);
    };
    if entries.is_empty() {
        return None;
    }
    let keys = runtime_shape_keys(entries)?;
    let literals: Option<Vec<PhpType>> = keys.iter().map(|key| shape_key_literal(key)).collect();
    literals.map(PhpType::union)
}

/// Whether a shape holding the entries `x` takes in no array of a shape
/// holding the entries `y`, the way PHPStan's
/// `ConstantArrayType::isSuperTypeOf()` answers `no`: `y` does not list a
/// key `x` requires, or holds under a key both list a value `x` does not
/// take in there ([`values_apart`]). A key only `y` lists is no objection.
///
/// `None` when a positional entry of either sits at an index its shape does
/// not settle.
fn shape_takes_in_none(x: &[ShapeEntry], y: &[ShapeEntry]) -> Option<bool> {
    let apart = |entry: &ShapeEntry, other: Option<&ShapeEntry>| match other {
        Some(other) => disjoint(&entry.value_type, &other.value_type, Arrays::AsPhpStan),
        None => !entry.optional,
    };
    // Entries that all spell their key occupy the keys they spell, so the
    // two shapes pair up without numbering either one's entries. Two shapes
    // compared mostly list their keys in the same order, so each key is
    // looked for from where the one before it was found.
    if x.iter().chain(y).all(|entry| entry.key.is_some()) {
        let mut from = 0;
        return Some(x.iter().any(|entry| {
            let found = (from..y.len())
                .chain(0..from)
                .find(|&at| y[at].key == entry.key);
            if let Some(at) = found {
                from = at + 1;
            }
            apart(entry, found.map(|at| &y[at]))
        }));
    }
    let x_keys = runtime_shape_keys(x)?;
    let y_keys = runtime_shape_keys(y)?;
    Some(x.iter().zip(&x_keys).any(|(entry, key)| {
        let found = y_keys.iter().position(|other| other == key);
        apart(entry, found.map(|at| &y[at]))
    }))
}
