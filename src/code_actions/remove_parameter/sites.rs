//! What the cursor, or a reference found elsewhere, is on: a declaration,
//! or a call and the arguments it passes.

use mago_span::HasSpan;
use mago_syntax::cst::{
    Argument, ArgumentList, ArrayElement, Expression, Node, PartialArgument, PartialArgumentList,
    Program, UnaryPrefixOperator, Variable,
};

use super::declaration::Declaration;
use super::rewrite::Arg;
use crate::atom::bytes_to_str;
use crate::code_actions::cursor_context::{FunctionLike, innermost_at};

/// Where the cursor of a code-action request is.
pub(super) enum CursorSite {
    /// On the parameter at `param` of the declaration named at
    /// `name_start`.
    Declaration { name_start: usize, param: usize },
    /// On an argument of a call: the offset of the name it calls, and
    /// whether it constructs an object.
    Call {
        callee: usize,
        constructs: bool,
        argument: ArgumentAt,
    },
}

/// The argument the cursor is on, as the call passes it.
pub(super) enum ArgumentAt {
    Position(usize),
    Name(String),
}

fn within(span: mago_span::Span, offset: u32) -> bool {
    span.start.offset <= offset && offset <= span.end.offset
}

/// What the cursor at `offset` of `content` is on, if it is a parameter or
/// an argument.
pub(super) fn cursor_site(content: &str, offset: u32) -> Option<CursorSite> {
    crate::parser::with_parsed_program(content, "remove_parameter", |program, _| {
        site_in(program, offset)
    })
}

fn site_in(program: &Program<'_>, offset: u32) -> Option<CursorSite> {
    let declaration = innermost_at(program, offset, |node| {
        let function = FunctionLike::of(node).filter(|f| !f.is_anonymous())?;
        let name = match function {
            FunctionLike::Function(f) => f.name.span,
            FunctionLike::Method(m) => m.name.span,
            _ => return None,
        };
        // Anywhere else in the declaration, a call is handled below.
        let param = function
            .parameter_list()
            .parameters
            .iter()
            .position(|p| within(p.span(), offset));
        Some(param.map(|param| CursorSite::Declaration {
            name_start: name.start.offset as usize,
            param,
        }))
    });
    if let Some(Some(site)) = declaration {
        return Some(site);
    }

    innermost_at(program, offset, |node| {
        let (callee, list, constructs) = match node {
            Node::FunctionCall(call) => match call.function {
                Expression::Identifier(name) => (name.span(), &call.argument_list, false),
                _ => return None,
            },
            Node::MethodCall(call) => (call.method.span(), &call.argument_list, false),
            Node::NullSafeMethodCall(call) => (call.method.span(), &call.argument_list, false),
            Node::StaticMethodCall(call) => (call.method.span(), &call.argument_list, false),
            Node::Instantiation(new) => match (new.class, &new.argument_list) {
                (Expression::Identifier(name), Some(list)) => (name.span(), list, true),
                _ => return None,
            },
            _ => return None,
        };
        let argument = argument_at(list, offset)?;
        // Definition lookup reads the last segment of a qualified name.
        Some(CursorSite::Call {
            callee: callee.end.offset.saturating_sub(1) as usize,
            constructs,
            argument,
        })
    })
}

/// The argument of `list` the cursor at `offset` is on.
fn argument_at(list: &ArgumentList<'_>, offset: u32) -> Option<ArgumentAt> {
    let (index, argument) = list
        .arguments
        .iter()
        .enumerate()
        .find(|(_, arg)| within(arg.span(), offset))?;
    Some(match argument {
        Argument::Positional(_) => ArgumentAt::Position(index),
        Argument::Named(named) => ArgumentAt::Name(bytes_to_str(named.name.value).to_string()),
    })
}

/// What a reference location in a file turned out to be.
pub(super) enum Found {
    Declaration(Declaration),
    Call(CallSite),
    /// A comment, or an import: nothing to rewrite.
    Ignored,
    /// A reference the edit cannot follow: a callable string, a
    /// first-class callable, an argument placeholder.
    Unhandled,
}

/// A call's arguments and where they are written.
pub(super) struct CallSite {
    pub(super) args: Vec<Arg>,
    /// The bytes between its parentheses.
    pub(super) interior: (usize, usize),
}

impl CallSite {
    fn of(list: &ArgumentList<'_>) -> Self {
        Self {
            args: list.arguments.iter().map(arg_of).collect(),
            interior: list_interior(list.left_parenthesis, list.right_parenthesis),
        }
    }

    fn of_partial(list: &PartialArgumentList<'_>) -> Option<Self> {
        let args = list
            .arguments
            .iter()
            .map(|arg| match arg {
                PartialArgument::Positional(p) => Some(arg_of(&Argument::Positional(p.clone()))),
                PartialArgument::Named(n) => Some(arg_of(&Argument::Named(n.clone()))),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            args,
            interior: list_interior(list.left_parenthesis, list.right_parenthesis),
        })
    }
}

fn list_interior(left: mago_span::Span, right: mago_span::Span) -> (usize, usize) {
    (left.end.offset as usize, right.start.offset as usize)
}

