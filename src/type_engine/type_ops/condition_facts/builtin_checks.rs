//! Scalar and structural type guards (`is_string`, `is_array`, …),
//! class-string and member-existence guards, `in_array` element
//! narrowing, and guard-clause (early-return) narrowing.

use std::borrow::Cow;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::ci_map::fold;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::{LiteralValue, PhpType, ShapeEntry, TypeKind};
use crate::types::{ClassInfo, ClassLikeKind, ResolvedType};

use mago_syntax::cst::*;

use super::super::int_interval::IntInterval;
use crate::type_engine::resolver::WrittenNames;
use crate::type_engine::variable::forward_walk::{
    rewrite_shape_key_in, shape_entry_at, truthy_part,
};

use super::*;

/// Detect a class-string narrowing guard on `var_name`:
///
///   - `is_a($var, ClassName::class, true)` — the `allow_string` third
///     argument lets `$var` be a class-string as well as an object, so
///     a string-typed `$var` narrows to `class-string<ClassName>`
///     rather than an instance of `ClassName`.
///   - `class_exists($var)`, `interface_exists($var)`, `enum_exists($var)`,
///     `trait_exists($var)` — confirms `$var` names *some* declared
///     class-like, narrowing a string to the generic `class-string`
///     (the target class is not known statically), or to
///     `class-string<UnitEnum>` for `enum_exists()`.
///
/// `is_subclass_of()` and `get_parent_class()` narrow the same way but
/// prove nothing when they fail; see [`try_extract_subclass_check`].
///
/// Returns `Some((target, negated, is_a))` where `target` is `Some(name)`
/// for `is_a()` with a resolvable second argument and for `enum_exists()`,
/// or `None` for the other `*_exists()` forms.  `negated` is `true` when
/// the guard is wrapped in `!`.  `is_a` is `true` for the `is_a()` form,
/// whose failing also proves something: the subject names no class at or
/// below the target.
pub(in crate::type_engine) fn try_extract_class_string_guard(
    expr: &Expression<'_>,
    var_name: &str,
) -> Option<(Option<String>, bool, bool)> {
    match expr {
        Expression::Parenthesized(inner) => {
            try_extract_class_string_guard(inner.expression, var_name)
        }
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            try_extract_class_string_guard(prefix.operand, var_name)
                .map(|(target, negated, is_a)| (target, !negated, is_a))
        }
        Expression::Call(Call::Function(func_call)) => {
            let Expression::Identifier(ident) = func_call.function else {
                return None;
            };
            let func_name = fold(bytes_to_str(ident.value()).trim_start_matches('\\'));
            let args: Vec<_> = func_call.argument_list.arguments.iter().collect();
            match func_name.as_ref() {
                "is_a" => {
                    if args.len() < 3 {
                        return None;
                    }
                    if expr_to_subject_key(argument_value(args[0])).as_deref() != Some(var_name) {
                        return None;
                    }
                    if !argument_value(args[2]).is_true() {
                        return None;
                    }
                    let target = written_class_name(argument_value(args[1]));
                    Some((target, false, true))
                }
                "class_exists" | "interface_exists" | "enum_exists" | "trait_exists" => {
                    if args.is_empty() {
                        return None;
                    }
                    if expr_to_subject_key(argument_value(args[0])).as_deref() != Some(var_name) {
                        return None;
                    }
                    // Every enum implements `UnitEnum`, so `enum_exists()`
                    // knows more than that the name is declared.
                    let target = (func_name == "enum_exists").then(|| "\\UnitEnum".to_string());
                    Some((target, false, false))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The class a subclass check names: written out (`Foo::class`, or a
/// string literal, which comes back fully qualified with a leading `\`),
/// or held in a value whose type says which class it is.
pub(in crate::type_engine) enum CheckedClass<'b> {
    Name(String),
    Value(&'b Expression<'b>),
}

/// A check that `$var` is a strict subclass of a class, as an object or as
/// the name of one.
pub(in crate::type_engine) struct SubclassCheck<'b> {
    pub class: CheckedClass<'b>,
    /// A class name passes the check as well as an object does.
    pub allow_string: bool,
    /// The check is wrapped in `!`, or compares with `!==` / `!=`.
    pub negated: bool,
}

/// Whether `expr` is a function call or an equality comparison with one,
/// however parenthesized or negated.  Nothing else can be a type guard
/// ([`try_extract_type_guard`]) or a subclass check
/// ([`try_extract_subclass_check`]), so a caller can ask this before working
/// out which subjects to try them with.
pub(in crate::type_engine) fn tests_function_result(expr: &Expression<'_>) -> bool {
    let is_function_call = |expr: &Expression<'_>| {
        matches!(
            crate::parser::unwrap_parens(expr),
            Expression::Call(Call::Function(_))
        )
    };
    let (inner, _) = unwrap_condition_negation(expr);
    match inner {
        Expression::Binary(bin) => {
            equality_negated(&bin.operator).is_some()
                && (is_function_call(bin.lhs) || is_function_call(bin.rhs))
        }
        _ => is_function_call(inner),
    }
}

/// Detect a subclass check on `var_name`:
///
///   - `is_subclass_of($var, $class)`, whose `allow_string` argument
///     defaults to `true`.
///   - `get_parent_class($var) === $class` (or `==`, either operand order).
///     A parent of `Foo` makes `$var` a subclass of `Foo`.
///
/// Only the check holding proves anything: `$var` failing it can still be
/// an instance of the class itself, or of a subclass further down, so
/// callers ignore the reading where it failed.
pub(in crate::type_engine) fn try_extract_subclass_check<'b>(
    expr: &'b Expression<'b>,
    var_name: &str,
) -> Option<SubclassCheck<'b>> {
    let class_of = |arg: &'b Expression<'b>| match written_class_name(arg) {
        Some(name) => CheckedClass::Name(name),
        None => CheckedClass::Value(arg),
    };
    let names_subject = |arg: Option<&'b Argument<'b>>| {
        arg.is_some_and(|arg| expr_to_subject_key(argument_value(arg)).as_deref() == Some(var_name))
    };
    let parent_class_of = |side: &'b Expression<'b>| match side {
        Expression::Call(Call::Function(call)) => {
            matches!(call.function, Expression::Identifier(ident)
                if crate::util::strip_fqn_prefix(bytes_to_str(ident.value()))
                    .eq_ignore_ascii_case("get_parent_class"))
                && names_subject(call.argument_list.arguments.iter().next())
        }
        _ => false,
    };
    match expr {
        Expression::Parenthesized(inner) => try_extract_subclass_check(inner.expression, var_name),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            try_extract_subclass_check(prefix.operand, var_name).map(|mut check| {
                check.negated = !check.negated;
                check
            })
        }
        Expression::Binary(bin) => {
            let negated = match bin.operator {
                BinaryOperator::Identical(_) | BinaryOperator::Equal(_) => false,
                BinaryOperator::NotIdentical(_) | BinaryOperator::NotEqual(_) => true,
                _ => return None,
            };
            let class = if parent_class_of(bin.lhs) {
                bin.rhs
            } else if parent_class_of(bin.rhs) {
                bin.lhs
            } else {
                return None;
            };
            Some(SubclassCheck {
                class: class_of(class),
                allow_string: true,
                negated,
            })
        }
        Expression::Call(Call::Function(call)) => {
            let Expression::Identifier(ident) = call.function else {
                return None;
            };
            if !crate::util::strip_fqn_prefix(bytes_to_str(ident.value()))
                .eq_ignore_ascii_case("is_subclass_of")
            {
                return None;
            }
            let args: Vec<_> = call.argument_list.arguments.iter().collect();
            if args.len() < 2 || !names_subject(args.first().copied()) {
                return None;
            }
            Some(SubclassCheck {
                class: class_of(argument_value(args[1])),
                allow_string: !args.get(2).is_some_and(|a| argument_value(a).is_false()),
                negated: false,
            })
        }
        _ => None,
    }
}

/// Detect a member-existence guard on `var_name`:
///
///   - `property_exists($var, 'name')` — proves `$var` has a property
///     called `name` in the branch where the guard is true.  PHPStan
///     models this as an `object&hasProperty(name)` intersection.
///   - `method_exists($var, 'name')` — same for a method called `name`.
///   - `isset($var->name)` — proves `$var` has a property called `name`
///     (and that it is non-null) in the branch where the guard is true.
///     PHPStan treats this as an existence proof for the guarded access.
///   - `!empty($var->name)` — the same proof as `isset($var->name)`.
///
/// Only literal member names are recognised — a dynamic name proves the
/// existence of *some* member but not which one, so nothing can be added
/// to the type.
///
/// Returns `Some((member_name, is_method, negated))`; `negated` is `true`
/// when the guard is wrapped in `!`.
pub(in crate::type_engine) fn try_extract_member_exists_guard(
    expr: &Expression<'_>,
    var_name: &str,
) -> Option<(String, bool, bool)> {
    match expr {
        Expression::Parenthesized(inner) => {
            try_extract_member_exists_guard(inner.expression, var_name)
        }
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            try_extract_member_exists_guard(prefix.operand, var_name)
                .map(|(name, is_method, negated)| (name, is_method, !negated))
        }
        // `isset($var->name)` proves the property exists on `$var`.  An
        // `isset()` may carry several arguments; the first whose subject
        // is `var_name` and whose member name is a literal identifier
        // proves that member.  Only direct property access on `var_name`
        // counts (a chained `$var->a->b` proves nothing about `$var`).
        Expression::Construct(Construct::Isset(isset)) => {
            for value in isset.values.iter() {
                let (object, property) = match value {
                    Expression::Access(Access::Property(pa)) => (pa.object, &pa.property),
                    Expression::Access(Access::NullSafeProperty(pa)) => (pa.object, &pa.property),
                    _ => continue,
                };
                if expr_to_subject_key(object).as_deref() != Some(var_name) {
                    continue;
                }
                if let ClassLikeMemberSelector::Identifier(ident) = property {
                    return Some((bytes_to_str(ident.value).to_string(), false, false));
                }
            }
            None
        }
        // `empty($var->name)` is `!isset($var->name) || !$var->name`, so
        // the bare form proves nothing and `!empty($var->name)` proves what
        // `isset($var->name)` does: report it as a negated guard.
        Expression::Construct(Construct::Empty(empty)) => {
            let (object, property) = match empty.value {
                Expression::Access(Access::Property(pa)) => (pa.object, &pa.property),
                Expression::Access(Access::NullSafeProperty(pa)) => (pa.object, &pa.property),
                _ => return None,
            };
            if expr_to_subject_key(object).as_deref() != Some(var_name) {
                return None;
            }
            let ClassLikeMemberSelector::Identifier(ident) = property else {
                return None;
            };
            Some((bytes_to_str(ident.value).to_string(), false, true))
        }
        Expression::Call(Call::Function(func_call)) => {
            let Expression::Identifier(ident) = func_call.function else {
                return None;
            };
            let is_method =
                match fold(bytes_to_str(ident.value()).trim_start_matches('\\')).as_ref() {
                    "property_exists" => false,
                    "method_exists" => true,
                    _ => return None,
                };
            let args: Vec<_> = func_call.argument_list.arguments.iter().collect();
            if args.len() < 2 {
                return None;
            }
            if expr_to_subject_key(argument_value(args[0])).as_deref() != Some(var_name) {
                return None;
            }
            let member = string_literal_value(argument_value(args[1]))?;
            Some((member, is_method, false))
        }
        _ => None,
    }
}

