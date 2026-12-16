//! The syntax side of inlining a call: what the callee's body is, how the
//! call stands in the caller, and the text that replaces it.
//!
//! [`Callee::analyse`] reads a declaration once into owned facts, and
//! [`CallSite::at`] reads a call the same way, so a call in another file
//! can be planned without holding two parsed programs at once.  [`plan`]
//! puts them together; the checks that need the backend (overrides,
//! visibility, how a name reads in the caller's file) are made by the
//! caller and handed in.

use std::collections::HashSet;

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::code_actions::cursor_context::innermost_at;

/// A byte range `[start, end)`.
pub(super) type Span = (usize, usize);

pub(super) fn span_of(span: mago_span::Span) -> Span {
    (span.start.offset as usize, span.end.offset as usize)
}

/// What kind of symbol a name in the body refers to, which decides how it
/// resolves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NameKind {
    Class,
    Function,
    Constant,
}

/// A class, function, or constant name written in the body or a default.
#[derive(Debug, Clone)]
pub(super) struct NameRef {
    pub(super) span: Span,
    pub(super) text: String,
    pub(super) kind: NameKind,
}

/// A parameter of the callee.
#[derive(Debug, Clone)]
pub(super) struct Param {
    /// Without its `$`.
    pub(super) name: String,
    /// The default value's span.
    pub(super) default: Option<Span>,
    /// Whether the default value needs parentheses where an expression of
    /// any precedence cannot stand.
    pub(super) default_atomic: bool,
}

/// What the body evaluates to.
#[derive(Debug, Clone, Copy)]
pub(super) enum Shape {
    /// Statements (maybe none) and a final `return value;`.
    Tail {
        rest: Option<Span>,
        value: Span,
        atomic: bool,
        low: bool,
        /// Leaving the value out changes nothing.
        stable: bool,
    },
    /// Statements and no value: no `return`, or a final bare `return;`.
    Void { rest: Option<Span> },
}

/// Where an expression stands: whether any expression can take its place
/// as written, and whether it is already in parentheses.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Slot {
    pub(super) safe: bool,
    pub(super) parenthesized: bool,
}

impl Slot {
    /// Whether `value` needs parentheses here.
    fn needs_parens(self, atomic: bool, low: bool) -> bool {
        !atomic && (!self.safe || (low && !self.parenthesized))
    }
}

/// An occurrence of a variable of the callee's scope.
#[derive(Debug, Clone)]
pub(super) struct VarUse {
    pub(super) offset: usize,
    /// Without its `$`.
    pub(super) name: String,
    /// A plain read in an expression position.
    pub(super) plain_read: bool,
    /// In a closure's `use` list or body, where only a variable can stand.
    pub(super) in_closure: bool,
    /// Interpolated in a string.
    pub(super) in_string: bool,
    /// An operand of `isset()`, `empty()` or `unset()`.
    pub(super) in_isset: bool,
    pub(super) slot: Slot,
}

/// Facts about the method a callee is, and its class.
#[derive(Debug, Clone)]
pub(super) struct MethodFacts {
    pub(super) is_static: bool,
    /// Private or final, or in a final class or an enum: no subclass can
    /// override it.
    pub(super) sealed: bool,
    /// The class it is declared in, as written in its declaration.
    pub(super) class_name: String,
}

/// A function or method declaration, read for inlining.
#[derive(Debug, Clone)]
pub(super) struct Callee {
    pub(super) name: String,
    pub(super) name_start: usize,
    /// The declaration with its docblock and attributes.
    pub(super) whole: Span,
    pub(super) method: Option<MethodFacts>,
    pub(super) params: Vec<Param>,
    pub(super) shape: Shape,
    pub(super) vars: Vec<VarUse>,
    /// The body's own variables, without their `$`.
    pub(super) locals: Vec<String>,
    /// Each `$this`, and whether it is in a closure.
    pub(super) this_uses: Vec<(usize, bool)>,
    /// The members the body reaches through `$this->`.
    pub(super) this_members: Vec<String>,
    /// `$this` used other than as a receiver of a named member.
    pub(super) this_dynamic: bool,
    /// `self::`, `parent::` or `__CLASS__`: only means the same in the
    /// declaring class.
    pub(super) uses_class: bool,
    /// `__FILE__`, `__DIR__` or `__NAMESPACE__`: only means the same in
    /// the declaring file.
    pub(super) file_bound: bool,
    /// A `&` binding in the body, which can alias an argument.
    pub(super) has_references: bool,
    pub(super) names: Vec<NameRef>,
    /// String literals, whose lines are not re-indented.
    pub(super) strings: Vec<Span>,
    /// The indentation of the body's statements.
    pub(super) indent: String,
}

