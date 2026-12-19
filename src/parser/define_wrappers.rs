//! Functions and methods that wrap PHP's `define()`.
//!
//! WooCommerce, and the plugins that copy it, define their constants
//! through a helper that hands its own parameters to `define()`:
//!
//! ```php
//! private function define( $name, $value ) {
//!     if ( ! defined( $name ) ) {
//!         define( $name, $value );
//!     }
//! }
//!
//! $this->define( 'WC_ABSPATH', dirname( WC_PLUGIN_FILE ) . '/' );
//! ```
//!
//! A call to such a wrapper with a literal name declares that constant the
//! way a `define()` call does.  A file's wrappers are found in the file
//! itself, and only its own calls to them are read: a method wrapper
//! through `$this->`, `self::` or `static::`, a function wrapper by name.

use mago_syntax::cst::*;

use crate::atom::literal_bytes_to_str;

use super::{class_like_body, for_each_concrete_method, for_each_nested_statement_list};

/// A function or method whose body passes one of its parameters to
/// `define()` as the constant's name.
#[derive(Debug, Clone)]
pub(crate) struct DefineWrapper {
    name: Box<str>,
    is_method: bool,
    /// The position of the parameter that names the constant.
    name_param: usize,
    /// The position of the parameter that gives its value, when the value
    /// is one.
    value_param: Option<usize>,
}

/// A call to a [`DefineWrapper`] with a literal name.
pub(crate) struct WrapperDefine<'s, 'ast> {
    /// The constant's name.
    pub(crate) name: &'s str,
    /// The string literal the call names the constant with.
    pub(crate) literal: &'s LiteralString<'ast>,
    /// The argument that gives the constant's value.
    pub(crate) value: Option<&'s Expression<'ast>>,
}

/// The `define()` wrappers `statements` declare: the functions outside
/// every other function and the methods of every class-like.
pub(crate) fn find_define_wrappers<'a>(
    statements: impl Iterator<Item = &'a Statement<'a>>,
) -> Vec<DefineWrapper> {
    let mut wrappers = Vec::new();
    collect_wrappers(statements, &mut wrappers);
    wrappers
}

fn collect_wrappers<'a>(
    statements: impl Iterator<Item = &'a Statement<'a>>,
    wrappers: &mut Vec<DefineWrapper>,
) {
    for statement in statements {
        match statement {
            Statement::Function(func) => {
                if let Some((name_param, value_param)) =
                    wrapped_define(&func.parameter_list, func.body.statements.iter())
                {
                    wrappers.push(DefineWrapper {
                        name: crate::atom::bytes_to_str(func.name.value).into(),
                        is_method: false,
                        name_param,
                        value_param,
                    });
                }
            }
            _ if let Some(body) = class_like_body(statement) => {
                for_each_concrete_method(body.members, |method, block| {
                    if let Some((name_param, value_param)) =
                        wrapped_define(&method.parameter_list, block.statements.iter())
                    {
                        wrappers.push(DefineWrapper {
                            name: crate::atom::bytes_to_str(method.name.value).into(),
                            is_method: true,
                            name_param,
                            value_param,
                        });
                    }
                });
            }
            _ => for_each_nested_statement_list(statement, |nested| {
                collect_wrappers(nested.iter(), wrappers);
            }),
        }
    }
}

/// The positions of the parameters a body hands to `define()` as the name
/// and the value, when it hands one as the name.
fn wrapped_define<'a>(
    parameters: &FunctionLikeParameterList<'_>,
    body: impl Iterator<Item = &'a Statement<'a>>,
) -> Option<(usize, Option<usize>)> {
    let position = |expr: &Expression<'_>| match expr {
        Expression::Variable(Variable::Direct(var)) => parameters
            .parameters
            .iter()
            .position(|param| param.variable.name == var.name && param.ellipsis.is_none()),
        _ => None,
    };
    let mut found = None;
    for_each_define_call(body, &mut |call| {
        if found.is_some() {
            return;
        }
        let mut args = call.argument_list.arguments.iter();
        if let Some(Argument::Positional(name)) = args.next()
            && let Some(name_param) = position(name.value)
        {
            let value_param = match args.next() {
                Some(Argument::Positional(value)) => position(value.value),
                _ => None,
            };
            found = Some((name_param, value_param));
        }
    });
    found
}

