//! Binary-operator result-type inference.
//!
//! Shared by [`resolve_rhs_expression`](super::resolve_rhs_expression) and
//! the forward walker's compound-assignment handling (`+=`, `-=`, …), so a
//! fix here reaches every consumer that asks "what type does this operator
//! produce?" rather than being answered twice.

use mago_syntax::cst::binary::{Binary, BinaryOperator};
use mago_syntax::cst::unary::UnaryPrefixOperator;
use mago_syntax::cst::{Expression, Literal, Variable};

use crate::atom::atom;
use crate::php_type::{LiteralValue, PhpType, TypeKind, with_keyword_lowercase};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::type_ops::const_fold::{self, BitwiseOp};
use crate::type_engine::type_ops::int_interval::IntInterval;
use crate::types::ResolvedType;

use super::scalar_fold;
use super::{operator_value, resolve_rhs_expression};

/// The result type of a comparison, logical, or `instanceof` operator, or
/// `None` for an operator this does not classify.  The operators that
/// combine their operands' types go through [`combine_with_lhs`] instead,
/// and `??` is handled by its own dedicated caller.
pub(super) fn resolve_binary_result_type<'b>(
    binary: &'b Binary<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    // Spaceship (<=>): always `-1`, `0` or `1`, and exactly one of them
    // when both operands are known scalars.
    if matches!(binary.operator, BinaryOperator::Spaceship(_)) {
        let cheap = scalar_fold::is_cheap_scalar_operand(binary.lhs)
            && scalar_fold::is_cheap_scalar_operand(binary.rhs);
        let operands = cheap.then(|| {
            (
                resolve_rhs_expression(binary.lhs, ctx),
                resolve_rhs_expression(binary.rhs, ctx),
            )
        });
        if let Some((lhs, rhs)) = &operands
            && (is_never(lhs) || is_never(rhs))
        {
            return Some(vec![ResolvedType::from_type_string(PhpType::never())]);
        }
        let folded = operands.and_then(|(lhs, rhs)| {
            let lhs = scalar_fold::single_scalar(&lhs)?;
            let rhs = scalar_fold::single_scalar(&rhs)?;
            scalar_fold::fold_spaceship(&lhs, &rhs)
        });
        return Some(vec![ResolvedType::from_type_string(
            folded.unwrap_or_else(|| PhpType::int_range("-1", "1")),
        )]);
    }

    // A comparison between two known numbers has one answer, which is what
    // lets `for ($i = 0; $i < 1; $i++)` be seen to run its body.  Only
    // operands that are cheap to look up are tried, so a comparison of two
    // call results does not resolve both calls just to learn it is a `bool`.
    if binary.operator.is_comparison()
        && may_be_literal_number(binary.lhs)
        && may_be_literal_number(binary.rhs)
        && let Some(result) = fold_literal_comparison(
            &binary.operator,
            &resolve_rhs_expression(binary.lhs, ctx),
            &resolve_rhs_expression(binary.rhs, ctx),
        )
    {
        let folded = if result {
            PhpType::true_()
        } else {
            PhpType::false_()
        };
        return Some(vec![ResolvedType::from_type_string(folded)]);
    }

    if let Some(result) = fold_identity_comparison(binary, ctx) {
        let folded = if result {
            PhpType::true_()
        } else {
            PhpType::false_()
        };
        return Some(vec![ResolvedType::from_type_string(folded)]);
    }

    // instanceof, comparison, logical: always bool.
    if binary.operator.is_instanceof()
        || binary.operator.is_comparison()
        || binary.operator.is_logical()
    {
        return Some(vec![ResolvedType::from_type_string(PhpType::bool())]);
    }

    None
}

/// Whether the operator's result is computed from the types of both of its
/// operands: concatenation, arithmetic, and the bitwise operators.  These
/// are the ones [`combine_with_lhs`] answers.
pub(super) fn combines_operand_types(operator: &BinaryOperator) -> bool {
    operator.is_concatenation()
        || bitwise_op(operator).is_some()
        || matches!(
            operator,
            BinaryOperator::Modulo(_)
                | BinaryOperator::Addition(_)
                | BinaryOperator::Subtraction(_)
                | BinaryOperator::Multiplication(_)
                | BinaryOperator::Division(_)
                | BinaryOperator::Exponentiation(_)
        )
}

/// The result type of `binary`, an operator [`combines_operand_types`]
/// accepts, given the already-resolved type of its left operand.
///
/// Taking the left operand's type rather than resolving it lets a long
/// left-nested chain (`"a" . "b" . "c" . …`) be folded bottom-up in a loop
/// instead of one recursive call per operator.
pub(super) fn combine_with_lhs<'b>(
    binary: &'b Binary<'b>,
    lhs_types: Vec<ResolvedType>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // An operand no path holds leaves no result either.
    if is_never(&lhs_types) {
        return lhs_types;
    }
    // Concatenation: operands that each hold one of a few known scalars
    // concatenate to the literals PHP would build (`'1' . ('a'|'b')` is
    // `'1a'|'1b'`). Otherwise a non-empty operand makes the result
    // non-empty (`'x' . $u`).
    if binary.operator.is_concatenation() {
        let foldable = scalar_fold::is_cheap_scalar_operand(binary.lhs)
            && scalar_fold::is_cheap_scalar_operand(binary.rhs);
        if !foldable {
            return vec![ResolvedType::from_type_string(scalar_fold::concat_result(
                &lhs_types,
                || resolve_rhs_expression(binary.rhs, ctx),
            ))];
        }
        let rhs_types = resolve_rhs_expression(binary.rhs, ctx);
        let result = match scalar_fold::concat_operand_strings(binary.lhs, &lhs_types)
            .zip(scalar_fold::concat_operand_strings(binary.rhs, &rhs_types))
        {
            Some((lhs, rhs)) => scalar_fold::concat_string_sets(&lhs, &rhs).map_or_else(
                || scalar_fold::unfolded_concat_result(&lhs_types, &rhs_types),
                scalar_fold::literal_strings_type,
            ),
            None => scalar_fold::unfolded_concat_result(&lhs_types, &rhs_types),
        };
        return vec![ResolvedType::from_type_string(result)];
    }

    let rhs_types = resolve_rhs_expression(binary.rhs, ctx);
    if is_never(&rhs_types) {
        return rhs_types;
    }
    let result = match binary.operator {
        // Modulo (%): always int.
        BinaryOperator::Modulo(_) => infer_modulo_result_type(&lhs_types, &rhs_types),
        // Addition (+): PHP overloads this for array union vs numeric addition.
        BinaryOperator::Addition(_) => infer_addition_result_type(&lhs_types, &rhs_types),
        // Arithmetic: -, *, /, **.
        BinaryOperator::Subtraction(_)
        | BinaryOperator::Multiplication(_)
        | BinaryOperator::Division(_)
        | BinaryOperator::Exponentiation(_) => {
            let op_kind = ArithmeticOpKind::from_binary_operator(&binary.operator);
            infer_arithmetic_result_type(&lhs_types, &rhs_types, op_kind)
        }
        // Bitwise operators (&, |, ^, <<, >>).
        _ => match bitwise_op(&binary.operator) {
            Some(op) => bitwise_result_type(op, &lhs_types, &rhs_types),
            None => return vec![],
        },
    };
    operator_value(result, ctx.current_class, &ctx.file)
}

