//! The interval of integers a type can hold.
//!
//! Arithmetic on `int<a, b>` operands works on these bounds, the way
//! PHPStan's `InitializerExprTypeResolver::integerRangeMath()` does, and a
//! loop widens a variable whose interval keeps growing between passes to
//! the range covering every pass.

use crate::php_type::{LiteralValue, PhpType, TypeKind, refined_int_to_range};
use crate::types::ResolvedType;

/// An inclusive interval of integers; a `None` bound is unbounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IntInterval {
    pub(crate) min: Option<i64>,
    pub(crate) max: Option<i64>,
}

impl IntInterval {
    pub(crate) const UNBOUNDED: Self = Self {
        min: None,
        max: None,
    };

    fn exact(value: i64) -> Self {
        Self {
            min: Some(value),
            max: Some(value),
        }
    }

    /// The interval covering every value an arithmetic operand of type `ty`
    /// can hold, reading `null` and `bool` the way PHP's arithmetic does
    /// (`0`, `0`/`1`). `None` when some alternative is not an integer.
    pub(crate) fn of_operand(ty: &PhpType) -> Option<Self> {
        match ty.kind() {
            TypeKind::Union(members) => {
                let mut members = members.iter();
                let first = Self::of_operand(members.next()?)?;
                members.try_fold(first, |hull, member| {
                    Some(hull.hull(Self::of_operand(member)?))
                })
            }
            TypeKind::Nullable(inner) => Some(Self::of_operand(inner)?.hull(Self::exact(0))),
            TypeKind::Named(name) if name.eq_ignore_ascii_case("null") => Some(Self::exact(0)),
            TypeKind::Named(name) if name.eq_ignore_ascii_case("false") => Some(Self::exact(0)),
            TypeKind::Named(name) if name.eq_ignore_ascii_case("true") => Some(Self::exact(1)),
            TypeKind::Named(name)
                if name.eq_ignore_ascii_case("bool") || name.eq_ignore_ascii_case("boolean") =>
            {
                Some(Self {
                    min: Some(0),
                    max: Some(1),
                })
            }
            _ => Self::of_int(ty),
        }
    }

    /// The interval of a single integer type (a literal, a range, or one of
    /// the named `int` refinements), or `None` for anything else.
    pub(crate) fn of_int(ty: &PhpType) -> Option<Self> {
        match ty.kind() {
            TypeKind::Literal(literal) => match **literal {
                LiteralValue::Int(_) => literal.parse_i64().map(Self::exact),
                _ => None,
            },
            TypeKind::IntRange(min, max) => Some(Self {
                min: parse_bound(min, "min"),
                max: parse_bound(max, "max"),
            }),
            TypeKind::Named(name) => {
                let lower = name.to_ascii_lowercase();
                if let Some((min, max)) = refined_int_to_range(&lower) {
                    Some(Self {
                        min: parse_bound(min, "min"),
                        max: parse_bound(max, "max"),
                    })
                } else {
                    ty.is_int_subtype().then_some(Self::UNBOUNDED)
                }
            }
            _ => None,
        }
    }

    /// The smallest interval covering both.
    fn hull(self, other: Self) -> Self {
        Self {
            min: self.min.zip(other.min).map(|(a, b)| a.min(b)),
            max: self.max.zip(other.max).map(|(a, b)| a.max(b)),
        }
    }

    /// The integers both hold, or `None` when they share none.
    pub(crate) fn intersect(self, other: Self) -> Option<Self> {
        let pick = |a: Option<i64>, b: Option<i64>, tighter: fn(i64, i64) -> i64| match (a, b) {
            (Some(a), Some(b)) => Some(tighter(a, b)),
            (bound, None) | (None, bound) => bound,
        };
        let min = pick(self.min, other.min, i64::max);
        let max = pick(self.max, other.max, i64::min);
        match (min, max) {
            (Some(min), Some(max)) if min > max => None,
            _ => Some(Self { min, max }),
        }
    }