/// Call `visit` for each `define()` call written as a statement of the
/// body, or inside a block or branch of it, on its own or on either side of
/// a logical operator (`defined($name) || define($name, $value)`).
fn for_each_define_call<'a>(
    statements: impl Iterator<Item = &'a Statement<'a>>,
    visit: &mut dyn FnMut(&'a FunctionCall<'a>),
) {
    for statement in statements {
        match statement {
            Statement::Expression(expr_stmt) => visit_define_calls(expr_stmt.expression, visit),
            _ => for_each_nested_statement_list(statement, |nested| {
                for_each_define_call(nested.iter(), visit);
            }),
        }
    }
}

fn visit_define_calls<'a>(expr: &'a Expression<'a>, visit: &mut dyn FnMut(&'a FunctionCall<'a>)) {
    match expr {
        Expression::Call(Call::Function(call)) if is_define(call.function) => visit(call),
        Expression::Binary(binary) => {
            visit_define_calls(binary.lhs, visit);
            visit_define_calls(binary.rhs, visit);
        }
        Expression::Parenthesized(inner) => visit_define_calls(inner.expression, visit),
        _ => {}
    }
}

fn is_define(function: &Expression<'_>) -> bool {
    let Expression::Identifier(ident) = function else {
        return false;
    };
    let name = ident.value();
    name.strip_prefix(b"\\")
        .unwrap_or(name)
        .eq_ignore_ascii_case(b"define")
}

/// The constant `call` declares, when it calls one of `wrappers` with a
/// literal name.
pub(crate) fn wrapper_define<'s, 'ast>(
    call: &'s Call<'ast>,
    wrappers: &[DefineWrapper],
) -> Option<WrapperDefine<'s, 'ast>> {
    let (called, is_method, arguments) = match call {
        Call::Method(call) => {
            let Expression::Variable(Variable::Direct(object)) = call.object else {
                return None;
            };
            let ClassLikeMemberSelector::Identifier(method) = &call.method else {
                return None;
            };
            if object.name != b"$this" {
                return None;
            }
            (method.value, true, &call.argument_list)
        }
        Call::StaticMethod(call) => {
            if !matches!(call.class, Expression::Self_(_) | Expression::Static(_)) {
                return None;
            }
            let ClassLikeMemberSelector::Identifier(method) = &call.method else {
                return None;
            };
            (method.value, true, &call.argument_list)
        }
        Call::Function(call) => {
            let Expression::Identifier(ident) = call.function else {
                return None;
            };
            let name = ident.value();
            let short = name
                .iter()
                .rposition(|&b| b == b'\\')
                .map_or(name, |at| &name[at + 1..]);
            (short, false, &call.argument_list)
        }
        Call::NullSafeMethod(_) => return None,
    };
    let wrapper = wrappers.iter().find(|wrapper| {
        wrapper.is_method == is_method && wrapper.name.as_bytes().eq_ignore_ascii_case(called)
    })?;
    let positional = |at: usize| match arguments.arguments.get(at)? {
        Argument::Positional(arg) if arg.ellipsis.is_none() => Some(arg.value),
        _ => None,
    };
    let Expression::Literal(Literal::String(literal)) = positional(wrapper.name_param)? else {
        return None;
    };
    let name = literal.value.and_then(literal_bytes_to_str)?;
    if name.is_empty() {
        return None;
    }
    Some(WrapperDefine {
        name,
        literal,
        value: wrapper.value_param.and_then(positional),
    })
}