/// Whether an operand's resolved types say no path holds a value there.
fn is_never(types: &[ResolvedType]) -> bool {
    !types.is_empty() && types.iter().all(|rt| rt.type_string.is_never())
}

/// When both operands are strings, PHP applies bitwise ops
/// character-by-character and returns a string.  Otherwise int — or the
/// exact value, when both operands are known integers.
pub(crate) fn bitwise_result_type(
    op: BitwiseOp,
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> PhpType {
    if let Some(result) = overloaded_number_result(lhs_types, rhs_types, true) {
        return result;
    }
    // `&`, `|` and `^` are the ones PHP overloads for strings; a shift
    // always produces an int.
    if matches!(op, BitwiseOp::And | BitwiseOp::Or | BitwiseOp::Xor)
        && let Some(ty) = string_overload_result(lhs_types, rhs_types)
    {
        return ty;
    }
    // A mask built from constants (`$flags = JSON_PRETTY_PRINT |
    // JSON_THROW_ON_ERROR`) keeps its value, so a call that is handed it
    // can still read the bits it sets.  An operand with a few known values
    // (`int<0, 3>`, `1|4`) is worked out for each pair of them, as PHPStan
    // does.
    if let Some(lhs) = finite_int_values(lhs_types)
        && let Some(rhs) = finite_int_values(rhs_types)
        && lhs.len() * rhs.len() <= INT_COMBINATION_LIMIT
    {
        let mut results: Vec<i64> = Vec::with_capacity(lhs.len() * rhs.len());
        for &a in &lhs {
            for &b in &rhs {
                let Some(value) = const_fold::apply_bitwise(op, a, b) else {
                    return PhpType::int();
                };
                results.push(value);
            }
        }
        results.sort_unstable();
        results.dedup();
        return PhpType::union(results.into_iter().map(literal_int).collect());
    }
    non_negative_bitwise_interval(op, lhs_types, rhs_types)
        .map_or_else(PhpType::int, IntInterval::into_type)
}

/// The range of a `&` or `>>` that cannot be negative. One non-negative
/// operand clears the sign bit of a `&` and bounds it, whatever the other
/// one holds. A `>>` keeps the sign of its left operand and never grows it.
fn non_negative_bitwise_interval(
    op: BitwiseOp,
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> Option<IntInterval> {
    let non_negative = |types: &[ResolvedType]| {
        let interval = IntInterval::hull_of(&operand_intervals(types)?);
        interval.min.is_some_and(|min| min >= 0).then_some(interval)
    };
    let max = match op {
        BitwiseOp::And => {
            let operands = [non_negative(lhs_types), non_negative(rhs_types)];
            if operands.iter().all(Option::is_none) {
                return None;
            }
            operands.iter().flatten().filter_map(|i| i.max).min()
        }
        BitwiseOp::RightShift => {
            let shift = non_negative(rhs_types).and_then(|rhs| rhs.min).unwrap_or(0);
            let max = non_negative(lhs_types)?.max;
            max.and_then(|max| const_fold::apply_bitwise(op, max, shift))
        }
        BitwiseOp::Or | BitwiseOp::Xor | BitwiseOp::LeftShift => return None,
    };
    // `$x & PHP_INT_MAX` only clears the sign bit, so it is `int<0, max>`.
    let max = max.filter(|&max| max != i64::MAX);
    Some(IntInterval { min: Some(0), max })
}

/// Every int a bitwise operand can hold once PHP converts it to one, when it
/// is made of literals and integer ranges small enough to list (at most
/// [`INT_COMBINATION_LIMIT`] values in all). A float literal is truncated, a
/// numeric string is read as its number, and `null` and `bool` are `0` or
/// `1`, as PHP does (`15.9 >> 1` is `7`, `true << 1` is `2`).
fn finite_int_values(types: &[ResolvedType]) -> Option<Vec<i64>> {
    let mut values: Vec<i64> = Vec::new();
    for rt in types {
        for member in rt.type_string.union_members() {
            if let Some(value) = member.as_literal().and_then(literal_as_int) {
                values.push(value);
                continue;
            }
            let interval = IntInterval::of_operand(member)?;
            let (min, max) = interval.min.zip(interval.max)?;
            if usize::try_from(max.checked_sub(min)?).ok()? >= INT_COMBINATION_LIMIT {
                return None;
            }
            values.extend(min..=max);
            if values.len() > INT_COMBINATION_LIMIT {
                return None;
            }
        }
    }
    values.sort_unstable();
    values.dedup();
    (!values.is_empty()).then_some(values)
}

/// The int PHP converts a literal to for a bitwise operator, or `None` when
/// it is not a number, a numeric string, or a float that fits in an `int`.
fn literal_as_int(literal: &LiteralValue) -> Option<i64> {
    if let Some(value) = literal.parse_i64() {
        return Some(value);
    }
    if let Some(value) = literal.parse_f64() {
        // `i64::MAX as f64` rounds up to 2^63, so the upper bound is
        // exclusive.
        let truncated = value.trunc();
        return (truncated >= i64::MIN as f64 && truncated < i64::MAX as f64)
            .then_some(truncated as i64);
    }
    literal_as_int(&literal.numeric_string_value()?)
}

/// A built-in class whose instances overload PHP's arithmetic operators.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverloadedNumber {
    Gmp,
    BcMathNumber,
}

impl OverloadedNumber {
    fn of_type(ty: &PhpType) -> Option<Self> {
        let name = ty.class_name()?;
        let name = name.strip_prefix('\\').unwrap_or(name);
        if name.eq_ignore_ascii_case("GMP") {
            Some(Self::Gmp)
        } else if name.eq_ignore_ascii_case("BcMath\\Number") {
            Some(Self::BcMathNumber)
        } else {
            None
        }
    }

    /// The class an operand is an instance of, when every branch of it
    /// (bar `null`) is that one class.
    pub(crate) fn of_operand(types: &[ResolvedType]) -> Option<Self> {
        let mut found = None;
        for rt in types {
            Self::collect(&rt.type_string, &mut found)?;
        }
        found
    }

    fn collect(ty: &PhpType, found: &mut Option<Self>) -> Option<()> {
        match ty.kind() {
            TypeKind::Union(members) => {
                for member in members {
                    Self::collect(member, found)?;
                }
                Some(())
            }
            TypeKind::Nullable(inner) => Self::collect(inner, found),
            _ if ty.is_null() => Some(()),
            _ => {
                let class = Self::of_type(ty)?;
                if found.is_some_and(|seen| seen != class) {
                    return None;
                }
                *found = Some(class);
                Some(())
            }
        }
    }

    /// Whether the class also overloads the bitwise operators (`&`, `|`,
    /// `^`, `<<`, `>>`, `~`). Only `GMP` does.
    fn overloads_bitwise(self) -> bool {
        self == Self::Gmp
    }

    pub(crate) fn to_type(self) -> PhpType {
        PhpType::named(atom(match self {
            Self::Gmp => "GMP",
            Self::BcMathNumber => "BcMath\\Number",
        }))
    }
}

/// The result of an operator one of whose operands is a `GMP` or a
/// `BcMath\Number`: an instance of that class. Both classes take the other
/// operand as an instance of the class, an `int`, or a numeric string, and
/// throw for anything else, so whenever the operation produces a value it
/// is the class. `None` when neither operand is one, or the two are
/// instances of different such classes (which throws).
pub(crate) fn overloaded_number_result(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
    bitwise: bool,
) -> Option<PhpType> {
    let class = match (
        OverloadedNumber::of_operand(lhs_types),
        OverloadedNumber::of_operand(rhs_types),
    ) {
        (Some(lhs), Some(rhs)) if lhs != rhs => return None,
        (Some(class), _) | (None, Some(class)) => class,
        (None, None) => return None,
    };
    (!bitwise || class.overloads_bitwise()).then(|| class.to_type())
}

/// `**` between a `GMP` or `BcMath\Number` and a plain object: either
/// operand may be the one whose class takes the operation over, so the
/// result is one of the two. PHPStan's `ObjectType::exponentiate()` answers
/// the same. `None` unless both operands are objects throughout and exactly
/// one of them is one of those classes.
fn object_power_result(lhs_types: &[ResolvedType], rhs_types: &[ResolvedType]) -> Option<PhpType> {
    let all_objects = |types: &[ResolvedType]| {
        !types.is_empty()
            && types.iter().all(|rt| {
                rt.type_string
                    .union_members()
                    .iter()
                    .all(|m| m.is_object_like())
            })
    };
    if !all_objects(lhs_types) || !all_objects(rhs_types) {
        return None;
    }
    match (
        OverloadedNumber::of_operand(lhs_types),
        OverloadedNumber::of_operand(rhs_types),
    ) {
        (Some(_), None) | (None, Some(_)) => Some(PhpType::union(vec![
            ResolvedType::types_joined(lhs_types),
            ResolvedType::types_joined(rhs_types),
        ])),
        _ => None,
    }
}

/// Classify a resolved operand as `int`, `float`, or unknown for arithmetic
/// type promotion.
///
/// Returns `Some(true)` for float, `Some(false)` for int/bool, `None` when
/// the type is mixed or otherwise ambiguous. Handles unions and nullable
/// types by classifying each member.
pub(crate) fn classify_numeric_operand(types: &[ResolvedType]) -> Option<bool> {
    if types.is_empty() {
        return None;
    }
    let mut saw_float = false;
    let mut saw_int = false;
    for rt in types {
        classify_php_type(&rt.type_string, &mut saw_float, &mut saw_int)?;
    }
    if saw_float && saw_int {
        // Both int-like and float-like members present (e.g. int|float
        // union) — the runtime result could be either, so return None to
        // fall back to the conservative int|float.
        None
    } else if saw_float {
        Some(true)
    } else if saw_int {
        Some(false)
    } else if types.iter().all(|rt| rt.type_string.is_null()) {
        // An operand that is only ever `null` is `0` to arithmetic.
        Some(false)
    } else {
        None
    }
}

/// Recursively classify a `PhpType` as int-like or float-like.
///
/// Returns `None` (and short-circuits) if any member is ambiguous (mixed,
/// string, object, etc.). Updates `saw_float` and `saw_int` flags for known
/// numeric members. `null` members are ignored since they coerce to 0 in
/// arithmetic context.
fn classify_php_type(ty: &PhpType, saw_float: &mut bool, saw_int: &mut bool) -> Option<()> {
    // Defer to `is_int_subtype`/`is_float_subtype` so every PHPDoc int
    // refinement (`int<0,max>`, `positive-int`, …) and float spelling is
    // recognised, not just the bare `int`/`float` names.
    if ty.is_float_subtype() {
        *saw_float = true;
        return Some(());
    }
    if ty.is_int_subtype() {
        *saw_int = true;
        return Some(());
    }
    match ty.kind() {
        TypeKind::Named(n) => {
            with_keyword_lowercase(n, |lower| match lower {
                "bool" | "boolean" | "true" | "false" => {
                    *saw_int = true;
                    Some(())
                }
                "numeric" | "number" => {
                    *saw_int = true;
                    *saw_float = true;
                    Some(())
                }
                // null coerces to 0 (int) in arithmetic; ignore it so that
                // `int|null` classifies as int-like.
                "null" => Some(()),
                _ => None, // mixed, string, object, etc.
            })
        }
        TypeKind::Union(members) => {
            for member in members {
                classify_php_type(member, saw_float, saw_int)?;
            }
            Some(())
        }
        TypeKind::Nullable(inner) => {
            // ?T is T|null — classify the inner type, ignore null.
            classify_php_type(inner, saw_float, saw_int)
        }
        _ => None,
    }
}

/// Which arithmetic operator is being inferred. Distinguishes every operator
/// [`infer_arithmetic_result_type`] handles, both for the widening fallback
/// (which two of them can still turn `int op int` into a `float` at runtime)
/// and for folding two literal operands to the exact value PHP would
/// compute.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArithmeticOpKind {
    /// `+` / `+=`, once [`infer_addition_result_type`] has ruled out its
    /// array-union overload.
    Addition,
    /// `-` / `-=`.
    Subtraction,
    /// `*` / `*=`.
    Multiplication,
    /// `/` / `/=`: an uneven division produces a float (e.g. `7 / 2`).
    Division,
    /// `**` / `**=`: overflow or a negative exponent produces a float
    /// (e.g. `2 ** 64`, `2 ** -1`).
    Exponentiation,
}