/// The function `expr` calls by name under any parentheses and `!`, without
/// its leading namespace separator.
fn guarding_call<'b>(expr: &'b Expression<'b>) -> Option<&'b str> {
    match expr {
        Expression::Parenthesized(inner) => guarding_call(inner.expression),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            guarding_call(prefix.operand)
        }
        Expression::Call(Call::Function(call)) => match call.function {
            Expression::Identifier(ident) => {
                Some(bytes_to_str(ident.value()).trim_start_matches('\\'))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether [`try_extract_class_string_guard`] could answer for some subject
/// of `expr`, read off the function it calls alone.
pub(in crate::type_engine) fn may_guard_class_string(expr: &Expression<'_>) -> bool {
    guarding_call(expr).is_some_and(|name| {
        [
            "is_a",
            "class_exists",
            "interface_exists",
            "enum_exists",
            "trait_exists",
        ]
        .iter()
        .any(|guard| name.eq_ignore_ascii_case(guard))
    })
}

/// Whether [`try_extract_member_exists_guard`] could answer for some subject
/// of `expr`, read off the construct or function it names alone.
pub(in crate::type_engine) fn may_guard_member(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Parenthesized(inner) => may_guard_member(inner.expression),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            may_guard_member(prefix.operand)
        }
        Expression::Construct(Construct::Isset(isset)) => {
            isset.values.iter().any(|value| fetches_property(value))
        }
        Expression::Construct(Construct::Empty(empty)) => fetches_property(empty.value),
        _ => guarding_call(expr).is_some_and(|name| {
            name.eq_ignore_ascii_case("property_exists")
                || name.eq_ignore_ascii_case("method_exists")
        }),
    }
}

fn fetches_property(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Access(Access::Property(_) | Access::NullSafeProperty(_))
    )
}

// ── in_array strict-mode narrowing ───────────────────────────────

/// The `in_array()` call `expr` is, under at most one pair of parentheses.
fn in_array_call<'b>(expr: &'b Expression<'b>) -> Option<&'b FunctionCall<'b>> {
    let expr = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    let Expression::Call(Call::Function(call)) = expr else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    crate::util::strip_fqn_prefix(bytes_to_str(ident.value()))
        .eq_ignore_ascii_case("in_array")
        .then_some(call)
}

/// Whether `expr` is a call [`try_extract_in_array`] could read a needle and
/// a haystack from.
pub(in crate::type_engine) fn is_in_array_call(expr: &Expression<'_>) -> bool {
    in_array_call(expr).is_some()
}

/// Extract the haystack expression from an
/// `in_array($needle, $haystack, true)` call where the needle
/// matches `var_name`.
///
/// Returns `Some(haystack_expr)` when:
///   - The function name is `in_array`
///   - The first argument is a simple `$variable` matching `var_name`
///   - There are at least 3 arguments and the third is the literal `true`
///
/// The caller is responsible for resolving the haystack expression's
/// iterable element type.
pub(in crate::type_engine) fn try_extract_in_array<'b>(
    expr: &'b Expression<'b>,
    var_name: &str,
) -> Option<&'b Expression<'b>> {
    let func_call = in_array_call(expr)?;
    let args: Vec<_> = func_call.argument_list.arguments.iter().collect();
    if args.len() < 3 {
        return None;
    }

    let third_expr = match &args[2] {
        Argument::Positional(pos) => pos.value,
        Argument::Named(named) => named.value,
    };
    if !third_expr.is_true() {
        return None;
    }

    let first_expr = match &args[0] {
        Argument::Positional(pos) => pos.value,
        Argument::Named(named) => named.value,
    };
    // The needle is a subject like any other, so a property path
    // (`$row->email`) or a call (`$user->getEmail()`) names one just as a
    // bare variable does.
    if expr_to_subject_key(first_expr).as_deref() != Some(var_name) {
        return None;
    }

    let second_expr = match &args[1] {
        Argument::Positional(pos) => pos.value,
        Argument::Named(named) => named.value,
    };
    Some(second_expr)
}

/// The category of a PHP type-checking function like `is_array`, `is_string`, etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypeGuardKind {
    Array,
    String,
    Int,
    Float,
    Bool,
    Object,
    Numeric,
    Callable,
    Null,
    Scalar,
    Resource,
    /// `is_iterable` / `@phpstan-assert iterable`: an array or anything
    /// `foreach` can walk, i.e. a `Traversable`.
    Iterable,
    /// `is_countable`: an array or a `Countable` object, what `count()`
    /// accepts.
    Countable,
    /// `ctype_digit`: a non-empty string of the digits `0`-`9`, or an
    /// integer whose byte or decimal spelling is one (see
    /// [`CTYPE_DIGIT_INTS`]).
    CtypeDigit,
}

/// Return the canonical `PhpType` that a type-guard narrows `mixed` to.
///
/// When a variable has type `mixed` and a type-guard like `is_object()`
/// succeeds, the variable should narrow to `object` (not stay `mixed`
/// and not become empty).  This function maps each guard kind to the
/// PHP type it asserts.
pub(crate) fn guard_kind_to_narrowed_type(kind: TypeGuardKind) -> PhpType {
    match kind {
        TypeGuardKind::Array => PhpType::array(),
        TypeGuardKind::String => PhpType::string(),
        TypeGuardKind::Int => PhpType::int(),
        TypeGuardKind::Float => PhpType::float(),
        TypeGuardKind::Bool => PhpType::bool(),
        TypeGuardKind::Object => PhpType::object(),
        TypeGuardKind::Numeric => PhpType::numeric(),
        TypeGuardKind::Callable => PhpType::callable(),
        TypeGuardKind::Null => PhpType::null(),
        TypeGuardKind::Scalar => PhpType::union(vec![
            PhpType::int(),
            PhpType::float(),
            PhpType::string(),
            PhpType::bool(),
        ]),
        TypeGuardKind::Resource => PhpType::named(atom("resource")),
        // `iterable` is PHP's own name for exactly this union, so keeping
        // the keyword says more than spelling it out would.
        TypeGuardKind::Iterable => PhpType::named(atom("iterable")),
        TypeGuardKind::Countable => {
            PhpType::union(vec![PhpType::array(), PhpType::named(atom(COUNTABLE_FQN))])
        }
        TypeGuardKind::CtypeDigit => {
            let mut members: Vec<PhpType> = CTYPE_DIGIT_INTS
                .iter()
                .map(|interval| interval.into_type())
                .collect();
            members.push(PhpType::numeric_string());
            PhpType::union(members)
        }
    }
}

/// The interface every non-array iterable implements.
const TRAVERSABLE_FQN: &str = "Traversable";

/// The interface every object `count()` accepts implements.
const COUNTABLE_FQN: &str = "Countable";

/// The domain a `is_*()` builtin tests its argument against.
///
/// Returns `None` for any other function name.  PHP function names are
/// case-insensitive, so `Is_String` names the same check as `is_string`.
pub(crate) fn type_guard_kind_from_name(name: &str) -> Option<TypeGuardKind> {
    Some(match fold(name.trim_start_matches('\\')).as_ref() {
        "is_array" => TypeGuardKind::Array,
        "is_string" => TypeGuardKind::String,
        "is_int" | "is_integer" | "is_long" => TypeGuardKind::Int,
        "is_float" | "is_double" | "is_real" => TypeGuardKind::Float,
        "is_bool" => TypeGuardKind::Bool,
        "is_object" => TypeGuardKind::Object,
        "is_numeric" => TypeGuardKind::Numeric,
        "is_callable" => TypeGuardKind::Callable,
        "is_null" => TypeGuardKind::Null,
        "is_scalar" => TypeGuardKind::Scalar,
        "is_resource" => TypeGuardKind::Resource,
        "is_iterable" => TypeGuardKind::Iterable,
        "is_countable" => TypeGuardKind::Countable,
        "ctype_digit" => TypeGuardKind::CtypeDigit,
        _ => return None,
    })
}