    /// The integers `ordering` admits against `bound`: `Less` is
    /// `int<min, bound - 1>`, `GreaterOrEqual` is `int<bound, max>`, and so
    /// on. `None` for a bound past what an `int` can reach.
    pub(crate) fn ordered_against(bound: i64, less: bool, or_equal: bool) -> Option<Self> {
        Some(match (less, or_equal) {
            (true, true) => Self {
                min: None,
                max: Some(bound),
            },
            (true, false) => Self {
                min: None,
                max: Some(bound.checked_sub(1)?),
            },
            (false, true) => Self {
                min: Some(bound),
                max: None,
            },
            (false, false) => Self {
                min: Some(bound.checked_add(1)?),
                max: None,
            },
        })
    }

    /// This interval with `value` ruled out, when `value` sits at one of its
    /// edges: `int<0, max>` without `0` is `int<1, max>`. The outer `None`
    /// means `value` is not an edge (taking an inner value out would split
    /// the interval in two, and an unbounded side has no edge to move); the
    /// inner `None` means `value` was the only integer left.
    pub(crate) fn without_edge(self, value: i64) -> Option<Option<Self>> {
        match (self.min, self.max) {
            (Some(min), Some(max)) if min == value && max == value => Some(None),
            (Some(min), max) if min == value => Some(Some(Self {
                min: Some(value.checked_add(1)?),
                max,
            })),
            (min, Some(max)) if max == value => Some(Some(Self {
                min,
                max: Some(value.checked_sub(1)?),
            })),
            _ => None,
        }
    }

    /// The smallest interval covering all of `intervals`.
    pub(crate) fn hull_of(intervals: &[Self]) -> Self {
        intervals
            .iter()
            .copied()
            .reduce(Self::hull)
            .unwrap_or(Self::UNBOUNDED)
    }