impl ArithmeticOpKind {
    pub(crate) fn from_binary_operator(operator: &BinaryOperator<'_>) -> Self {
        match operator {
            BinaryOperator::Addition(_) => Self::Addition,
            BinaryOperator::Subtraction(_) => Self::Subtraction,
            BinaryOperator::Multiplication(_) => Self::Multiplication,
            BinaryOperator::Division(_) => Self::Division,
            BinaryOperator::Exponentiation(_) => Self::Exponentiation,
            // Every caller only reaches here for one of the five arithmetic
            // operators above; anything else has no arithmetic meaning to
            // pick between, so `*` is as reasonable a default as any.
            _ => Self::Multiplication,
        }
    }
}

/// Infer the result type of an arithmetic operation based on operand types,
/// following PHP's numeric type promotion rules.
///
/// - `int op int` → `int` (for `+`, `-`, `*`)
/// - `int op float` or `float op int` → `float`
/// - `float op float` → `float`
/// - `int / int` or `int ** int` → benevolent `int|float` (either can
///   produce a float depending on the operand values)
/// - an operand that is a `GMP` or `BcMath\Number` → that class
/// - Anything else → `int|float`
pub(crate) fn infer_arithmetic_result_type(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
    op_kind: ArithmeticOpKind,
) -> PhpType {
    if op_kind == ArithmeticOpKind::Exponentiation
        && let Some(result) = object_power_result(lhs_types, rhs_types)
    {
        return result;
    }
    if let Some(result) = overloaded_number_result(lhs_types, rhs_types, false) {
        return result;
    }
    // `**` throws for an operand it cannot read as a number, so there is no
    // result to type (PHPStan's `*ERROR*`).
    if op_kind == ArithmeticOpKind::Exponentiation
        && (super::exponentiation::is_rejected_operand(lhs_types)
            || super::exponentiation::is_rejected_operand(rhs_types))
    {
        return PhpType::mixed();
    }

    let lhs_numbers = numeric_strings_as_numbers(lhs_types);
    let rhs_numbers = numeric_strings_as_numbers(rhs_types);
    let lhs_types = lhs_numbers.as_deref().unwrap_or(lhs_types);
    let rhs_types = rhs_numbers.as_deref().unwrap_or(rhs_types);

    // Two operands that are each pinned to one literal value fold to the
    // exact value PHP would compute, the same way a mask built from two
    // literal ints already folds through `apply_bitwise` above. Division by
    // zero and the handful of other cases PHP itself has no single value
    // for fall through to the classification below instead.
    if let (Some(lhs_lit), Some(rhs_lit)) = (
        single_arithmetic_number(lhs_types),
        single_arithmetic_number(rhs_types),
    ) && let Some(folded) = fold_literal_arithmetic(op_kind, lhs_lit, rhs_lit)
    {
        return folded;
    }
    if let Some(folded) = fold_literal_number_sets(op_kind, lhs_types, rhs_types) {
        return folded;
    }

    if op_kind == ArithmeticOpKind::Exponentiation
        && let Some(result) = super::exponentiation::exponentiation_result(lhs_types, rhs_types)
    {
        return result;
    }

    let lhs = classify_numeric_operand(lhs_types);
    let rhs = classify_numeric_operand(rhs_types);
    match (lhs, rhs) {
        // Both are known int (not float): int op int.
        (Some(false), Some(false)) => {
            if op_kind == ArithmeticOpKind::Division
                && let Some(result) = int_division_by_literal(lhs_types, rhs_types)
            {
                result
            } else if matches!(
                op_kind,
                ArithmeticOpKind::Division | ArithmeticOpKind::Exponentiation
            ) {
                // int / int can return float (e.g. 7/2 = 3.5), and
                // int ** int can too (overflow, or a negative exponent, e.g.
                // 2 ** 64 or 2 ** -1) — but in both cases the float half only
                // materialises for particular operand *values*, which no
                // annotation on the operands can rule out. Enforcing the
                // whole union would turn every `$total / $count` or
                // `$base ** $exp` handed to an `int` parameter into a
                // mismatch, so the union is tagged benevolent: one branch
                // satisfying a target is enough. PHPStan resolves both
                // operators to `__benevolent<int|float>` for the same
                // reason.
                //
                // Only this branch is tagged. When an operand is already
                // `int|float` the union is the operand's own, not one the
                // operator invented, and it stays strict.
                PhpType::benevolent(PhpType::union(vec![PhpType::int(), PhpType::float()]))
            } else {
                int_arithmetic_result(lhs_types, rhs_types, op_kind).unwrap_or_else(PhpType::int)
            }
        }
        // At least one float, the other is known: result is float.
        (Some(true), Some(_)) | (Some(_), Some(true)) => PhpType::float(),
        // A float against a value PHP coerces to a number (`'1.5'`, `true`,
        // `null`, or `int|float`) is float too: the coerced side can only
        // ever be an int or a float.
        (Some(true), None) if coerces_to_number(rhs_types) => PhpType::float(),
        (None, Some(true)) if coerces_to_number(lhs_types) => PhpType::float(),
        // One or both operands are unknown: fall back to int|float.
        _ => {
            // An operand that is part int, part float (`float|int<min, 6>`)
            // works out its int half against the other operand as an int
            // would; any pairing with a float is a float.
            if let Some(result) = split_int_float_result(lhs_types, rhs_types, op_kind) {
                return result;
            }
            let union = PhpType::union(vec![PhpType::int(), PhpType::float()]);
            // An operand nobody typed decides neither half. The union is
            // the operator's own invention over a gap in what the code
            // said, not a value measured to be two things, so enforcing
            // both halves would turn every `$row['count'] - 1` handed to
            // an `int` parameter into a mismatch. Tag it benevolent —
            // one branch satisfying the target is enough. PHPStan
            // resolves the same operands to `__benevolent<int|float>`.
            //
            // An operand that resolved to a real but non-numeric type
            // (`string`, an object) keeps the strict union: there the
            // code did say something, and PHP's own answer for it is not
            // a number this can vouch for.
            if operand_is_unenforceable(lhs_types) || operand_is_unenforceable(rhs_types) {
                PhpType::benevolent(union)
            } else {
                union
            }
        }
    }
}

