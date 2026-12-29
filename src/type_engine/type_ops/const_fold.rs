//! Folding a constant expression to the value PHP would compute for it.
//!
//! A flags argument, a `match` subject, and a comparison against a constant
//! all need the constant's *value*, not just its type. PHP lets a constant be
//! defined in terms of other constants, so the value is often one level of
//! indirection away from the initialiser text:
//!
//! ```php
//! const FLAGS = JSON_THROW_ON_ERROR;
//! const COMBO = JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR;
//! ```
//!
//! Reading the initialiser as text stops at the first name. This module folds
//! the rest: names are resolved through the shared resolver the caller hands
//! in, the bitwise and integer arithmetic operators PHP allows in a constant
//! expression are applied to the integers they come back as, and a
//! concatenation joins the scalars its operands hold. A term that cannot be
//! pinned down leaves an integer expression unfolded, so a mask nobody can
//! read stays unread rather than becoming a wrong number. A concatenation or
//! a `~` whose operands hold no one value still has the type PHP's operator
//! gives them, as the expression resolver reads it.
//!
//! Names are resolved in the scope of the *reading* file, not the file the
//! constant was declared in, because that is all the shared text resolver has
//! to go on. An unqualified `Flags::BITS` written behind a `use` in another
//! file therefore folds only when the same name resolves the same way here;
//! otherwise it stays unfolded.

use std::cell::{Cell, RefCell};

use crate::php_type::{LiteralValue, PhpType, parse_php_int_literal};
use crate::text_scan::{ScanStep, find_matching_forward, scan_top_level};
use crate::types::ResolvedType;

/// Resolver from an expression's source text to its type, as
/// [`crate::type_engine::type_ops::conditional::ArgTypeResolver`] provides.
type TextResolver<'a> = &'a dyn Fn(&str) -> Option<PhpType>;

/// A PHP bitwise operator, as far as folding two integers with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BitwiseOp {
    And,
    Or,
    Xor,
    LeftShift,
    RightShift,
}

/// The integer `lhs op rhs` produces, or `None` when PHP would not produce one
/// (a negative shift count raises an `ArithmeticError`).
///
/// A shift count of 64 or more is not undefined in PHP the way it is in Rust:
/// the bits are all shifted out, leaving `0`, or `-1` for a negative value
/// shifted right (the sign bit is what is left).
pub(crate) fn apply_bitwise(op: BitwiseOp, lhs: i64, rhs: i64) -> Option<i64> {
    Some(match op {
        BitwiseOp::And => lhs & rhs,
        BitwiseOp::Or => lhs | rhs,
        BitwiseOp::Xor => lhs ^ rhs,
        BitwiseOp::LeftShift if rhs < 0 => return None,
        BitwiseOp::LeftShift if rhs >= 64 => 0,
        BitwiseOp::LeftShift => lhs.wrapping_shl(rhs as u32),
        BitwiseOp::RightShift if rhs < 0 => return None,
        BitwiseOp::RightShift if rhs >= 64 => {
            if lhs < 0 {
                -1
            } else {
                0
            }
        }
        BitwiseOp::RightShift => lhs >> rhs,
    })
}

/// The value of a literal-integer type, or `None` for anything else.
pub(crate) fn literal_int_value(ty: &PhpType) -> Option<i64> {
    ty.as_literal().and_then(LiteralValue::parse_i64)
}

/// An operator [`fold_int_expression`] splits an expression at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum IntOp {
    Bitwise(BitwiseOp),
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

impl IntOp {
    /// How tightly the operator binds; the lower, the earlier the split.
    fn precedence(self) -> u8 {
        match self {
            IntOp::Bitwise(BitwiseOp::Or) => 0,
            IntOp::Bitwise(BitwiseOp::Xor) => 1,
            IntOp::Bitwise(BitwiseOp::And) => 2,
            IntOp::Bitwise(BitwiseOp::LeftShift | BitwiseOp::RightShift) => 3,
            IntOp::Add | IntOp::Sub => 4,
            IntOp::Mul | IntOp::Div | IntOp::Mod => 5,
        }
    }

    /// The integer `lhs op rhs` produces, or `None` when PHP would produce a
    /// float instead (an overflow, a division that does not come out even) or
    /// no value at all (a division by zero).
    fn apply(self, lhs: i64, rhs: i64) -> Option<i64> {
        match self {
            IntOp::Bitwise(op) => apply_bitwise(op, lhs, rhs),
            IntOp::Add => lhs.checked_add(rhs),
            IntOp::Sub => lhs.checked_sub(rhs),
            IntOp::Mul => lhs.checked_mul(rhs),
            IntOp::Div if lhs.checked_rem(rhs)? == 0 => lhs.checked_div(rhs),
            IntOp::Div => None,
            IntOp::Mod => lhs.checked_rem(rhs),
        }
    }
}

