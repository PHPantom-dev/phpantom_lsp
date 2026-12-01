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
    disjoint(x, y, EmptyArrays::Shared)
}

/// Whether `x` and `y` rule each other out the way PHPStan's
/// `isSuperTypeOf()` answering `no` says: [`values_disjoint`], except that
/// two arrays whose entries rule each other out count as apart even when
/// both may be empty. `array<string, string>` and `array<string, int>`
/// share only `[]`, which is no reason to read a value of one as a value of
/// the other.
pub(crate) fn values_apart(x: &PhpType, y: &PhpType) -> bool {
    disjoint(x, y, EmptyArrays::Ignored)
}

/// Whether the empty array two arrays may both be counts as a value they
/// share.
#[derive(Clone, Copy)]
enum EmptyArrays {
    Shared,
    Ignored,
}

fn disjoint(x: &PhpType, y: &PhpType, empty: EmptyArrays) -> bool {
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
    match (x.kind(), y.kind()) {
        (TypeKind::Union(members), _) => members.iter().all(|m| disjoint(m, y, empty)),
        (TypeKind::Nullable(inner), _) => {
            disjoint(inner, y, empty) && disjoint(&PhpType::null(), y, empty)
        }
        (_, TypeKind::Union(_) | TypeKind::Nullable(_)) => disjoint(y, x, empty),
        _ if is_array_value(x) && is_array_value(y) => arrays_disjoint(x, y, empty),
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
            }
        },
    }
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
/// shapes (`array{kind: 'a'}`, `array{kind: 'b'}`) apart.
fn arrays_disjoint(x: &PhpType, y: &PhpType, empty: EmptyArrays) -> bool {
    match empty {
        EmptyArrays::Shared if !x.is_provably_non_empty() && !y.is_provably_non_empty() => {
            return false;
        }
        EmptyArrays::Shared if x.is_empty_array_shape() || y.is_empty_array_shape() => {
            return true;
        }
        EmptyArrays::Ignored if x.is_empty_array_shape() => return y.is_provably_non_empty(),
        EmptyArrays::Ignored if y.is_empty_array_shape() => return x.is_provably_non_empty(),
        _ => {}
    }
    let is_shape =
        |ty: &PhpType| matches!(ty.kind(), TypeKind::ArrayShape(_) | TypeKind::ListShape(_));
    if is_shape(x) && is_shape(y) {
        return tags_differ(x, y) || (!x.is_subtype_of(y) && !y.is_subtype_of(x));
    }
    match (x.iterable_element_type(), y.iterable_element_type()) {
        (Some(x_values), Some(y_values)) => disjoint(&x_values, &y_values, empty),
        _ => false,
    }
}