/// How a call stands in its statement.
#[derive(Debug, Clone)]
pub(super) enum Context {
    /// `name(…);`
    Statement { statement: Span, in_list: bool },
    /// `$x = name(…);`, with the span of `$x`.
    Assign {
        statement: Span,
        in_list: bool,
        lhs: Span,
    },
    /// `return name(…);`
    Return { statement: Span, in_list: bool },
    /// Anywhere else in an expression.  `anchor` is the statement a local
    /// can be assigned before, when the call runs exactly once each time
    /// that statement does.
    Expression {
        slot: Slot,
        anchor: Option<usize>,
        /// Something with a side effect runs before the call in the anchor
        /// statement, so assigning an argument first would reorder them.
        effects_before: bool,
    },
}

/// How the call reaches the callee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Receiver {
    /// A function call.
    None,
    /// `$this->name()`, or `self::`/`static::`/`parent::name()`.
    This,
    /// `self::` or `parent::` in a static method, or `Foo::name()`.
    Class,
    /// `static::name()`.
    LateStatic,
    /// `$var->name()`, without its `$`.
    Variable(String),
    /// A receiver that has to be evaluated, or `?->`.
    Other,
}

/// An argument of the call.
#[derive(Debug, Clone)]
pub(super) struct CallArg {
    pub(super) value: Span,
    pub(super) name: Option<String>,
    pub(super) unpack: bool,
    pub(super) stable: bool,
    pub(super) atomic: bool,
    pub(super) low: bool,
    pub(super) plain_variable: bool,
    pub(super) constant: bool,
}

/// A call of a named function or method.
#[derive(Debug, Clone)]
pub(super) struct CallSite {
    pub(super) span: Span,
    pub(super) receiver: Receiver,
    pub(super) is_method: bool,
    /// Which method it calls depends on the receiver's runtime class.
    pub(super) polymorphic: bool,
    pub(super) args: Vec<CallArg>,
    pub(super) context: Context,
    /// The variables of the caller's scope, without their `$`.
    pub(super) taken: HashSet<String>,
}

/// A replacement in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ByteEdit {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) text: String,
}

// ─── Expression facts ───────────────────────────────────────────────────────

/// Evaluating it twice, or later, gives the same value and does nothing
/// else, as long as the variables it reads keep their values.
pub(super) fn is_stable(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Literal(_)
        | Expression::Variable(Variable::Direct(_))
        | Expression::ConstantAccess(_)
        | Expression::Access(Access::ClassConstant(_)) => true,
        Expression::Parenthesized(inner) => is_stable(inner.expression),
        Expression::Array(array) => array.elements.iter().all(stable_element),
        Expression::LegacyArray(array) => array.elements.iter().all(stable_element),
        Expression::ArrayAccess(access) => is_stable(access.array) && is_stable(access.index),
        Expression::UnaryPrefix(unary) => {
            !unary.operator.is_increment_or_decrement()
                && !unary.operator.is_reference()
                && is_stable(unary.operand)
        }
        Expression::Binary(binary) => is_stable(binary.lhs) && is_stable(binary.rhs),
        Expression::Conditional(conditional) => {
            is_stable(conditional.condition)
                && conditional.then.is_none_or(is_stable)
                && is_stable(conditional.r#else)
        }
        _ => false,
    }
}

fn stable_element(element: &ArrayElement<'_>) -> bool {
    match element {
        ArrayElement::KeyValue(element) => is_stable(element.key) && is_stable(element.value),
        ArrayElement::Value(element) => is_stable(element.value),
        _ => false,
    }
}

/// Binds tighter than any operator around it.
pub(super) fn is_atomic(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Literal(_)
            | Expression::CompositeString(_)
            | Expression::Variable(_)
            | Expression::ConstantAccess(_)
            | Expression::Identifier(_)
            | Expression::MagicConstant(_)
            | Expression::Access(_)
            | Expression::ArrayAccess(_)
            | Expression::Call(_)
            | Expression::Array(_)
            | Expression::LegacyArray(_)
            | Expression::Parenthesized(_)
    )
}

