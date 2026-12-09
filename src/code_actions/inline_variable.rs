//! **Inline Variable** code action (`refactor.inline`).
//!
//! When the cursor is on a simple variable assignment like
//! `$name = $user->getName();`, this action replaces every read of
//! `$name` in the enclosing scope with the RHS expression and removes
//! the assignment statement.
//!
//! ### Safety checks
//!
//! 1. **Single assignment.** The variable must be assigned exactly once
//!    in the enclosing scope.  If reassigned, the action is not offered.
//! 2. **Pure expression.** If the RHS has side effects (function/method
//!    calls, `new`) and there are multiple reads, the action is not
//!    offered.  A single read is always safe.
//! 3. **Every read sees this value.** Each read follows the assignment in
//!    the same statement list, and no loop around the assignment reads the
//!    variable before it.  A variable bound by reference, declared `static`
//!    or `global`, or reachable by name (`compact()`, `extract()`, `$$name`,
//!    `get_defined_vars()`) is left alone.
//! 4. **Each read can be an expression.** A read that has to stay a
//!    variable (the operand of `isset()` or `empty()`, a closure's `use`,
//!    a by-reference argument, a `&` target, an array or property write)
//!    blocks the action, as does a read an arrow function captures.
//! 5. **The value does not change.** No variable the value reads is
//!    written between the assignment and the last read, counting the rest
//!    of a loop that holds a read but not the assignment.  Nor is a
//!    property, static property or element it reads, and when it reads
//!    one (or makes a call) no call runs in between either.
//! 6. **Parenthesisation.** When substituting the RHS into a larger
//!    expression, binary/ternary/assignment expressions are wrapped in
//!    parentheses to preserve precedence, and so is any other value that
//!    is not a primary expression when the read is an operand.

use mago_span::HasSpan;
use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::code_actions::cursor_context::{PlainAssignment, plain_assignment_at};
use crate::code_actions::extract_variable::{
    holds_statement_list, is_written_place, path_to, span_of,
};
use crate::code_actions::{CodeActionData, make_code_action_data};
use crate::diagnostics::undefined_variables::ByRefSite;
use crate::parser::with_parsed_program;
use crate::scope_collector::{
    AccessKind, AccessRole, ByRefCallKind, ByRefResolver, Frame, FrameKind, ScopeMap,
};
use crate::text_position::{offset_to_position, position_to_byte_offset};

// ─── AST helpers ────────────────────────────────────────────────────────────

/// Information about an assignment statement found at the cursor.
struct AssignmentInfo {
    /// The variable name including `$` prefix (e.g. `"$name"`).
    var_name: String,
    /// Byte offset of the `$` in the variable on the LHS.
    var_offset: u32,
    /// Byte range of the RHS expression `[start, end)`.
    rhs_start: usize,
    rhs_end: usize,
    /// Byte range of the entire statement (including semicolon) for deletion.
    stmt_start: usize,
    stmt_end: usize,
    /// Whether the RHS expression needs parentheses when substituted into
    /// a larger expression.
    needs_parens: bool,
    /// Whether the RHS has side effects (calls, `new`).
    has_side_effects: bool,
}

/// The facts the inline needs about a `$var = expr;` statement.
fn assignment_info(assignment: &PlainAssignment<'_, '_>) -> AssignmentInfo {
    let statement = assignment.statement.span();
    let value = assignment.value.span();
    AssignmentInfo {
        var_name: bytes_to_str(assignment.variable.name).to_string(),
        var_offset: assignment.variable.span().start.offset,
        rhs_start: value.start.offset as usize,
        rhs_end: value.end.offset as usize,
        stmt_start: statement.start.offset as usize,
        stmt_end: statement.end.offset as usize,
        needs_parens: expression_needs_parens(assignment.value),
        has_side_effects: expression_has_side_effects(assignment.value),
    }
}

/// Check whether an expression needs parentheses when substituted into a
/// surrounding expression context.
///
/// Binary, ternary, and assignment expressions need wrapping to preserve
/// precedence.  Everything else (literals, variables, calls, property
/// accesses, array accesses) is fine without parens.
fn expression_needs_parens(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Binary(_) | Expression::Conditional(_) | Expression::Assignment(_)
    )
}