/// The operand with each numeric-string literal alternative replaced by the
/// int or float literal arithmetic converts it to (`'3'` is `3`, `'1e3'` is
/// `1000.0`), so `'1'|'2'` adds like `1|2` rather than as a `numeric-string`
/// that may hold a float. `None` when the operand holds no such literal.
fn numeric_strings_as_numbers(types: &[ResolvedType]) -> Option<Vec<ResolvedType>> {
    let as_number = |member: &PhpType| {
        member
            .as_literal()
            .and_then(|literal| literal.numeric_string_value())
            .map(PhpType::literal)
    };
    let has_numeric_string = |rt: &ResolvedType| {
        rt.type_string
            .union_members()
            .into_iter()
            .any(|member| as_number(member).is_some())
    };
    if !types.iter().any(has_numeric_string) {
        return None;
    }
    Some(
        types
            .iter()
            .map(|rt| {
                if !has_numeric_string(rt) {
                    return rt.clone();
                }
                let members = rt
                    .type_string
                    .union_members()
                    .into_iter()
                    .map(|member| as_number(member).unwrap_or_else(|| member.clone()))
                    .collect();
                ResolvedType::from_type_string(PhpType::union(members))
            })
            .collect(),
    )
}

/// Whether every alternative of an operand is a scalar arithmetic turns into
/// an int or a float, rather than an object that may overload the operator
/// or a value it rejects.
fn coerces_to_number(types: &[ResolvedType]) -> bool {
    !types.is_empty()
        && types.iter().all(|rt| {
            rt.type_string.union_members().into_iter().all(|member| {
                member.is_int_subtype()
                    || member.is_float_subtype()
                    || member.is_string_subtype()
                    || member.is_bool()
                    || member.is_null()
            })
        })
}