/// Binds looser than `=`, so it needs parentheses even where a whole
/// expression stands.
pub(super) fn is_low(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::Binary(binary) if binary.operator.is_low_precedence())
        || matches!(expr, Expression::Assignment(_) | Expression::Yield(_))
}

/// Whether running `node` can do something besides produce a value.
pub(super) fn has_effect(node: Node<'_, '_>) -> bool {
    match node {
        Node::Call(_)
        | Node::Instantiation(_)
        | Node::Assignment(_)
        | Node::UnaryPostfix(_)
        | Node::Yield(_)
        | Node::Throw(_)
        | Node::Clone(_)
        | Node::Pipe(_)
        | Node::IncludeConstruct(_)
        | Node::IncludeOnceConstruct(_)
        | Node::RequireConstruct(_)
        | Node::RequireOnceConstruct(_)
        | Node::EvalConstruct(_)
        | Node::PrintConstruct(_)
        | Node::ExitConstruct(_)
        | Node::DieConstruct(_) => true,
        Node::UnaryPrefix(unary) => unary.operator.is_increment_or_decrement(),
        _ => false,
    }
}

// ─── Tree helpers ───────────────────────────────────────────────────────────

/// The nodes from the root down to the innermost one holding `offset`.
pub(super) fn path_at<'ast, 'arena>(
    program: &'ast Program<'arena>,
    offset: u32,
) -> Vec<Node<'ast, 'arena>> {
    let mut path = Vec::new();
    innermost_at(program, offset, |node| {
        path.push(node);
        None::<()>
    });
    path
}

/// The nearest node above `path[i]` that is not an `Expression` or `Call`
/// wrapper.
pub(super) fn parent_of(path: &[Node<'_, '_>], i: usize) -> Option<usize> {
    (0..i)
        .rev()
        .find(|&k| !matches!(path[k], Node::Expression(_) | Node::Call(_)))
}

/// How an expression spanning `target` stands in `parent`.
pub(super) fn slot_in(parent: Node<'_, '_>, target: Span) -> Slot {
    let safe = match parent {
        Node::PositionalArgument(_)
        | Node::NamedArgument(_)
        | Node::ValueArrayElement(_)
        | Node::KeyValueArrayElement(_)
        | Node::Return(_)
        | Node::Echo(_)
        | Node::ExpressionStatement(_)
        | Node::Parenthesized(_) => true,
        Node::Assignment(assignment) => span_of(assignment.rhs.span()) == target,
        _ => false,
    };
    Slot {
        safe,
        parenthesized: matches!(parent, Node::Parenthesized(_)),
    }
}

/// Whether `node` holds a list of statements, so one statement in it can
/// become several.
pub(super) fn holds_statement_list(node: Node<'_, '_>) -> bool {
    matches!(
        node,
        Node::Block(_)
            | Node::Program(_)
            | Node::Namespace(_)
            | Node::NamespaceImplicitBody(_)
            | Node::SwitchExpressionCase(_)
            | Node::SwitchDefaultCase(_)
            | Node::IfColonDelimitedBody(_)
            | Node::IfColonDelimitedBodyElseIfClause(_)
            | Node::IfColonDelimitedBodyElseClause(_)
            | Node::WhileColonDelimitedBody(_)
            | Node::ForColonDelimitedBody(_)
            | Node::ForeachColonDelimitedBody(_)
            | Node::DeclareColonDelimitedBody(_)
    )
}

/// Whether the expression at `path[to]` runs exactly once each time the
/// statement at `path[from]` does: not in a loop, a branch, the right of
/// `&&`/`||`/`??`, a ternary or `match` arm, or a function body.
pub(super) fn runs_once(path: &[Node<'_, '_>], from: usize, to: usize) -> bool {
    let target = path[to].span();
    let within = |expr: &Expression<'_>| {
        let span = expr.span();
        span.start.offset <= target.start.offset && target.end.offset <= span.end.offset
    };
    path[from..to].iter().all(|node| match node {
        Node::If(node) => within(node.condition),
        Node::Switch(node) => within(node.expression),
        Node::Foreach(node) => within(node.expression),
        Node::For(node) => node.initializations.iter().any(|e| within(e)),
        Node::While(_) | Node::DoWhile(_) => false,
        Node::Try(_) => false,
        Node::Binary(binary)
            if binary.operator.is_logical() || binary.operator.is_null_coalesce() =>
        {
            within(binary.lhs)
        }
        Node::Conditional(node) => within(node.condition),
        Node::Match(node) => within(node.expression),
        Node::Closure(_) | Node::ArrowFunction(_) | Node::Function(_) | Node::Method(_) => false,
        _ => true,
    })
}