/// Check whether an expression has side effects.
///
/// Expressions with side effects:
/// - Function calls, method calls, static method calls
/// - `new` (instantiation)
/// - `clone`
/// - Language constructs: `include`, `require`, `eval`, `print`, `exit`, `die`
/// - Yield expressions
/// - Assignment expressions
///
/// Pure expressions:
/// - Variables, literals, constants
/// - Property/array access
/// - Binary/unary operations (on pure operands)
/// - Ternary/null-coalescing
/// - String interpolation
/// - `isset`, `empty`
fn expression_has_side_effects(expr: &Expression<'_>) -> bool {
    match expr {
        // Calls — always side-effectful.
        Expression::Call(_) => true,
        // Instantiation — side-effectful.
        Expression::Instantiation(_) => true,
        // Clone — side-effectful (calls __clone).
        Expression::Clone(_) => true,
        // Yield — side-effectful.
        Expression::Yield(_) => true,
        // Throw — side-effectful.
        Expression::Throw(_) => true,
        // Assignment in the RHS is side-effectful; the RHS need not be
        // inspected separately.
        Expression::Assignment(_) => true,
        // Language constructs with side effects.
        Expression::Construct(construct) => matches!(
            construct,
            Construct::Eval(_)
                | Construct::Include(_)
                | Construct::IncludeOnce(_)
                | Construct::Require(_)
                | Construct::RequireOnce(_)
                | Construct::Print(_)
                | Construct::Exit(_)
                | Construct::Die(_)
        ),
        // Unary postfix (++/--) is side-effectful.
        Expression::UnaryPostfix(_) => true,
        // Unary prefix: check if it's ++ or -- (side-effectful) or
        // a pure operator like `-`, `!`, `~`.
        Expression::UnaryPrefix(u) => {
            // The increment/decrement operators in prefix position
            // are side-effectful.  We check for `++` and `--`.
            let op_span = u.operator.span();
            let op_len = (op_span.end.offset - op_span.start.offset) as usize;
            // `++` and `--` are 2 chars; `!`, `~`, `-`, `+` are 1 char.
            if op_len >= 2 {
                true
            } else {
                expression_has_side_effects(u.operand)
            }
        }
        // Recursive checks for compound pure expressions.
        Expression::Binary(b) => {
            expression_has_side_effects(b.lhs) || expression_has_side_effects(b.rhs)
        }
        Expression::Conditional(c) => {
            expression_has_side_effects(c.condition)
                || c.then.is_some_and(|t| expression_has_side_effects(t))
                || expression_has_side_effects(c.r#else)
        }
        Expression::Parenthesized(p) => expression_has_side_effects(p.expression),
        Expression::Array(arr) => arr.elements.iter().any(|el| match el {
            ArrayElement::KeyValue(kv) => {
                expression_has_side_effects(kv.key) || expression_has_side_effects(kv.value)
            }
            ArrayElement::Value(v) => expression_has_side_effects(v.value),
            ArrayElement::Variadic(s) => expression_has_side_effects(s.value),
            ArrayElement::Missing(_) => false,
        }),
        Expression::LegacyArray(arr) => arr.elements.iter().any(|el| match el {
            ArrayElement::KeyValue(kv) => {
                expression_has_side_effects(kv.key) || expression_has_side_effects(kv.value)
            }
            ArrayElement::Value(v) => expression_has_side_effects(v.value),
            ArrayElement::Variadic(s) => expression_has_side_effects(s.value),
            ArrayElement::Missing(_) => false,
        }),
        Expression::CompositeString(cs) => cs.parts().iter().any(|part| match part {
            StringPart::Expression(e) => expression_has_side_effects(e),
            StringPart::BracedExpression(b) => expression_has_side_effects(b.expression),
            StringPart::Literal(_) => false,
        }),
        Expression::ArrayAccess(a) => {
            expression_has_side_effects(a.array) || expression_has_side_effects(a.index)
        }
        // Pipe operator — the callable is invoked, so side-effectful.
        Expression::Pipe(_) => true,
        // Match expressions — arms may contain side effects.
        Expression::Match(m) => {
            expression_has_side_effects(m.expression)
                || m.arms.iter().any(|arm| match arm {
                    MatchArm::Expression(ea) => {
                        ea.conditions.iter().any(|c| expression_has_side_effects(c))
                            || expression_has_side_effects(ea.expression)
                    }
                    MatchArm::Default(da) => expression_has_side_effects(da.expression),
                })
        }
        // Anonymous class — side-effectful (creates a class).
        Expression::AnonymousClass(_) => true,
        // Closures and arrow functions are pure values (they don't
        // execute until called).
        Expression::Closure(_) | Expression::ArrowFunction(_) => false,
        // Everything else: variables, literals, property access,
        // static property access, class constant access, identifiers,
        // magic constants, self/static/parent, etc.
        _ => false,
    }
}

// ─── Safety checks ──────────────────────────────────────────────────────────

/// The `(offset, replacement)` of each read the inline rewrites, or `None`
/// when inlining `info` would change what the code does.
///
/// A simple assignment `$var = expr;` completely overwrites the variable,
/// so earlier writes and read-writes (e.g. `$arr[] = …` building up an
/// array) are irrelevant to the inline.  Only occurrences **after** the
/// assignment matter, and there must be at least one read among them.
fn plan_reads(
    program: &Program<'_>,
    content: &str,
    value: &Expression<'_>,
    info: &AssignmentInfo,
    scope_map: &ScopeMap,
) -> Option<Vec<(u32, String)>> {
    let frame = scope_map.enclosing_frame(info.var_offset)?;
    let stmt_start = info.stmt_start as u32;
    let stmt_end = info.stmt_end as u32;
    let name = info.var_name.as_str();

    // A write that reaches another variable, the next call, or the global
    // scope is observable even when this scope never reads it again.
    if scope_map.is_reference_bound(name, frame) {
        return None;
    }
    let accesses = scope_map.accesses_in_frame(name, frame);
    if accesses.iter().any(|a| {
        matches!(
            a.role,
            AccessRole::StaticDeclaration | AccessRole::GlobalDeclaration
        )
    }) {
        return None;
    }

    let mut reads = Vec::new();
    for access in &accesses {
        // The RHS may read the variable (e.g. `$x = foo($x)`), but that
        // read consumes the *old* value and is part of the statement being
        // deleted, so it must not count as a post-assignment read.
        if access.offset < stmt_end {
            continue;
        }
        if access.kind != AccessKind::Read || access.role == AccessRole::ClosureUse {
            return None;
        }
        reads.push(access.offset);
    }
    if reads.is_empty() || (info.has_side_effects && reads.len() > 1) {
        return None;
    }
    if is_captured_by_arrow_function(scope_map, frame, name, stmt_end) {
        return None;
    }
    if scope_map.dynamic_scope_accesses.iter().any(|d| {
        d.offset >= stmt_end
            && scope_map.frame_owns(frame, d.offset)
            && d.name.as_deref().is_none_or(|n| n == name)
    }) {
        return None;
    }

    // Every read must run after the assignment, in the statement list
    // holding it, and no loop around the assignment may read the variable
    // before it (the next iteration would see the deleted value).
    let stmt_path = path_to(program, (stmt_start, stmt_end));
    let stmt_index = stmt_path.iter().rposition(|node| {
        matches!(node, Node::Statement(_)) && span_of(node) == (stmt_start, stmt_end)
    })?;
    let parent = stmt_index.checked_sub(1).map(|i| &stmt_path[i])?;
    if !holds_statement_list(parent) {
        return None;
    }
    let block_end = span_of(parent).1;
    for node in enclosing_loops(&stmt_path[..stmt_index]) {
        let loop_start = span_of(node).0;
        if accesses
            .iter()
            .any(|a| a.offset >= loop_start && a.offset < stmt_start && a.kind != AccessKind::Write)
        {
            return None;
        }
    }

    let rhs_text = &content[info.rhs_start..info.rhs_end];
    let mut replacements = Vec::with_capacity(reads.len());
    // The value must stay the same up to the last read, and through the
    // rest of any loop that runs a read again without the assignment.
    let mut live_until = 0;
    for &offset in &reads {
        let path = path_to(program, (offset, offset + name.len() as u32));
        if offset >= block_end || is_written_place(&path) || is_instantiated_class(&path) {
            return None;
        }
        for node in enclosing_loops(&path) {
            let (loop_start, loop_end) = span_of(node);
            if loop_start > stmt_start {
                live_until = live_until.max(loop_end);
            }
        }
        live_until = live_until.max(offset);
        let replacement = match interpolation_context(&path) {
            Some(braced) => interpolated_replacement(value, rhs_text, braced, &path)?,
            None if info.needs_parens || needs_parens_as_operand(value, &path) => {
                format!("({rhs_text})")
            }
            None => rhs_text.to_string(),
        };
        replacements.push((offset, replacement));
    }

    // A variable the value reads must not be written before a read sees it.
    let rhs_range = (info.rhs_start as u32, info.rhs_end as u32);
    let mut dependencies: Vec<&str> = scope_map
        .accesses
        .iter()
        .filter(|a| a.offset >= rhs_range.0 && a.offset < rhs_range.1 && a.name != "$this")
        .map(|a| a.name.as_str())
        .collect();
    dependencies.sort_unstable();
    dependencies.dedup();
    for dependency in dependencies {
        if scope_map
            .accesses_in_frame(dependency, frame)
            .iter()
            .any(|a| a.kind != AccessKind::Read && a.offset >= stmt_end && a.offset < live_until)
        {
            return None;
        }
    }

    // Nor may a property, static property or element it reads, which a
    // write to the same member or any call can change.
    let mut reads_state = StateUse::default();
    note_state_reads(Node::Expression(value), &mut reads_state);
    if reads_state.reads_any() {
        let mut between = StateUse::default();
        note_state_changes(parent, (stmt_end, live_until), &mut between);
        if reads_state.is_changed_by(&between) {
            return None;
        }
    }

    Some(replacements)
}

/// The members and calls an expression reads, or a stretch of code writes
/// and makes.  A member name is `None` when it is computed at runtime.
#[derive(Default)]
struct StateUse<'a> {
    properties: Vec<Option<&'a [u8]>>,
    static_properties: Vec<Option<&'a [u8]>>,
    elements: bool,
    calls: bool,
}

