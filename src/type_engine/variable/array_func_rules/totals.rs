//! The numbers `array_sum()`, `array_product()`, `min()` and `max()` make of
//! the values they are given.

use crate::php_type::{LiteralValue, PhpType, TypeKind};

use super::ArrayFuncArgs;

/// How many alternatives an `array_sum()`/`array_product()` total may carry
/// while a shape is worked through entry by entry.
const MAX_TOTAL_ALTERNATIVES: usize = 32;

/// `array_sum()` / `array_product()`: the total of the array's values, worked
/// out with the arithmetic `+` / `*` performs, so the declared `int|float`
/// narrows as far as the values decide it. `None` for an array whose values
/// say nothing the declared type does not.
pub(super) fn array_arithmetic_type(raw: &PhpType, product: bool) -> Option<PhpType> {
    // An array nobody typed the elements of decides neither half, and the
    // sum is then exactly what adding two `mixed` values is: the pair,
    // benevolent, because it is a gap in what the code said rather than a
    // value measured to be two things. Enforcing both halves reported
    // `array_sum($bytes)` handed to an `int` parameter as a mismatch on code
    // that is fine. PHPStan reaches the same answer by summing the element
    // type with itself.
    let undecided = || {
        Some(PhpType::benevolent(PhpType::union(vec![
            PhpType::int(),
            PhpType::float(),
        ])))
    };
    let mut results: Vec<PhpType> = Vec::new();
    for array in raw.union_members() {
        let total = if matches!(
            array.kind(),
            TypeKind::ArrayShape(..) | TypeKind::ListShape(_)
        ) {
            shape_total(array, product)?
        } else {
            let Some(element) = array.iterable_element_type() else {
                return undecided();
            };
            if element.union_members().iter().any(|m| m.is_mixed()) {
                return undecided();
            }
            element_total(&element, array.is_provably_non_empty(), product)?
        };
        if !results.contains(&total) {
            results.push(total);
        }
    }
    (!results.is_empty()).then(|| PhpType::union(results))
}

/// The total of a shape, each entry combined with the running total one
/// alternative at a time (so `array{1, 2|3.4}` sums to `3|4.4`), an optional
/// entry counted both present and absent.
fn shape_total(shape: &PhpType, product: bool) -> Option<PhpType> {
    use super::super::rhs_resolution::{ArithmeticOpKind, infer_arithmetic_result_type};
    use crate::types::ResolvedType;

    let (op, identity) = if product {
        (ArithmeticOpKind::Multiplication, "1")
    } else {
        (ArithmeticOpKind::Addition, "0")
    };
    let mut totals = vec![PhpType::literal_int(identity)];
    for entry in shape.shape_entries()? {
        let mut next: Vec<PhpType> = Vec::new();
        if entry.optional {
            next.clone_from(&totals);
        }
        for value in entry.value_type.union_members() {
            let value = [ResolvedType::from_type_string(value.clone())];
            for total in &totals {
                let total = [ResolvedType::from_type_string(total.clone())];
                let combined = infer_arithmetic_result_type(&total, &value, op);
                for member in combined.union_members() {
                    if !next.contains(member) {
                        next.push(member.clone());
                    }
                }
            }
        }
        if next.len() > MAX_TOTAL_ALTERNATIVES {
            return None;
        }
        totals = next;
    }
    Some(PhpType::union(totals))
}

