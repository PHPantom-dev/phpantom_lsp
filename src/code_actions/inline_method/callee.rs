//! Reading a function or method declaration into a [`Callee`].

use std::collections::HashSet;

use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::plan::*;
use crate::atom::bytes_to_str;
use crate::code_actions::cursor_context::{FunctionLike, innermost_at};
use crate::scope_collector::{AccessKind, AccessRole, ByRefResolver, FrameKind, ScopeMap};

/// What a nested node is inside of, while walking a body.
#[derive(Debug, Clone, Copy, Default)]
struct Nesting {
    /// In a closure or arrow function.
    function: bool,
    /// In a closure, which does not see the enclosing variables.
    closure: bool,
}

impl Callee {
    /// Read the function or method whose name starts at `name_start`.
    pub(super) fn analyse(
        program: &Program<'_>,
        content: &str,
        name_start: usize,
        resolver: Option<ByRefResolver<'_>>,
    ) -> Result<Self, String> {
        let at = name_start as u32;
        let mut class: Option<(String, bool, bool)> = None;
        let function = innermost_at(program, at, |node| {
            match node {
                Node::Class(c) => {
                    let is_final = c.modifiers.iter().any(|m| m.is_final());
                    class = Some((bytes_to_str(c.name.value).to_string(), is_final, false));
                }
                Node::Enum(e) => {
                    class = Some((bytes_to_str(e.name.value).to_string(), true, false))
                }
                Node::Trait(_) | Node::Interface(_) | Node::AnonymousClass(_) => {
                    class = Some((String::new(), false, true));
                }
                _ => {}
            }
            let function = FunctionLike::of(node)?;
            let name = match function {
                FunctionLike::Function(f) => f.name.span,
                FunctionLike::Method(m) => m.name.span,
                _ => return None,
            };
            (name.start.offset == at).then_some(function)
        })
        .ok_or("the declaration changed")?;

        let (name, by_ref, method) = match function {
            FunctionLike::Function(f) => (f.name.value, f.ampersand.is_some(), None),
            FunctionLike::Method(m) => {
                let (class_name, class_final, unsupported) =
                    class.clone().ok_or("the declaration changed")?;
                if unsupported {
                    return Err("only methods of a class or an enum can be inlined".into());
                }
                (
                    m.name.value,
                    m.ampersand.is_some(),
                    Some(MethodFacts {
                        is_static: m.modifiers.iter().any(|x| x.is_static()),
                        sealed: class_final
                            || m.modifiers.iter().any(|x| x.is_private() || x.is_final()),
                        class_name,
                    }),
                )
            }
            _ => return Err("the declaration changed".into()),
        };
        let name = bytes_to_str(name).to_string();
        if method.is_some() && name.starts_with("__") {
            return Err(format!("`{name}()` is a magic method"));
        }
        if by_ref {
            return Err(format!("`{name}()` returns by reference"));
        }
        let block = function
            .body()
            .ok_or_else(|| format!("`{name}()` has no body"))?;
        let statements = block.statements.as_slice();

        let list = function.parameter_list();
        if list
            .parameters
            .iter()
            .any(|p| p.ampersand.is_some() || p.ellipsis.is_some())
        {
            return Err(format!(
                "`{name}()` takes a parameter by reference or a variadic one"
            ));
        }
        let params: Vec<Param> = list
            .parameters
            .iter()
            .map(|p| Param {
                name: bytes_to_str(p.variable.name)
                    .trim_start_matches('$')
                    .to_string(),
                default: p.default_value.as_ref().map(|d| span_of(d.value.span())),
                default_atomic: p.default_value.as_ref().is_none_or(|d| is_atomic(d.value)),
            })
            .collect();

        // What the body does.
        let lower_name = name.to_ascii_lowercase();
        let is_method = method.is_some();
        let mut refusal: Option<String> = None;
        let mut refuse = |reason: &str| {
            refusal.get_or_insert_with(|| reason.to_string());
        };
        let mut returns: Vec<Span> = Vec::new();
        let mut this_uses: Vec<(usize, bool)> = Vec::new();
        let mut this_members: Vec<String> = Vec::new();
        let mut this_dynamic = false;
        let mut uses_class = false;
        let mut file_bound = false;
        let mut names: Vec<NameRef> = Vec::new();
        let mut named: HashSet<usize> = HashSet::new();
        let mut strings: Vec<Span> = Vec::new();
        let mut isset_spans: Vec<Span> = Vec::new();

        let mut on_node = |node: Node<'_, '_>, nesting: Nesting| match node {
            Node::Return(r) if !nesting.function => returns.push(span_of(r.span())),
            Node::Yield(_) | Node::YieldFrom(_) | Node::YieldValue(_) | Node::YieldPair(_)
                if !nesting.function =>
            {
                refuse("it is a generator");
            }
            Node::Static(_) if !nesting.function => refuse("it declares a static variable"),
            Node::Global(_) => refuse("it declares a global variable"),
            Node::Goto(_) | Node::Label(_) => refuse("it uses `goto`"),
            Node::Function(_)
            | Node::Class(_)
            | Node::Interface(_)
            | Node::Trait(_)
            | Node::Enum(_)
            | Node::AnonymousClass(_) => refuse("it declares a function or class"),
            Node::FunctionCall(call) => {
                if let Expression::Identifier(id) = call.function {
                    let text = bytes_to_str(id.value());
                    let short = text
                        .rsplit('\\')
                        .next()
                        .unwrap_or(text)
                        .to_ascii_lowercase();
                    if matches!(
                        short.as_str(),
                        "func_get_args" | "func_get_arg" | "func_num_args"
                    ) {
                        refuse("it reads its arguments by position");
                    }
                    if !is_method && short == lower_name {
                        refuse("it is recursive");
                    }
                    let span = span_of(id.span());
                    named.insert(span.0);
                    names.push(NameRef {
                        span,
                        text: text.to_string(),
                        kind: NameKind::Function,
                    });
                }
            }
            Node::ConstantAccess(constant) => {
                let span = span_of(constant.name.span());
                named.insert(span.0);
                names.push(NameRef {
                    span,
                    text: bytes_to_str(constant.name.value()).to_string(),
                    kind: NameKind::Constant,
                });
            }
            Node::Identifier(id) => {
                let span = span_of(id.span());
                if !named.contains(&span.0) {
                    names.push(NameRef {
                        span,
                        text: bytes_to_str(id.value()).to_string(),
                        kind: NameKind::Class,
                    });
                }
            }
            Node::MethodCall(call) => {
                recursive_member(is_method, &lower_name, &call.method, &mut refuse);
                match this_member(call.object, &call.method) {
                    Some(Some(member)) => this_members.push(member),
                    Some(None) => this_dynamic = true,
                    None => {}
                }
            }
            Node::NullSafeMethodCall(call) => {
                recursive_member(is_method, &lower_name, &call.method, &mut refuse);
                match this_member(call.object, &call.method) {
                    Some(Some(member)) => this_members.push(member),
                    Some(None) => this_dynamic = true,
                    None => {}
                }
            }
            Node::StaticMethodCall(call) => {
                recursive_member(is_method, &lower_name, &call.method, &mut refuse);
                if is_this(call.class) {
                    this_dynamic = true;
                }
            }
            Node::PropertyAccess(access) => match this_member(access.object, &access.property) {
                Some(Some(member)) => this_members.push(member),
                Some(None) => this_dynamic = true,
                None => {}
            },
            Node::NullSafePropertyAccess(access) => {
                match this_member(access.object, &access.property) {
                    Some(Some(member)) => this_members.push(member),
                    Some(None) => this_dynamic = true,
                    None => {}
                }
            }
            Node::ClassConstantAccess(access) if is_this(access.class) => {
                this_dynamic = true;
            }
            Node::StaticPropertyAccess(access) if is_this(access.class) => {
                this_dynamic = true;
            }
            Node::Expression(Expression::Static(_)) => refuse("it uses `static::`"),
            Node::Expression(Expression::Self_(_) | Expression::Parent(_)) => {
                uses_class = true;
            }
            Node::Hint(Hint::Static(_)) => refuse("it uses `static`"),
            Node::Hint(Hint::Self_(_) | Hint::Parent(_)) => uses_class = true,
            Node::MagicConstant(constant) => match constant {
                MagicConstant::Class(_) => uses_class = true,
                MagicConstant::File(_)
                | MagicConstant::Directory(_)
                | MagicConstant::Namespace(_) => file_bound = true,
                _ => refuse("it reads a magic constant that names where it is"),
            },
            Node::DirectVariable(variable) if variable.name == b"$this" => {
                this_uses.push((variable.span.start.offset as usize, nesting.closure));
            }
            Node::CompositeString(string) => strings.push(span_of(string.span())),
            Node::Literal(Literal::String(string)) => strings.push(span_of(string.span())),
            Node::IssetConstruct(isset) => isset_spans.push(span_of(isset.span())),
            Node::EmptyConstruct(empty) => isset_spans.push(span_of(empty.span())),
            Node::Unset(unset) => isset_spans.push(span_of(unset.span())),
            _ => {}
        };
        for statement in statements {
            walk_body(Node::Statement(statement), Nesting::default(), &mut on_node);
        }
        // A default's names are written in the declaring file too.
        for parameter in list.parameters.iter() {
            if let Some(default) = &parameter.default_value {
                walk_body(
                    Node::Expression(default.value),
                    Nesting::default(),
                    &mut on_node,
                );
            }
        }
        if let Some(reason) = refusal {
            return Err(reason);
        }

        let shape = match statements {
            [] => Shape::Void { rest: None },
            [.., last] => {
                let rest_of = |stmts: &[Statement<'_>]| match (stmts.first(), stmts.last()) {
                    (Some(first), Some(last)) => Some((
                        first.span().start.offset as usize,
                        last.span().end.offset as usize,
                    )),
                    _ => None,
                };
                let all_but_last = &statements[..statements.len() - 1];
                match (returns.as_slice(), last) {
                    ([], _) => Shape::Void {
                        rest: rest_of(statements),
                    },
                    ([only], Statement::Return(r)) if *only == span_of(r.span()) => match r.value {
                        Some(value) => Shape::Tail {
                            rest: rest_of(all_but_last),
                            value: span_of(value.span()),
                            atomic: is_atomic(value),
                            low: is_low(value),
                            stable: is_stable(value),
                        },
                        None => Shape::Void {
                            rest: rest_of(all_but_last),
                        },
                    },
                    _ => return Err(format!("`{name}()` returns from more than one place")),
                }
            }
        };

        // The body's variables.
        let body_start = block.left_brace.start.offset;
        let body_end = block.right_brace.end.offset;
        let kind = if is_method {
            FrameKind::Method
        } else {
            FrameKind::Function
        };
        let scope = crate::scope_collector::collect_function_scope_with_kind_and_resolver(
            list,
            crate::scope_collector::ScopeBody::Statements(statements),
            body_start,
            body_end,
            kind,
            resolver,
            method.as_ref().map(|m| m.class_name.clone()),
        );
        if !scope.dynamic_scope_accesses.is_empty() {
            return Err(format!(
                "`{name}()` reads its variables by name (`compact()`, `extract()`, `$$name`)"
            ));
        }
        let frame = scope
            .frames
            .iter()
            .find(|f| f.start == body_start && f.kind == kind)
            .ok_or("the declaration changed")?;
        let mut seen_names: Vec<&str> = Vec::new();
        for access in &scope.accesses {
            if access.name != "$this" && !seen_names.contains(&access.name.as_str()) {
                seen_names.push(&access.name);
            }
        }
        let mut vars: Vec<VarUse> = Vec::new();
        let mut locals: Vec<String> = Vec::new();
        for dollar_name in seen_names {
            let mut group = Vec::new();
            binding_group(&scope, frame, dollar_name, false, &mut group);
            if group.is_empty() {
                continue;
            }
            let bare = dollar_name.trim_start_matches('$').to_string();
            if !params.iter().any(|p| p.name == bare) && !locals.contains(&bare) {
                locals.push(bare.clone());
            }
            for (offset, kind, role, in_closure) in group {
                let within = |spans: &[Span]| spans.iter().any(|s| s.0 <= offset && offset < s.1);
                let slot = {
                    let path = path_at(program, offset as u32);
                    let j = (0..path.len())
                        .rev()
                        .find(|&j| matches!(path[j], Node::Expression(Expression::Variable(_))));
                    match j.and_then(|j| parent_of(&path, j).map(|p| (j, p))) {
                        Some((j, p)) => slot_in(path[p], span_of(path[j].span())),
                        None => Slot::default(),
                    }
                };
                vars.push(VarUse {
                    offset,
                    name: bare.clone(),
                    plain_read: kind == AccessKind::Read && role == AccessRole::Expression,
                    in_closure: in_closure || role == AccessRole::ClosureUse,
                    in_string: within(&strings),
                    in_isset: within(&isset_spans),
                    slot,
                });
            }
        }

        let whole = function.span();
        let start = crate::code_actions::FunctionDocblock::of(program, content, whole)
            .docblock
            .map_or(whole.start.offset as usize, |doc| doc.start);
        let indent = statements
            .first()
            .map(|s| line_indent(content, s.span().start.offset as usize).to_string())
            .unwrap_or_default();
        Ok(Self {
            name,
            name_start,
            whole: (
                start.min(whole.start.offset as usize),
                whole.end.offset as usize,
            ),
            method,
            params,
            shape,
            vars,
            locals,
            this_uses,
            this_members,
            this_dynamic,
            uses_class,
            file_bound,
            has_references: !scope.reference_bindings.is_empty(),
            names,
            strings,
            indent,
        })
    }