impl StateUse<'_> {
    fn reads_any(&self) -> bool {
        self.calls
            || self.elements
            || !self.properties.is_empty()
            || !self.static_properties.is_empty()
    }

    /// Whether the value `self` reads can differ after `changes`.  A call
    /// can change any member, and a call in the value can read any.
    fn is_changed_by(&self, changes: &StateUse<'_>) -> bool {
        if changes.calls {
            return true;
        }
        if self.calls {
            return changes.reads_any();
        }
        let overlap = |reads: &[Option<&[u8]>], writes: &[Option<&[u8]>]| {
            reads
                .iter()
                .any(|r| writes.iter().any(|w| r.is_none() || w.is_none() || r == w))
        };
        (self.elements && changes.elements)
            || overlap(&self.properties, &changes.properties)
            || overlap(&self.static_properties, &changes.static_properties)
    }
}

/// Whether evaluating `node` runs code elsewhere, which may read or write
/// any member.
fn is_call(node: &Node<'_, '_>) -> bool {
    matches!(
        node,
        Node::Call(_)
            | Node::Instantiation(_)
            | Node::AnonymousClass(_)
            | Node::Clone(_)
            | Node::Pipe(_)
            | Node::Yield(_)
            | Node::EvalConstruct(_)
            | Node::IncludeConstruct(_)
            | Node::IncludeOnceConstruct(_)
            | Node::RequireConstruct(_)
            | Node::RequireOnceConstruct(_)
    )
}