/// Whether a call to the function `name` is a check that narrows the
/// subject passed as its first argument.
///
/// A local variable is narrowed by offering every in-scope name to the
/// extractors, but a property path (`$this->stream`) only exists in scope
/// once the condition scan has seeded it, and that scan asks this. So it
/// must name every function an extractor reads a first-argument subject
/// from: [`type_guard_kind_from_name`], `gettype()`, `is_a()` (both the instanceof and
/// the class-string form), `try_extract_class_string_guard`,
/// `try_extract_member_exists_guard`, and `try_extract_in_array`.
pub(crate) fn narrows_first_argument(name: &str) -> bool {
    let name = fold(name.trim_start_matches('\\'));
    type_guard_kind_from_name(&name).is_some()
        || matches!(
            name.as_ref(),
            "is_a"
                | "gettype"
                | "is_subclass_of"
                | "class_exists"
                | "interface_exists"
                | "enum_exists"
                | "trait_exists"
                | "property_exists"
                | "method_exists"
                | "in_array"
        )
}

/// Split `ty` by the type-check function `name` (`is_int`, `is_string`, …)
/// into the values it accepts and whether it can reject any.
///
/// A type check decides by type alone, so unlike an arbitrary callback
/// both halves are known: the accepted part is `None` when no value of
/// `ty` passes, and the flag is `false` when every value does.  Returns
/// `None` for a name that is not a type check.
pub(crate) fn split_type_by_guard_name(
    name: &str,
    ty: &PhpType,
    class_loader: GuardClassLoader<'_>,
) -> Option<(Option<PhpType>, bool)> {
    let kind = type_guard_kind_from_name(name)?;
    let accepted = match filter_type_by_guard(ty, kind, true, class_loader) {
        None => Some(ty.clone()),
        Some(filtered) if filtered.is_empty_sentinel() => None,
        Some(filtered) => Some(filtered),
    };
    let may_reject = guard_outcome_possible(ty, kind, false, class_loader);
    Some((accepted, may_reject))
}

/// Narrow `ty` to the values of `var_name` that can make `condition`
/// truthy (or, when `holds` is false, falsy): `never` when it admits no
/// value of `ty` at all, which a filter callback deciding what survives
/// the filter can use.
///
/// `&&` chains narrow through each operand in turn, `||` chains join what
/// each branch admits, and `!` flips which outcome is asked about. The
/// answer may admit more than the condition does (an operand it cannot
/// read admits everything), never less. Returns `None` when the condition
/// says nothing about `var_name`, so the caller keeps the type it has.
pub(in crate::type_engine) fn narrow_type_by_condition(
    condition: &Expression<'_>,
    var_name: &str,
    ty: &PhpType,
    holds: bool,
    class_loader: GuardClassLoader<'_>,
    names: &WrittenNames<'_>,
) -> Option<PhpType> {
    let narrowed = narrow_by_condition_inner(condition, var_name, ty, holds, class_loader, names)?;
    Some(if narrowed.is_empty_sentinel() {
        PhpType::never()
    } else {
        narrowed
    })
}

fn narrow_by_condition_inner(
    condition: &Expression<'_>,
    var_name: &str,
    ty: &PhpType,
    holds: bool,
    class_loader: GuardClassLoader<'_>,
    names: &WrittenNames<'_>,
) -> Option<PhpType> {
    let narrow = |expr: &Expression<'_>, ty: &PhpType, holds: bool| {
        narrow_by_condition_inner(expr, var_name, ty, holds, class_loader, names)
    };
    match condition {
        Expression::Parenthesized(inner) => {
            return narrow(inner.expression, ty, holds);
        }
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            return narrow(prefix.operand, ty, !holds);
        }
        Expression::Binary(bin) => {
            let conjunction = match bin.operator {
                BinaryOperator::And(_) | BinaryOperator::LowAnd(_) => Some(true),
                BinaryOperator::Or(_) | BinaryOperator::LowOr(_) => Some(false),
                _ => None,
            };
            // `a && b` holding, like `a || b` failing, means both operands
            // came out the same way, so the right-hand one narrows whatever
            // the left-hand one left behind.
            if let Some(conjunction) = conjunction
                && conjunction == holds
            {
                let lhs = narrow(bin.lhs, ty, holds);
                let base = lhs.as_ref().unwrap_or(ty);
                return narrow(bin.rhs, base, holds).or(lhs);
            }
            // Otherwise either operand may be what decided it, so the
            // answer is what they admit between them. An operand that says
            // nothing about `var_name` admits everything, which makes the
            // whole condition uninformative.
            if conjunction.is_some() {
                let lhs = narrow(bin.lhs, ty, holds)?;
                let rhs = narrow(bin.rhs, ty, holds)?;
                let members: Vec<PhpType> = [lhs, rhs]
                    .into_iter()
                    .filter(|m| !m.is_empty_sentinel())
                    .collect();
                return match members.len() {
                    0 => Some(PhpType::empty_sentinel()),
                    1 => members.into_iter().next(),
                    _ => Some(PhpType::join_runtime_value_types(members)),
                };
            }
        }
        _ => {}
    }

    // `$v instanceof Foo` is the type test a filter callback is most often
    // written with, and `$v !== null` the one `is_null()` is spelled as
    // when nobody reaches for a function call.
    if let Some(mut extraction) =
        super::try_extract_instanceof_with_negation(condition, var_name, names)
    {
        extraction.negated ^= !holds;
        return narrow_type_by_instanceof(ty, &extraction, class_loader);
    }
    if let Some(comparison) = extract_null_comparison(condition, var_name) {
        let expects_null = comparison.expects_null == holds;
        // Only the strict operators prove a value is null (see
        // `extract_null_comparison`).
        if expects_null && !comparison.strict {
            return None;
        }
        return filter_type_by_guard(ty, TypeGuardKind::Null, expects_null, class_loader);
    }
    if let Some(narrowed) =
        crate::type_engine::variable::forward_walk::narrow_type_by_literal_identity(
            condition,
            var_name,
            ty,
            holds,
            class_loader,
        )
    {
        return Some(narrowed);
    }
    if let Some(truthy) = truthiness_test(condition, var_name) {
        let narrowed = if truthy == holds {
            ty.truthy_type()
        } else {
            match class_loader {
                Some(loader) => falsy_part(ty, loader),
                None => ty.falsy_type(),
            }
        };
        return Some(narrowed.unwrap_or_else(PhpType::empty_sentinel));
    }

    if let Some((kind, negated)) = try_extract_type_guard(condition, var_name) {
        return filter_type_by_guard(ty, kind, negated != holds, class_loader);
    }

    // `$row['id'] !== null` says nothing about `$row` as a whole, but it
    // decides what the entry the test reads can hold.
    let (element, index) = tested_element(condition, var_name)?;
    narrow_shape_entry(ty, &index, |entry| {
        narrow_by_condition_inner(condition, &element, entry, holds, class_loader, names)
    })
}

/// The element of `var_name` that `condition` tests, as its subject key
/// (`$row["id"]`) and the array key it is read under (`id`).
///
/// A test further down (`$row["a"]["b"]`) answers with the element next to
/// the variable (`$row["a"]`), whose own narrowing goes the rest of the way.
fn tested_element(condition: &Expression<'_>, var_name: &str) -> Option<(String, String)> {
    match condition {
        Expression::Parenthesized(inner) => tested_element(inner.expression, var_name),
        Expression::UnaryPrefix(prefix) => tested_element(prefix.operand, var_name),
        Expression::Binary(bin) => {
            tested_element(bin.lhs, var_name).or_else(|| tested_element(bin.rhs, var_name))
        }
        Expression::Call(Call::Function(call)) => call
            .argument_list
            .arguments
            .iter()
            .find_map(|argument| tested_element(argument.value(), var_name)),
        Expression::ArrayAccess(_) => {
            let key = expr_to_subject_key(condition)?;
            let index = key.strip_prefix(var_name)?.strip_prefix("[\"")?;
            let index = index[..index.find("\"]")?].to_string();
            Some((format!("{var_name}[\"{index}\"]"), index))
        }
        _ => None,
    }
}

/// `ty` with the entry its shapes hold under the runtime key `key` narrowed
/// by `narrow`, and without the shapes whose entry it leaves nothing of.
/// `None` when that changes nothing.
///
/// An entry a shape may lack is narrowed together with the `null` that
/// reading it gives then, and is there for certain once that is ruled out.
fn narrow_shape_entry(
    ty: &PhpType,
    key: &str,
    narrow: impl Fn(&PhpType) -> Option<PhpType>,
) -> Option<PhpType> {
    let mut changed = false;
    let mut members: Vec<PhpType> = Vec::new();
    for member in ty.union_members() {
        let Some(entry) = shape_entry_at(member, key) else {
            members.push(member.clone());
            continue;
        };
        let read = match entry.optional {
            true => entry.value_type.clone().or_null(),
            false => entry.value_type.clone(),
        };
        match narrow(&read) {
            Some(left) if left.is_empty_sentinel() => changed = true,
            Some(left) if left != read && !(entry.optional && left.accepts_null()) => {
                changed = true;
                members.push(rewrite_shape_key_in(member, key, &|entry| {
                    Some(ShapeEntry {
                        value_type: left.clone(),
                        optional: false,
                        ..entry.clone()
                    })
                }));
            }
            _ => members.push(member.clone()),
        }
    }
    changed.then(|| match members.len() {
        0 => PhpType::empty_sentinel(),
        1 => members.remove(0),
        _ => PhpType::union(members).with_benevolence_of(ty),
    })
}