/// Visit `node` and everything below it, pre-order.
pub(super) fn visit<'ast, 'arena>(
    node: Node<'ast, 'arena>,
    f: &mut impl FnMut(Node<'ast, 'arena>) -> bool,
) {
    if !f(node) {
        return;
    }
    node.visit_children(|child| visit(child, f));
}

/// The whitespace a line starts with, for the line holding `offset`.
pub(super) fn line_indent(text: &str, offset: usize) -> &str {
    let start = text[..offset].rfind('\n').map_or(0, |nl| nl + 1);
    let line = &text[start..];
    let width = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..width]
}

/// The line terminator `text` uses.
pub(super) fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The names `$x` spells in `text[start..end]`, without their `$`.
pub(super) fn variables_in(text: &str, (start, end): Span) -> HashSet<String> {
    let bytes = text.as_bytes();
    let mut names = HashSet::new();
    let mut i = start;
    while i < end {
        if bytes[i] == b'$' {
            let from = i + 1;
            let mut to = from;
            while to < end
                && (bytes[to].is_ascii_alphanumeric() || bytes[to] == b'_' || bytes[to] >= 0x80)
            {
                to += 1;
            }
            if to > from {
                names.insert(text[from..to].to_string());
            }
            i = to;
        } else {
            i += 1;
        }
    }
    names
}

/// `base`, or `base` with the first number that makes it free.
fn unique_name(base: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_string();
    }
    (1..)
        .map(|i| format!("{base}{i}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_default()
}

// ─── The plan ───────────────────────────────────────────────────────────────

/// What the backend found out about a call, for [`plan`].
pub(super) struct Checks<'a> {
    /// The call is made in the class that declares the callee.
    pub(super) same_class: bool,
    /// The call is made in the file that declares the callee.
    pub(super) same_file: bool,
    /// Every member the body reaches through `$this` is public.
    pub(super) this_members_public: bool,
    /// How a name of the body, or of a default, has to be written at the
    /// call; `None` when as it is.
    pub(super) qualify: &'a dyn Fn(&NameRef) -> Option<String>,
}