/// Whether `node` declares code that does not run where it is written.
fn is_deferred_code(node: &Node<'_, '_>) -> bool {
    matches!(
        node,
        Node::Closure(_)
            | Node::ArrowFunction(_)
            | Node::AnonymousClass(_)
            | Node::Function(_)
            | Node::Class(_)
            | Node::Interface(_)
            | Node::Trait(_)
            | Node::Enum(_)
    )
}

fn member_name<'a>(selector: &ClassLikeMemberSelector<'a>) -> Option<&'a [u8]> {
    match selector {
        ClassLikeMemberSelector::Identifier(identifier) => Some(identifier.value),
        _ => None,
    }
}

fn static_property_name<'a>(property: &Variable<'a>) -> Option<&'a [u8]> {
    match property {
        Variable::Direct(variable) => Some(variable.name),
        _ => None,
    }
}

/// Record the members and calls evaluating `node` reads into `out`.
fn note_state_reads<'a>(node: Node<'_, 'a>, out: &mut StateUse<'a>) {
    if is_call(&node) {
        out.calls = true;
    }
    match node {
        Node::PropertyAccess(access) => out.properties.push(member_name(&access.property)),
        Node::NullSafePropertyAccess(access) => {
            out.properties.push(member_name(&access.property));
        }
        Node::StaticPropertyAccess(access) => {
            out.static_properties
                .push(static_property_name(&access.property));
        }
        Node::ArrayAccess(_) => out.elements = true,
        _ => {}
    }
    if is_deferred_code(&node) {
        return;
    }
    node.visit_children(|child| note_state_reads(child, out));
}