/// The integer the constant expression `text` folds to.
///
/// Handles the operators PHP allows in a constant expression that produce an
/// integer from integers: `|`, `^`, `&`, `<<`, `>>`, `+`, `-`, `*`, `/`, `%`,
/// unary `~`/`-`/`+`, and parentheses. An arithmetic result that is a float
/// (an overflow, or a division that does not come out even) leaves the
/// expression unfolded. Every other term is handed to `resolve` and folds
/// only when it comes back a literal integer, which covers a global constant,
/// a class constant, and a variable holding one.
pub(crate) fn fold_int_expression(text: &str, resolve: TextResolver<'_>) -> Option<i64> {
    let text = strip_wrapping_parens(text.trim());
    match split_point(text) {
        Some((index, op_len, op)) => {
            // `%` and the bitwise operators convert a float operand to an
            // integer first, so `5.9 % 2.0` is `1`.
            let operand = |text: &str| {
                fold_int_expression(text, resolve).or_else(|| {
                    matches!(op, IntOp::Mod | IntOp::Bitwise(_))
                        .then(|| truncated_float_literal(text))
                        .flatten()
                })
            };
            let lhs = operand(&text[..index])?;
            let rhs = operand(&text[index + op_len..])?;
            op.apply(lhs, rhs)
        }
        None => fold_term(text, resolve),
    }
}

/// The integer PHP converts the float literal `text` to, or `None` when
/// `text` is not one or its value has no integer.
fn truncated_float_literal(text: &str) -> Option<i64> {
    let text = strip_wrapping_parens(text.trim());
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, text),
    };
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || !digits.contains(['.', 'e', 'E'])
    {
        return None;
    }
    let value: f64 = digits.replace('_', "").parse().ok()?;
    let value = if negative { -value } else { value };
    // An integer this conversion can hold: below 2^63 in magnitude.
    (value.is_finite() && value.abs() < 9_223_372_036_854_775_808.0).then(|| value.trunc() as i64)
}

/// The type of the arithmetic or bitwise expression `text`, when no single
/// value is known for it: `$n - 1` is an `int`, `count($items) + 1` an
/// `int<1, max>`, and `$n * 1.5` a `float`.
///
/// The operands are combined by the same rules the AST resolver applies to
/// the expression, so the type an argument carries does not depend on which
/// of the two read it. `None` when `text` has no such operator or lacks an
/// operand.
pub(crate) fn arithmetic_expression_type(text: &str, resolve: TextResolver<'_>) -> Option<PhpType> {
    use crate::type_engine::variable::rhs_resolution::{
        ArithmeticOpKind, bitwise_not_result_type, bitwise_result_type, infer_addition_result_type,
        infer_arithmetic_result_type, infer_modulo_result_type, signed_numeric_type,
    };

    let text = strip_wrapping_parens(text.trim());
    let operand = |text: &str| arithmetic_operand_types(text, resolve);
    let Some((index, op_len, op)) = split_point(text) else {
        let (sign, rest) = (text.get(..1)?, text.get(1..)?);
        return match sign {
            "~" => Some(bitwise_not_result_type(&operand(rest)?)),
            "-" | "+" => Some(signed_numeric_type(&operand(rest)?, sign == "-")),
            // `**` binds tighter than a sign in front of it, and to the
            // right: `2 ** 3 ** 2` is `2 ** (3 ** 2)`.
            _ => {
                let at = scan_top_level(text.as_bytes(), |bytes, i| {
                    if bytes[i..].starts_with(b"**") {
                        ScanStep::Stop
                    } else {
                        ScanStep::Skip(1)
                    }
                })?;
                let base = operand(&text[..at])?;
                let exponent = operand(&text[at + 2..])?;
                Some(infer_arithmetic_result_type(
                    &base,
                    &exponent,
                    ArithmeticOpKind::Exponentiation,
                ))
            }
        };
    };
    let lhs = operand(&text[..index])?;
    let rhs = operand(&text[index + op_len..])?;
    Some(match op {
        IntOp::Bitwise(op) => bitwise_result_type(op, &lhs, &rhs),
        IntOp::Add => infer_addition_result_type(&lhs, &rhs),
        IntOp::Sub => infer_arithmetic_result_type(&lhs, &rhs, ArithmeticOpKind::Subtraction),
        IntOp::Mul => infer_arithmetic_result_type(&lhs, &rhs, ArithmeticOpKind::Multiplication),
        IntOp::Div => infer_arithmetic_result_type(&lhs, &rhs, ArithmeticOpKind::Division),
        IntOp::Mod => infer_modulo_result_type(&lhs, &rhs),
    })
}

/// The type of one operand of an arithmetic operator, empty when nothing
/// types it, and `None` when there is no operand.
fn arithmetic_operand_types(text: &str, resolve: TextResolver<'_>) -> Option<Vec<ResolvedType>> {
    let text = strip_wrapping_parens(text.trim());
    // The second `+` of `$n++` reads as a sign with no operand.
    if text.trim_start_matches(['+', '-']).is_empty() {
        return None;
    }
    let ty = parse_php_int_literal(text)
        .map(|value| PhpType::literal_int(value.to_string()))
        .or_else(|| arithmetic_expression_type(text, resolve))
        .or_else(|| resolve(text));
    Some(ty.map(ResolvedType::from_type_string).into_iter().collect())
}