/// The edits that replace the call with the callee's body, in the caller's
/// text.  `introduced` collects the variables the edit adds to the
/// caller's scope, and holds those other inlines in the same file added.
pub(super) fn plan(
    callee: &Callee,
    decl_text: &str,
    call: &CallSite,
    caller_text: &str,
    checks: &Checks<'_>,
    introduced: &mut HashSet<String>,
) -> Result<Vec<ByteEdit>, String> {
    let name = &callee.name;

    // How the call reaches the callee.
    let receiver_this = match (&call.receiver, &callee.method) {
        (Receiver::None, None) => None,
        (Receiver::None, Some(_)) | (_, None) => return Err("the call changed".into()),
        (Receiver::Other, _) => {
            return Err("the call's receiver would have to be evaluated first".into());
        }
        (Receiver::LateStatic, _) => {
            return Err("the call is made through `static::`".into());
        }
        (_, Some(m)) if m.is_static => None,
        (Receiver::This, _) => None,
        (Receiver::Class, _) => {
            if callee.uses_this() {
                return Err(format!("`{name}()` uses `$this`"));
            }
            None
        }
        (Receiver::Variable(var), _) => Some(var.clone()),
    };
    if receiver_this.is_some() && callee.uses_this() {
        if callee.this_dynamic || callee.this_uses.iter().any(|(_, closure)| *closure) {
            return Err(format!(
                "`{name}()` uses `$this` in a way that cannot move to the receiver"
            ));
        }
        if !checks.same_class && !checks.this_members_public {
            return Err(format!(
                "`{name}()` uses members of `$this` the caller cannot reach"
            ));
        }
    }
    if callee.uses_class && !checks.same_class {
        return Err(format!(
            "`{name}()` uses `self`, `parent` or `__CLASS__`, which mean something else at the call"
        ));
    }
    if callee.file_bound && !checks.same_file {
        return Err(format!(
            "`{name}()` uses `__FILE__`, `__DIR__` or `__NAMESPACE__`"
        ));
    }

    // Arguments to parameters.
    let mut given: Vec<Option<&CallArg>> = vec![None; callee.params.len()];
    for (i, arg) in call.args.iter().enumerate() {
        if arg.unpack {
            return Err("the call unpacks its arguments".into());
        }
        let at = match &arg.name {
            None if i < given.len() => i,
            None => {
                return Err(format!(
                    "the call passes `{name}()` more arguments than it takes"
                ));
            }
            Some(label) => callee
                .params
                .iter()
                .position(|p| p.name == *label)
                .ok_or_else(|| format!("`{name}()` has no parameter `${label}`"))?,
        };
        if given[at].is_some() {
            return Err("the call passes a parameter twice".into());
        }
        given[at] = Some(arg);
    }
    let any_temp = given.iter().flatten().any(|arg| !arg.stable);

    // Names in use: the caller's, the body's own, and what other inlines
    // in this file introduced.
    let mut taken: HashSet<String> = call.taken.clone();
    taken.extend(introduced.iter().cloned());
    taken.extend(callee.locals.iter().cloned());
    if let Some(var) = &receiver_this {
        taken.insert(var.clone());
    }

    let mut splices: Vec<ByteEdit> = Vec::new();
    for name_ref in &callee.names {
        if let Some(text) = (checks.qualify)(name_ref) {
            splices.push(ByteEdit {
                start: name_ref.span.0,
                end: name_ref.span.1,
                text,
            });
        }
    }
    splices.sort_by_key(|s| s.start);

    // The body's own variables keep their names unless the caller uses them.
    let mut renamed: Vec<(String, String)> = Vec::new();
    for local in &callee.locals {
        if callee.params.iter().any(|p| p.name == *local) {
            continue;
        }
        let new = if call.taken.contains(local) || introduced.contains(local) {
            let new = unique_name(local, &taken);
            taken.insert(new.clone());
            new
        } else {
            local.clone()
        };
        introduced.insert(new.clone());
        renamed.push((local.clone(), new));
    }

    // Parameters: substituted, or a variable assigned first.
    let mut temps: Vec<String> = Vec::new();
    let mut substituted: Vec<(String, String, bool, bool, bool)> = Vec::new();
    for (i, param) in callee.params.iter().enumerate() {
        let uses: Vec<&VarUse> = callee
            .vars
            .iter()
            .filter(|v| v.name == param.name)
            .collect();
        let (text, stable, atomic, low, plain_variable, from_caller, constant) = match given[i] {
            Some(arg) => (
                caller_text[arg.value.0..arg.value.1].to_string(),
                arg.stable,
                arg.atomic,
                arg.low,
                arg.plain_variable,
                true,
                arg.constant,
            ),
            None => {
                let span = param
                    .default
                    .ok_or_else(|| format!("the call passes no argument for `${}`", param.name))?;
                let text = render(decl_text, span, &splices, &callee.strings, "", "", "\n");
                (text, true, param.default_atomic, false, false, false, true)
            }
        };
        let only_read = !callee.has_references
            && uses.iter().all(|u| {
                u.plain_read
                    && !u.in_closure
                    && (!u.in_isset || plain_variable)
                    && (!u.in_string || plain_variable)
            });
        // When another argument is assigned first, only a constant is
        // substituted, so the arguments still run in their order.
        let substitute = only_read && stable && !(any_temp && from_caller && !constant);
        if substitute {
            substituted.push((param.name.clone(), text, atomic, low, plain_variable));
        } else if uses.is_empty() {
            if !stable {
                temps.push(format!("{text};"));
            }
        } else {
            let new = unique_name(&param.name, &taken);
            taken.insert(new.clone());
            introduced.insert(new.clone());
            temps.push(format!("${new} = {text};"));
            renamed.push((param.name.clone(), new));
        }
    }

    for var in &callee.vars {
        let end = var.offset + 1 + var.name.len();
        if let Some((_, new)) = renamed.iter().find(|(old, _)| *old == var.name) {
            if new != &var.name {
                splices.push(ByteEdit {
                    start: var.offset,
                    end,
                    text: format!("${new}"),
                });
            }
        } else if let Some((_, text, atomic, low, _)) =
            substituted.iter().find(|(p, ..)| *p == var.name)
        {
            let text = if var.slot.needs_parens(*atomic, *low) {
                format!("({text})")
            } else {
                text.clone()
            };
            splices.push(ByteEdit {
                start: var.offset,
                end,
                text,
            });
        }
    }
    if let Some(var) = &receiver_this {
        for (offset, _) in &callee.this_uses {
            splices.push(ByteEdit {
                start: *offset,
                end: offset + "$this".len(),
                text: format!("${var}"),
            });
        }
    }
    splices.sort_by_key(|s| s.start);

    let nl = newline(caller_text);
    let (rest, value) = match callee.shape {
        Shape::Tail {
            rest,
            value,
            atomic,
            low,
            stable,
        } => (rest, Some((value, atomic, low, stable))),
        Shape::Void { rest } => (rest, None),
    };

    match &call.context {
        Context::Expression {
            slot,
            anchor,
            effects_before,
        } => {
            let Some((value, atomic, low, _)) = value else {
                return Err(format!("`{name}()` returns no value"));
            };
            if rest.is_some() {
                return Err(format!(
                    "`{name}()` runs statements before its value, and the call is inside an expression"
                ));
            }
            let indent = line_indent(caller_text, call.span.0);
            let text = render(
                decl_text,
                value,
                &splices,
                &callee.strings,
                &callee.indent,
                indent,
                nl,
            );
            let text = if slot.needs_parens(atomic, low) {
                format!("({text})")
            } else {
                text
            };
            let mut edits = Vec::new();
            if !temps.is_empty() {
                let Some(anchor) = anchor else {
                    return Err(
                        "an argument has to be assigned first, and the call does not always run"
                            .into(),
                    );
                };
                if *effects_before {
                    return Err(
                        "an argument has to be assigned first, which would run it before the code ahead of the call"
                            .into(),
                    );
                }
                let anchor_indent = line_indent(caller_text, *anchor);
                let prefix: String = temps
                    .iter()
                    .map(|temp| format!("{temp}{nl}{anchor_indent}"))
                    .collect();
                edits.push(ByteEdit {
                    start: *anchor,
                    end: *anchor,
                    text: prefix,
                });
            }
            edits.push(ByteEdit {
                start: call.span.0,
                end: call.span.1,
                text,
            });
            Ok(edits)
        }
        context => {
            let (statement, in_list) = call.statement().ok_or("the call changed")?;
            let indent = line_indent(caller_text, statement.0);
            let mut pieces = temps;
            if let Some(rest) = rest {
                pieces.push(render(
                    decl_text,
                    rest,
                    &splices,
                    &callee.strings,
                    &callee.indent,
                    indent,
                    nl,
                ));
            }
            if let Some((value, _, low, stable)) = value {
                let text = render(
                    decl_text,
                    value,
                    &splices,
                    &callee.strings,
                    &callee.indent,
                    indent,
                    nl,
                );
                match context {
                    Context::Statement { .. } => {
                        if !stable {
                            pieces.push(format!("{text};"));
                        }
                    }
                    Context::Assign { lhs, .. } => {
                        let text = if low { format!("({text})") } else { text };
                        pieces.push(format!("{} = {text};", &caller_text[lhs.0..lhs.1]));
                    }
                    Context::Return { .. } => pieces.push(format!("return {text};")),
                    Context::Expression { .. } => {}
                }
            } else if !matches!(context, Context::Statement { .. }) {
                return Err(format!("`{name}()` returns no value"));
            }
            if pieces.len() != 1 && !in_list {
                return Err("the call stands where only one statement can".into());
            }
            if pieces.is_empty() {
                let (start, end) = line_removal(caller_text, statement);
                return Ok(vec![ByteEdit {
                    start,
                    end,
                    text: String::new(),
                }]);
            }
            Ok(vec![ByteEdit {
                start: statement.0,
                end: statement.1,
                text: pieces.join(&format!("{nl}{indent}")),
            }])
        }
    }
}