/// Record the members written and the calls made by the code in `node`
/// that starts and finishes within `range` into `out`.
fn note_state_changes<'a>(node: &Node<'_, 'a>, range: (u32, u32), out: &mut StateUse<'a>) {
    node.visit_children(|child| {
        let (start, end) = span_of(&child);
        if end <= range.0 || start >= range.1 {
            return;
        }
        if start >= range.0 && end <= range.1 {
            if is_call(&child) {
                out.calls = true;
            }
            match child {
                Node::Assignment(assignment) => note_written(assignment.lhs, out),
                Node::UnaryPrefix(unary)
                    if unary.operator.is_increment_or_decrement()
                        || unary.operator.is_reference() =>
                {
                    note_written(unary.operand, out);
                }
                Node::UnaryPostfix(unary) => note_written(unary.operand, out),
                Node::Unset(unset) => {
                    for value in unset.values.iter() {
                        note_written(value, out);
                    }
                }
                Node::ForeachTarget(ForeachTarget::Value(target)) => {
                    note_written(target.value, out);
                }
                Node::ForeachTarget(ForeachTarget::KeyValue(target)) => {
                    note_written(target.key, out);
                    note_written(target.value, out);
                }
                Node::Foreach(foreach) if foreach.target.value().is_reference() => {
                    note_written(foreach.expression, out);
                }
                _ => {}
            }
        }
        if !is_deferred_code(&child) {
            note_state_changes(&child, range, out);
        }
    });
}

/// Record the members writing to the place `expr` changes into `out`.
/// An element write also changes the array holding it, which is a value.
fn note_written<'a>(expr: &Expression<'a>, out: &mut StateUse<'a>) {
    match expr {
        Expression::Access(Access::Property(access)) => {
            out.properties.push(member_name(&access.property));
        }
        Expression::Access(Access::StaticProperty(access)) => {
            out.static_properties
                .push(static_property_name(&access.property));
        }
        Expression::ArrayAccess(access) => {
            out.elements = true;
            note_written(access.array, out);
        }
        Expression::ArrayAppend(append) => {
            out.elements = true;
            note_written(append.array, out);
        }
        Expression::Array(Array { elements, .. })
        | Expression::LegacyArray(LegacyArray { elements, .. })
        | Expression::List(List { elements, .. }) => {
            for element in elements.iter() {
                match element {
                    ArrayElement::KeyValue(element) => note_written(element.value, out),
                    ArrayElement::Value(element) => note_written(element.value, out),
                    _ => {}
                }
            }
        }
        Expression::UnaryPrefix(unary) if unary.operator.is_reference() => {
            note_written(unary.operand, out);
        }
        _ => {}
    }
}

/// Whether an arrow function after `from` in `frame` reads `name`, which
/// it captures by value when it is created.
fn is_captured_by_arrow_function(
    scope_map: &ScopeMap,
    frame: &Frame,
    name: &str,
    from: u32,
) -> bool {
    scope_map.accesses.iter().any(|a| {
        a.name == name
            && a.offset >= from
            && a.offset <= frame.end
            && !scope_map.frame_owns(frame, a.offset)
            // Only arrow functions (and `catch` blocks) between the read and
            // `frame`: a closure has a scope of its own.
            && scope_map.frames.iter().all(|f| {
                !(f.start > frame.start && f.end <= frame.end && a.offset >= f.start && a.offset <= f.end)
                    || matches!(f.kind, FrameKind::ArrowFunction | FrameKind::Catch)
            })
    })
}