/// Whether `text` has a bitwise or integer arithmetic operator outside any
/// nested expression, i.e. whether [`fold_int_expression`] would read it as
/// an operator expression rather than as a single term.
///
/// Callers that resolve arbitrary expression text consult this first: folding
/// a single term asks `resolve` about that same text, which for a caller
/// reached *from* `resolve` would not terminate.
pub(crate) fn has_top_level_int_operator(text: &str) -> bool {
    split_point(strip_wrapping_parens(text.trim())).is_some()
}

/// Where [`fold_int_expression`] splits `text`, as the byte index of the
/// operator, its length, and which operator it is.
///
/// The split goes at the loosest-binding operator the expression has, and at
/// its last occurrence within that tier, so the recursion reproduces PHP's
/// precedence and left associativity. Quoted text and anything inside a
/// bracket pair is not top level, the doubled forms `||` and `&&` are the
/// boolean operators rather than the bitwise ones, and a `+`/`-` that does
/// not follow an operand is a sign rather than a binary operator. Returns
/// `None` for an expression with no operator of its own.
fn split_point(text: &str) -> Option<(usize, usize, IntOp)> {
    let best: Cell<Option<(usize, usize, IntOp)>> = Cell::new(None);
    scan_top_level(text.as_bytes(), |bytes, i| {
        let byte = bytes[i];
        // `||`, `&&` and `**` are not operators this folds, so they are
        // never a split point either, and `->` is a member access.
        if (matches!(byte, b'|' | b'&' | b'*') && bytes.get(i + 1) == Some(&byte))
            || bytes[i..].starts_with(b"->")
        {
            return ScanStep::Skip(2);
        }
        let matched = match byte {
            b'|' => Some((1, IntOp::Bitwise(BitwiseOp::Or))),
            b'^' => Some((1, IntOp::Bitwise(BitwiseOp::Xor))),
            b'&' => Some((1, IntOp::Bitwise(BitwiseOp::And))),
            b'<' if bytes.get(i + 1) == Some(&b'<') => {
                Some((2, IntOp::Bitwise(BitwiseOp::LeftShift)))
            }
            b'>' if bytes.get(i + 1) == Some(&b'>') => {
                Some((2, IntOp::Bitwise(BitwiseOp::RightShift)))
            }
            b'+' if follows_operand(bytes, i) => Some((1, IntOp::Add)),
            b'-' if follows_operand(bytes, i) => Some((1, IntOp::Sub)),
            b'*' => Some((1, IntOp::Mul)),
            b'/' => Some((1, IntOp::Div)),
            b'%' => Some((1, IntOp::Mod)),
            _ => None,
        };
        let Some((op_len, op)) = matched else {
            return ScanStep::Skip(1);
        };
        if best
            .get()
            .is_none_or(|(_, _, found)| op.precedence() <= found.precedence())
        {
            best.set(Some((i, op_len, op)));
        }
        ScanStep::Skip(op_len)
    });
    best.get()
}

/// Whether the code before `i` ends an operand, which is what makes a `+`
/// or `-` at `i` a binary operator rather than a sign.
fn follows_operand(bytes: &[u8], i: usize) -> bool {
    bytes[..i]
        .iter()
        .rev()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|&byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'_' | b'$' | b'\\' | b')' | b']' | b'}' | b'\'' | b'"'
                )
        })
}

/// The integer a single operand folds to: an integer literal, a unary
/// operator applied to one, or a name the shared resolver reports as a
/// literal integer.
fn fold_term(text: &str, resolve: TextResolver<'_>) -> Option<i64> {
    if text.is_empty() {
        return None;
    }
    if let Some(rest) = text.strip_prefix('~') {
        return fold_int_expression(rest, resolve).map(|value| !value);
    }
    if let Some(rest) = text.strip_prefix('-') {
        return fold_int_expression(rest, resolve).and_then(i64::checked_neg);
    }
    if let Some(rest) = text.strip_prefix('+') {
        return fold_int_expression(rest, resolve);
    }
    if let Some(value) = parse_php_int_literal(text) {
        return Some(value);
    }
    resolve(text).as_ref().and_then(literal_int_value)
}

/// `text` without a pair of parentheses wrapping the whole of it.
pub(crate) fn strip_wrapping_parens(text: &str) -> &str {
    let mut text = text;
    // `(a) | (b)` also starts with `(` and ends with `)`, but the two
    // pairs are not one wrapper: the first `(` closes before the end.
    while text.starts_with('(')
        && find_matching_forward(text, 0, b'(', b')') == Some(text.len() - 1)
    {
        text = text[1..text.len() - 1].trim();
    }
    text
}