    /// Whether `other` reaches below or above this interval.
    fn is_exceeded_by(self, other: Self) -> (bool, bool) {
        let below = match (self.min, other.min) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(mine), Some(theirs)) => theirs < mine,
        };
        let above = match (self.max, other.max) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(mine), Some(theirs)) => theirs > mine,
        };
        (below, above)
    }

    pub(crate) fn add(self, other: Self) -> Self {
        Self {
            min: self.min.zip(other.min).and_then(|(a, b)| a.checked_add(b)),
            max: self.max.zip(other.max).and_then(|(a, b)| a.checked_add(b)),
        }
    }

    pub(crate) fn sub(self, other: Self) -> Self {
        Self {
            min: self.min.zip(other.max).and_then(|(a, b)| a.checked_sub(b)),
            max: self.max.zip(other.min).and_then(|(a, b)| a.checked_sub(b)),
        }
    }

    /// The interval of the integer quotients `value / divisor` takes for the
    /// values evenly divisible by `divisor` (an uneven one is a `float`):
    /// `int<min, 32> / 5` is `int<min, 6>`. `None` when no value in the
    /// interval divides evenly, or for a zero divisor.
    pub(crate) fn div_exact(self, divisor: i64) -> Option<Self> {
        if divisor == 0 {
            return None;
        }
        let d = i128::from(divisor);
        let floor = |a: i64| -> i128 {
            let a = i128::from(a);
            if d > 0 {
                a.div_euclid(d)
            } else {
                (-a).div_euclid(-d)
            }
        };
        let ceil = |a: i64| -> i128 {
            let a = i128::from(a);
            if d > 0 {
                -(-a).div_euclid(d)
            } else {
                -a.div_euclid(-d)
            }
        };
        // `PHP_INT_MIN / -1` is past what an `int` holds, so PHP gives a
        // float for it; every other quotient fits.
        let clamp = |q: i128| i64::try_from(q).unwrap_or(i64::MAX);
        let (min, max) = if divisor > 0 {
            (self.min.map(ceil), self.max.map(floor))
        } else {
            (self.max.map(ceil), self.min.map(floor))
        };
        let (min, max) = (min.map(clamp), max.map(clamp));
        match (min, max) {
            (Some(min), Some(max)) if min > max => None,
            _ => Some(Self { min, max }),
        }
    }

    /// The product's interval: the extremes of the four corner products,
    /// where an unbounded side times zero is zero.
    pub(crate) fn mul(self, other: Self) -> Self {
        let corners = [
            Bound::low(self.min).mul(Bound::low(other.min)),
            Bound::low(self.min).mul(Bound::high(other.max)),
            Bound::high(self.max).mul(Bound::low(other.min)),
            Bound::high(self.max).mul(Bound::high(other.max)),
        ];
        let min = corners.iter().copied().min().unwrap_or(Bound::NegInf);
        let max = corners.iter().copied().max().unwrap_or(Bound::PosInf);
        Self {
            min: min.finite(),
            max: max.finite(),
        }
    }

    /// The interval of `base ** exponent` for every integer pair the two
    /// intervals hold, or `None` when some pair can produce a `float`: a
    /// negative exponent, a result past what an `int` holds, or a base that
    /// is unbounded below (whose odd powers are too).
    ///
    /// For one exponent the power is monotonic in the base on either side
    /// of zero, and for one base its magnitude is monotonic in the exponent
    /// with the sign following the exponent's parity, so the extremes are
    /// among the edge bases (and `-1`, `0`, `1` inside the interval) raised
    /// to the lowest and highest exponent of each parity.
    ///
    /// An exponent unbounded above leaves the result open on the side a
    /// base past `1` grows towards, the way PHPStan's ranges ignore the
    /// overflow into `float` there; a base past `-1` below makes both sides
    /// open, which is no range at all.
    pub(crate) fn pow(self, exponent: Self) -> Option<Self> {
        let e_min = exponent.min.filter(|&e| e >= 0)?;
        let b_min = self.min?;
        if exponent.max.is_none() && b_min <= -2 {
            return None;
        }
        let grows_open =
            self.max.is_none() || (exponent.max.is_none() && self.max.is_some_and(|b| b >= 2));
        let mut bases: Vec<i64> = [Some(b_min), self.max]
            .into_iter()
            .flatten()
            .chain(
                [-1, 0, 1]
                    .into_iter()
                    .filter(|&b| b >= b_min && self.max.is_none_or(|max| b <= max)),
            )
            .collect();
        bases.dedup();
        let mut exponents: Vec<i64> = vec![e_min, e_min.saturating_add(1)];
        if let Some(e_max) = exponent.max {
            exponents.extend([e_max.saturating_sub(1), e_max]);
            exponents.retain(|&e| e >= e_min && e <= e_max);
        }
        let mut lowest: Option<i64> = None;
        let mut highest: Option<i64> = None;
        for &base in &bases {
            for &e in &exponents {
                let value = i128::from(base).checked_pow(u32::try_from(e).ok()?)?;
                let value = i64::try_from(value).ok()?;
                lowest = Some(lowest.map_or(value, |low| low.min(value)));
                highest = Some(highest.map_or(value, |high| high.max(value)));
            }
        }
        Some(Self {
            min: lowest,
            max: if grows_open { None } else { highest },
        })
    }

    /// The interval of the absolute values: `int<-123, 5>` gives
    /// `int<0, 123>`.
    pub(crate) fn abs(self) -> Self {
        let negate = |bound: Option<i64>| bound.and_then(i64::checked_neg);
        match (self.min, self.max) {
            (Some(min), _) if min >= 0 => self,
            (min, Some(max)) if max <= 0 => Self {
                min: negate(Some(max)),
                max: negate(min),
            },
            (min, max) => Self {
                min: Some(0),
                max: negate(min).zip(max).map(|(a, b)| a.max(b)),
            },
        }
    }

    /// The fewest intervals covering exactly the integers of `intervals`:
    /// overlapping and adjacent ones merge (`123|int<124, 125>` is
    /// `int<123, 125>`), the rest stay apart, ordered from the lowest.
    pub(crate) fn merged(mut intervals: Vec<Self>) -> Vec<Self> {
        intervals.sort_by_key(|interval| (interval.min.is_some(), interval.min));
        let mut merged: Vec<Self> = Vec::with_capacity(intervals.len());
        for interval in intervals {
            if let Some(last) = merged.last_mut() {
                let touches = match (last.max, interval.min) {
                    (None, _) | (_, None) => true,
                    (Some(max), Some(min)) => max.checked_add(1).is_none_or(|next| min <= next),
                };
                if touches {
                    last.max = last.max.zip(interval.max).map(|(a, b)| a.max(b));
                    continue;
                }
            }
            merged.push(interval);
        }
        merged
    }

    /// The type holding exactly the integers of this interval.
    pub(crate) fn into_type(self) -> PhpType {
        match (self.min, self.max) {
            (None, None) => PhpType::int(),
            (Some(min), Some(max)) if min == max => PhpType::literal_int(min.to_string()),
            (min, max) => PhpType::int_range(
                min.map_or_else(|| "min".to_string(), |v| v.to_string()),
                max.map_or_else(|| "max".to_string(), |v| v.to_string()),
            ),
        }
    }
}