/// The loops among `path` that sit in the same function as its last node.
fn enclosing_loops<'p, 'ast, 'arena>(
    path: &'p [Node<'ast, 'arena>],
) -> impl Iterator<Item = &'p Node<'ast, 'arena>> {
    let scope = path
        .iter()
        .rposition(|node| {
            matches!(
                node,
                Node::Function(_)
                    | Node::Method(_)
                    | Node::Closure(_)
                    | Node::ArrowFunction(_)
                    | Node::PropertyHook(_)
            )
        })
        .map_or(0, |i| i + 1);
    path[scope..].iter().filter(|node| {
        matches!(
            node,
            Node::While(_) | Node::DoWhile(_) | Node::For(_) | Node::Foreach(_)
        )
    })
}

/// Whether the variable at the end of `path` names the class of a `new`,
/// where an expression has no place (`new $class`).
fn is_instantiated_class(path: &[Node<'_, '_>]) -> bool {
    let Some(var) = path.last() else {
        return false;
    };
    let span = span_of(var);
    path.iter().rev().any(|node| match node {
        Node::Instantiation(new) => {
            let class = new.class.span();
            (class.start.offset, class.end.offset) == span
        }
        _ => false,
    })
}

/// The first ancestor of the variable at the end of `path` that is more
/// than the variable itself.
fn parent_of<'p, 'ast, 'arena>(path: &'p [Node<'ast, 'arena>]) -> Option<&'p Node<'ast, 'arena>> {
    let span = span_of(path.last()?);
    path.iter().rev().find(|node| span_of(node) != span)
}

/// `Some(braced)` when the variable at the end of `path` is interpolated
/// into a string, `braced` telling `"{$x}"` from `"$x"`.
fn interpolation_context(path: &[Node<'_, '_>]) -> Option<bool> {
    let string = path.iter().rposition(|node| {
        matches!(
            node,
            Node::CompositeString(_)
                | Node::InterpolatedString(_)
                | Node::DocumentString(_)
                | Node::ShellExecuteString(_)
        )
    })?;
    // A closure or `match` in a braced part starts an expression of its
    // own, but only a variable chain can follow `{$`, so no read sits
    // deeper than one string.
    Some(
        path[string..]
            .iter()
            .any(|node| matches!(node, Node::BracedExpressionStringPart(_))),
    )
}

/// The text that replaces the interpolated variable at the end of `path`,
/// or `None` when the value cannot be spelled inside the string.
///
/// A variable stays valid anywhere, a `$`-rooted chain inside braces,
/// and a plain decimal integer in place of a bare `"$x"`.
fn interpolated_replacement(
    value: &Expression<'_>,
    rhs_text: &str,
    braced: bool,
    path: &[Node<'_, '_>],
) -> Option<String> {
    if matches!(value, Expression::Variable(Variable::Direct(_))) {
        return Some(rhs_text.to_string());
    }
    if braced {
        return is_variable_chain(value).then(|| rhs_text.to_string());
    }
    let bare = matches!(
        parent_of(path),
        Some(
            Node::StringPart(_)
                | Node::CompositeString(_)
                | Node::InterpolatedString(_)
                | Node::DocumentString(_)
                | Node::ShellExecuteString(_)
        )
    );
    let decimal = matches!(value, Expression::Literal(Literal::Integer(_)))
        && (rhs_text == "0"
            || (!rhs_text.starts_with('0') && rhs_text.bytes().all(|b| b.is_ascii_digit())));
    (bare && decimal).then(|| rhs_text.to_string())
}

/// Whether `expr` is a variable with property, method or element access
/// on it, which is what may follow `{` in a string.
fn is_variable_chain(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Variable(Variable::Direct(_)) => true,
        Expression::ArrayAccess(access) => is_variable_chain(access.array),
        Expression::Access(Access::Property(access)) => is_variable_chain(access.object),
        Expression::Access(Access::NullSafeProperty(access)) => is_variable_chain(access.object),
        Expression::Call(Call::Method(call)) => is_variable_chain(call.object),
        Expression::Call(Call::NullSafeMethod(call)) => is_variable_chain(call.object),
        _ => false,
    }
}

