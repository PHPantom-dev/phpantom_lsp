//! Reading a call of a named function or method into a [`CallSite`].

use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::plan::*;
use crate::atom::bytes_to_str;

/// Where the cursor is, if it is on the name of a call.
pub(super) fn call_name_at(program: &Program<'_>, offset: u32) -> Option<Span> {
    let path = path_at(program, offset);
    (0..path.len())
        .rev()
        .find_map(|i| call_name(path[i]).filter(|(s, e)| *s <= offset && offset <= *e))
        .map(|(start, end)| (start as usize, end as usize))
}

/// The span of the name a call of a named function or method calls.
fn call_name(node: Node<'_, '_>) -> Option<(u32, u32)> {
    let span = match node {
        Node::FunctionCall(call) => match call.function {
            Expression::Identifier(id) => id.span(),
            _ => return None,
        },
        Node::MethodCall(call) => match &call.method {
            ClassLikeMemberSelector::Identifier(id) => id.span,
            _ => return None,
        },
        Node::NullSafeMethodCall(call) => match &call.method {
            ClassLikeMemberSelector::Identifier(id) => id.span,
            _ => return None,
        },
        Node::StaticMethodCall(call) => match &call.method {
            ClassLikeMemberSelector::Identifier(id) => id.span,
            _ => return None,
        },
        _ => return None,
    };
    Some((span.start.offset, span.end.offset))
}

impl CallSite {
    /// The call whose name starts at `name_start`.
    pub(super) fn at(program: &Program<'_>, content: &str, name_start: usize) -> Option<Self> {
        let path = path_at(program, name_start as u32);
        let ci = (0..path.len())
            .rev()
            .find(|&i| call_name(path[i]).is_some_and(|(s, _)| s as usize == name_start))?;
        let call = path[ci];
        let (receiver, is_method, list) = match call {
            Node::FunctionCall(call) => {
                let Expression::Identifier(_) = call.function else {
                    return None;
                };
                (Receiver::None, false, &call.argument_list)
            }
            Node::MethodCall(call) => {
                let ClassLikeMemberSelector::Identifier(_) = &call.method else {
                    return None;
                };
                let receiver = match call.object {
                    Expression::Variable(Variable::Direct(v)) if v.name == b"$this" => {
                        Receiver::This
                    }
                    Expression::Variable(Variable::Direct(v)) => {
                        Receiver::Variable(bytes_to_str(v.name).trim_start_matches('$').to_string())
                    }
                    _ => Receiver::Other,
                };
                (receiver, true, &call.argument_list)
            }
            Node::NullSafeMethodCall(call) => {
                let ClassLikeMemberSelector::Identifier(_) = &call.method else {
                    return None;
                };
                (Receiver::Other, true, &call.argument_list)
            }
            Node::StaticMethodCall(call) => {
                let ClassLikeMemberSelector::Identifier(_) = &call.method else {
                    return None;
                };
                let receiver = match call.class {
                    Expression::Self_(_) | Expression::Parent(_) => Receiver::This,
                    Expression::Static(_) => Receiver::LateStatic,
                    Expression::Identifier(_) => Receiver::Class,
                    _ => Receiver::Other,
                };
                (receiver, true, &call.argument_list)
            }
            _ => return None,
        };
        let args = list
            .arguments
            .iter()
            .map(|argument| {
                let (value, name, unpack) = match argument {
                    Argument::Positional(p) => (p.value, None, p.ellipsis.is_some()),
                    Argument::Named(n) => {
                        (n.value, Some(bytes_to_str(n.name.value).to_string()), false)
                    }
                };
                CallArg {
                    value: span_of(value.span()),
                    name,
                    unpack,
                    stable: is_stable(value),
                    atomic: is_atomic(value),
                    low: is_low(value),
                    plain_variable: matches!(value, Expression::Variable(Variable::Direct(_))),
                    constant: matches!(
                        value,
                        Expression::Literal(_)
                            | Expression::ConstantAccess(_)
                            | Expression::Access(Access::ClassConstant(_))
                    ),
                }
            })
            .collect();

        let call_span = span_of(call.span());
        let statement_list = |s: usize| s >= 1 && holds_statement_list(path[s - 1]);
        let statement_above =
            |k: usize| parent_of(&path, k).filter(|&s| matches!(path[s], Node::Statement(_)));
        let p = parent_of(&path, ci)?;
        let context = match path[p] {
            Node::ExpressionStatement(_) if statement_above(p).is_some() => {
                let s = statement_above(p)?;
                Context::Statement {
                    statement: span_of(path[s].span()),
                    in_list: statement_list(s),
                }
            }
            Node::Return(_) if statement_above(p).is_some() => {
                let s = statement_above(p)?;
                Context::Return {
                    statement: span_of(path[s].span()),
                    in_list: statement_list(s),
                }
            }
            Node::Assignment(assignment)
                if assignment.operator.is_assign()
                    && span_of(assignment.rhs.span()) == call_span
                    && matches!(
                        assignment.lhs,
                        Expression::Variable(Variable::Direct(v)) if v.name != b"$this"
                    )
                    && parent_of(&path, p)
                        .is_some_and(|q| matches!(path[q], Node::ExpressionStatement(_)))
                    && parent_of(&path, p).and_then(statement_above).is_some() =>
            {
                let s = parent_of(&path, p).and_then(statement_above)?;
                Context::Assign {
                    statement: span_of(path[s].span()),
                    in_list: statement_list(s),
                    lhs: span_of(assignment.lhs.span()),
                }
            }
            parent => {
                let slot = slot_in(parent, call_span);
                let anchor = (0..ci)
                    .rev()
                    .find(|&s| matches!(path[s], Node::Statement(_)))
                    .filter(|&s| statement_list(s) && runs_once(&path, s, ci));
                let effects_before = anchor.is_some_and(|s| {
                    let mut found = false;
                    visit(path[s], &mut |node| {
                        let span = node.span();
                        if span.start.offset as usize >= call_span.0 {
                            return false;
                        }
                        if span.end.offset as usize <= call_span.0 && has_effect(node) {
                            found = true;
                        }
                        !found
                    });
                    found
                });
                Context::Expression {
                    slot,
                    anchor: anchor.map(|s| path[s].span().start.offset as usize),
                    effects_before,
                }
            }
        };

        // The variables of the scope the call is in: the function it is in,
        // or the whole file at the top level.
        let scope = (0..ci)
            .rev()
            .find(|&k| {
                matches!(
                    path[k],
                    Node::Function(_) | Node::Method(_) | Node::Closure(_)
                )
            })
            .map_or((0, content.len()), |k| span_of(path[k].span()));
        let mut taken = variables_in(content, scope);
        taken.insert("this".to_string());

        Some(Self {
            span: call_span,
            polymorphic: matches!(call, Node::MethodCall(_) | Node::NullSafeMethodCall(_))
                || receiver == Receiver::LateStatic,
            receiver,
            is_method,
            args,
            context,
            taken,
        })
    }

    /// The offset of the statement the call is in, if it stands alone in one.
    pub(super) fn statement(&self) -> Option<(Span, bool)> {
        match &self.context {
            Context::Statement { statement, in_list }
            | Context::Return { statement, in_list }
            | Context::Assign {
                statement, in_list, ..
            } => Some((*statement, *in_list)),
            Context::Expression { .. } => None,
        }
    }
}