/// The total of an array known only by its element type.
///
/// A sum of integers stays on the side of zero its elements are on: adding
/// any number of `int<1, max>` gives `int<0, max>`, or `int<1, max>` when
/// there is at least one. An array that may be empty sums to `0`, which an
/// all-`float` array otherwise never produces. A product of integers is an
/// integer and a product of floats a float.
fn element_total(element: &PhpType, non_empty: bool, product: bool) -> Option<PhpType> {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    let mut ints: Vec<IntInterval> = Vec::new();
    let mut has_float = false;
    for member in element.union_members() {
        if member.is_float() || member.is_float_subtype() {
            has_float = true;
        } else {
            ints.push(IntInterval::of_operand(member)?);
        }
    }
    let mut parts: Vec<PhpType> = Vec::new();
    if product {
        if has_float && !ints.is_empty() {
            return None;
        }
        parts.push(if has_float {
            PhpType::float()
        } else {
            PhpType::int()
        });
        return Some(PhpType::union(parts));
    }
    if ints.is_empty() {
        if !non_empty {
            parts.push(PhpType::literal_int("0"));
        }
    } else {
        let hull = IntInterval::hull_of(&ints);
        let edge = |bound: Option<i64>, toward_zero: bool| match bound {
            Some(bound) if toward_zero => Some(if non_empty { bound } else { 0 }),
            _ => None,
        };
        parts.push(
            IntInterval {
                min: edge(hull.min, hull.min.is_some_and(|min| min >= 0)),
                max: edge(hull.max, hull.max.is_some_and(|max| max <= 0)),
            }
            .into_type(),
        );
    }
    if has_float {
        parts.push(PhpType::float());
    }
    Some(PhpType::union(parts))
}

/// The type of `max()`/`min()`'s result.
///
/// PHP gives the function two shapes: handed a single iterable it compares
/// the entries and returns one of them, and handed several values it
/// compares those. Either way the result is one of the values that went in,
/// so the answer is a member of what was passed rather than a new type.
///
/// Returns `None` as soon as one argument cannot be resolved, since a union
/// missing a member would be narrower than the call can promise.
pub(super) fn min_max_type(args: &dyn ArrayFuncArgs, want_max: bool) -> Option<PhpType> {
    if !args.has_arg(1) {
        let iterable = args.arg_raw_type(0)?;
        // Every number a literal array holds is known, so the one that
        // comes out is too: for a union of such arrays, one per array.
        let shape_extreme = |member: &PhpType| match member.kind() {
            TypeKind::ArrayShape(entries, _) if entries.iter().all(|entry| !entry.optional) => {
                extreme_number(entries.iter().map(|entry| &entry.value_type), want_max)
            }
            _ => None,
        };
        let mut extremes: Vec<PhpType> = Vec::new();
        for member in iterable.union_members() {
            let Some(extreme) = shape_extreme(member) else {
                return iterable.iterable_element_type();
            };
            if !extremes.contains(&extreme) {
                extremes.push(extreme);
            }
        }
        return match extremes.len() {
            0 => iterable.iterable_element_type(),
            1 => extremes.pop(),
            _ => Some(PhpType::union(extremes)),
        };
    }

    let mut raw_args = Vec::new();
    let mut index = 0;
    while args.has_arg(index) {
        let raw = args.arg_raw_type(index)?;
        if args.is_spread(index) {
            // A spread hands over its entries as arguments of their own.
            // A literal array's are known one by one; otherwise each is one
            // of the element type.
            match raw.kind() {
                TypeKind::ArrayShape(entries, _) if entries.iter().all(|entry| !entry.optional) => {
                    raw_args.extend(entries.iter().map(|entry| entry.value_type.clone()));
                }
                _ => raw_args.push(raw.iterable_element_type()?),
            }
        } else {
            raw_args.push(raw);
        }
        index += 1;
    }
    if let Some(extreme) = extreme_number(raw_args.iter(), want_max) {
        return Some(extreme);
    }
    if let Some(extreme) = extreme_int_range(&raw_args, want_max) {
        return Some(extreme);
    }

    let mut members = Vec::new();
    for raw in &raw_args {
        let widened = widen_non_bool_scalar_literals(raw);
        for member in widened.union_members() {
            if !members.contains(member) {
                members.push(member.clone());
            }
        }
    }
    match members.len() {
        0 => None,
        1 => members.pop(),
        _ => Some(PhpType::union(members)),
    }
}