/// Whether `expr` tests `var_name` for truthiness (`$v`, `(bool) $v`,
/// `!!$v`), and which outcome passing it proves: `true` for a truthy value,
/// `false` for a falsy one (`!$v`).
fn truthiness_test(expr: &Expression<'_>, var_name: &str) -> Option<bool> {
    match expr {
        Expression::Parenthesized(inner) => truthiness_test(inner.expression, var_name),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            truthiness_test(prefix.operand, var_name).map(|truthy| !truthy)
        }
        Expression::UnaryPrefix(prefix)
            if matches!(
                prefix.operator,
                UnaryPrefixOperator::BoolCast(..) | UnaryPrefixOperator::BooleanCast(..)
            ) =>
        {
            truthiness_test(prefix.operand, var_name)
        }
        Expression::Variable(_) | Expression::ArrayAccess(_) => {
            (expr_to_subject_key(expr)? == var_name).then_some(true)
        }
        _ => None,
    }
}

/// What a `null` comparison concludes about the value that passes it.
pub(super) struct NullComparison {
    /// Whether passing the comparison proves the value *is* null.
    pub(super) expects_null: bool,
    /// Whether the operator carrying that conclusion was the strict one.
    pub(super) strict: bool,
}

/// The raw conclusion of a `null` comparison on `var_name`, before the
/// loose operators are ruled out.
///
/// Only the strict operators prove a value is null: `$v == null` is also
/// true for `''`, `0` and `[]`, so reporting `null` for it would claim
/// more than the comparison shows, and neither does the negated spelling
/// of the same thing, `!($v != null)`. Proving a value is *not* null needs
/// no such care, since anything that survives either `!==` or `!=` is
/// non-null.
///
/// Strictness travels through the negations so that the caller can judge
/// `!($v != null)` by the operator that actually appears in it.
pub(super) fn extract_null_comparison(
    expr: &Expression<'_>,
    var_name: &str,
) -> Option<NullComparison> {
    match expr {
        Expression::Parenthesized(inner) => extract_null_comparison(inner.expression, var_name),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            extract_null_comparison(prefix.operand, var_name).map(|c| NullComparison {
                expects_null: !c.expects_null,
                strict: c.strict,
            })
        }
        Expression::Binary(bin) => {
            let (expects_null, strict) = match bin.operator {
                BinaryOperator::Identical(_) => (true, true),
                BinaryOperator::Equal(_) => (true, false),
                BinaryOperator::NotIdentical(_) => (false, true),
                BinaryOperator::NotEqual(_) => (false, false),
                _ => return None,
            };
            let (subject, literal) = if is_null_literal(bin.rhs) {
                (bin.lhs, bin.rhs)
            } else {
                (bin.rhs, bin.lhs)
            };
            if !is_null_literal(literal) || expr_to_subject_key(subject)? != var_name {
                return None;
            }
            Some(NullComparison {
                expects_null,
                strict,
            })
        }
        _ => None,
    }
}

/// Whether `expr` is the `null` keyword.
fn is_null_literal(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Parenthesized(inner) => is_null_literal(inner.expression),
        Expression::Literal(Literal::Null(_)) => true,
        Expression::ConstantAccess(access) => bytes_to_str(access.name.value())
            .trim_start_matches('\\')
            .eq_ignore_ascii_case("null"),
        _ => false,
    }
}

/// `$x` for `$x ?? null`, and `expr` itself otherwise.
///
/// A check that `null` cannot pass reads the same through the fallback, so
/// the subject it proves something about is the left side.
pub(crate) fn strip_null_fallback<'a>(expr: &'a Expression<'a>) -> &'a Expression<'a> {
    match expr.unparenthesized() {
        Expression::Binary(bin)
            if matches!(bin.operator, BinaryOperator::NullCoalesce(_))
                && matches!(
                    bin.rhs.unparenthesized(),
                    Expression::Literal(Literal::Null(_))
                ) =>
        {
            bin.lhs
        }
        _ => expr,
    }
}

/// Try to extract a type-guard function call on a variable.
///
/// Matches `is_array($var)`, `is_string($var)`, etc. (with optional
/// parenthesisation and negation).
///
/// Returns `Some((kind, negated))` when the expression is a recognised
/// type-guard call on `var_name`.
pub(crate) fn try_extract_type_guard(
    expr: &Expression<'_>,
    var_name: &str,
) -> Option<(TypeGuardKind, bool)> {
    match expr {
        Expression::Parenthesized(inner) => try_extract_type_guard(inner.expression, var_name),
        Expression::UnaryPrefix(prefix) if prefix.operator.is_not() => {
            try_extract_type_guard(prefix.operand, var_name).map(|(kind, neg)| (kind, !neg))
        }
        Expression::Call(Call::Function(fc)) => {
            let func_name = match &fc.function {
                Expression::Identifier(ident) => {
                    bytes_to_str(ident.value()).trim_start_matches('\\')
                }
                _ => return None,
            };
            let kind = type_guard_kind_from_name(func_name)?;
            let args = &fc.argument_list.arguments;
            if args.len() != 1 {
                return None;
            }
            let arg_expr = match args.first() {
                Some(Argument::Positional(pos)) => pos.value,
                Some(Argument::Named(named)) => named.value,
                _ => return None,
            };
            // `is_int($x['k'] ?? null)` holds exactly where `is_int($x['k'])`
            // does: the `null` fallback never passes a guard for another type.
            let arg_expr = if kind == TypeGuardKind::Null {
                arg_expr
            } else {
                strip_null_fallback(arg_expr)
            };
            let arg_name = expr_to_subject_key(arg_expr)?;
            if arg_name != var_name {
                return None;
            }
            Some((kind, false))
        }
        Expression::Binary(bin) => try_extract_gettype_comparison(bin, var_name),
        _ => None,
    }
}

/// Detect `gettype($var) === 'integer'` (or `==`, `!==`, `!=`, either way
/// round), which holds exactly where the matching `is_*()` call does.  The
/// name may also be spelled as the `gettype()` of a literal (`gettype(3)`).
fn try_extract_gettype_comparison(
    bin: &Binary<'_>,
    var_name: &str,
) -> Option<(TypeGuardKind, bool)> {
    let negated = equality_negated(&bin.operator)?;
    let (call, name) = match (written_type_name(bin.rhs), written_type_name(bin.lhs)) {
        (Some(name), _) => (bin.lhs, name),
        (_, Some(name)) => (bin.rhs, name),
        _ => return None,
    };
    if expr_to_subject_key(gettype_argument(call)?)? != var_name {
        return None;
    }
    Some((gettype_guard_kind(&name)?, negated))
}

/// The `gettype()` name `expr` spells out: a string literal, or a
/// `gettype()` call on a scalar literal.
fn written_type_name(expr: &Expression<'_>) -> Option<Cow<'static, str>> {
    if let Some(name) = string_literal_value(expr) {
        return Some(Cow::Owned(name));
    }
    let Expression::Literal(literal) = crate::parser::unwrap_parens(gettype_argument(expr)?) else {
        return None;
    };
    Some(Cow::Borrowed(match literal {
        Literal::String(_) => "string",
        Literal::Integer(_) => "integer",
        Literal::Float(_) => "double",
        Literal::True(_) | Literal::False(_) => "boolean",
        Literal::Null(_) => "NULL",
    }))
}

/// Detect `gettype($x)` compared (`===`, `==`, `!==`, `!=`, either way
/// round) with a value that is not written as a string literal, such as a
/// variable holding the type names to accept.  Returns the call's
/// argument, the value it is compared with, and whether the comparison is
/// negated.  [`try_extract_type_guard`] reads the literal spelling.
pub(crate) fn try_extract_gettype_comparand<'b>(
    expr: &'b Expression<'b>,
) -> Option<(&'b Expression<'b>, &'b Expression<'b>, bool)> {
    let (inner, outer_negated) = unwrap_condition_negation(expr);
    let Expression::Binary(bin) = inner else {
        return None;
    };
    let negated = equality_negated(&bin.operator)?;
    if string_literal_value(bin.lhs).is_some() || string_literal_value(bin.rhs).is_some() {
        return None;
    }
    let (argument, comparand) = match (gettype_argument(bin.lhs), gettype_argument(bin.rhs)) {
        (Some(argument), _) => (argument, bin.rhs),
        (_, Some(argument)) => (argument, bin.lhs),
        _ => return None,
    };
    Some((argument, comparand, negated != outer_negated))
}

/// Whether `operator` compares for (in)equality, and whether it is the
/// negated form; `None` for any other operator.
fn equality_negated(operator: &BinaryOperator<'_>) -> Option<bool> {
    match operator {
        BinaryOperator::Identical(_) | BinaryOperator::Equal(_) => Some(false),
        BinaryOperator::NotIdentical(_) | BinaryOperator::NotEqual(_) => Some(true),
        _ => None,
    }
}

/// The argument of `expr`, when `expr` is a `gettype()` call.
fn gettype_argument<'b>(expr: &'b Expression<'b>) -> Option<&'b Expression<'b>> {
    let Expression::Call(Call::Function(fc)) = crate::parser::unwrap_parens(expr) else {
        return None;
    };
    let Expression::Identifier(ident) = fc.function else {
        return None;
    };
    if !bytes_to_str(ident.value())
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("gettype")
    {
        return None;
    }
    let mut args = fc.argument_list.arguments.iter();
    let (Some(arg), None) = (args.next(), args.next()) else {
        return None;
    };
    Some(argument_value(arg))
}

/// The type check that `gettype()` returning `name` amounts to.
///
/// `'resource (closed)'` and `'unknown type'` name no type a guard
/// describes, and any other string never matches.
pub(crate) fn gettype_guard_kind(name: &str) -> Option<TypeGuardKind> {
    Some(match name {
        "boolean" => TypeGuardKind::Bool,
        "integer" => TypeGuardKind::Int,
        "double" => TypeGuardKind::Float,
        "string" => TypeGuardKind::String,
        "array" => TypeGuardKind::Array,
        "object" => TypeGuardKind::Object,
        "resource" => TypeGuardKind::Resource,
        "NULL" => TypeGuardKind::Null,
        _ => return None,
    })
}