    pub(super) fn is_method(&self) -> bool {
        self.method.is_some()
    }

    pub(super) fn uses_this(&self) -> bool {
        !self.this_uses.is_empty()
    }
}

/// The member `object->selector` reaches, when `object` is `$this`:
/// `Some(None)` for a member named by an expression.
fn this_member(
    object: &Expression<'_>,
    selector: &ClassLikeMemberSelector<'_>,
) -> Option<Option<String>> {
    if !matches!(object, Expression::Variable(Variable::Direct(v)) if v.name == b"$this") {
        return None;
    }
    Some(match selector {
        ClassLikeMemberSelector::Identifier(id) => Some(bytes_to_str(id.value).to_string()),
        _ => None,
    })
}

fn is_this(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::Variable(Variable::Direct(v)) if v.name == b"$this")
}

/// Refuse a method whose body calls a method of its own name, which may
/// be itself.
fn recursive_member(
    is_method: bool,
    lower_name: &str,
    selector: &ClassLikeMemberSelector<'_>,
    refuse: &mut impl FnMut(&str),
) {
    if let ClassLikeMemberSelector::Identifier(id) = selector
        && is_method
        && bytes_to_str(id.value).eq_ignore_ascii_case(lower_name)
    {
        refuse("it is recursive");
    }
}