/// `text[span]` with `splices` applied, its continuation lines moved from
/// `from_indent` to `to_indent`, except for lines that start inside a
/// string.
fn render(
    text: &str,
    (start, end): Span,
    splices: &[ByteEdit],
    strings: &[Span],
    from_indent: &str,
    to_indent: &str,
    newline: &str,
) -> String {
    let mut out = String::with_capacity(end - start);
    let mut at = start;
    let in_string = |offset: usize| strings.iter().any(|s| s.0 < offset && offset < s.1);
    let copy = |out: &mut String, from: usize, to: usize| {
        let mut i = from;
        while i < to {
            let Some(nl) = text[i..to].find('\n') else {
                out.push_str(&text[i..to]);
                break;
            };
            let line_end = i + nl;
            let before = text[i..line_end].trim_end_matches('\r');
            out.push_str(before);
            out.push_str(newline);
            i = line_end + 1;
            if in_string(i) {
                continue;
            }
            if text[i..to].starts_with(from_indent) {
                // A blank line stays blank.  What follows the indentation
                // may be a splice, so look past `to`.
                let after = &text[i + from_indent.len()..];
                if !after.starts_with(['\n', '\r']) && !after.is_empty() {
                    out.push_str(to_indent);
                }
                i += from_indent.len();
            }
        }
    };
    for splice in splices {
        if splice.start < at || splice.start < start || splice.end > end {
            continue;
        }
        copy(&mut out, at, splice.start);
        out.push_str(&splice.text);
        at = splice.end;
    }
    copy(&mut out, at, end);
    out
}