/// Detect `ctype_digit($x)`, returning the scope key of `(int) $x` and
/// whether the check is negated.
///
/// A string that passes holds only the digits 0-9, and an int that passes
/// is an ASCII digit code or at least 256, so either way `(int) $x` cannot
/// be negative.
pub(in crate::type_engine) fn try_extract_ctype_digit_int_cast(
    expr: &Expression<'_>,
) -> Option<(String, bool)> {
    let (inner, negated) = crate::parser::unwrap_negation(expr);
    let Expression::Call(Call::Function(fc)) = inner else {
        return None;
    };
    let Expression::Identifier(ident) = fc.function else {
        return None;
    };
    if !bytes_to_str(ident.value())
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("ctype_digit")
    {
        return None;
    }
    let mut args = fc.argument_list.arguments.iter();
    let (Some(arg), None) = (args.next(), args.next()) else {
        return None;
    };
    Some((conversion_call_key("intval", argument_value(arg))?, negated))
}

/// Resolution `type_matches_guard` needs for the kinds whose answer is
/// nominal rather than structural.
///
/// Only `Iterable` and `Countable` use it: whether a class is
/// `foreach`-able or countable is a question about its interfaces, which
/// the type alone cannot answer.
/// `None` means no loader was available, in which case a class type is
/// assumed to pass — a guard that has already passed at runtime is
/// better evidence than an unresolvable name.
pub(crate) type GuardClassLoader<'a> = Option<&'a ResolvedClassLoader<'a>>;

/// Check whether a `PhpType` matches a given type-guard kind.
///
/// For `TypeGuardKind::Array`, returns `true` for array-like types
/// (`array`, `list<T>`, `T[]`, `array{…}`, `iterable`, etc.).
fn type_matches_guard(
    ty: &PhpType,
    kind: TypeGuardKind,
    class_loader: GuardClassLoader<'_>,
) -> bool {
    match kind {
        TypeGuardKind::Array => ty.is_array_like(),
        TypeGuardKind::String => ty.is_subtype_of(&PhpType::string()),
        TypeGuardKind::Int => ty.is_subtype_of(&PhpType::int()),
        // `is_float()` returns false for integers at runtime. The dedicated
        // helper includes exact float literals without applying PHP's
        // int-to-float parameter coercion.
        TypeGuardKind::Float => ty.is_float_subtype(),
        TypeGuardKind::Bool => ty.is_subtype_of(&PhpType::bool()),
        TypeGuardKind::Numeric => ty.is_subtype_of(&PhpType::numeric()),
        TypeGuardKind::Callable => ty.is_callable() || ty.is_subtype_of(&PhpType::callable()),
        TypeGuardKind::Object => ty.is_object_like(),
        TypeGuardKind::Null => ty.is_null(),
        TypeGuardKind::Scalar => {
            ty.is_subtype_of(&PhpType::string())
                || ty.is_subtype_of(&PhpType::int())
                || ty.is_subtype_of(&PhpType::float())
                || ty.is_subtype_of(&PhpType::bool())
        }
        TypeGuardKind::Resource => ty.is_subtype_of(&PhpType::named(atom("resource"))),
        TypeGuardKind::Iterable => type_is_array_or(ty, TRAVERSABLE_FQN, class_loader),
        TypeGuardKind::Countable => {
            !ty.is_iterable() && type_is_array_or(ty, COUNTABLE_FQN, class_loader)
        }
        TypeGuardKind::CtypeDigit => ctype_digit_split(ty)
            .is_some_and(|(passing, failing)| passing.is_some() && failing.is_none()),
    }
}

/// Whether a value of the non-union type `ty` can land in the branch of
/// a type guard selected by `keep_matching`.
///
/// For most guards the answer follows from the type alone, but
/// `is_resource()` returns false for a closed resource, so a plain
/// `resource` reaches both branches: only `open-resource` is sure to pass
/// and only `closed-resource` is sure to fail.
fn guard_member_survives(
    ty: &PhpType,
    kind: TypeGuardKind,
    keep_matching: bool,
    class_loader: GuardClassLoader<'_>,
) -> bool {
    // A template parameter stands for some type within its bound, which
    // may land on either side of the check.
    if let Some((_, bound)) = ty.as_template_param() {
        return bound.is_mixed()
            || guard_outcome_possible(bound, kind, keep_matching, class_loader);
    }
    // A `mixed` alternative, or a name that loads no class (an unbounded
    // template parameter, a class this project lacks), says nothing about
    // the value.
    if could_be_anything(ty, class_loader) {
        return true;
    }
    // A plain `callable` can be a string naming a function, an array
    // naming a method, or an object, so those checks can go either way.
    if matches!(
        kind,
        TypeGuardKind::String | TypeGuardKind::Array | TypeGuardKind::Object
    ) && is_open_callable(ty)
    {
        return true;
    }
    if kind == TypeGuardKind::Resource && type_matches_guard(ty, kind, class_loader) {
        return if ty.is_named("open-resource") {
            keep_matching
        } else if ty.is_named("closed-resource") {
            !keep_matching
        } else {
            true
        };
    }
    // An object whose class does not implement `Countable` may still be of
    // a subclass that does.
    if kind == TypeGuardKind::Countable
        && keep_matching
        && may_have_countable_subclass(ty, class_loader)
    {
        return true;
    }
    type_matches_guard(ty, kind, class_loader) == keep_matching
}

/// Whether an object of type `ty` may be of a class below it that
/// implements `Countable`: any `object`, and a class or interface that can
/// be extended.
fn may_have_countable_subclass(ty: &PhpType, class_loader: GuardClassLoader<'_>) -> bool {
    if ty.is_object() {
        return true;
    }
    let name = match ty.kind() {
        TypeKind::Named(name) => name,
        TypeKind::Generic(generic) => &generic.name,
        TypeKind::Intersection(members) => {
            return members
                .iter()
                .all(|member| may_have_countable_subclass(member, class_loader));
        }
        _ => return false,
    };
    !crate::php_type::is_keyword_type(name)
        && class_loader
            .and_then(|loader| loader(Fqn::new(name)))
            .is_some_and(|class| !class.is_final_for_types() && class.kind != ClassLikeKind::Enum)
}

/// What is left of the non-union member `ty` in the branch of a type guard
/// selected by `keep_matching`, or `None` when no value of it gets there.
///
/// A `mixed` alternative, or a name that loads no class, could be anything,
/// so a check it is not known to pass narrows it to what the check accepts.
fn guard_member_after(
    ty: &PhpType,
    kind: TypeGuardKind,
    keep_matching: bool,
    class_loader: GuardClassLoader<'_>,
) -> Option<PhpType> {
    // A template alternative narrows the way a template on its own does.
    if ty.as_template_param().is_some() {
        return match filter_type_by_guard(ty, kind, keep_matching, class_loader) {
            None => Some(ty.clone()),
            Some(left) if left.is_empty_sentinel() || left.is_never() => None,
            Some(left) => Some(left),
        };
    }
    if !guard_member_survives(ty, kind, keep_matching, class_loader) {
        return None;
    }
    if keep_matching
        && could_be_anything(ty, class_loader)
        && !type_matches_guard(ty, kind, class_loader)
    {
        return Some(guard_kind_to_narrowed_type(kind));
    }
    if kind == TypeGuardKind::Countable
        && keep_matching
        && !type_matches_guard(ty, kind, class_loader)
    {
        return Some(PhpType::intersection(vec![
            ty.clone(),
            PhpType::named(atom(COUNTABLE_FQN)),
        ]));
    }
    if keep_matching
        && is_open_callable(ty)
        && let Some(narrowed) = callable_of_form(ty, kind)
    {
        return Some(narrowed);
    }
    Some(ty.clone())
}

/// What is left of the open callable `ty` once a check has proved it is a
/// string, an array or an object: the callable of that form, keeping a
/// signature it has (`callable(int): string&object`). `None` for any other
/// check.
fn callable_of_form(ty: &PhpType, kind: TypeGuardKind) -> Option<PhpType> {
    let (keyword, base) = match kind {
        TypeGuardKind::String => ("callable-string", PhpType::string()),
        TypeGuardKind::Array => ("callable-array", PhpType::array()),
        TypeGuardKind::Object => ("callable-object", PhpType::object()),
        _ => return None,
    };
    let has_signature = matches!(
        ty.kind(),
        TypeKind::Callable(callable)
            if !callable.params.is_empty()
                || callable.return_type.as_ref().is_some_and(|ret| !ret.is_mixed())
    );
    Some(if has_signature {
        PhpType::intersection(vec![ty.clone(), base])
    } else {
        PhpType::named(atom(keyword))
    })
}

/// Whether `ty` says nothing about the value: `mixed`, or a class name the
/// loader finds nothing for (an unbounded template parameter, or a class
/// this project lacks).  A name counts only with a loader to ask.
fn could_be_anything(ty: &PhpType, class_loader: GuardClassLoader<'_>) -> bool {
    if ty.is_mixed() {
        return true;
    }
    match (class_loader, ty.kind()) {
        (Some(loader), TypeKind::Named(name)) => {
            !crate::php_type::is_keyword_type(name) && loader(Fqn::new(name)).is_none()
        }
        _ => false,
    }
}

/// Whether `ty` is a callable that is not known to be a `Closure`.
fn is_open_callable(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Named(name) => name
            .trim_start_matches('\\')
            .eq_ignore_ascii_case("callable"),
        TypeKind::Callable(callable) => !callable.is_closure(),
        _ => false,
    }
}

