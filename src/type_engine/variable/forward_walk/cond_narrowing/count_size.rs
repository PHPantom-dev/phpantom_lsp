use super::*;

use crate::php_type::ShapeEntry;
use crate::type_engine::variable::array_func_rules::is_never_an_array;

/// The largest size a `count()` check spells out as a shape.  Beyond it
/// the list keeps its generic form, the same cut-off PHPStan makes.
const SHAPE_SIZE_LIMIT: i64 = 256;

/// Narrow a list or shape whose `count()` a condition compares with one
/// size.
///
/// ```php
/// /** @param list<int> $xs */
/// if (count($xs) === 3) { $xs; } // array{int, int, int}
/// ```
///
/// The size is a written integer, or the `count()` of a shape whose length
/// is fixed: `count($a) == count($b)` gives `$b` the length of an
/// `array{int, int, int}` `$a`.  A shape with optional entries keeps as
/// many of them as the size needs, when that says which ones.  The branch
/// where the sizes differ rules that one size out, which settles a shape
/// that had only one other size it could be.  A size the subject cannot
/// have (a negative one, or one its shape has no room for) exhausts it.
pub(super) fn apply_count_size_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    let equal = match bin.operator {
        BinaryOperator::Identical(_) | BinaryOperator::Equal(_) => !negated,
        BinaryOperator::NotIdentical(_) | BinaryOperator::NotEqual(_) => negated,
        _ => return,
    };
    let equal = equal == truthy;
    for (counted, other) in [(bin.lhs, bin.rhs), (bin.rhs, bin.lhs)] {
        if let Some((subject, recursive)) = count_call(counted) {
            narrow_to_size(&subject, recursive, other, equal, scope, ctx);
        }
        // No count or length is negative, so equalling a value that only
        // ever is leaves the subject nothing it could hold.
        if equal
            && known_size(other, scope).is_none()
            && let Some((subject, _)) = count_call_subject(counted)
            && always_negative(other, scope, ctx)
        {
            seed_synthetic_key_if_needed(&subject, scope, ctx);
            if !scope.get(&subject).is_empty() {
                mark_exhausted(&subject, scope);
            }
        }
    }
}

/// Narrow an array whose `count()` a condition orders against a size, or
/// compares with a size it only knows a range of.
///
/// ```php
/// /** @param array{0: string, 1?: string} $a */
/// if (count($a) > 1) { $a; } // array{string, string}
/// ```
///
/// The comparison holds for the counts in some interval, and each
/// alternative of the subject keeps what it holds of that interval: a
/// shape too short or too long for it drops out, a shape whose entries
/// come from the front keeps as many of them as the interval needs, and a
/// generic array is non-empty once the interval rules `0` out.  A size
/// compared with `===` that is one written integer is
/// [`apply_count_size_narrowing`]'s, which can spell lists out.
pub(super) fn apply_count_range_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    let holds = truthy != negated;
    for (counted, other, count_on_left) in [(bin.lhs, bin.rhs, true), (bin.rhs, bin.lhs, false)] {
        let Some((subject, false)) = count_call(counted) else {
            continue;
        };
        let literal = known_size(other, scope);
        let scope_resolver = scope.snapshot_resolver();
        let var_ctx = build_var_ctx("", ctx, &scope_resolver);
        let Some(size) = literal
            .map(|n| IntInterval {
                min: Some(n),
                max: Some(n),
            })
            .or_else(|| {
                crate::type_engine::variable::resolution::resolve_arg_raw_type(other, &var_ctx)
                    .and_then(|ty| IntInterval::of_operand(&ty))
            })
        else {
            continue;
        };
        // The counts for which the comparison, read with the count on the
        // left, comes out as `holds`.
        let Some(operator) = Ordering::of(&bin.operator, count_on_left) else {
            return;
        };
        let operator = if holds { operator } else { operator.negated() };
        // A written size compared for equality is sized more precisely by
        // the identity pass, except on a subject with no type to size.
        let untyped = scope
            .get(&subject)
            .iter()
            .all(|rt| rt.type_string.is_mixed());
        if literal.is_some() && matches!(operator, Ordering::Equal | Ordering::NotEqual) && !untyped
        {
            continue;
        }
        let Some((lo, hi)) = operator.counts(size) else {
            continue;
        };
        let exact = matches!(operator, Ordering::Equal);
        narrow_to_counts(&subject, lo, hi, exact, scope, ctx);
    }
}