/// How many integers a range may hold for its string form to be spelled
/// out value by value, as PHPStan's `CALCULATE_SCALARS_LIMIT`.
const SPELLED_RANGE_LIMIT: i64 = 128;

/// The string PHP converts an integer of type `ty` to, or `None` when `ty`
/// is not an integer type.
///
/// A small range spells out each value (`int<5, 10>` is `'10'|'5'|…`).
/// Otherwise the string is numeric and, having no letters, both lowercase
/// and uppercase; one that cannot be `'0'` is non-falsy too.
pub(crate) fn int_string_form(ty: &PhpType) -> Option<PhpType> {
    let interval = IntInterval::of_int(ty)?;
    if let (Some(min), Some(max)) = (interval.min, interval.max)
        && max
            .checked_sub(min)
            .is_some_and(|size| size <= SPELLED_RANGE_LIMIT)
    {
        return Some(PhpType::union(
            (min..=max)
                .map(|value| PhpType::literal_string_value(value.to_string()))
                .collect(),
        ));
    }
    let can_be_zero =
        interval.min.is_none_or(|min| min <= 0) && interval.max.is_none_or(|max| max >= 0);
    let mut parts = vec![PhpType::lowercase_string()];
    if !can_be_zero {
        parts.push(PhpType::non_falsy_string());
    }
    parts.push(PhpType::numeric_string());
    parts.push(PhpType::uppercase_string());
    Some(PhpType::intersection(parts))
}

/// The string PHP converts a float to: numeric, and uppercase because the
/// only letter it can hold is the exponent's `E`.
pub(crate) fn float_string_form() -> PhpType {
    PhpType::intersection(vec![PhpType::numeric_string(), PhpType::uppercase_string()])
}

/// A range bound, with `"min"`/`"max"` (or anything unparsable) unbounded.
fn parse_bound(bound: &str, unbounded: &str) -> Option<i64> {
    if bound.eq_ignore_ascii_case(unbounded) {
        return None;
    }
    bound.trim().parse().ok()
}

/// An interval end on the extended number line, wide enough that a product
/// of two `i64`s cannot overflow it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Bound {
    NegInf,
    Finite(i128),
    PosInf,
}

impl Bound {
    fn low(bound: Option<i64>) -> Self {
        bound.map_or(Self::NegInf, |v| Self::Finite(v.into()))
    }

    fn high(bound: Option<i64>) -> Self {
        bound.map_or(Self::PosInf, |v| Self::Finite(v.into()))
    }