/// How many pairs of alternatives two integer operands may make before
/// `+`, `-` and `*` answer with the range covering every operand value
/// instead of working each pair out. PHPStan's `CALCULATE_SCALARS_LIMIT`.
const INT_COMBINATION_LIMIT: usize = 128;

/// The result of `+`, `-` or `*` on two integer operands, worked out for
/// each pair of their alternatives the way PHPStan's `integerRangeMath()`
/// does: `(1|2) + 1` is `2|3` and `int<0, max> + 1` is `int<1, max>`.
/// `None` for any other operator, or an operand that is not made of
/// integers.
fn int_arithmetic_result(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
    op_kind: ArithmeticOpKind,
) -> Option<PhpType> {
    let apply = match op_kind {
        ArithmeticOpKind::Addition => IntInterval::add,
        ArithmeticOpKind::Subtraction => IntInterval::sub,
        ArithmeticOpKind::Multiplication => IntInterval::mul,
        ArithmeticOpKind::Division | ArithmeticOpKind::Exponentiation => return None,
    };
    let mut lhs = operand_intervals(lhs_types)?;
    let mut rhs = operand_intervals(rhs_types)?;
    if lhs.len() * rhs.len() > INT_COMBINATION_LIMIT {
        lhs = vec![IntInterval::hull_of(&lhs)];
        rhs = vec![IntInterval::hull_of(&rhs)];
    }

    let mut results: Vec<IntInterval> = lhs
        .iter()
        .flat_map(|&a| rhs.iter().map(move |&b| apply(a, b)))
        .collect();
    if results.contains(&IntInterval::UNBOUNDED) {
        return Some(PhpType::int());
    }
    results.sort_by_key(|interval| (interval.min.is_some(), interval.min, interval.max));
    results.dedup();
    Some(PhpType::union(
        results.into_iter().map(IntInterval::into_type).collect(),
    ))
}