/// Whether `ty` is an array (in any of its spellings, `iterable` included)
/// or an object implementing `interface`: what `foreach` can walk for
/// `Traversable`.
///
/// A `Generator`, an `ArrayIterator`, and a collection declaring
/// `IteratorAggregate` all qualify through the interface walk, which
/// follows transitive extension, so `Traversable` need not be named
/// directly.
fn type_is_array_or(ty: &PhpType, interface: &str, class_loader: GuardClassLoader<'_>) -> bool {
    if ty.is_array_like() {
        return true;
    }
    let name = match ty.kind() {
        TypeKind::Named(n) => n.as_str(),
        TypeKind::Generic(g) => g.name.as_str(),
        TypeKind::Nullable(inner) => return type_is_array_or(inner, interface, class_loader),
        // An object shape is a `stdClass`-alike, which is not traversable.
        _ => return false,
    };
    if !ty.is_object_like() {
        return false;
    }
    if name
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(interface)
    {
        return true;
    }
    match class_loader {
        Some(loader) => loader(Fqn::new(name))
            .is_some_and(|cls| crate::class_lookup::is_subtype_of(&cls, interface, loader)),
        None => true,
    }
}

/// Narrow `results` to only the union members that match the given
/// type-guard kind.
///
/// For example, when `kind` is `Array` and the type string is
/// `null|list<Request>|Request`, the result is narrowed to
/// `list<Request>`.
pub(crate) fn apply_type_guard_inclusion(
    kind: TypeGuardKind,
    results: &mut Vec<ResolvedType>,
    class_loader: GuardClassLoader<'_>,
) {
    let impossible = !results.is_empty() && results.iter().all(|rt| guard_cannot_pass(rt, kind));
    let had_types = !results.is_empty();
    for rt in results.iter_mut() {
        let filtered = filter_type_by_guard(&rt.type_string, kind, true, class_loader);
        if let Some(narrowed) = filtered {
            rt.replace_type(narrowed);
        }
    }
    // Remove entries that became empty (no union member matched).
    results.retain(|rt| !rt.type_string.is_empty_sentinel());

    // The filter keeps what is known to pass, so an alternative it cannot
    // place (a template, a class that does not load, `callable`) drops out
    // as surely as one that cannot pass.  Only a subject whose every
    // alternative is a value of a kind the guard rejects leaves nothing;
    // anything else passed for a value the static type did not account
    // for, which the guard's own type describes.
    if had_types && results.is_empty() && !impossible {
        results.push(ResolvedType::from_type_string(guard_kind_to_narrowed_type(
            kind,
        )));
    }
}

/// Whether no value `rt` describes can pass the type guard `kind`: every
/// alternative is of a kind of value the guard rejects outright.
fn guard_cannot_pass(rt: &ResolvedType, kind: TypeGuardKind) -> bool {
    // The kinds of value, as bits: null, bool, int, float, string, array,
    // object.
    const NULL: u8 = 1;
    const BOOL: u8 = 1 << 1;
    const INT: u8 = 1 << 2;
    const FLOAT: u8 = 1 << 3;
    const STRING: u8 = 1 << 4;
    const ARRAY: u8 = 1 << 5;
    const OBJECT: u8 = 1 << 6;
    let passing = match kind {
        TypeGuardKind::Null => NULL,
        TypeGuardKind::Bool => BOOL,
        TypeGuardKind::Int => INT,
        TypeGuardKind::Float => FLOAT,
        TypeGuardKind::String => STRING,
        TypeGuardKind::Array => ARRAY,
        TypeGuardKind::Object => OBJECT,
        TypeGuardKind::Scalar => BOOL | INT | FLOAT | STRING,
        TypeGuardKind::Numeric => INT | FLOAT | STRING,
        TypeGuardKind::CtypeDigit => INT | STRING,
        TypeGuardKind::Callable => STRING | ARRAY | OBJECT,
        TypeGuardKind::Iterable | TypeGuardKind::Countable => ARRAY | OBJECT,
        TypeGuardKind::Resource => return false,
    };
    let members = rt.type_string.union_members();
    // A class only counts as an object of a class the loader found.
    let single_class = rt.class_info.is_some() && members.len() == 1;
    let kind_of = |ty: &PhpType| -> Option<u8> {
        if ty.is_mixed() || ty.is_untyped() {
            None
        } else if is_truthy_mixed(ty) {
            Some(!NULL)
        } else if ty.is_null() {
            Some(NULL)
        } else if ty.is_bool() || ty.is_true() || ty.is_false() {
            Some(BOOL)
        } else if ty.is_int_subtype() {
            Some(INT)
        } else if ty.is_float_subtype() {
            Some(FLOAT)
        } else if ty.is_string_subtype() {
            Some(STRING)
        } else if ty.is_array_like() && !ty.is_named("iterable") {
            Some(ARRAY)
        } else if ty.is_object()
            || ty.is_named_ci("callable-object")
            || matches!(ty.kind(), TypeKind::ObjectShape(_))
            || matches!(ty.kind(), TypeKind::Callable(c) if c.is_closure())
            || (single_class && ty.is_object_like())
        {
            Some(OBJECT)
        } else {
            None
        }
    };
    members.into_iter().all(|member| {
        let member = match member.kind() {
            TypeKind::Nullable(inner) => {
                if passing & NULL != 0 {
                    return false;
                }
                inner
            }
            _ => member,
        };
        kind_of(member).is_some_and(|bits| bits & passing == 0)
    })
}

/// Narrow `results` to only the union members that do NOT match the
/// given type-guard kind (inverse / else-body narrowing).
pub(crate) fn apply_type_guard_exclusion(
    kind: TypeGuardKind,
    results: &mut Vec<ResolvedType>,
    class_loader: GuardClassLoader<'_>,
) {
    for rt in results.iter_mut() {
        let filtered = filter_type_by_guard(&rt.type_string, kind, false, class_loader);
        if let Some(narrowed) = filtered {
            rt.replace_type(narrowed);
        }
    }
    results.retain(|rt| !rt.type_string.is_empty_sentinel());
}

/// Report whether `ty` can produce the given outcome for a type guard:
/// with `expect_match = true`, whether the guard can pass; with `false`,
/// whether it can fail.
///
/// A `false` answer is a proof, not a guess: no value of `ty` reaches
/// that branch.  That is what lets a union of objects be discriminated by
/// a check on one of their properties.
pub(crate) fn guard_outcome_possible(
    ty: &PhpType,
    kind: TypeGuardKind,
    expect_match: bool,
    class_loader: GuardClassLoader<'_>,
) -> bool {
    match filter_type_by_guard(ty, kind, expect_match, class_loader) {
        Some(filtered) => !filtered.is_empty_sentinel(),
        None => true,
    }
}

/// Filter a `PhpType` to keep only members that match (or don't match)
/// the given type-guard kind.
///
/// When `keep_matching` is `true`, keeps only members where
/// `type_matches_guard` returns `true` (then-body semantics).
/// When `false`, keeps only members where it returns `false`
/// (else-body semantics).
///
/// Returns `None` when no filtering is needed (non-union type that
/// already satisfies the predicate).  Returns `Some(Named("__empty"))`
/// when all members are filtered out.
fn filter_type_by_guard(
    ty: &PhpType,
    kind: TypeGuardKind,
    keep_matching: bool,
    class_loader: GuardClassLoader<'_>,
) -> Option<PhpType> {
    // A template is filtered by what it stands for, and stays the template
    // around what is left: `is_string()` on a `T of int|string` is a
    // `T of string`.
    if let Some((name, bound)) = ty.as_template_param() {
        return filter_type_by_guard(bound, kind, keep_matching, class_loader)
            .map(|left| PhpType::narrowed_template(name, left));
    }
    if let Some(split) = split_truthy_mixed(ty, kind, keep_matching, class_loader) {
        return split;
    }
    // Expand compound pseudo-types into their constituent unions so
    // that type guards can filter individual members.  For example,
    // `array-key` → `int|string`, so `is_string()` on `array-key`
    // correctly narrows to `string`.
    if let Some(expanded) = expand_pseudo_type_for_guard(ty) {
        return filter_type_by_guard(&expanded, kind, keep_matching, class_loader);
    }
    // `is_array()` and `is_object()` each keep one half of an `iterable`,
    // and `is_countable()` treats the two differently, so it has to be
    // split first.
    if matches!(
        kind,
        TypeGuardKind::Array | TypeGuardKind::Object | TypeGuardKind::Countable
    ) && let Some(split) = ty.split_iterable()
    {
        return filter_type_by_guard(&split, kind, keep_matching, class_loader);
    }

    // `is_numeric()` also returns true for numeric strings, not just
    // `int`/`float`.  Narrow string-like members to `numeric-string`
    // instead of dropping them or widening to bare `int|float`, so the
    // narrowed type stays a subtype of the original `string`.
    if kind == TypeGuardKind::Numeric && keep_matching {
        let narrowed = narrow_to_numeric_inclusive(ty);
        return (narrowed != ty.clone()).then_some(narrowed);
    }

    if kind == TypeGuardKind::CtypeDigit {
        return filter_by_ctype_digit(ty, keep_matching);
    }

    if kind == TypeGuardKind::Callable
        && keep_matching
        && let Some(narrowed) = narrow_to_callable(ty, class_loader)
    {
        return Some(narrowed);
    }

    match ty.kind() {
        TypeKind::Union(members) => {
            let filtered: Vec<PhpType> = members
                .iter()
                .filter_map(|m| guard_member_after(m, kind, keep_matching, class_loader))
                .collect();
            if filtered[..] == members[..] {
                // Nothing was filtered out.
                None
            } else if filtered.is_empty() {
                Some(PhpType::empty_sentinel())
            } else if filtered.len() == 1 {
                Some(filtered.into_iter().next().unwrap())
            } else {
                Some(PhpType::union(filtered))
            }
        }
        TypeKind::Nullable(inner) => {
            // `?T` is `T|null`.  For `is_array`, null doesn't match,
            // so we keep only what is left of the inner type (if any of
            // it matches) or only null (if none does).
            match (
                guard_member_after(inner, kind, keep_matching, class_loader),
                guard_member_survives(&PhpType::null(), kind, keep_matching, class_loader),
            ) {
                (Some(kept), true) if kept == *inner => None, // keep both → no change
                (Some(kept), true) => Some(PhpType::union(vec![kept, PhpType::null()])),
                (Some(kept), false) => Some(kept),
                (None, true) => Some(PhpType::null()),
                (None, false) => Some(PhpType::empty_sentinel()),
            }
        }
        _ => {
            // `mixed` includes all types.  When narrowing in the
            // then-body (`keep_matching = true`), replace `mixed`
            // with the canonical type for the guard kind (e.g.
            // `is_object($mixed)` → `object`).  In the else-body
            // (`keep_matching = false`), it is `mixed` less that kind
            // (`mixed~object`).
            if ty.is_mixed() {
                let guarded = guard_kind_to_narrowed_type(kind);
                return if keep_matching {
                    Some(guarded)
                } else {
                    ty.mixed_without(&guarded)
                };
            }
            // Non-union type: if it matches the predicate, keep it.
            match guard_member_after(ty, kind, keep_matching, class_loader) {
                Some(kept) if kept == *ty => None, // no change needed
                Some(narrowed) => Some(narrowed),
                None => Some(PhpType::empty_sentinel()),
            }
        }
    }
}