/// Walk a body, telling `f` which closures each node is in.
fn walk_body<'ast, 'arena>(
    node: Node<'ast, 'arena>,
    nesting: Nesting,
    f: &mut impl FnMut(Node<'ast, 'arena>, Nesting),
) {
    f(node, nesting);
    let inner = match node {
        Node::Closure(closure) => Nesting {
            function: true,
            closure: closure.r#static.is_none() || nesting.closure,
        },
        Node::ArrowFunction(_) => Nesting {
            function: true,
            ..nesting
        },
        _ => nesting,
    };
    node.visit_children(|child| walk_body(child, inner, f));
}

/// The occurrences of `name` that are the variable of `frame`: its own,
/// those in arrow functions that don't declare a parameter of that name,
/// and those in closures that capture it.  Each with its offset, access,
/// role, and whether it is in a closure.
fn binding_group(
    scope: &ScopeMap,
    frame: &crate::scope_collector::Frame,
    name: &str,
    in_closure: bool,
    out: &mut Vec<(usize, AccessKind, AccessRole, bool)>,
) {
    for access in &scope.accesses {
        if access.name == name
            && scope.frame_owns(frame, access.offset)
            && !matches!(
                access.role,
                AccessRole::Parameter | AccessRole::ClosureCapture
            )
        {
            out.push((access.offset as usize, access.kind, access.role, in_closure));
        }
    }
    for child in scope.child_frames(frame) {
        match child.kind {
            FrameKind::ArrowFunction if !child.parameters.iter().any(|p| p == name) => {
                binding_group(scope, child, name, in_closure, out);
            }
            FrameKind::Closure
                if scope.closure_use_lists.iter().any(|list| {
                    list.frame_start == child.start && list.items.iter().any(|i| i.name == name)
                }) =>
            {
                binding_group(scope, child, name, true, out);
            }
            _ => {}
        }
    }
}