/// Record the entry a list holds at an index a condition proved below its
/// length.
///
/// ```php
/// /** @param list<int> $list */
/// for ($i = 0; $i < count($list); $i++) {
///     $list[$i] = 1; // overwrites an entry, so `$list` stays a list
/// }
/// ```
///
/// An index that is not negative and lies below the length of a list, the
/// way `$i < count($list)` and `$i <= count($list) - 1` put it, names one
/// of its entries, as `isset($list[$i])` proves. An index that is a single
/// number is left to the checks that size the list.
pub(super) fn apply_count_bound_offset_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    use crate::type_engine::type_ops::int_interval::IntInterval;

    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    let holds = truthy != negated;
    for (counted, index, count_on_left) in [(bin.lhs, bin.rhs, true), (bin.rhs, bin.lhs, false)] {
        // `count($list)`, or `count($list) - N` with `N` written out.
        let (count_expr, subtracted) = match unwrap_parens(counted) {
            Expression::Binary(minus)
                if matches!(minus.operator, BinaryOperator::Subtraction(_)) =>
            {
                let Some(subtracted) = literal_comparand_type(minus.rhs)
                    .and_then(|literal| literal.as_literal()?.parse_i64())
                else {
                    continue;
                };
                (minus.lhs, subtracted)
            }
            other => (other, 0),
        };
        let Some((subject, false)) = count_call(count_expr) else {
            continue;
        };
        let Some(ordering) = Ordering::of(&bin.operator, count_on_left) else {
            return;
        };
        let below_length = match if holds { ordering } else { ordering.negated() } {
            Ordering::Greater => subtracted >= 0,
            Ordering::GreaterOrEqual => subtracted >= 1,
            _ => false,
        };
        if !below_length {
            continue;
        }
        let scope_resolver = scope.snapshot_resolver();
        let var_ctx = build_var_ctx("", ctx, &scope_resolver);
        let in_range =
            crate::type_engine::variable::resolution::resolve_arg_raw_type(index, &var_ctx)
                .and_then(|ty| {
                    let intervals: Option<Vec<IntInterval>> = ty
                        .union_members()
                        .into_iter()
                        .map(IntInterval::of_int)
                        .collect();
                    Some(IntInterval::hull_of(&intervals?))
                })
                .is_some_and(|interval| {
                    interval.min.is_some_and(|min| min >= 0) && interval.max != interval.min
                });
        if !in_range {
            continue;
        }
        seed_synthetic_key_if_needed(&subject, scope, ctx);
        let types = scope.get(&subject);
        let is_list = !types.is_empty()
            && types.iter().all(|rt| {
                rt.type_string.union_members().iter().all(|member| {
                    matches!(member.kind(), TypeKind::Generic(generic)
                        if generic.args.len() == 1
                            && matches!(generic.name.as_str(), "list" | "non-empty-list"))
                })
            });
        if is_list {
            record_proven_offset(&subject, index, scope, ctx);
        }
    }
}

/// An ordering a condition puts the count in, read with the count on the
/// left.
#[derive(Clone, Copy)]
enum Ordering {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

impl Ordering {
    /// The ordering `operator` puts its operands in, read with the count on
    /// the left: `count_on_left` says whether it is written there.
    fn of(operator: &BinaryOperator<'_>, count_on_left: bool) -> Option<Self> {
        Some(match (operator, count_on_left) {
            (BinaryOperator::LessThan(_), true) | (BinaryOperator::GreaterThan(_), false) => {
                Ordering::Less
            }
            (BinaryOperator::LessThanOrEqual(_), true)
            | (BinaryOperator::GreaterThanOrEqual(_), false) => Ordering::LessOrEqual,
            (BinaryOperator::GreaterThan(_), true) | (BinaryOperator::LessThan(_), false) => {
                Ordering::Greater
            }
            (BinaryOperator::GreaterThanOrEqual(_), true)
            | (BinaryOperator::LessThanOrEqual(_), false) => Ordering::GreaterOrEqual,
            (BinaryOperator::Identical(_) | BinaryOperator::Equal(_), _) => Ordering::Equal,
            (BinaryOperator::NotIdentical(_) | BinaryOperator::NotEqual(_), _) => {
                Ordering::NotEqual
            }
            _ => return None,
        })
    }

    /// The ordering that holds where this one fails.
    fn negated(self) -> Self {
        match self {
            Ordering::Less => Ordering::GreaterOrEqual,
            Ordering::LessOrEqual => Ordering::Greater,
            Ordering::Greater => Ordering::LessOrEqual,
            Ordering::GreaterOrEqual => Ordering::Less,
            Ordering::Equal => Ordering::NotEqual,
            Ordering::NotEqual => Ordering::Equal,
        }
    }