/// [`filter_type_by_guard`] for a type with a `non-empty-mixed` alternative,
/// or `None` when it has none.
///
/// A truthy value of unknown type can be of any kind but `null`, so a check
/// that passes leaves the truthy values it accepts (`non-empty-array` for
/// `is_array()`), and one that fails rules out nothing the type can say.
fn split_truthy_mixed(
    ty: &PhpType,
    kind: TypeGuardKind,
    keep_matching: bool,
    class_loader: GuardClassLoader<'_>,
) -> Option<Option<PhpType>> {
    let null = PhpType::null();
    let members: Vec<&PhpType> = match ty.kind() {
        TypeKind::Named(_) if is_truthy_mixed(ty) => vec![ty],
        TypeKind::Nullable(inner) if is_truthy_mixed(inner) => vec![inner, &null],
        TypeKind::Union(members) if members.iter().any(is_truthy_mixed) => members.iter().collect(),
        _ => return None,
    };
    let mut kept: Vec<PhpType> = Vec::with_capacity(members.len());
    let mut changed = false;
    for member in members {
        let left = if !is_truthy_mixed(member) {
            match filter_type_by_guard(member, kind, keep_matching, class_loader) {
                None => Some(member.clone()),
                Some(left) => (!left.is_empty_sentinel()).then_some(left),
            }
        } else if keep_matching {
            truthy_part(&guard_kind_to_narrowed_type(kind))
        } else {
            Some(member.clone())
        };
        changed |= left.as_ref() != Some(member);
        kept.extend(left);
    }
    Some(changed.then(|| {
        if kept.is_empty() {
            PhpType::empty_sentinel()
        } else {
            PhpType::union(kept)
        }
    }))
}

/// Whether `ty` is `non-empty-mixed`: any truthy value.
fn is_truthy_mixed(ty: &PhpType) -> bool {
    ty.is_named_ci("non-empty-mixed")
}

/// What `is_callable()` passing leaves of `ty` when some alternative names
/// a class, is a string or is an `object`, or `None` when none does and the
/// type alone decides.
///
/// A string passes only when it names a function or static method, so it
/// narrows to `callable-string`. An exact literal keeps its own spelling,
/// since it already says more than `callable-string` would.
///
/// An instance is callable when its class declares `__invoke`, so such a
/// class stays as it is.  A class that cannot be extended (final, or an
/// enum) and declares none drops out.  Any other class or interface may
/// have a callable subclass, so it survives as that subclass would:
/// `Route&callable`.  Without a loader, class alternatives are left to the
/// type-only filter.
fn narrow_to_callable(ty: &PhpType, class_loader: GuardClassLoader<'_>) -> Option<PhpType> {
    let members: Vec<PhpType> = match ty.kind() {
        TypeKind::Nullable(inner) => inner.union_members().into_iter().cloned().collect(),
        _ => ty.union_members().into_iter().cloned().collect(),
    };
    let mut refined = false;
    let mut kept: Vec<PhpType> = Vec::with_capacity(members.len());
    for member in members {
        if member.is_callable() || member.is_subtype_of(&PhpType::callable()) {
            kept.push(member);
            continue;
        }
        if member.is_mixed() {
            kept.push(PhpType::callable());
            continue;
        }
        if member.is_subtype_of(&PhpType::string()) {
            // The type-only filter would drop a string literal as not
            // callable, so keeping one is a refinement too.
            refined = true;
            if matches!(member.kind(), TypeKind::Literal(_)) {
                if !names_instance_method(&member, class_loader) {
                    kept.push(member);
                }
            } else {
                kept.push(PhpType::callable_string());
            }
            continue;
        }
        // An object of no known class passes when it has `__invoke`.
        if member.is_object() {
            refined = true;
            kept.push(match member.kind() {
                TypeKind::Named(_) => PhpType::named(atom("callable-object")),
                _ => PhpType::intersection(vec![member, PhpType::callable()]),
            });
            continue;
        }
        let class = class_loader.and_then(|loader| {
            let class = match member.kind() {
                TypeKind::Named(name) if !crate::php_type::is_keyword_type(name) => {
                    loader(Fqn::new(name))
                }
                TypeKind::Generic(g) if !crate::php_type::is_keyword_type(&g.name) => {
                    loader(Fqn::new(&g.name))
                }
                _ => None,
            }?;
            Some((class, loader))
        });
        let Some((class, loader)) = class else {
            continue;
        };
        refined = true;
        if declares_invoke(&class, loader) {
            kept.push(member);
        } else if !class.is_final_for_types() && class.kind != ClassLikeKind::Enum {
            kept.push(PhpType::intersection(vec![member, PhpType::callable()]));
        }
    }
    if !refined {
        return None;
    }
    Some(match kept.len() {
        0 => PhpType::empty_sentinel(),
        1 => kept.swap_remove(0),
        _ => PhpType::union(kept),
    })
}

/// Whether `class`, a trait it uses, or an ancestor declares `__invoke`.
pub(crate) fn declares_invoke(class: &ClassInfo, loader: &ResolvedClassLoader<'_>) -> bool {
    find_through_ancestors(class, loader, |cls| {
        cls.get_method_ci("__invoke").is_some().then_some(())
    })
    .is_some()
}

/// The first answer `find` gives for `class`, a trait it uses, or an
/// ancestor, nearest first.
fn find_through_ancestors<T>(
    class: &ClassInfo,
    loader: &ResolvedClassLoader<'_>,
    mut find: impl FnMut(&ClassInfo) -> Option<T>,
) -> Option<T> {
    if let Some(found) = find(class) {
        return Some(found);
    }
    let mut seen: Vec<Atom> = Vec::new();
    let mut pending: Vec<Atom> = class
        .parent_class
        .iter()
        .chain(class.used_traits.iter())
        .copied()
        .collect();
    while let Some(name) = pending.pop() {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        let Some(cls) = loader(Fqn::new(&name)) else {
            continue;
        };
        if let Some(found) = find(&cls) {
            return Some(found);
        }
        pending.extend(
            cls.parent_class
                .iter()
                .chain(cls.used_traits.iter())
                .copied(),
        );
    }
    None
}

/// Whether the string literal `ty` names an instance method as
/// `'Class::method'`, which `is_callable()` rejects: such a string only
/// calls a static method.
///
/// A class that does not load, or a method it does not declare (which a
/// `__callStatic` may still answer), leaves the string undecided.
fn names_instance_method(ty: &PhpType, class_loader: GuardClassLoader<'_>) -> bool {
    let Some(loader) = class_loader else {
        return false;
    };
    let Some(text) = ty.as_literal().and_then(LiteralValue::string_content) else {
        return false;
    };
    let Some((class_name, method)) = text.split_once("::") else {
        return false;
    };
    let Some(class) = loader(Fqn::new(class_name.trim_start_matches('\\'))) else {
        return false;
    };
    find_through_ancestors(&class, loader, |cls| {
        cls.get_method_ci(method).map(|found| found.is_static)
    }) == Some(false)
}

/// Expand compound pseudo-types into unions of their constituent scalar
/// types so that type guard filtering can operate on individual members.
///
/// - `array-key` → `int|string`
/// - `scalar` → `int|float|string|bool`
/// - `numeric` → `int|float|numeric-string`
/// - `number` → `int|float`
///
/// A pseudo-type that is one alternative of a union (`array-key|null`, the
/// `array_key_first()` of an array) is expanded in place, since no check
/// passes or fails for the pseudo-type as a whole.
fn expand_pseudo_type_for_guard(ty: &PhpType) -> Option<PhpType> {
    let members: Vec<&PhpType> = match ty.kind() {
        TypeKind::Named(_) => return expand_pseudo_member_for_guard(ty),
        TypeKind::Union(members) => members.iter().collect(),
        TypeKind::Nullable(inner) => vec![inner],
        _ => return None,
    };
    let expanded: Vec<Option<PhpType>> = members
        .iter()
        .map(|member| expand_pseudo_member_for_guard(member))
        .collect();
    if expanded.iter().all(Option::is_none) {
        return None;
    }
    let mut flat: Vec<PhpType> = Vec::with_capacity(members.len() + 3);
    for (member, expansion) in members.into_iter().zip(expanded) {
        match expansion {
            Some(expansion) => flat.extend(expansion.union_members().into_iter().cloned()),
            None => flat.push(member.clone()),
        }
    }
    if matches!(ty.kind(), TypeKind::Nullable(_)) {
        flat.push(PhpType::null());
    }
    Some(PhpType::union(flat))
}