/// Whether `value` needs parentheses in place of the variable at the end
/// of `path`: it is not a primary expression and the read is an operand
/// rather than a whole argument, element, statement or right-hand side.
fn needs_parens_as_operand(value: &Expression<'_>, path: &[Node<'_, '_>]) -> bool {
    let primary = matches!(
        value,
        Expression::Variable(_)
            | Expression::Literal(_)
            | Expression::CompositeString(_)
            | Expression::Parenthesized(_)
            | Expression::Array(_)
            | Expression::LegacyArray(_)
            | Expression::ArrayAccess(_)
            | Expression::ConstantAccess(_)
            | Expression::Identifier(_)
            | Expression::MagicConstant(_)
            | Expression::Call(_)
            | Expression::Access(_)
            | Expression::Construct(Construct::Isset(_) | Construct::Empty(_))
    );
    if primary {
        return false;
    }
    let Some(var) = path.last() else {
        return true;
    };
    let span = span_of(var);
    let is_whole = |expr: &Expression<'_>| {
        let s = expr.span();
        (s.start.offset, s.end.offset) == span
    };
    // An argument or element spans exactly its value, so the first larger
    // ancestor is the list holding it.
    match parent_of(path) {
        Some(
            Node::ArgumentList(_)
            | Node::NamedArgument(_)
            | Node::Array(_)
            | Node::LegacyArray(_)
            | Node::KeyValueArrayElement(_)
            | Node::Parenthesized(_)
            | Node::Echo(_)
            | Node::Return(_)
            | Node::ExpressionStatement(_),
        ) => false,
        Some(Node::Assignment(assignment)) => !is_whole(assignment.rhs),
        _ => true,
    }
}

// ─── Line deletion helpers ──────────────────────────────────────────────────

/// Compute the byte range for deleting an entire statement line.
///
/// Extends the statement span to include leading whitespace and the
/// trailing newline (if present), so that removing the statement doesn't
/// leave a blank line.
fn deletion_range(content: &str, stmt_start: usize, stmt_end: usize) -> (usize, usize) {
    // Extend backward to the start of the line (include leading whitespace).
    let line_start = content[..stmt_start]
        .rfind('\n')
        .map(|pos| pos + 1)
        .unwrap_or(0);

    // Check that everything between line_start and stmt_start is whitespace.
    let prefix = &content[line_start..stmt_start];
    let del_start = if prefix.chars().all(|c| c == ' ' || c == '\t') {
        line_start
    } else {
        stmt_start
    };

    // Extend forward past the trailing newline.
    let del_end = if stmt_end < content.len() && content.as_bytes()[stmt_end] == b'\n' {
        stmt_end + 1
    } else if stmt_end + 1 < content.len()
        && content.as_bytes()[stmt_end] == b'\r'
        && content.as_bytes()[stmt_end + 1] == b'\n'
    {
        stmt_end + 2
    } else {
        stmt_end
    };

    (del_start, del_end)
}

// ─── Code action ────────────────────────────────────────────────────────────

impl Backend {
    /// The assignment under `cursor` and the replacement of each read,
    /// when inlining it keeps the code's behaviour.
    fn plan_inline_variable(
        &self,
        uri: &str,
        content: &str,
        cursor: u32,
    ) -> Option<(AssignmentInfo, Vec<(u32, String)>)> {
        // Most requests are not on an assignment; skip the file context
        // they would not use.
        with_parsed_program(content, "inline_variable", |program, _| {
            plain_assignment_at(program, cursor).map(|_| ())
        })?;
        let ctx = self.file_context_at(uri, cursor);
        let symbol_map = self.symbol_map_for(uri).unwrap_or_default();
        let site = ByRefSite {
            file_ctx: &ctx,
            at: cursor,
            content,
            symbol_map: &symbol_map,
        };
        // An argument passed to a by-reference parameter is a write, which
        // only the callee's signature tells apart from a read.
        let resolver: ByRefResolver<'_> = &|call_kind: &ByRefCallKind<'_>, enclosing| {
            self.resolve_by_ref_positions(call_kind, enclosing, &site)
        };
        with_parsed_program(content, "inline_variable", |program, content| {
            let assignment = plain_assignment_at(program, cursor)?;
            let info = assignment_info(&assignment);
            let scope_map = crate::scope_collector::build_scope_map_for_offset_with_resolver(
                program.statements.as_slice(),
                cursor,
                content.len() as u32,
                Some(resolver),
            );
            let reads = plan_reads(program, content, assignment.value, &info, &scope_map)?;
            Some((info, reads))
        })
    }