fn arg_of(argument: &Argument<'_>) -> Arg {
    let span = argument.span();
    let (value, name, unpack) = match argument {
        Argument::Positional(p) => (p.value, None, p.ellipsis.is_some()),
        Argument::Named(n) => (n.value, Some(bytes_to_str(n.name.value).to_string()), false),
    };
    Arg {
        span: (span.start.offset as usize, span.end.offset as usize),
        name,
        unpack,
        has_side_effects: !is_side_effect_free(value),
    }
}

/// Whether evaluating `expression` can do nothing but produce its value, so
/// a call that stops passing it behaves the same.
fn is_side_effect_free(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::Literal(_)
        | Expression::MagicConstant(_)
        | Expression::ConstantAccess(_)
        | Expression::Identifier(_)
        | Expression::Self_(_)
        | Expression::Static(_)
        | Expression::Parent(_)
        | Expression::Closure(_)
        | Expression::ArrowFunction(_)
        | Expression::CompositeString(_)
        | Expression::Variable(Variable::Direct(_)) => true,
        Expression::Parenthesized(inner) => is_side_effect_free(inner.expression),
        Expression::Access(access) => match access {
            mago_syntax::cst::Access::Property(p) => is_side_effect_free(p.object),
            mago_syntax::cst::Access::NullSafeProperty(p) => is_side_effect_free(p.object),
            mago_syntax::cst::Access::StaticProperty(p) => is_side_effect_free(p.class),
            mago_syntax::cst::Access::ClassConstant(c) => is_side_effect_free(c.class),
        },
        Expression::ArrayAccess(access) => {
            is_side_effect_free(access.array) && is_side_effect_free(access.index)
        }
        Expression::Array(array) => array.elements.iter().all(element_is_side_effect_free),
        Expression::LegacyArray(array) => array.elements.iter().all(element_is_side_effect_free),
        Expression::UnaryPrefix(unary) => {
            matches!(
                unary.operator,
                UnaryPrefixOperator::Not(_)
                    | UnaryPrefixOperator::Negation(_)
                    | UnaryPrefixOperator::Plus(_)
                    | UnaryPrefixOperator::BitwiseNot(_)
            ) && is_side_effect_free(unary.operand)
        }
        Expression::Binary(binary) => {
            is_side_effect_free(binary.lhs) && is_side_effect_free(binary.rhs)
        }
        Expression::Conditional(conditional) => {
            is_side_effect_free(conditional.condition)
                && conditional.then.is_none_or(is_side_effect_free)
                && is_side_effect_free(conditional.r#else)
        }
        _ => false,
    }
}

fn element_is_side_effect_free(element: &ArrayElement<'_>) -> bool {
    match element {
        ArrayElement::KeyValue(kv) => is_side_effect_free(kv.key) && is_side_effect_free(kv.value),
        ArrayElement::Value(v) => is_side_effect_free(v.value),
        ArrayElement::Variadic(v) => is_side_effect_free(v.value),
        ArrayElement::Missing(_) => true,
    }
}

/// What the reference at each of `offsets` in `content` is.
pub(super) fn classify_all(content: &str, offsets: &[usize]) -> Vec<Found> {
    crate::parser::with_parsed_program(content, "remove_parameter", |program, content| {
        offsets
            .iter()
            .map(|&offset| classify(program, content, offset))
            .collect()
    })
}

/// What the reference at `offset` is.
fn classify(program: &Program<'_>, content: &str, offset: usize) -> Found {
    let at = offset as u32;
    let in_comment = program.trivia.iter().any(|trivia| {
        trivia.kind.is_comment() && trivia.span.start.offset <= at && at < trivia.span.end.offset
    });
    if in_comment {
        return Found::Ignored;
    }
    let on = |span: mago_span::Span| span.start.offset <= at && at < span.end.offset;
    innermost_at(program, at, |node| match node {
        Node::Use(_) => Some(Found::Ignored),
        Node::Function(_) | Node::Method(_) => {
            let function = FunctionLike::of(node)?;
            let decl = Declaration::of(program, content, function)?;
            let name_end = decl.name_start + decl.name.len();
            (decl.name_start <= offset && offset < name_end).then_some(Found::Declaration(decl))
        }
        Node::FunctionCall(call) if on(call.function.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        Node::MethodCall(call) if on(call.method.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        Node::NullSafeMethodCall(call) if on(call.method.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        Node::StaticMethodCall(call) if on(call.method.span()) => {
            Some(Found::Call(CallSite::of(&call.argument_list)))
        }
        // `new Foo` without parentheses passes nothing to remove.
        Node::Instantiation(new) if on(new.class.span()) => Some(
            new.argument_list
                .as_ref()
                .map_or(Found::Ignored, |list| Found::Call(CallSite::of(list))),
        ),
        Node::Attribute(attribute) if on(attribute.name.span()) => {
            Some(match &attribute.argument_list {
                Some(list) => CallSite::of_partial(list).map_or(Found::Unhandled, Found::Call),
                None => Found::Ignored,
            })
        }
        Node::FunctionPartialApplication(p) if on(p.function.span()) => Some(Found::Unhandled),
        Node::MethodPartialApplication(p) if on(p.method.span()) => Some(Found::Unhandled),
        Node::StaticMethodPartialApplication(p) if on(p.method.span()) => Some(Found::Unhandled),
        _ => None,
    })
    .unwrap_or(Found::Unhandled)
}