    /// The counts, from `lo` to `hi` (unbounded above at `None`), that
    /// stand in this ordering to some value of `size`, or `None` when that
    /// rules out no count.
    fn counts(
        self,
        size: crate::type_engine::type_ops::int_interval::IntInterval,
    ) -> Option<(i64, Option<i64>)> {
        let (lo, hi) = match self {
            Ordering::Less => (0, Some(size.max?.checked_sub(1)?)),
            Ordering::LessOrEqual => (0, Some(size.max?)),
            Ordering::Greater => (size.min?.checked_add(1)?, None),
            Ordering::GreaterOrEqual => (size.min?, None),
            Ordering::Equal => (size.min.unwrap_or(0), size.max),
            // A count unequal to one of several sizes may still be any of
            // them.
            Ordering::NotEqual => return None,
        };
        let lo = lo.max(0);
        (lo > 0 || hi.is_some()).then_some((lo, hi))
    }
}

/// Narrow `subject` to the values whose `count()` lies between `lo` and
/// `hi` (unbounded above at `None`).  `exact` says the count was compared
/// for equality with a size that may be any of those, which spells a list
/// out the way [`of_size`] does for one size.
fn narrow_to_counts(
    subject: &str,
    lo: i64,
    hi: Option<i64>,
    exact: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    seed_synthetic_key_if_needed(subject, scope, ctx);
    if hi.is_some_and(|hi| hi < lo) {
        if !scope.get(subject).is_empty() {
            mark_exhausted(subject, scope);
        }
        return;
    }
    let lo = lo as usize;
    let hi = hi.map(|hi| hi as usize);
    let types = scope.get(subject);
    // A value with no known type that counted nothing can only have been
    // an empty array or a `Countable`.  Any other count is left alone, the
    // way PHPStan leaves it: the `Countable` it would add makes every read
    // that treats the value as the array it usually is a type error.
    if types.is_empty() || types.iter().all(|rt| rt.type_string.is_mixed()) {
        if hi != Some(0) || (types.is_empty() && !scope.contains(subject)) {
            return;
        }
        scope.set(
            subject,
            vec![ResolvedType::from_type_string(PhpType::union(vec![
                PhpType::array_shape(Vec::new()),
                PhpType::named(atom("Countable")),
            ]))],
        );
        return;
    }
    let mut changed = false;
    let mut narrowed: Vec<ResolvedType> = Vec::with_capacity(types.len());
    for rt in types {
        if rt.class_info.is_some() {
            narrowed.push(rt.clone());
            continue;
        }
        match refine_members(&rt.type_string, &|member| {
            counted_part(member, lo, hi, exact)
        }) {
            Some(members) => {
                changed = true;
                narrowed.extend(members.into_iter().map(ResolvedType::from_type_string));
            }
            None => narrowed.push(rt.clone()),
        }
    }
    if !changed {
        return;
    }
    ResolvedType::drop_subsumed_entries(&mut narrowed, false);
    if narrowed.is_empty() {
        mark_exhausted(subject, scope);
    } else {
        scope.set(subject, narrowed);
    }
}

/// What one alternative holds of the values with between `lo` and `hi`
/// entries: `Some(None)` when it holds none, `None` when it is left as it
/// is.
fn counted_part(
    member: &PhpType,
    lo: usize,
    hi: Option<usize>,
    exact: bool,
) -> Option<Option<PhpType>> {
    if member.as_unsealed_shape().is_some() {
        return None;
    }
    match member.kind() {
        TypeKind::ArrayShape(entries, _) => {
            let (required, total) = shape_size_bounds(entries);
            let new_lo = required.max(lo);
            let new_hi = hi.map_or(total, |hi| total.min(hi));
            if new_lo > new_hi {
                return Some(None);
            }
            if new_lo == required && new_hi == total {
                return None;
            }
            let is_list = is_list_ordered(member, entries);
            let sized: Vec<ShapeEntry> = if is_list {
                entries[..new_hi]
                    .iter()
                    .enumerate()
                    .map(|(i, entry)| ShapeEntry {
                        optional: entry.optional && i >= new_lo,
                        ..entry.clone()
                    })
                    .collect()
            } else if new_lo == total {
                entries
                    .iter()
                    .map(|entry| ShapeEntry {
                        optional: false,
                        ..entry.clone()
                    })
                    .collect()
            } else if new_hi == required {
                entries.iter().filter(|e| !e.optional).cloned().collect()
            } else {
                return None;
            };
            Some(Some(rebuild_shape(member, sized)))
        }
        _ if member.is_array_like() && !member.is_object_like() => {
            if exact
                && let Some(hi) = hi.filter(|&hi| hi > lo && hi < SHAPE_SIZE_LIMIT as usize)
                && let Some(element) = list_element(member)
            {
                let lo = if member.is_provably_non_empty() {
                    lo.max(1)
                } else {
                    lo
                };
                return Some(Some(sized_list_shape(&element, lo, hi)));
            }
            if hi == Some(0) {
                return Some(
                    (!member.is_provably_non_empty()).then(|| PhpType::array_shape(Vec::new())),
                );
            }
            (lo > 0 && !member.is_provably_non_empty()).then(|| Some(member.non_empty_array_form()))
        }
        _ => None,
    }
}

/// Whether every value `expr` can hold is a negative integer.
fn always_negative(expr: &Expression<'_>, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) -> bool {
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = build_var_ctx("", ctx, &scope_resolver);
    crate::type_engine::variable::resolution::resolve_arg_raw_type(expr, &var_ctx)
        .and_then(|ty| crate::type_engine::type_ops::int_interval::IntInterval::of_operand(&ty))
        .is_some_and(|interval| interval.max.is_some_and(|max| max < 0))
}

/// Narrow `haystack` the way PHPUnit's `assertCount($expected, $haystack)`
/// (`equal`) or `assertNotCount()` proves it, which is the
/// `count($haystack) === $expected` the assertion stands for.
pub(crate) fn apply_count_assertion(
    haystack: &Expression<'_>,
    expected: &Expression<'_>,
    equal: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if let Some(subject) = expr_to_subject(haystack) {
        narrow_to_size(&subject, false, expected, equal, scope, ctx);
    }
}

/// Narrow `subject`, whose count `size` is (`equal`) or is not.
fn narrow_to_size(
    subject: &str,
    recursive: bool,
    size: &Expression<'_>,
    equal: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Some(size) = known_size(size, scope) else {
        return;
    };
    // `count()` never returns a negative number.
    if size < 0 {
        if equal {
            seed_synthetic_key_if_needed(subject, scope, ctx);
            if !scope.get(subject).is_empty() {
                mark_exhausted(subject, scope);
            }
        }
        return;
    }
    // A size too long to spell out as a shape still says the subject has
    // entries.
    if size >= SHAPE_SIZE_LIMIT {
        if equal {
            seed_synthetic_key_if_needed(subject, scope, ctx);
            refine_non_empty_in_scope(subject, EmptyValue::Array, scope, ctx);
        }
        return;
    }
    seed_synthetic_key_if_needed(subject, scope, ctx);
    let types = scope.get(subject);
    if types.is_empty() {
        return;
    }
    let mut changed = false;
    let mut narrowed: Vec<ResolvedType> = Vec::with_capacity(types.len());
    for rt in types {
        // A class-backed entry is no array to size, and a recursive
        // count adds the entries of nested arrays, so it is the list's
        // length only when no element is one.
        if rt.class_info.is_some()
            || recursive
                && !rt
                    .type_string
                    .iterable_element_type()
                    .is_some_and(|element| is_never_an_array(&element))
        {
            narrowed.push(rt.clone());
            continue;
        }
        let sized = if equal {
            of_size(&rt.type_string, size as usize)
        } else {
            not_of_size(&rt.type_string, size as usize)
        };
        match sized {
            // Each alternative stays its own entry, so the join after
            // the branch can fold a sized shape back together with
            // the one the other branch sized.
            Some(members) => {
                changed = true;
                narrowed.extend(members.into_iter().map(ResolvedType::from_type_string));
            }
            None => narrowed.push(rt.clone()),
        }
    }
    if !changed {
        return;
    }
    // Sizing two alternatives can leave the same shape twice.
    ResolvedType::drop_subsumed_entries(&mut narrowed, false);
    if narrowed.is_empty() {
        mark_exhausted(subject, scope);
    } else {
        scope.set(subject, narrowed);
    }
}

/// The subject of a `count()` / `sizeof()` call, and whether it passed a
/// mode argument that may make it count recursively: anything but a
/// written `COUNT_NORMAL` or `0`.
fn count_call(expr: &Expression<'_>) -> Option<(String, bool)> {
    let Expression::Call(Call::Function(call)) = unwrap_parens(expr) else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    let name = crate::util::strip_fqn_prefix(bytes_to_str(ident.value()));
    if !name.eq_ignore_ascii_case("count") && !name.eq_ignore_ascii_case("sizeof") {
        return None;
    }
    let mut args = call.argument_list.arguments.iter();
    let first = args.next()?;
    let recursive = args
        .next()
        .is_some_and(|mode| !is_count_normal(condition_facts::argument_value(mode)));
    Some((
        expr_to_subject(condition_facts::argument_value(first))?,
        recursive,
    ))
}

/// Whether a `count()` mode argument is spelled as the non-recursive mode.
fn is_count_normal(mode: &Expression<'_>) -> bool {
    match unwrap_parens(mode) {
        Expression::ConstantAccess(access) => {
            crate::util::strip_fqn_prefix(bytes_to_str(access.name.value())) == "COUNT_NORMAL"
        }
        Expression::Literal(Literal::Integer(integer)) => integer.value == Some(0),
        _ => false,
    }
}

/// The size `expr` is known to be: an integer literal, or the `count()`
/// of a subject whose type is a shape with no optional entries.
///
/// A recursive count also counts the entries of nested arrays, so it gives
/// the shape's length only when no entry can hold one.
fn known_size(expr: &Expression<'_>, scope: &ScopeState) -> Option<i64> {
    if let Some(literal) = literal_comparand_type(expr) {
        return match literal.as_literal()? {
            LiteralValue::Int(_) => literal.as_literal()?.parse_i64(),
            _ => None,
        };
    }
    let (subject, recursive) = count_call(expr)?;
    let types = scope.get(&subject);
    let mut size = None;
    for rt in types {
        let TypeKind::ArrayShape(entries, _) = rt.type_string.kind() else {
            return None;
        };
        if entries.iter().any(|entry| entry.optional) {
            return None;
        }
        if recursive
            && entries
                .iter()
                .any(|entry| !is_never_an_array(&entry.value_type))
        {
            return None;
        }
        let len = entries.len() as i64;
        if size.is_some_and(|known| known != len) {
            return None;
        }
        size = Some(len);
    }
    size
}

/// The alternatives of `ty` that have exactly `size` entries, or `None`
/// when it is not a list or shape this knows how to size.  A union is
/// sized member by member.
fn of_size(ty: &PhpType, size: usize) -> Option<Vec<PhpType>> {
    refine_members(ty, &|member| match member.kind() {
        TypeKind::ArrayShape(entries, _) => {
            let is_list = is_list_ordered(member, entries);
            let (required, total) = shape_size_bounds(entries);
            if size < required || size > total {
                return Some(None);
            }
            // Which optional entries a size in between leaves is known
            // only for a list, whose entries are present from the front.
            (size == required || size == total || is_list)
                .then(|| Some(shape_prefix(member, entries, size, is_list)))
        }
        // A size of zero is the empty array, which the emptiness checks
        // already narrow to.
        _ if size == 0 => None,
        _ => list_element(member).map(|element| Some(repeated_shape(&element, size))),
    })
}

/// The alternatives of `ty` that do not have exactly `size` entries, with
/// the same answers as [`of_size`].
///
/// Only a shape learns anything: ruling one size out of a list leaves every
/// other size it could have.  A shape whose sizes run from its required
/// entries to all of them keeps the ones either side of `size`, which it
/// can spell when they are one size, or when it is a list and `size` is at
/// one end of the run.
fn not_of_size(ty: &PhpType, size: usize) -> Option<Vec<PhpType>> {
    refine_members(ty, &|member| {
        let TypeKind::ArrayShape(entries, _) = member.kind() else {
            return None;
        };
        let is_list = is_list_ordered(member, entries);
        let (required, total) = shape_size_bounds(entries);
        if size < required || size > total {
            return None;
        }
        if required == total {
            return Some(None);
        }
        if required + 1 == total {
            let other = if size == required { total } else { required };
            return Some(Some(shape_prefix(member, entries, other, is_list)));
        }
        if !is_list {
            return None;
        }
        if size == required {
            // The entry after the required ones is present too.
            let entries: Vec<ShapeEntry> = entries
                .iter()
                .enumerate()
                .map(|(i, entry)| ShapeEntry {
                    optional: entry.optional && i != required,
                    ..entry.clone()
                })
                .collect();
            return Some(Some(rebuild_shape(member, entries)));
        }
        if size == total {
            let entries = entries[..total - 1].to_vec();
            return Some(Some(rebuild_shape(member, entries)));
        }
        None
    })
}

/// Distribute a per-member sizing over a union: each member is refined by
/// `refine`, kept when it answers `None`, and dropped when it answers
/// `Some(None)`.  `None` when no member changed.
fn refine_members(
    ty: &PhpType,
    refine: &dyn Fn(&PhpType) -> Option<Option<PhpType>>,
) -> Option<Vec<PhpType>> {
    let mut changed = false;
    let mut kept = Vec::new();
    for member in ty.union_members() {
        match refine(member) {
            Some(sized) => {
                changed = true;
                kept.extend(sized);
            }
            None => kept.push(member.clone()),
        }
    }
    changed.then_some(kept)
}

/// How many entries a shape holds at the least and at the most.
fn shape_size_bounds(entries: &[ShapeEntry]) -> (usize, usize) {
    let required = entries.iter().filter(|entry| !entry.optional).count();
    (required, entries.len())
}

/// Whether a shape's entries are present from the front, the way a list's
/// are: it is a `list{…}`, or its keys are `0, 1, …` in order (by position
/// or spelled out, as `array{A, 1?: B}` spells them), and no required
/// entry follows an optional one.
fn is_list_ordered(shape: &PhpType, entries: &[ShapeEntry]) -> bool {
    let positional = matches!(shape.raw_kind(), TypeKind::ListShape(_))
        || entries.iter().all(|entry| entry.key.is_none())
        || crate::php_type::runtime_shape_keys(entries).is_some_and(|keys| {
            keys.iter().enumerate().all(|(index, key)| {
                crate::php_type::canonical_int_key(key) == i64::try_from(index).ok()
            })
        });
    positional
        && entries
            .iter()
            .skip_while(|entry| !entry.optional)
            .all(|entry| entry.optional)
}

/// The shape with exactly `size` of its entries: its required ones and,
/// when `size` is more than those, every optional one (`size` is its
/// full length) or the ones at the front (a list).
fn shape_prefix(shape: &PhpType, entries: &[ShapeEntry], size: usize, is_list: bool) -> PhpType {
    let (required, total) = shape_size_bounds(entries);
    let sized: Vec<ShapeEntry> = if is_list {
        entries[..size].to_vec()
    } else if size == total {
        entries.to_vec()
    } else {
        debug_assert_eq!(size, required);
        entries
            .iter()
            .filter(|entry| !entry.optional)
            .cloned()
            .collect()
    };
    let mut sized: Vec<ShapeEntry> = sized
        .into_iter()
        .map(|entry| ShapeEntry {
            optional: false,
            ..entry
        })
        .collect();
    crate::php_type::spell_sequential_keys_by_position(&mut sized);
    rebuild_shape(shape, sized)
}

/// A shape with `entries`, tagged as a list when `like` was one.
fn rebuild_shape(like: &PhpType, entries: Vec<ShapeEntry>) -> PhpType {
    let shape = PhpType::array_shape(entries);
    if matches!(like.raw_kind(), TypeKind::ListShape(_)) {
        PhpType::as_list_shape(shape)
    } else {
        shape
    }
}

/// The element type of a `list<T>` (or a bare `list`).
fn list_element(member: &PhpType) -> Option<PhpType> {
    match member.kind() {
        TypeKind::Generic(g)
            if g.args.len() == 1
                && matches!(
                    g.name.to_ascii_lowercase().as_str(),
                    "list" | "non-empty-list"
                ) =>
        {
            Some(g.args[0].clone())
        }
        TypeKind::Named(name)
            if matches!(
                name.to_ascii_lowercase().as_str(),
                "list" | "non-empty-list"
            ) =>
        {
            Some(PhpType::mixed())
        }
        _ => None,
    }
}

/// `list{T, …, n?: T, …}` holding `lo` entries for sure and up to `hi`.
fn sized_list_shape(value: &PhpType, lo: usize, hi: usize) -> PhpType {
    PhpType::as_list_shape(PhpType::array_shape(
        (0..hi)
            .map(|i| ShapeEntry {
                key: (i >= lo).then(|| i.to_string()),
                value_type: value.clone(),
                optional: i >= lo,
            })
            .collect(),
    ))
}

/// `array{T, T, …}` with `size` entries.
fn repeated_shape(value: &PhpType, size: usize) -> PhpType {
    PhpType::array_shape(
        (0..size)
            .map(|_| ShapeEntry {
                key: None,
                value_type: value.clone(),
                optional: false,
            })
            .collect(),
    )
}