    fn signum(self) -> i128 {
        match self {
            Self::NegInf => -1,
            Self::Finite(v) => v.signum(),
            Self::PosInf => 1,
        }
    }

    fn mul(self, other: Self) -> Self {
        match (self, other) {
            (Self::Finite(a), Self::Finite(b)) => Self::Finite(a * b),
            _ => match self.signum() * other.signum() {
                0 => Self::Finite(0),
                s if s < 0 => Self::NegInf,
                _ => Self::PosInf,
            },
        }
    }

    /// The bound as an `i64`, or `None` past what an `int` can hold (where
    /// PHP itself overflows into a `float`, which the range ignores the
    /// same way PHPStan's does).
    fn finite(self) -> Option<i64> {
        match self {
            Self::Finite(v) => i64::try_from(v).ok(),
            _ => None,
        }
    }
}

/// The interval covering a local's integer alternatives, ignoring every
/// other alternative, or `None` when it has no integer alternative.
fn int_alternatives_hull(types: &[ResolvedType]) -> Option<IntInterval> {
    let mut hull: Option<IntInterval> = None;
    for rt in types {
        for member in rt.type_string.union_members() {
            if let Some(interval) = IntInterval::of_int(member) {
                hull = Some(hull.map_or(interval, |h| h.hull(interval)));
            }
        }
    }
    hull
}

/// The integer alternatives of `types`, sorted, with the ones that overlap
/// or touch joined into one.
fn int_alternatives(types: &[ResolvedType]) -> Vec<IntInterval> {
    let mut intervals: Vec<IntInterval> = types
        .iter()
        .flat_map(|rt| rt.type_string.union_members())
        .filter_map(IntInterval::of_int)
        .collect();
    intervals.sort_by_key(|interval| interval.min.unwrap_or(i64::MIN));
    let mut joined: Vec<IntInterval> = Vec::with_capacity(intervals.len());
    for interval in intervals {
        match joined.last_mut() {
            Some(last)
                if last.max.is_none_or(|max| {
                    interval.min.is_none_or(|min| min <= max.saturating_add(1))
                }) =>
            {
                *last = last.hull(interval);
            }
            _ => joined.push(interval),
        }
    }
    joined
}

/// Whether every integer `after` holds is one `before` held.
fn ints_covered(before: &[IntInterval], after: &[IntInterval]) -> bool {
    after.iter().all(|interval| {
        before.iter().any(|held| {
            let (below, above) = held.is_exceeded_by(*interval);
            !below && !above
        })
    })
}