/// The largest (or smallest) of `values` when every one is an `int` or
/// `float` literal. `None` when any is not, or there are none.
fn extreme_number<'a>(
    values: impl Iterator<Item = &'a PhpType>,
    want_max: bool,
) -> Option<PhpType> {
    let mut best: Option<(f64, &PhpType)> = None;
    for value in values {
        let n = match value.as_literal()? {
            literal @ LiteralValue::Int(_) => literal.parse_i64()? as f64,
            literal @ LiteralValue::Float(_) => literal.parse_f64()?,
            LiteralValue::String(_) => return None,
        };
        let better = best.is_none_or(|(b, _)| if want_max { n > b } else { n < b });
        if better {
            best = Some((n, value));
        }
    }
    best.map(|(_, value)| value.clone())
}

/// The range `max()` (or `min()`) of integer arguments lands in, so
/// `max(1, $n)` is `int<1, max>` for an `int $n`. `None` when any argument
/// may be something other than an integer.
fn extreme_int_range(args: &[PhpType], want_max: bool) -> Option<PhpType> {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    // `null` compares below every int but zero, so once another argument
    // is at least one it can never be `max()`'s answer.
    let null_loses = want_max
        && args.iter().any(|arg| {
            arg.union_members()
                .into_iter()
                .map(IntInterval::of_int)
                .collect::<Option<Vec<_>>>()
                .is_some_and(|members| {
                    IntInterval::hull_of(&members)
                        .min
                        .is_some_and(|min| min >= 1)
                })
        });
    let mut intervals = args.iter().map(|arg| {
        let mut members = Vec::new();
        for member in arg.union_members() {
            let member = match member.kind() {
                TypeKind::Nullable(inner) if null_loses => inner,
                _ => member,
            };
            if null_loses && member.is_null() {
                continue;
            }
            members.push(IntInterval::of_int(member)?);
        }
        (!members.is_empty()).then(|| IntInterval::hull_of(&members))
    });
    let first = intervals.next()??;
    // A `None` bound is unbounded, so on the side the extreme moves
    // towards it wins, and on the other side it loses.
    let toward = |a: Option<i64>, b: Option<i64>| {
        a.zip(b)
            .map(|(a, b)| if want_max { a.max(b) } else { a.min(b) })
    };
    let away = |a: Option<i64>, b: Option<i64>| match (a, b) {
        (Some(a), Some(b)) => Some(if want_max { a.max(b) } else { a.min(b) }),
        (bound, None) | (None, bound) => bound,
    };
    let extreme = intervals.try_fold(first, |acc, interval| {
        let interval = interval?;
        Some(if want_max {
            IntInterval {
                min: away(acc.min, interval.min),
                max: toward(acc.max, interval.max),
            }
        } else {
            IntInterval {
                min: toward(acc.min, interval.min),
                max: away(acc.max, interval.max),
            }
        })
    })?;
    Some(extreme.into_type())
}

/// Widen literal `int`/`float`/`string` members the way
/// [`PhpType::widen_scalar_literals`] does, but leave `true`/`false` alone.
///
/// `widen_scalar_literals` folds both halves of a boolean literal into
/// `bool` because it targets a mutable-collection boundary (an array
/// element, a stored property) where tracking which exact literal arrived
/// stops being useful. `max()`/`min()` hand back one of their arguments
/// verbatim instead of storing it, so a lone `false` argument (`int|false`
/// from `filemtime()`) must stay `false` rather than degrade to `bool`: a
/// later `!== false` check or `?:` fallback depends on the narrower type.
fn widen_non_bool_scalar_literals(ty: &PhpType) -> PhpType {
    match ty.kind() {
        TypeKind::Literal(value) => match &**value {
            LiteralValue::Int(_) => PhpType::int(),
            LiteralValue::Float(_) => PhpType::float(),
            LiteralValue::String(_) => PhpType::string(),
        },
        TypeKind::Union(members) => {
            PhpType::union(members.iter().map(widen_non_bool_scalar_literals).collect())
        }
        TypeKind::Nullable(inner) => PhpType::nullable(widen_non_bool_scalar_literals(inner)),
        _ => ty.clone(),
    }
}