/// [`expand_pseudo_type_for_guard`] for a type that is not a union.
fn expand_pseudo_member_for_guard(ty: &PhpType) -> Option<PhpType> {
    let name = match ty.kind() {
        TypeKind::Named(n) => n.to_ascii_lowercase(),
        _ => return None,
    };
    match name.as_str() {
        "array-key" => Some(PhpType::union(vec![PhpType::int(), PhpType::string()])),
        "scalar" => Some(PhpType::union(vec![
            PhpType::int(),
            PhpType::float(),
            PhpType::string(),
            PhpType::bool(),
        ])),
        "numeric" => Some(PhpType::union(vec![
            PhpType::int(),
            PhpType::float(),
            PhpType::parse("numeric-string"),
        ])),
        "number" if ty.is_named("number") => {
            Some(PhpType::union(vec![PhpType::int(), PhpType::float()]))
        }
        _ => None,
    }
}

/// The integers `ctype_digit()` accepts. PHP reads an integer from -128 to
/// 255 as a byte, and only the bytes `0`-`9` are digits; any other integer
/// is read as its decimal spelling, which is all digits from 256 up and
/// starts with a `-` below -128.
const CTYPE_DIGIT_INTS: [IntInterval; 2] = [
    IntInterval {
        min: Some(48),
        max: Some(57),
    },
    IntInterval {
        min: Some(256),
        max: None,
    },
];

/// The integers `ctype_digit()` rejects: the complement of
/// [`CTYPE_DIGIT_INTS`].
const CTYPE_NON_DIGIT_INTS: [IntInterval; 2] = [
    IntInterval {
        min: None,
        max: Some(47),
    },
    IntInterval {
        min: Some(58),
        max: Some(255),
    },
];

/// Narrow `ty` to the values that land in the branch of `ctype_digit()`
/// selected by `keep_matching`, with [`filter_type_by_guard`]'s return
/// convention.
///
/// Passing proves a string is numeric, but failing proves nothing about
/// it, since a numeric string can have a sign or a decimal point. So only
/// the passing branch refines a string, while integers are split exactly
/// in both.
fn filter_by_ctype_digit(ty: &PhpType, keep_matching: bool) -> Option<PhpType> {
    if ty.is_mixed() {
        return keep_matching.then(|| guard_kind_to_narrowed_type(TypeGuardKind::CtypeDigit));
    }
    let null = PhpType::null();
    let members: Vec<&PhpType> = match ty.kind() {
        TypeKind::Nullable(inner) => {
            let mut members = inner.union_members();
            members.push(&null);
            members
        }
        _ => ty.union_members(),
    };
    let mut kept: Vec<PhpType> = Vec::with_capacity(members.len());
    let mut changed = false;
    for member in members {
        let (passing, failing) =
            ctype_digit_split(member).unwrap_or_else(|| (None, Some(member.clone())));
        let part = if keep_matching { passing } else { failing };
        changed |= part.as_ref() != Some(member);
        kept.extend(part);
    }
    if !changed {
        return None;
    }
    Some(if kept.is_empty() {
        PhpType::empty_sentinel()
    } else {
        PhpType::union(kept)
    })
}

/// Split the non-union type `ty` into the values `ctype_digit()` accepts
/// and the ones it rejects, either side `None` when it holds no value.
///
/// Returns `None` for a type that is neither an integer nor a string, which
/// `ctype_digit()` rejects outright. `mixed` is the caller's to handle.
fn ctype_digit_split(ty: &PhpType) -> Option<(Option<PhpType>, Option<PhpType>)> {
    if let Some(interval) = IntInterval::of_int(ty) {
        let pieces = |ranges: &[IntInterval; 2]| -> Option<PhpType> {
            let parts: Vec<PhpType> = ranges
                .iter()
                .filter_map(|range| interval.intersect(*range))
                .map(IntInterval::into_type)
                .collect();
            (!parts.is_empty()).then(|| PhpType::union(parts))
        };
        let passing = pieces(&CTYPE_DIGIT_INTS);
        let failing = pieces(&CTYPE_NON_DIGIT_INTS);
        // A side that keeps every value keeps the type as it was written,
        // so `int<50, 52>` does not come back as an equal but different
        // spelling.
        return Some(match (passing, failing) {
            (Some(_), None) => (Some(ty.clone()), None),
            (None, Some(_)) => (None, Some(ty.clone())),
            split => split,
        });
    }
    if let Some(literal) = ty.as_literal() {
        let content = literal.string_content()?;
        let digits = !content.is_empty() && content.bytes().all(|b| b.is_ascii_digit());
        return Some(if digits {
            (Some(ty.clone()), None)
        } else {
            (None, Some(ty.clone()))
        });
    }
    if ty.is_subtype_of(&PhpType::string()) {
        let numeric = if ty.is_subtype_of(&PhpType::numeric_string()) {
            ty.clone()
        } else {
            PhpType::numeric_string()
        };
        return Some((Some(numeric), Some(ty.clone())));
    }
    None
}

/// Narrow a type to what `is_numeric()` guarantees, keeping string-like
/// members within `numeric-string` rather than widening them to `int|float`
/// or dropping them.
fn narrow_to_numeric_inclusive(ty: &PhpType) -> PhpType {
    match ty.kind() {
        TypeKind::Union(members) => {
            let narrowed: Vec<PhpType> = members
                .iter()
                .filter_map(narrow_single_type_to_numeric)
                .collect();
            if narrowed.is_empty() {
                PhpType::empty_sentinel()
            } else {
                PhpType::union(narrowed)
            }
        }
        // `null` never satisfies `is_numeric()`; narrow the inner type only.
        TypeKind::Nullable(inner) => {
            narrow_single_type_to_numeric(inner).unwrap_or_else(PhpType::empty_sentinel)
        }
        _ => narrow_single_type_to_numeric(ty).unwrap_or_else(PhpType::empty_sentinel),
    }
}

/// Narrow a single (non-union) type to what `is_numeric()` guarantees.
/// Returns `None` when the type can never be numeric (e.g. an object).
fn narrow_single_type_to_numeric(ty: &PhpType) -> Option<PhpType> {
    if ty.is_mixed() {
        return Some(PhpType::union(vec![
            PhpType::int(),
            PhpType::float(),
            PhpType::parse("numeric-string"),
        ]));
    }
    if type_matches_guard(ty, TypeGuardKind::Numeric, None) {
        return Some(ty.clone());
    }
    // An exact non-numeric literal cannot become numeric merely because its
    // broad scalar type is string. Only an imprecise string-like type can be
    // refined to `numeric-string`.
    if matches!(ty.kind(), TypeKind::Literal(_)) {
        return None;
    }
    if ty.is_subtype_of(&PhpType::string()) {
        return Some(PhpType::parse("numeric-string"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_guard_accepts_float_literals_but_not_int_literals() {
        let float = PhpType::literal_float("1.5");
        let int = PhpType::literal_int("1");

        assert!(type_matches_guard(&float, TypeGuardKind::Float, None));
        assert!(type_matches_guard(
            &PhpType::parse("real"),
            TypeGuardKind::Float,
            None
        ));
        assert!(!type_matches_guard(&int, TypeGuardKind::Float, None));
        assert_eq!(
            filter_type_by_guard(&float, TypeGuardKind::Float, true, None),
            None
        );
        assert_eq!(
            filter_type_by_guard(&float, TypeGuardKind::Float, false, None),
            Some(PhpType::empty_sentinel())
        );
    }

    #[test]
    fn float_guard_filters_literal_unions_in_both_directions() {
        let float = PhpType::literal_float("1.5");
        let int = PhpType::literal_int("1");
        let union = PhpType::union(vec![float.clone(), int.clone()]);

        assert_eq!(
            filter_type_by_guard(&union, TypeGuardKind::Float, true, None),
            Some(float)
        );
        assert_eq!(
            filter_type_by_guard(&union, TypeGuardKind::Float, false, None),
            Some(int)
        );
    }

    #[test]
    fn numeric_guard_accepts_only_numeric_string_literals() {
        let numeric_string = PhpType::literal_string_raw("'1.5'");
        let text = PhpType::literal_string_raw("'draft'");
        // `\x31` decodes to `"1"`, a numeric string, once escapes are decoded.
        let escaped = PhpType::literal_string_raw("\"\\x31\"");

        assert!(type_matches_guard(
            &numeric_string,
            TypeGuardKind::Numeric,
            None
        ));
        assert!(!type_matches_guard(&text, TypeGuardKind::Numeric, None));
        assert!(type_matches_guard(&escaped, TypeGuardKind::Numeric, None));
        assert_eq!(
            filter_type_by_guard(&numeric_string, TypeGuardKind::Numeric, true, None),
            None
        );
        assert_eq!(
            filter_type_by_guard(&text, TypeGuardKind::Numeric, true, None),
            Some(PhpType::empty_sentinel())
        );
        assert_eq!(
            filter_type_by_guard(&numeric_string, TypeGuardKind::Numeric, false, None),
            Some(PhpType::empty_sentinel())
        );
        assert_eq!(
            filter_type_by_guard(&text, TypeGuardKind::Numeric, false, None),
            None
        );
        assert_eq!(
            filter_type_by_guard(&escaped, TypeGuardKind::Numeric, true, None),
            None
        );
    }
}