/// Widen a loop-carried local whose integers grew from one entry of the
/// loop body to the next, the way PHPStan's `generalizeWith()` does.
///
/// A bound that moved is taken as one that keeps moving on every further
/// pass: `$i = $i + 1` enters the body as `0`, then as `0|1`, and the loop
/// may run any number of times, so the range is opened on that side
/// (`int<0, max>`). Every other alternative the local holds is kept.
///
/// Integers that grew into a gap between two of its ranges move toward
/// the range above or below on every pass, so the gap is filled:
/// `0|int<5, max>`, then `int<0, 1>|int<5, max>`, widens to `int<0, max>`.
///
/// Returns `None` when nothing grew, or the widened types otherwise.
pub(crate) fn widen_grown_ints(
    previous: &[ResolvedType],
    current: &[ResolvedType],
) -> Option<Vec<ResolvedType>> {
    let before = int_alternatives_hull(previous)?;
    let after = int_alternatives_hull(current)?;
    let (below, above) = before.is_exceeded_by(after);
    let hull = IntInterval {
        min: if below { None } else { after.min },
        max: if above { None } else { after.max },
    };
    let current_ints = int_alternatives(current);
    if hull == after
        && (current_ints.len() < 2 || ints_covered(&int_alternatives(previous), &current_ints))
    {
        return None;
    }
    // Growth on one side opens a range from the first value past what the
    // local held, and keeps what it held apart from it: `$i += 2` enters
    // as `1`, then as `1|3`, which widens to `1|int<3, max>`.
    let widened = match (below, above) {
        (false, true) => {
            let edge = before.max;
            let first = current_ints.iter().position(|interval| {
                interval
                    .max
                    .is_none_or(|max| edge.is_some_and(|edge| max > edge))
            });
            match first {
                Some(first) => {
                    let mut kept = current_ints[..first].to_vec();
                    kept.push(IntInterval {
                        min: current_ints[first].min,
                        max: None,
                    });
                    kept
                }
                None => vec![hull],
            }
        }
        (true, false) => {
            let edge = before.min;
            let last = current_ints.iter().rposition(|interval| {
                interval
                    .min
                    .is_none_or(|min| edge.is_some_and(|edge| min < edge))
            });
            match last {
                Some(last) => {
                    let mut kept = vec![IntInterval {
                        min: None,
                        max: current_ints[last].max,
                    }];
                    kept.extend_from_slice(&current_ints[last + 1..]);
                    kept
                }
                None => vec![hull],
            }
        }
        _ => vec![hull],
    };

    let mut types = Vec::with_capacity(current.len());
    for rt in current {
        let members = rt.type_string.union_members();
        if !members.iter().any(|m| IntInterval::of_int(m).is_some()) {
            types.push(rt.clone());
            continue;
        }
        let rest: Vec<PhpType> = members
            .into_iter()
            .filter(|m| IntInterval::of_int(m).is_none())
            .cloned()
            .collect();
        if !rest.is_empty() {
            types.push(ResolvedType::from_type_string(PhpType::union(rest)));
        }
    }
    let widened = PhpType::union(widened.into_iter().map(IntInterval::into_type).collect());
    types.insert(0, ResolvedType::from_type_string(widened));
    Some(types)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interval(min: Option<i64>, max: Option<i64>) -> IntInterval {
        IntInterval { min, max }
    }

    fn ints(text: &str) -> Vec<ResolvedType> {
        vec![ResolvedType::from_type_string(PhpType::parse(text))]
    }

    #[test]
    fn growth_into_a_gap_fills_it() {
        let widened = widen_grown_ints(&ints("0|int<5, max>"), &ints("int<0, 1>|int<5, max>"))
            .expect("the lower range grew");
        assert_eq!(widened.len(), 1);
        assert_eq!(widened[0].type_string.to_string(), "int<0, max>");
        assert!(widen_grown_ints(&ints("0|int<5, max>"), &ints("0|int<5, max>")).is_none());
        assert!(
            widen_grown_ints(&ints("0|1|int<5, max>"), &ints("int<0, 1>|int<5, max>")).is_none()
        );
    }

    #[test]
    fn addition_and_subtraction_move_the_bounds() {
        let non_negative = interval(Some(0), None);
        assert_eq!(
            non_negative.add(IntInterval::exact(1)),
            interval(Some(1), None)
        );
        assert_eq!(
            interval(Some(0), Some(10)).sub(interval(Some(1), Some(3))),
            interval(Some(-3), Some(9))
        );
        assert_eq!(
            non_negative.sub(IntInterval::exact(1)),
            interval(Some(-1), None)
        );
    }

    #[test]
    fn division_keeps_the_quotients_that_come_out_even() {
        assert_eq!(
            interval(None, Some(32)).div_exact(5),
            Some(interval(None, Some(6)))
        );
        assert_eq!(
            interval(Some(-7), Some(7)).div_exact(2),
            Some(interval(Some(-3), Some(3)))
        );
        assert_eq!(
            interval(Some(-7), Some(20)).div_exact(-3),
            Some(interval(Some(-6), Some(2)))
        );
        assert_eq!(
            interval(None, Some(10)).div_exact(-5),
            Some(interval(Some(-2), None))
        );
        assert_eq!(interval(Some(1), Some(4)).div_exact(5), None);
        assert_eq!(IntInterval::exact(3).div_exact(0), None);
        assert_eq!(
            interval(None, Some(0)).div_exact(-1),
            Some(interval(Some(0), None))
        );
    }

    #[test]
    fn multiplication_takes_the_extreme_corners() {
        assert_eq!(
            interval(Some(-2), Some(3)).mul(interval(Some(4), Some(5))),
            interval(Some(-10), Some(15))
        );
        assert_eq!(
            interval(Some(0), None).mul(IntInterval::exact(2)),
            interval(Some(0), None)
        );
        assert_eq!(
            interval(Some(0), None).mul(IntInterval::exact(-1)),
            interval(None, Some(0))
        );
        assert_eq!(
            IntInterval::UNBOUNDED.mul(IntInterval::exact(0)),
            IntInterval::exact(0)
        );
    }

    #[test]
    fn powers_take_the_extremes_of_each_exponent_parity() {
        let i = |min, max| interval(Some(min), Some(max));
        assert_eq!(i(1, 3).pow(i(2, 2)), Some(i(1, 9)));
        assert_eq!(i(2, 3).pow(i(2, 3)), Some(i(4, 27)));
        // An odd exponent keeps a negative base negative.
        assert_eq!(i(-6, -4).pow(i(4, 6)), Some(i(-7776, 46656)));
        assert_eq!(i(-2, 3).pow(i(0, 1)), Some(i(-2, 3)));
        // A negative exponent can give a float.
        assert_eq!(i(2, 3).pow(interval(None, Some(3))), None);
        // So can an overflow.
        assert_eq!(i(2, 3).pow(i(64, 64)), None);
        // An exponent unbounded above opens the side a base past 1 grows to.
        assert_eq!(
            i(2, 3).pow(interval(Some(1), None)),
            Some(interval(Some(2), None))
        );
        assert_eq!(i(-2, 3).pow(interval(Some(1), None)), None);
        assert_eq!(i(-1, 1).pow(interval(Some(1), None)), Some(i(-1, 1)));
    }

    #[test]
    fn overflowing_bounds_become_unbounded() {
        assert_eq!(
            interval(Some(i64::MAX - 1), Some(i64::MAX)).add(IntInterval::exact(1)),
            interval(Some(i64::MAX), None)
        );
        assert_eq!(
            interval(Some(i64::MAX / 2), Some(i64::MAX)).mul(IntInterval::exact(4)),
            interval(None, None)
        );
    }

    #[test]
    fn operands_read_null_and_bool_as_numbers() {
        let ty = PhpType::parse("int<1, 5>|null");
        assert_eq!(
            IntInterval::of_operand(&ty),
            Some(interval(Some(0), Some(5)))
        );
        assert_eq!(
            IntInterval::of_operand(&PhpType::parse("bool")),
            Some(interval(Some(0), Some(1)))
        );
        assert_eq!(
            IntInterval::of_operand(&PhpType::parse("positive-int")),
            Some(interval(Some(1), None))
        );
        assert_eq!(IntInterval::of_operand(&PhpType::parse("int|string")), None);
    }

    #[test]
    fn a_grown_bound_is_opened() {
        let previous = [ResolvedType::from_type_string(PhpType::parse("1"))];
        let current = [ResolvedType::from_type_string(PhpType::parse("1|2"))];
        let widened = widen_grown_ints(&previous, &current).unwrap();
        assert_eq!(
            ResolvedType::types_joined(&widened).to_string(),
            "int<1, max>"
        );

        let current = [ResolvedType::from_type_string(PhpType::parse("1|2|null"))];
        let widened = widen_grown_ints(&previous, &current).unwrap();
        assert_eq!(
            ResolvedType::types_joined(&widened).to_string(),
            "int<1, max>|null"
        );

        let same = [ResolvedType::from_type_string(PhpType::parse("0|5"))];
        assert!(widen_grown_ints(&same, &same).is_none());
    }
}
