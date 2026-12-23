//! The type guard a function's own body amounts to.
//!
//! `function isUser($v) { return $v instanceof User; }` promises exactly
//! what an `@phpstan-assert-if-true User $v` tag would, so it is read as
//! that assertion and narrows wherever a tagged function does.

use crate::atom::{atom, bytes_to_str};
use crate::php_type::PhpType;
use crate::types::{AssertionKind, TypeAssertion};

use mago_syntax::cst::*;

use super::*;

/// The assertion a function, method or closure makes about one of its
/// parameters by being nothing but a `return` of a single type check: an
/// `instanceof` or `is_a()`, an `is_*()` call or its `gettype()` spelling,
/// a comparison with `null`, or a negation of one of these.
///
/// Any other body answers `None`: with an earlier statement, the outcome no
/// longer follows from the check alone.  Class names are left as written,
/// for the caller to resolve where the body was written.
pub(crate) fn body_assertion<'a>(
    parameters: &FunctionLikeParameterList<'a>,
    statements: &'a [Statement<'a>],
) -> Option<TypeAssertion> {
    let [Statement::Return(ret)] = statements else {
        return None;
    };
    expression_assertion(parameters, ret.value?)
}

/// [`body_assertion`] for a closure or arrow function literal.
pub(crate) fn closure_assertion<'a>(
    closure: &'a Expression<'a>,
) -> Option<(&'a FunctionLikeParameterList<'a>, TypeAssertion)> {
    match closure {
        Expression::Closure(closure) => {
            let parameters = &closure.parameter_list;
            let assertion = body_assertion(parameters, closure.body.statements.as_slice())?;
            Some((parameters, assertion))
        }
        Expression::ArrowFunction(arrow) => {
            let parameters = &arrow.parameter_list;
            let assertion = expression_assertion(parameters, arrow.expression)?;
            Some((parameters, assertion))
        }
        _ => None,
    }
}

fn expression_assertion<'a>(
    parameters: &FunctionLikeParameterList<'a>,
    returned: &'a Expression<'a>,
) -> Option<TypeAssertion> {
    let (check, negated) = unwrap_condition_negation(returned);
    // Every check read here is one of these two, which rules out most
    // bodies before any parameter is looked at.
    if !matches!(
        check,
        Expression::Binary(_) | Expression::Call(Call::Function(_))
    ) {
        return None;
    }
    parameters
        .parameters
        .iter()
        // A variadic parameter holds the array of the arguments, so a check
        // on it says nothing about any one of them.
        .filter(|param| param.ellipsis.is_none())
        .find_map(|param| {
            let name = bytes_to_str(param.variable.name);
            check_assertion(check, negated, name)
        })
}

/// What `check`, or its negation, returning `true` says about `param`.
fn check_assertion(check: &Expression<'_>, negated: bool, param: &str) -> Option<TypeAssertion> {
    let assertion = |kind, asserted_type, negated, is_equality| TypeAssertion {
        kind,
        param_name: param.to_string(),
        asserted_type,
        negated,
        is_equality,
        from_body: true,
    };
    if let Some(class) = checked_class(check, param) {
        return Some(assertion(AssertionKind::IfTrue, class, negated, false));
    }
    if let Some(comparison) = extract_null_comparison(check, param) {
        let expects_null = comparison.expects_null != negated;
        if comparison.strict {
            let null = PhpType::null();
            return Some(assertion(AssertionKind::IfTrue, null, !expects_null, false));
        }
        // `$v == null` also holds for `''` and `0`, so only the outcome that
        // rules `null` out proves anything, and it may not be inverted.
        let rules_out_null = if expects_null {
            AssertionKind::IfFalse
        } else {
            AssertionKind::IfTrue
        };
        return Some(assertion(rules_out_null, PhpType::null(), true, true));
    }
    let (kind, guard_negated) = try_extract_type_guard(check, param)?;
    let checked = match kind {
        // Failing it says nothing a type can: `'1.5'` is numeric and fails.
        TypeGuardKind::CtypeDigit => return None,
        // The keyword is applied as the one guard, where the union it
        // stands for would be applied a member at a time.
        TypeGuardKind::Scalar => PhpType::named(atom("scalar")),
        _ => guard_kind_to_narrowed_type(kind),
    };
    Some(assertion(
        AssertionKind::IfTrue,
        checked,
        guard_negated != negated,
        false,
    ))
}

/// The class `$param instanceof Foo` or `is_a($param, Foo::class)` checks
/// for, as written.
fn checked_class(check: &Expression<'_>, param: &str) -> Option<PhpType> {
    let is_param = |expr: &Expression<'_>| expr_to_subject_key(expr).as_deref() == Some(param);
    let name = match check {
        Expression::Binary(bin) if bin.operator.is_instanceof() && is_param(bin.lhs) => {
            match bin.rhs {
                Expression::Identifier(ident) => bytes_to_str(ident.value()).to_string(),
                Expression::Self_(_) => "self".to_string(),
                Expression::Static(_) => "static".to_string(),
                _ => return None,
            }
        }
        Expression::Call(Call::Function(call)) => {
            let Expression::Identifier(function) = call.function else {
                return None;
            };
            if !crate::util::strip_fqn_prefix(bytes_to_str(function.value()))
                .eq_ignore_ascii_case("is_a")
            {
                return None;
            }
            // A third argument may let a class name pass as well.
            let [Argument::Positional(subject), Argument::Positional(class)] =
                call.argument_list.arguments.as_slice()
            else {
                return None;
            };
            if !is_param(subject.value) {
                return None;
            }
            written_class_name(class.value)?
        }
        _ => return None,
    };
    Some(PhpType::named(atom(&name)))
}