    /// Collect "Inline Variable" code actions.
    ///
    /// This action is offered when the cursor is on a simple variable
    /// assignment statement (`$var = expr;`).  It replaces every read of
    /// the variable with the RHS expression and deletes the assignment.
    ///
    /// Phase 1 only parses the AST to verify the cursor is on an
    /// assignment.  The expensive scope analysis and safety checks are
    /// deferred to [`resolve_inline_variable`] (Phase 2).
    pub(crate) fn collect_inline_variable_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        let cursor_offset = position_to_byte_offset(content, params.range.start) as u32;

        // Run the same checks that Phase 2 uses so the action is only
        // offered when it can actually be applied.  The parse is cached
        // by `with_parsed_program`, so there is no extra parse cost.
        let Some((info, _)) = self.plan_inline_variable(uri, content, cursor_offset) else {
            return;
        };

        out.push(CodeActionResponse::CodeAction(CodeAction {
            title: format!("Inline variable {}", info.var_name),
            kind: Some(CodeActionKind::RefactorInline),
            diagnostics: None,
            edit: None,
            command: None,
            is_preferred: Some(false),
            disabled: None,
            data: Some(make_code_action_data(
                "refactor.inlineVariable",
                uri,
                &params.range,
                serde_json::json!({}),
            )),
            tags: None,
        }));
    }

    /// Resolve a deferred "Inline Variable" code action.
    ///
    /// Re-runs the full analysis using the cursor range from `data` to
    /// find the assignment, build the scope, locate all usages, and
    /// construct the workspace edit with deletion + replacements.
    ///
    /// The safety checks are also performed in Phase 1 (so the action
    /// is not offered when unsafe), but they are repeated here because
    /// the file content may have changed between phases.
    pub(crate) fn resolve_inline_variable(
        &self,
        data: &CodeActionData,
        content: &str,
    ) -> Option<WorkspaceEdit> {
        let cursor_offset = position_to_byte_offset(content, data.range.start) as u32;
        let (info, reads) = self.plan_inline_variable(&data.uri, content, cursor_offset)?;

        let doc_uri: Uri = match data.uri.parse() {
            Ok(u) => u,
            Err(_) => return None,
        };

        let mut edits: Vec<TextEdit> = Vec::new();

        // Delete the assignment statement line.
        let (del_start, del_end) = deletion_range(content, info.stmt_start, info.stmt_end);
        let del_start_pos = offset_to_position(content, del_start);
        let del_end_pos = offset_to_position(content, del_end);
        edits.push(TextEdit {
            range: Range {
                start: del_start_pos,
                end: del_end_pos,
            },
            new_text: String::new(),
        });

        // Replace each read with the value.
        for (offset, replacement) in reads {
            if let Some(edit) = crate::code_actions::occurrence_replacement_edit(
                content,
                offset as usize,
                &info.var_name,
                &replacement,
            ) {
                edits.push(edit);
            }
        }

        crate::code_actions::sort_edits_by_position(&mut edits);

        Some(crate::code_actions::single_file_edit(doc_uri, edits))
    }
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── Deletion range helper ───────────────────────────────────────

    #[test]
    fn deletion_range_includes_indentation_and_newline() {
        let content = "    $x = 1;\n    echo $x;\n";
        let (start, end) = deletion_range(content, 4, 15); // "$x = 1;" is at 4..15
        // Should include leading spaces and trailing newline.
        assert_eq!(start, 0, "should start at line beginning");
        assert!(end > 10, "should extend past the semicolon");
    }
}