/// The bytes to delete to remove the statement at `span` with its line,
/// when nothing else is on it.
pub(super) fn line_removal(text: &str, (start, end): Span) -> Span {
    let line_start = text[..start].rfind('\n').map_or(0, |nl| nl + 1);
    let from = if text[line_start..start].trim().is_empty() {
        line_start
    } else {
        start
    };
    let rest = &text[end..];
    let to = if rest.starts_with("\r\n") {
        end + 2
    } else if rest.starts_with('\n') {
        end + 1
    } else {
        end
    };
    if from == line_start && to > end {
        (from, to)
    } else {
        (start, end)
    }
}

/// The bytes to delete to remove a declaration spanning `span`, with the
/// blank line that separates it from its neighbours.
pub(super) fn declaration_removal(text: &str, span: Span) -> Span {
    let (mut from, mut to) = line_removal(text, span);
    let rest = &text[to..];
    let blank_after = rest
        .find('\n')
        .is_some_and(|nl| rest[..nl].trim().is_empty());
    if blank_after {
        to += rest.find('\n').unwrap_or(0) + 1;
    } else if rest.trim_start().starts_with('}') {
        // The last member: the blank line before it goes instead.
        while let Some(before) = text[..from].strip_suffix('\n') {
            let line_start = before.rfind('\n').map_or(0, |nl| nl + 1);
            if !before[line_start..].trim().is_empty() || line_start == 0 {
                break;
            }
            from = line_start;
        }
    }
    (from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_moves_continuation_lines_to_the_new_indent() {
        let text = "        if ($a) {\n            b();\n        }\n";
        let out = render(
            text,
            (8, text.len() - 1),
            &[],
            &[],
            "        ",
            "    ",
            "\n",
        );
        assert_eq!(out, "if ($a) {\n        b();\n    }");
    }

    #[test]
    fn render_leaves_lines_inside_strings_alone() {
        let text = "    $a = 'x\n    y';\n    b();";
        let string = (9, 18);
        let out = render(text, (4, text.len()), &[], &[string], "    ", "", "\n");
        assert_eq!(out, "$a = 'x\n    y';\nb();");
    }

    #[test]
    fn declaration_removal_takes_the_blank_line_after() {
        let text = "<?php\nfunction a() {}\n\necho 1;\n";
        let start = text.find("function").unwrap();
        let end = text.find("}").unwrap() + 1;
        let (from, to) = declaration_removal(text, (start, end));
        assert_eq!(
            format!("{}{}", &text[..from], &text[to..]),
            "<?php\necho 1;\n"
        );
    }

    #[test]
    fn declaration_removal_of_the_last_member_takes_the_blank_line_before() {
        let text = "class A\n{\n    public function a() {}\n\n    public function b() {}\n}\n";
        let start = text.rfind("public").unwrap();
        let end = text.rfind("{}").unwrap() + 2;
        let (from, to) = declaration_removal(text, (start, end));
        assert_eq!(
            format!("{}{}", &text[..from], &text[to..]),
            "class A\n{\n    public function a() {}\n}\n"
        );
    }
}