thread_local! {
    /// The constants whose initialiser is being folded further up the stack,
    /// named as the caller spells them (`Foo::FLAGS`, `JSON_FLAGS`).
    ///
    /// A constant defined in terms of itself, directly or through another
    /// constant, would otherwise fold forever. Re-entry on the same constant
    /// reports it unfoldable, which is what it was before this module read it.
    ///
    /// A stack rather than a set: folding nests strictly, so the guard pops
    /// its own entry and no key has to be kept a second time to remove it.
    static FOLDING: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// RAII guard for [`FOLDING`].
///
/// Also used outside this module by [`super::super::call_resolution::resolve_static_access_type`]
/// to guard its own recursive re-resolution of an untyped constant's
/// initialiser, which shares the same re-entrancy hazard (a constant
/// defined in terms of itself) but is not itself a fold.
pub(crate) struct FoldGuard;

impl FoldGuard {
    /// Claim `key` for folding, or `None` when it is already being folded
    /// further up the stack.
    pub(crate) fn acquire(key: &str) -> Option<Self> {
        FOLDING.with(|stack| {
            let mut stack = stack.borrow_mut();
            if stack.iter().any(|entry| entry == key) {
                return None;
            }
            stack.push(key.to_string());
            Some(FoldGuard)
        })
    }
}

impl Drop for FoldGuard {
    fn drop(&mut self) {
        FOLDING.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

/// The type the constant named `key` holds, folded from its initialiser
/// text `value`: the literal it computes to, where that is one value.
///
/// This is the fallback for an initialiser that
/// [`crate::type_engine::variable::rhs_resolution::infer_type_from_constant_value`]
/// could not read on its own, which is every initialiser that names another
/// constant. Returns `None` when the value stays unknown, leaving the
/// constant's type to be read from its declaration as before.
pub(crate) fn folded_constant_type(
    key: &str,
    value: &str,
    resolve: TextResolver<'_>,
) -> Option<PhpType> {
    let _guard = FoldGuard::acquire(key)?;
    fold_scalar_expression(value, resolve)
}

/// The value one element of a constant's array initialiser folds to, the
/// way [`folded_constant_type`] folds a whole initialiser.
pub(crate) fn fold_constant_expression(text: &str, resolve: TextResolver<'_>) -> Option<PhpType> {
    fold_scalar_expression(text, resolve)
}

/// The type the constant expression `text` has: the literal it folds to,
/// or, where its operands do not pin one value, the type the operators give
/// their types (`'a' . PHP_OS` is a `non-falsy-string`, `~'a'` a `string`,
/// and `1 / 3` a `float`).
fn fold_scalar_expression(text: &str, resolve: TextResolver<'_>) -> Option<PhpType> {
    let text = strip_wrapping_parens(text.trim());
    match operator_expression_type(text, resolve) {
        Some(ty) => ty,
        // Anything else is one term, and a constant that is an alias of
        // another one (`const NS = Base::NS;`) holds whatever that one
        // holds. Asking the resolver directly rather than through the fold
        // covers the non-integer values too, and asks only once. A value
        // that is not a scalar (an enum case, an array, a closure) is left
        // to the caller, which reads those in the declaring class's scope.
        None => resolve(text).filter(is_scalar_value),
    }
}

/// Whether every value of `ty` is an int, float, string or bool.
fn is_scalar_value(ty: &PhpType) -> bool {
    ty.as_literal().is_some()
        || ty.is_subtype_of(&PhpType::union(vec![
            PhpType::int(),
            PhpType::float(),
            PhpType::string(),
            PhpType::bool(),
        ]))
}

/// The type of `text` when an operator sits at its top level: `Some(None)`
/// when it is an operator expression with no type, and `None` when it is a
/// single term.
fn operator_expression_type(text: &str, resolve: TextResolver<'_>) -> Option<Option<PhpType>> {
    // A ternary or `??` binds looser than every operator below, so it is
    // split first.
    if let Some(folded) = fold_conditional(text, resolve) {
        return Some(folded);
    }
    if let Some(operands) = split_top_level_concat(text) {
        return Some(fold_concat_operands(operands, resolve));
    }
    let has_binary_operator = has_top_level_int_operator(text);
    // `~` applies to a string as well as to an integer, so its operand is
    // typed as a whole rather than folded as an integer.
    if !has_binary_operator && let Some(operand) = text.strip_prefix('~') {
        return Some(operand_type(operand, resolve).map(|ty| {
            crate::type_engine::variable::rhs_resolution::bitwise_not_result_type(&[
                ResolvedType::from_type_string(ty),
            ])
        }));
    }
    // An operator expression is folded operand by operand.
    if has_binary_operator || text.starts_with(['-', '+']) {
        return Some(
            fold_int_expression(text, resolve)
                .map(|folded| PhpType::literal_int(folded.to_string()))
                .or_else(|| non_integral_quotient(text, resolve)),
        );
    }
    None
}

/// The type of one operand of an operator: a literal as written, an
/// operator expression as [`fold_scalar_expression`] types it, and a single
/// term as the resolver types it, asked once.
fn operand_type(text: &str, resolve: TextResolver<'_>) -> Option<PhpType> {
    let text = strip_wrapping_parens(text.trim());
    crate::type_engine::variable::rhs_resolution::infer_type_from_constant_value(text)
        .filter(|ty| ty.as_literal().is_some())
        .or_else(|| operator_expression_type(text, resolve).unwrap_or_else(|| resolve(text)))
}

/// The value of a ternary (`c ? a : b`, `c ?: b`) or a `??` written at the
/// top level of `text`: `Some(None)` when `text` is one but does not fold,
/// and `None` when it is not one.
///
/// A condition that folds picks its arm; one that does not leaves both
/// arms possible, joined.
fn fold_conditional(text: &str, resolve: TextResolver<'_>) -> Option<Option<PhpType>> {
    let bytes = text.as_bytes();
    // The first top-level `?` that is not part of `??` or `?->` opens a
    // ternary; failing that, the first `??` splits a coalesce.
    let question = scan_top_level(bytes, |bytes, i| match bytes[i] {
        b'?' if bytes.get(i + 1) == Some(&b'?') => ScanStep::Skip(2),
        b'?' if bytes.get(i + 1) == Some(&b'-') => ScanStep::Skip(2),
        b'?' => ScanStep::Stop,
        _ => ScanStep::Skip(1),
    });
    if let Some(q) = question {
        let condition = text[..q].trim();
        let rest = &text[q + 1..];
        let (then_arm, else_arm) = match rest.trim_start().strip_prefix(':') {
            Some(else_arm) => (None, else_arm),
            None => {
                let colon = ternary_colon(rest.as_bytes())?;
                (Some(rest[..colon].trim()), &rest[colon + 1..])
            }
        };
        let else_arm = else_arm.trim();
        let condition_value = fold_value(condition, resolve);
        let then_value = match then_arm {
            Some(arm) => fold_value(arm, resolve),
            None => condition_value.as_ref().and_then(PhpType::truthy_type),
        };
        let folded = match condition_value.as_ref().and_then(PhpType::truthiness) {
            Some(true) => then_value,
            Some(false) => fold_value(else_arm, resolve),
            None => then_value
                .zip(fold_value(else_arm, resolve))
                .map(|(a, b)| PhpType::union(vec![a, b])),
        };
        return Some(folded);
    }
    let coalesce = scan_top_level(bytes, |bytes, i| match bytes[i] {
        b'?' if bytes.get(i + 1) == Some(&b'?') => ScanStep::Stop,
        _ => ScanStep::Skip(1),
    })?;
    let left = fold_value(&text[..coalesce], resolve);
    let right = || fold_value(&text[coalesce + 2..], resolve);
    Some(match left {
        Some(left) if left.is_null() => right(),
        Some(left) if !left.accepts_null() => Some(left),
        Some(left) => left
            .non_null_type()
            .zip(right())
            .map(|(a, b)| PhpType::union(vec![a, b])),
        None => None,
    })
}

/// The offset of the `:` that closes the ternary whose `?` came just before
/// `bytes`, skipping `::` and the arms of a ternary nested inside it.
fn ternary_colon(bytes: &[u8]) -> Option<usize> {
    let open = Cell::new(0u32);
    scan_top_level(bytes, |bytes, i| match bytes[i] {
        b':' if bytes.get(i + 1) == Some(&b':') => ScanStep::Skip(2),
        b'?' if bytes.get(i + 1) == Some(&b'?') => ScanStep::Skip(2),
        b'?' => {
            open.set(open.get() + 1);
            ScanStep::Skip(1)
        }
        b':' if open.get() == 0 => ScanStep::Stop,
        b':' => {
            open.set(open.get() - 1);
            ScanStep::Skip(1)
        }
        _ => ScanStep::Skip(1),
    })
}

/// The value one operand of a ternary or `??` holds: a literal, `null`, a
/// boolean, or an expression that folds to one of those.
fn fold_value(text: &str, resolve: TextResolver<'_>) -> Option<PhpType> {
    let text = text.trim();
    let is_value =
        |ty: &PhpType| ty.as_literal().is_some() || ty.is_null() || ty.is_true() || ty.is_false();
    crate::type_engine::variable::rhs_resolution::infer_type_from_constant_value(text)
        .filter(is_value)
        .or_else(|| fold_scalar_expression(text, resolve))
        .or_else(|| resolve(text).filter(is_value))
}

/// Fold a concatenation without treating a quoted compound expression as
/// one literal or passing that same expression back to its own resolver.
pub(crate) fn fold_string_concatenation(text: &str, resolve: TextResolver<'_>) -> Option<PhpType> {
    fold_concat_operands(split_top_level_concat(text)?, resolve)
}

/// The string a concatenation builds, joined left to right by the rules the
/// expression resolver applies to `.`: every string it can be while each
/// operand holds one of a few known scalars, else the string type its
/// operands guarantee (`'a' . $x` is never empty). An operand nothing can
/// type promises nothing, but the result is still a string.
fn fold_concat_operands(operands: Vec<&str>, resolve: TextResolver<'_>) -> Option<PhpType> {
    let as_operand = |ty: Option<PhpType>| -> Vec<ResolvedType> {
        ty.map(ResolvedType::from_type_string).into_iter().collect()
    };
    let mut operands = operands.into_iter();
    let mut joined = operand_type(operands.next()?, resolve);
    for operand in operands {
        joined = Some(crate::type_engine::variable::rhs_resolution::concat_result(
            &as_operand(joined),
            || as_operand(operand_type(operand, resolve)),
        ));
    }
    joined
}

/// `float` when `text` divides two integers that do not divide evenly, which
/// is the one way integer operands make PHP produce a float. The value itself
/// is not kept: its decimal spelling is rarely the one PHP would print.
fn non_integral_quotient(text: &str, resolve: TextResolver<'_>) -> Option<PhpType> {
    let (index, op_len, IntOp::Div) = split_point(text)? else {
        return None;
    };
    fold_int_expression(&text[..index], resolve)?;
    let divisor = fold_int_expression(&text[index + op_len..], resolve)?;
    (divisor != 0).then(PhpType::float)
}

/// The operands of a concatenation written at the top level of `text`, or
/// `None` when there is none.
///
/// `.` binds looser than the arithmetic and shift operators but tighter than
/// the bitwise and comparison ones, so an expression with one of those at its
/// top level is not a concatenation at heart and is left alone. A `.` that is
/// part of a number (`1.5`, `.5`) or a spread (`...`) does not split.
fn split_top_level_concat(text: &str) -> Option<Vec<&str>> {
    use crate::text_scan::{ScanStep, scan_top_level};

    let dots = RefCell::new(Vec::new());
    let looser_operator = scan_top_level(text.as_bytes(), |bytes, i| match bytes[i] {
        b'-' if bytes.get(i + 1) == Some(&b'>') => ScanStep::Skip(2),
        b'<' | b'>' if bytes.get(i + 1) == Some(&bytes[i]) => ScanStep::Skip(2),
        b'|' | b'&' | b'^' | b'<' | b'>' | b'=' | b'!' | b'?' => ScanStep::Stop,
        b'.' if bytes[i..].starts_with(b"...") => ScanStep::Skip(3),
        b'.' if is_decimal_point(bytes, i) => ScanStep::Skip(1),
        b'.' => {
            dots.borrow_mut().push(i);
            ScanStep::Skip(1)
        }
        _ => ScanStep::Skip(1),
    });
    let dots = dots.into_inner();
    if looser_operator.is_some() || dots.is_empty() {
        return None;
    }
    let mut operands = Vec::with_capacity(dots.len() + 1);
    let mut start = 0;
    for dot in dots {
        operands.push(text[start..dot].trim());
        start = dot + 1;
    }
    operands.push(text[start..].trim());
    (!operands.iter().any(|operand| operand.is_empty())).then_some(operands)
}

/// Whether the `.` at `i` is the decimal point of a number literal: the word
/// before it is all digits, or there is no word before it and a digit after.
fn is_decimal_point(bytes: &[u8], i: usize) -> bool {
    let word_start = bytes[..i]
        .iter()
        .rposition(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
        .map_or(0, |p| p + 1);
    if word_start < i {
        return bytes[word_start].is_ascii_digit();
    }
    bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
}

#[cfg(test)]
mod tests {
    #[test]
    fn concatenation_does_not_fold_nonfinite_numbers() {
        // Only the type is known, not a value spelled the way PHP prints it.
        assert_eq!(
            super::fold_string_concatenation("'value=' . HUGE", &|name| {
                (name == "HUGE").then(|| crate::php_type::PhpType::literal_float("1e999"))
            }),
            Some(crate::php_type::PhpType::non_falsy_string())
        );
    }

    use super::*;

    /// Stands in for the shared resolver: the flags a `json_encode()` call
    /// would name, plus one non-integer constant.
    fn resolve(text: &str) -> Option<PhpType> {
        match text {
            "JSON_PRETTY_PRINT" => Some(PhpType::literal_int("128")),
            "JSON_THROW_ON_ERROR" => Some(PhpType::literal_int("4194304")),
            "Foo::NS" => Some(PhpType::literal_string_raw("'App\\\\Models'")),
            "$flags" => Some(PhpType::int()),
            "count($items)" => Some(PhpType::int_range("0", "max")),
            "PHP_EOL" => Some(PhpType::union(vec![
                PhpType::literal_string_value("\n"),
                PhpType::literal_string_value("\r\n"),
            ])),
            "PHP_OS" => Some(PhpType::non_falsy_string()),
            _ => None,
        }
    }

    fn fold(text: &str) -> Option<i64> {
        fold_int_expression(text, &resolve)
    }

    #[test]
    fn a_single_name_folds_to_its_value() {
        assert_eq!(fold("JSON_THROW_ON_ERROR"), Some(4194304));
        assert_eq!(fold("  JSON_PRETTY_PRINT  "), Some(128));
    }

    #[test]
    fn a_bitwise_chain_folds_to_the_combined_mask() {
        assert_eq!(
            fold("JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR"),
            Some(4194432)
        );
        assert_eq!(fold("JSON_PRETTY_PRINT | 1 | 2"), Some(131));
        assert_eq!(fold("4194432 & JSON_PRETTY_PRINT"), Some(128));
        assert_eq!(fold("JSON_PRETTY_PRINT ^ 128"), Some(0));
    }

    #[test]
    fn shifts_and_unary_operators_fold() {
        assert_eq!(fold("1 << 22"), Some(4194304));
        assert_eq!(fold("1 << 22 | 128"), Some(4194432));
        assert_eq!(fold("-16 >> 2"), Some(-4));
        assert_eq!(fold("~0"), Some(-1));
        assert_eq!(fold("JSON_PRETTY_PRINT & ~128"), Some(0));
    }

    #[test]
    fn mixed_operators_follow_php_precedence() {
        // `^` binds tighter than `|`, and `&` tighter than both.
        assert_eq!(fold("1 | 2 ^ 3"), Some(1));
        assert_eq!(fold("1 ^ 2 | 3"), Some(3));
        assert_eq!(fold("1 | 6 & 3"), Some(3));
        assert_eq!(fold("1 << 2 | 1"), Some(5));
        // Same tier, left-associative: `(16 >> 2) << 1`.
        assert_eq!(fold("16 >> 2 << 1"), Some(8));
    }

    #[test]
    fn parentheses_group_operands() {
        assert_eq!(fold("(JSON_PRETTY_PRINT)"), Some(128));
        assert_eq!(fold("(1 | 2) << 4"), Some(48));
        assert_eq!(fold("(1) | (2)"), Some(3));
    }

    #[test]
    fn a_term_that_is_not_an_integer_leaves_the_expression_unfolded() {
        assert_eq!(fold("$flags"), None);
        assert_eq!(fold("$flags | JSON_THROW_ON_ERROR"), None);
        assert_eq!(fold("Foo::NS"), None);
        assert_eq!(fold("UNKNOWN_FLAG"), None);
        assert_eq!(fold(""), None);
    }

    #[test]
    fn arithmetic_over_integers_is_an_integer_whatever_their_values() {
        for text in [
            "$flags - 1",
            "($flags + 1) * 2",
            "$flags % 7 | JSON_PRETTY_PRINT",
            "-$flags << 2",
            "-$flags",
            "2 + 3",
        ] {
            let ty = arithmetic_expression_type(text, &resolve);
            assert!(
                ty.is_some_and(|ty| ty.is_subtype_of(&PhpType::int())),
                "{text}"
            );
        }
    }

    #[test]
    fn arithmetic_that_may_not_be_an_integer_is_not_one() {
        for text in [
            "$flags / 2",
            "$flags - 1 / 2",
            "$flags - UNKNOWN_FLAG",
            "$flags ** 2",
            "-$flags ** 2",
        ] {
            let ty = arithmetic_expression_type(text, &resolve);
            assert!(
                ty.is_some_and(|ty| !ty.is_subtype_of(&PhpType::int())),
                "{text}"
            );
        }
        for text in [
            "$flags ** ",
            "Foo::NS . 1",
            "$flags - ",
            "$flags++",
            "$flags",
        ] {
            assert_eq!(arithmetic_expression_type(text, &resolve), None, "{text}");
        }
    }

    #[test]
    fn arithmetic_over_integer_ranges_keeps_the_range() {
        let ty = |text: &str| arithmetic_expression_type(text, &resolve).map(|ty| ty.to_string());
        assert_eq!(ty("count($items) + 1").as_deref(), Some("int<1, max>"));
        assert_eq!(ty("1 + count($items) * 2").as_deref(), Some("int<1, max>"));
        assert_eq!(ty("$flags - 1").as_deref(), Some("int"));
    }

    #[test]
    fn integer_arithmetic_folds() {
        // The stub initialiser of `PHP_INT_MIN`.
        assert_eq!(fold("-9223372036854775807 - 1"), Some(i64::MIN));
        assert_eq!(fold("2 + 3 * 4"), Some(14));
        assert_eq!(fold("10 - 3 - 2"), Some(5));
        assert_eq!(fold("-5 - -1"), Some(-4));
        assert_eq!(fold("1 << 2 + 1"), Some(8));
        assert_eq!(fold("JSON_PRETTY_PRINT - 1"), Some(127));
    }

    #[test]
    fn integer_arithmetic_that_overflows_or_is_not_integer_stays_unfolded() {
        assert_eq!(fold("9223372036854775807 + 1"), None);
        assert_eq!(fold("2 ** 3"), None);
        assert_eq!(fold("2 * 3 ** 2"), None);
        assert_eq!(fold("$flags - 1"), None);
    }

    #[test]
    fn division_folds_only_when_it_comes_out_even() {
        assert_eq!(fold("6 / 3"), Some(2));
        assert_eq!(fold("JSON_PRETTY_PRINT / 2 + 1"), Some(65));
        assert_eq!(fold("7 % 3"), Some(1));
        assert_eq!(fold("1 / 3"), None);
        assert_eq!(fold("1 / 0"), None);
        assert_eq!(fold("1 % 0"), None);
        assert_eq!(fold("(-9223372036854775807 - 1) / -1"), None);
    }

    fn fold_constant(value: &str) -> Option<String> {
        folded_constant_type("Test::VALUE", value, &resolve).map(|ty| ty.to_string())
    }

    #[test]
    fn an_uneven_division_is_a_float() {
        assert_eq!(fold_constant("1 / 3"), Some("float".to_string()));
        assert_eq!(
            fold_constant("JSON_PRETTY_PRINT / 3"),
            Some("float".to_string())
        );
        assert_eq!(fold_constant("1 / 0"), None);
        assert_eq!(fold_constant("$flags / 3"), None);
    }

    #[test]
    fn a_concatenation_folds_to_the_joined_string() {
        assert_eq!(
            fold_constant("'The value is ' . JSON_PRETTY_PRINT"),
            Some("'The value is 128'".to_string())
        );
        assert_eq!(
            fold_constant("Foo::NS . '\\\\' . 'User'"),
            Some("'App\\\\Models\\\\User'".to_string())
        );
        // Arithmetic binds tighter than `.`.
        assert_eq!(fold_constant("'a' . 1 + 2"), Some("'a3'".to_string()));
        assert_eq!(fold_constant("'v' . 1.5"), Some("'v1.5'".to_string()));
        // An operand with no one value still leaves a string, as `.` types it.
        assert_eq!(
            fold_constant("'a' . $flags"),
            Some("lowercase-string&non-falsy-string".to_string())
        );
        // A bitwise operator binds looser than `.`, so this is not a string.
        assert_eq!(fold_constant("'a' . 1 | 2"), None);
    }

    #[test]
    fn a_concatenation_with_a_value_set_joins_every_pair() {
        assert_eq!(
            folded_constant_type("Test::VALUE", "'bar' . PHP_EOL", &resolve),
            Some(PhpType::union(vec![
                PhpType::literal_string_value("bar\n"),
                PhpType::literal_string_value("bar\r\n"),
            ]))
        );
        assert_eq!(
            fold_constant("PHP_OS . '/'"),
            Some("non-falsy-string".to_string())
        );
    }

    #[test]
    fn a_single_term_keeps_its_scalar_type() {
        assert_eq!(
            fold_constant("PHP_OS"),
            Some("non-falsy-string".to_string())
        );
        assert_eq!(fold_constant("UNKNOWN_FLAG"), None);
    }

    #[test]
    fn bitwise_not_of_a_string_is_a_string() {
        assert_eq!(fold_constant("~'aa'"), Some("string".to_string()));
        assert_eq!(fold_constant("~\"aa\""), Some("string".to_string()));
        assert_eq!(
            fold_constant("~JSON_PRETTY_PRINT"),
            Some("-129".to_string())
        );
        assert_eq!(fold_constant("~(1 | 2)"), Some("-4".to_string()));
        assert_eq!(fold_constant("~UNKNOWN_FLAG"), None);
    }

    #[test]
    fn a_negative_shift_count_has_no_value() {
        assert_eq!(fold("1 << -1"), None);
        assert_eq!(fold("1 << 64"), Some(0));
        assert_eq!(fold("-1 >> 64"), Some(-1));
    }

    #[test]
    fn boolean_operators_are_not_bitwise_ones() {
        assert!(!has_top_level_int_operator("$a || JSON_THROW_ON_ERROR"));
        assert!(!has_top_level_int_operator("$a && $b"));
        assert!(!has_top_level_int_operator("$foo->bar"));
        assert!(!has_top_level_int_operator("mask(1 | 2)"));
        assert!(has_top_level_int_operator("1 | 2"));
        assert!(has_top_level_int_operator("(1 | 2)"));
        assert!(has_top_level_int_operator("(1 | 2) << 4"));
        assert!(!has_top_level_int_operator("-1"));
        assert!(has_top_level_int_operator("-1 - 1"));
    }

    #[test]
    fn an_alias_of_a_string_constant_folds_to_its_value() {
        let key = "Bar::NS";
        assert_eq!(
            folded_constant_type(key, "Foo::NS", &resolve).map(|ty| ty.to_string()),
            Some("'App\\\\Models'".to_string())
        );
    }

    #[test]
    fn a_cyclic_initialiser_terminates() {
        // `const A = self::B;` / `const B = self::A;`: resolving either one
        // re-enters folding for the other, and the resolver re-enters the
        // fold the way the real one does.
        fn cyclic(text: &str) -> Option<PhpType> {
            match text {
                "A" => folded_constant_type("A", "B", &cyclic),
                "B" => folded_constant_type("B", "A", &cyclic),
                _ => None,
            }
        }
        assert_eq!(folded_constant_type("A", "B", &cyclic), None);
    }
}