/// The result of dividing an integer operand by a nonzero int literal: the
/// integer quotients of the values that divide evenly, beside the `float`
/// the rest produce (`int<min, 30> / 5` is `float|int<min, 6>`). Dividing
/// by `1`, or by `-1` when `PHP_INT_MIN` is out of reach, is always exact
/// and leaves no `float`. `None` when the divisor is not such a literal,
/// or the quotients are as unbounded as a bare `int`, which keeps the
/// benevolent `int|float` an unconstrained division gets.
fn int_division_by_literal(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> Option<PhpType> {
    let Some(LiteralNumber::Int(divisor)) = single_arithmetic_number(rhs_types) else {
        return None;
    };
    if divisor == 0 {
        return None;
    }
    let lhs = operand_intervals(lhs_types)?;
    let quotients: Vec<IntInterval> = lhs
        .iter()
        .filter_map(|interval| interval.div_exact(divisor))
        .collect();
    if quotients.contains(&IntInterval::UNBOUNDED) {
        return None;
    }
    let always_exact = divisor == 1
        || (divisor == -1
            && lhs
                .iter()
                .all(|interval| interval.min.is_some_and(|min| min != i64::MIN)));
    let mut members: Vec<PhpType> = IntInterval::merged(quotients)
        .into_iter()
        .map(IntInterval::into_type)
        .collect();
    if !always_exact {
        members.push(PhpType::float());
    }
    Some(PhpType::union(members))
}

/// The result of an operator over operands made of ints and floats, where
/// at least one mixes the two: the int halves combine as two ints would,
/// beside the `float` every pairing involving a float produces. `None` when
/// an operand holds anything else, is a benevolent union (whose two halves
/// are a gap in what the code said, not values to work out separately), or
/// the int halves only come to the same `int|float` the fallback gives.
fn split_int_float_result(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
    op_kind: ArithmeticOpKind,
) -> Option<PhpType> {
    if operand_is_unenforceable(lhs_types) || operand_is_unenforceable(rhs_types) {
        return None;
    }
    let int_half = |types: &[ResolvedType]| -> Option<Vec<ResolvedType>> {
        let mut ints = Vec::new();
        for rt in types {
            for member in rt.type_string.union_members() {
                if member.is_int_subtype() {
                    ints.push(member.clone());
                } else if !member.is_float_subtype() {
                    return None;
                }
            }
        }
        (!ints.is_empty()).then(|| vec![ResolvedType::from_type_string(PhpType::union(ints))])
    };
    let lhs_ints = int_half(lhs_types)?;
    let rhs_ints = int_half(rhs_types)?;
    let ints = infer_arithmetic_result_type(&lhs_ints, &rhs_ints, op_kind);
    if ints.is_benevolent() {
        return None;
    }
    let mut members: Vec<PhpType> = ints.union_members().into_iter().cloned().collect();
    if !members.iter().any(PhpType::is_float_subtype) {
        members.push(PhpType::float());
    }
    Some(PhpType::union(members))
}

/// The interval of each alternative of an arithmetic operand, or `None`
/// when one of them is not an integer (nor a `null` or `bool`, which
/// arithmetic reads as one).
fn operand_intervals(types: &[ResolvedType]) -> Option<Vec<IntInterval>> {
    let mut intervals = Vec::new();
    for rt in types {
        for member in rt.type_string.union_members() {
            let interval = IntInterval::of_operand(member)?;
            if !intervals.contains(&interval) {
                intervals.push(interval);
            }
        }
    }
    (!intervals.is_empty()).then_some(intervals)
}

/// Infer the result type of `+` / `+=`, which PHP overloads for the array
/// union as well as numeric addition.
///
/// Two arrays union their keys, which
/// [`merge_array_plus`](super::super::array_shape_writes::merge_array_plus) works
/// out from whatever both sides know. Only a mix of an array and a number
/// has no meaningful result type: PHP raises a `TypeError` for it, so a bare
/// `array` stands in rather than a number the operation cannot produce.
pub(crate) fn infer_addition_result_type(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> PhpType {
    // A union of shapes is as much an array as each of its members.
    let holds_array = |rt: &ResolvedType| {
        rt.type_string
            .union_members()
            .iter()
            .all(|member| member.is_array_like())
    };
    let lhs_is_array = lhs_types.iter().any(holds_array);
    let rhs_is_array = rhs_types.iter().any(holds_array);
    if rhs_is_array && (lhs_is_array || lhs_types.is_empty()) {
        // An operand with no tracked type still gets everything the array
        // beside it contributes: `+` only accepts arrays, so whatever it
        // held was one too. A declared bare `array` would instead keep the
        // result as unknown as itself.
        let rhs_type = ResolvedType::types_joined(rhs_types);
        let lhs_type = if lhs_types.is_empty() {
            PhpType::mixed()
        } else {
            let lhs_type = ResolvedType::types_joined(lhs_types);
            // What an operand known to hold anything (a `mixed` value, a
            // bare `array`) holds may win over the other's entries, so the
            // result says no more than that, beyond having an entry when
            // either operand has one.
            if [&lhs_type, &rhs_type]
                .iter()
                .flat_map(|operand| operand.union_members())
                .any(|member| {
                    !member.is_empty_array_shape()
                        && member
                            .iterable_element_type()
                            .is_none_or(|value| value.is_empty())
                })
            {
                return if lhs_type.is_provably_non_empty() || rhs_type.is_provably_non_empty() {
                    PhpType::named(crate::atom::atom("non-empty-array"))
                } else {
                    PhpType::array()
                };
            }
            lhs_type
        };
        return super::super::array_shape_writes::merge_array_plus(&lhs_type, &rhs_type);
    }
    if lhs_is_array || rhs_is_array {
        return PhpType::array();
    }
    // Two operands nobody typed may both be arrays, and `+` then unions
    // them; any other operator (or an operand known to be a number) can
    // only produce a number.
    if operand_is_undecided(lhs_types) && operand_is_undecided(rhs_types) {
        return PhpType::benevolent(PhpType::union(vec![
            PhpType::array(),
            PhpType::int(),
            PhpType::float(),
        ]));
    }
    infer_arithmetic_result_type(lhs_types, rhs_types, ArithmeticOpKind::Addition)
}

/// Infer the result type of `%` / `%=`: an `int`, and the exact one when
/// both operands are known integers, unless an operand overloads it.
pub(crate) fn infer_modulo_result_type(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> PhpType {
    if let Some(result) = overloaded_number_result(lhs_types, rhs_types, false) {
        return result;
    }
    match (
        single_arithmetic_number(lhs_types),
        single_arithmetic_number(rhs_types),
    ) {
        // `checked_rem` gives up on a zero divisor (PHP throws) and on
        // `PHP_INT_MIN % -1`.
        (Some(LiteralNumber::Int(lhs)), Some(LiteralNumber::Int(rhs))) => lhs
            .checked_rem(rhs)
            .map(literal_int)
            .unwrap_or_else(PhpType::int),
        _ => PhpType::int(),
    }
}

/// The result of `&`, `|` or `^` when the operands do not settle it as an
/// int, or `None` when they do.
///
/// PHP works byte by byte, producing a string, only when both operands are
/// strings. Two operands nobody typed decide nothing: the same operator
/// produces a string from two strings and an int from two numbers, and a
/// `mixed` could be either. The honest answer is the pair, benevolent
/// because it is a gap in what the code said rather than a value measured
/// to be two things. An operand that is already that benevolent pair (an
/// earlier `$a | $b`, or `$a |= $b` on untyped operands) is just as
/// undecided, so a chain keeps the answer.
///
/// An untyped operand beside a string is just as undecided: `'1' & 1` is
/// the int `1`, so `$string & $mixed` is the benevolent pair too. (Beside
/// an int it settles nothing, since an int on either side gives an int.)
/// Two typed operands that may each be a string (`int|string & string`)
/// can produce either, so the result is the plain pair.
fn string_overload_result(
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> Option<PhpType> {
    let undecided = PhpType::benevolent(PhpType::union(vec![PhpType::int(), PhpType::string()]));
    let is_undecided = |types: &[ResolvedType]| {
        operand_is_undecided(types) || types.iter().any(|rt| rt.type_string == undecided)
    };
    let all_strings = |types: &[ResolvedType]| {
        !types.is_empty()
            && types
                .iter()
                .all(|rt| rt.type_string.is_subtype_of(&PhpType::string()))
    };
    let may_be_string = |types: &[ResolvedType]| {
        types.iter().any(|rt| {
            rt.type_string
                .union_members()
                .iter()
                .any(|m| m.is_string_subtype())
        })
    };

    let (lhs_undecided, rhs_undecided) = (is_undecided(lhs_types), is_undecided(rhs_types));
    let (lhs_string, rhs_string) = (all_strings(lhs_types), all_strings(rhs_types));
    if lhs_string && rhs_string {
        return Some(PhpType::string());
    }
    if (lhs_string || lhs_undecided) && (rhs_string || rhs_undecided) {
        return Some(undecided);
    }
    let lhs_may = lhs_undecided || may_be_string(lhs_types);
    let rhs_may = rhs_undecided || may_be_string(rhs_types);
    (lhs_may && rhs_may).then(|| PhpType::union(vec![PhpType::int(), PhpType::string()]))
}

/// The bitwise operator `operator` is, or `None` for every other binary
/// operator.
fn bitwise_op(operator: &BinaryOperator<'_>) -> Option<BitwiseOp> {
    Some(match operator {
        BinaryOperator::BitwiseAnd(_) => BitwiseOp::And,
        BinaryOperator::BitwiseOr(_) => BitwiseOp::Or,
        BinaryOperator::BitwiseXor(_) => BitwiseOp::Xor,
        BinaryOperator::LeftShift(_) => BitwiseOp::LeftShift,
        BinaryOperator::RightShift(_) => BitwiseOp::RightShift,
        _ => return None,
    })
}

/// Whether an operand says nothing about which of PHP's overloads applies
/// (a bitwise operator on strings or numbers, `+` on arrays or numbers):
/// either it resolved to nothing at all, or one of its branches is `mixed`,
/// which absorbs the rest (`mixed|null` is still `mixed`).
fn operand_is_undecided(types: &[ResolvedType]) -> bool {
    types.is_empty() || types.iter().any(|rt| rt.type_string.is_mixed())
}

/// Whether an operand leaves the arithmetic result unenforceable — either
/// nothing typed it at all ([`operand_is_undecided`]), or it is already a
/// benevolent union that an earlier operator produced for the same reason.
///
/// The second case is what keeps a chain honest: in `strlen($s) + $line - 1`
/// the addition already answered benevolent `int|float`, and re-reading that
/// as a plain two-valued union would make the subtraction strict again and
/// reject the `int` the whole expression is declared to return.
fn operand_is_unenforceable(types: &[ResolvedType]) -> bool {
    operand_is_undecided(types) || types.iter().any(|rt| rt.type_string.is_benevolent())
}

/// A single literal numeric operand, keeping whether it was spelled as an
/// int or a float so folding can tell whether an all-int operation stays an
/// int or must produce a float, the same way PHP itself decides.
#[derive(Clone, Copy)]
enum LiteralNumber {
    Int(i64),
    Float(f64),
}

impl LiteralNumber {
    fn as_f64(self) -> f64 {
        match self {
            Self::Int(value) => value as f64,
            Self::Float(value) => value,
        }
    }
}

/// The literal number an operand holds, when it resolved to exactly one
/// literal int or float. An operand that could be several types, or a
/// non-literal `int`/`float`, is not a known value.
fn single_literal_number(types: &[ResolvedType]) -> Option<LiteralNumber> {
    let [only] = types else {
        return None;
    };
    let literal = only.type_string.as_literal()?;
    if let Some(value) = literal.parse_i64() {
        return Some(LiteralNumber::Int(value));
    }
    literal.parse_f64().map(LiteralNumber::Float)
}

/// The literal PHP value `lhs op rhs` folds to, or `None` when there is no
/// single value to fold to (division by zero), which leaves the operation
/// to the classification [`infer_arithmetic_result_type`] falls back to.
/// An integer result that overflows is the float PHP computes instead
/// (`PHP_INT_MAX + 1`).
fn fold_literal_arithmetic(
    op_kind: ArithmeticOpKind,
    lhs: LiteralNumber,
    rhs: LiteralNumber,
) -> Option<PhpType> {
    use LiteralNumber::Int;
    // An infinite result is still a float (`0 ** -1` is `INF`).
    let float = |value: f64| Some(literal_float(value).unwrap_or_else(PhpType::float));
    match (op_kind, lhs, rhs) {
        (ArithmeticOpKind::Addition, Int(a), Int(b)) => a
            .checked_add(b)
            .map(literal_int)
            .or_else(|| float(a as f64 + b as f64)),
        (ArithmeticOpKind::Addition, _, _) => float(lhs.as_f64() + rhs.as_f64()),
        (ArithmeticOpKind::Subtraction, Int(a), Int(b)) => a
            .checked_sub(b)
            .map(literal_int)
            .or_else(|| float(a as f64 - b as f64)),
        (ArithmeticOpKind::Subtraction, _, _) => float(lhs.as_f64() - rhs.as_f64()),
        (ArithmeticOpKind::Multiplication, Int(a), Int(b)) => a
            .checked_mul(b)
            .map(literal_int)
            .or_else(|| float(a as f64 * b as f64)),
        (ArithmeticOpKind::Multiplication, _, _) => float(lhs.as_f64() * rhs.as_f64()),
        (ArithmeticOpKind::Division, Int(a), Int(b)) => {
            if b == 0 {
                return None;
            }
            match (a.checked_div(b), a.checked_rem(b)) {
                (Some(quotient), Some(0)) => Some(literal_int(quotient)),
                _ => float(a as f64 / b as f64),
            }
        }
        (ArithmeticOpKind::Division, _, _) => {
            let divisor = rhs.as_f64();
            if divisor == 0.0 {
                return None;
            }
            float(lhs.as_f64() / divisor)
        }
        (ArithmeticOpKind::Exponentiation, Int(a), Int(b))
            if let Ok(exponent) = u32::try_from(b)
                && let Some(result) = (a as i128).checked_pow(exponent)
                && let Ok(result) = i64::try_from(result) =>
        {
            Some(literal_int(result))
        }
        (ArithmeticOpKind::Exponentiation, _, _) => float(lhs.as_f64().powf(rhs.as_f64())),
    }
}

/// The result of an operator over two operands made only of number
/// literals, worked out for each pair of them (`(20|40) / (2|4)` is
/// `5|10|20`). `None` when an operand holds anything else, there are more
/// than [`INT_COMBINATION_LIMIT`] pairs, or one pair has no single value to
/// fold to (a division by zero).
fn fold_literal_number_sets(
    op_kind: ArithmeticOpKind,
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> Option<PhpType> {
    let lhs = literal_numbers(lhs_types)?;
    let rhs = literal_numbers(rhs_types)?;
    if lhs.len() * rhs.len() > INT_COMBINATION_LIMIT {
        return None;
    }
    let mut results: Vec<(f64, PhpType)> = Vec::with_capacity(lhs.len() * rhs.len());
    for &a in &lhs {
        for &b in &rhs {
            let folded = fold_literal_arithmetic(op_kind, a, b)?;
            if !results.iter().any(|(_, seen)| *seen == folded) {
                let value = folded
                    .as_literal()
                    .and_then(|l| l.parse_i64().map(|v| v as f64).or_else(|| l.parse_f64()))
                    .unwrap_or(f64::NAN);
                results.push((value, folded));
            }
        }
    }
    results.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    Some(PhpType::union(
        results.into_iter().map(|(_, ty)| ty).collect(),
    ))
}

/// Every alternative of an operand, when each is an int or float literal.
fn literal_numbers(types: &[ResolvedType]) -> Option<Vec<LiteralNumber>> {
    let mut numbers = Vec::new();
    for rt in types {
        for member in rt.type_string.union_members() {
            let literal = member.as_literal()?;
            numbers.push(match literal.parse_i64() {
                Some(value) => LiteralNumber::Int(value),
                None => LiteralNumber::Float(literal.parse_f64()?),
            });
        }
    }
    (!numbers.is_empty()).then_some(numbers)
}

/// [`single_literal_number`], also reading a numeric-string literal as the
/// number it spells, the way PHP's arithmetic operators do (`'1' + 1` is
/// `2`). Comparisons keep to [`single_literal_number`]: `'1' === 1` is
/// false, so a numeric string is not interchangeable with its number there.
fn single_arithmetic_number(types: &[ResolvedType]) -> Option<LiteralNumber> {
    if let Some(number) = single_literal_number(types) {
        return Some(number);
    }
    let [only] = types else {
        return None;
    };
    let number = only.type_string.as_literal()?.numeric_string_value()?;
    match number.parse_i64() {
        Some(value) => Some(LiteralNumber::Int(value)),
        None => number.parse_f64().map(LiteralNumber::Float),
    }
}

/// Whether an operand is a number literal or a variable, the operands a
/// comparison can be folded over without resolving anything costly.
fn may_be_literal_number(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Parenthesized(inner) => may_be_literal_number(inner.expression),
        Expression::Literal(Literal::Integer(_) | Literal::Float(_)) => true,
        Expression::Variable(Variable::Direct(_)) => true,
        Expression::UnaryPrefix(unary) => {
            matches!(
                unary.operator,
                UnaryPrefixOperator::Negation(_) | UnaryPrefixOperator::Plus(_)
            ) && may_be_literal_number(unary.operand)
        }
        _ => false,
    }
}

/// The result of comparing two operands that each resolved to one literal
/// number, or `None` when either is not a known number (or the operator is
/// `<=>`, whose result is an int).
fn fold_literal_comparison(
    operator: &BinaryOperator<'_>,
    lhs_types: &[ResolvedType],
    rhs_types: &[ResolvedType],
) -> Option<bool> {
    use std::cmp::Ordering;
    let lhs = single_literal_number(lhs_types)?;
    let rhs = single_literal_number(rhs_types)?;
    let ordering = match (lhs, rhs) {
        (LiteralNumber::Int(a), LiteralNumber::Int(b)) => a.cmp(&b),
        _ => lhs.as_f64().partial_cmp(&rhs.as_f64())?,
    };
    // `===` also compares the type: `1 === 1.0` is false.
    let same_kind = matches!(
        (lhs, rhs),
        (LiteralNumber::Int(_), LiteralNumber::Int(_))
            | (LiteralNumber::Float(_), LiteralNumber::Float(_))
    );
    Some(match operator {
        BinaryOperator::LessThan(_) => ordering == Ordering::Less,
        BinaryOperator::LessThanOrEqual(_) => ordering != Ordering::Greater,
        BinaryOperator::GreaterThan(_) => ordering == Ordering::Greater,
        BinaryOperator::GreaterThanOrEqual(_) => ordering != Ordering::Less,
        BinaryOperator::Equal(_) => ordering == Ordering::Equal,
        BinaryOperator::NotEqual(_) | BinaryOperator::AngledNotEqual(_) => {
            ordering != Ordering::Equal
        }
        BinaryOperator::Identical(_) => same_kind && ordering == Ordering::Equal,
        BinaryOperator::NotIdentical(_) => !same_kind || ordering != Ordering::Equal,
        _ => return None,
    })
}

/// `===` or `!==` between two operands that each hold only known scalars,
/// or `None` when the answer depends on the value. Two such operands with
/// no value in common are never identical, which is how
/// `$protocol === 'HTTP/1'` is seen to be `false` when `$protocol` is one
/// of `'HTTP/1.0'|'HTTP/1.1'`. One side must be cheap to resolve, and is
/// resolved first, so a comparison of two calls, or of a call with a value
/// that is not a known scalar, resolves at most one call.
fn fold_identity_comparison<'b>(
    binary: &'b Binary<'b>,
    ctx: &VarResolutionCtx<'_>,
) -> Option<bool> {
    let identical = match binary.operator {
        BinaryOperator::Identical(_) => true,
        BinaryOperator::NotIdentical(_) => false,
        _ => return None,
    };
    let (cheap, other) = if scalar_fold::is_cheap_scalar_operand(binary.rhs) {
        (binary.rhs, binary.lhs)
    } else if scalar_fold::is_cheap_scalar_operand(binary.lhs) {
        (binary.lhs, binary.rhs)
    } else {
        return None;
    };
    let cheap_values = known_scalars(&resolve_rhs_expression(cheap, ctx))?;
    let other_values = known_scalars(&resolve_rhs_expression(other, ctx))?;
    let equal = if cheap_values
        .iter()
        .all(|value| !other_values.contains(value))
    {
        false
    } else if let ([a], [b]) = (cheap_values.as_slice(), other_values.as_slice())
        && a == b
    {
        true
    } else {
        return None;
    };
    Some(equal == identical)
}

/// Every value a resolved operand can hold, when each is one known scalar.
/// `None` for an operand that admits any other value, or is unresolved.
fn known_scalars(types: &[ResolvedType]) -> Option<Vec<scalar_fold::Scalar>> {
    fn collect(ty: &PhpType, out: &mut Vec<scalar_fold::Scalar>) -> Option<()> {
        match ty.kind() {
            TypeKind::Union(members) => members.iter().try_for_each(|member| collect(member, out)),
            TypeKind::Nullable(inner) => {
                out.push(scalar_fold::Scalar::Null);
                collect(inner, out)
            }
            _ => {
                out.push(scalar_fold::Scalar::from_type(ty)?);
                Some(())
            }
        }
    }
    if types.is_empty() {
        return None;
    }
    let mut values = Vec::new();
    for resolved in types {
        collect(&resolved.type_string, &mut values)?;
    }
    Some(values)
}

fn literal_int(value: i64) -> PhpType {
    PhpType::literal_int(value.to_string())
}

/// An `f64` result as a literal float type: `NAN` for a result that is not a
/// number, or `None` for an infinite one.
pub(super) fn literal_float(value: f64) -> Option<PhpType> {
    if value.is_nan() {
        return Some(PhpType::literal_float("NAN"));
    }
    value
        .is_finite()
        .then(|| PhpType::literal_float(format!("{value:?}")))
}
