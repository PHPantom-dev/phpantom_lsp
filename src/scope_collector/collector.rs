//! The forward-pass AST walker: the `Collector` state and the `walk_*`
//! functions that record every variable read and write with byte
//! offsets.  Driven by the constructors in [`super::build`].

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::atom::bytes_to_str;
use crate::call_args::{CallArgument, resolve_declared_arg_indices};
use crate::parser::unwrap_parens;

use super::flow::FlowBuilder;
use super::scope_map::*;

// ─── Collector state ────────────────────────────────────────────────────────

/// Internal state for the forward-pass walker.
pub(super) struct Collector<'a> {
    pub(super) accesses: Vec<VarAccess>,
    pub(super) frames: Vec<Frame>,
    pub(super) has_this_or_self: bool,
    pub(super) reference_bindings: Vec<ReferenceBinding>,
    pub(super) closure_use_lists: Vec<ClosureUseList>,
    pub(super) dynamic_scope_accesses: Vec<DynamicScopeAccess>,
    pub(super) for_steps: Vec<ForStep>,
    pub(super) loops: Vec<LoopSpan>,
    /// The control flow between the accesses, recorded on request.
    pub(super) flow: FlowBuilder,
    /// Frames currently being walked, innermost last, as
    /// `(start, kind)`.  Used to attribute a `&$var` binding to the
    /// scope that owns it.
    scope_stack: Vec<(u32, FrameKind)>,
    /// Optional callback that resolves the parameters of the callee
    /// for function/static-method/constructor calls.
    by_ref_resolver: Option<ByRefResolver<'a>>,
    /// Name of the enclosing class (when walking a method body).
    /// Used to resolve `$this->method()` by-ref parameters.
    pub(super) enclosing_class_name: Option<String>,
}

impl<'a> Collector<'a> {
    fn push_loop(&mut self, start: u32, end: u32) {
        self.loops.push(LoopSpan { start, end });
    }

    pub(super) fn new() -> Self {
        Collector {
            accesses: Vec::new(),
            frames: Vec::new(),
            has_this_or_self: false,
            reference_bindings: Vec::new(),
            closure_use_lists: Vec::new(),
            dynamic_scope_accesses: Vec::new(),
            for_steps: Vec::new(),
            loops: Vec::new(),
            flow: FlowBuilder::default(),
            scope_stack: Vec::new(),
            by_ref_resolver: None,
            enclosing_class_name: None,
        }
    }

    pub(super) fn with_resolver(resolver: ByRefResolver<'a>) -> Self {
        Collector {
            by_ref_resolver: Some(resolver),
            ..Collector::new()
        }
    }

    fn enclosing_class_name(&self) -> Option<&str> {
        self.enclosing_class_name.as_deref()
    }

    fn push_access(&mut self, name: String, offset: u32, kind: AccessKind) {
        self.push_access_with_role(name, offset, kind, AccessRole::Expression);
    }

    pub(super) fn push_access_with_role(
        &mut self,
        name: String,
        offset: u32,
        kind: AccessKind,
        role: AccessRole,
    ) {
        self.flow.access(self.accesses.len(), kind);
        self.accesses.push(VarAccess {
            name,
            offset,
            kind,
            role,
        });
    }

    fn push_dynamic_scope_access(&mut self, offset: u32, name: Option<String>) {
        self.flow.read_all();
        self.dynamic_scope_accesses
            .push(DynamicScopeAccess { offset, name });
    }

    /// Record that `name` is bound by reference from `offset` onwards.
    ///
    /// The binding is attributed to the innermost enclosing frame that
    /// is a real variable scope; `catch` blocks are skipped because PHP
    /// leaks their variables into the surrounding function.
    pub(super) fn push_reference_binding(&mut self, name: String, offset: u32) {
        let frame_start = self
            .scope_stack
            .iter()
            .rev()
            .find(|(_, kind)| *kind != FrameKind::Catch)
            .map_or(0, |(start, _)| *start);
        self.reference_bindings.push(ReferenceBinding {
            name,
            offset,
            frame_start,
        });
    }

    pub(super) fn push_frame(&mut self, frame: Frame) {
        self.scope_stack.push((frame.start, frame.kind));
        self.frames.push(frame);
    }

    pub(super) fn pop_frame(&mut self) {
        self.scope_stack.pop();
    }
}

// ─── Statement walker ───────────────────────────────────────────────────────

pub(super) fn walk_statement(stmt: &Statement<'_>, collector: &mut Collector<'_>) {
    match stmt {
        Statement::Expression(expr_stmt) => {
            walk_expression(expr_stmt.expression, collector);
        }
        Statement::Return(ret) => {
            if let Some(val) = ret.value {
                walk_expression(val, collector);
            }
            collector.flow.leave_function();
        }
        Statement::Break(jump) => {
            collector.flow.leave_loop(jump_levels(jump.level), false);
        }
        Statement::Continue(jump) => {
            collector.flow.leave_loop(jump_levels(jump.level), true);
        }
        Statement::Goto(goto) => {
            collector.flow.goto(bytes_to_str(goto.label.value));
        }
        Statement::Label(label) => {
            collector.flow.label(bytes_to_str(label.name.value));
        }
        Statement::Echo(echo) => {
            for val in echo.values.iter() {
                walk_expression(val, collector);
            }
        }
        Statement::EchoTag(echo) => {
            for val in echo.values.iter() {
                walk_expression(val, collector);
            }
        }
        Statement::If(if_stmt) => {
            walk_expression(if_stmt.condition, collector);
            match &if_stmt.body {
                IfBody::Statement(if_body) => {
                    walk_if_statement_body(if_body, collector);
                }
                IfBody::ColonDelimited(body) => {
                    let mut ends = Vec::new();
                    let mut untaken = collector.flow.fork();
                    for s in body.statements.iter() {
                        walk_statement(s, collector);
                    }
                    collector.flow.end_branch(&mut ends);
                    for clause in body.else_if_clauses.iter() {
                        collector.flow.enter_after(untaken);
                        walk_expression(clause.condition, collector);
                        untaken = collector.flow.fork();
                        for s in clause.statements.iter() {
                            walk_statement(s, collector);
                        }
                        collector.flow.end_branch(&mut ends);
                    }
                    collector.flow.enter_after(untaken);
                    if let Some(ref else_clause) = body.else_clause {
                        for s in else_clause.statements.iter() {
                            walk_statement(s, collector);
                        }
                    }
                    collector.flow.end_branch(&mut ends);
                    collector.flow.join_all(&ends);
                }
            }
        }
        Statement::Foreach(foreach) => {
            collector.push_loop(foreach.span().start.offset, foreach.span().end.offset);
            walk_expression(foreach.expression, collector);
            let head = collector.flow.new_block();
            collector.flow.edge(collector.flow.current(), head);
            collector.flow.enter(head);
            let after = collector.flow.new_block();
            collector.flow.edge(head, after);
            collector.flow.push_loop(after, head);
            collector.flow.fork();
            // The key and value bindings are writes.
            if let Some(key_expr) = foreach.target.key() {
                walk_expression_as_write(key_expr, collector);
            }
            let value_expr = foreach.target.value();
            if value_expr.is_reference() {
                // By-reference foreach (`&$value`): the binding is
                // semantically "used" because writes through the
                // reference mutate the original array.  Record as
                // ReadWrite so the unused-variable diagnostic does
                // not fire on the foreach variable.
                walk_expression_as_readwrite(value_expr, collector);
                if let Some((name, offset)) = direct_variable(value_expr) {
                    collector.push_reference_binding(name, offset);
                }
            } else {
                walk_expression_as_write(value_expr, collector);
            }

            match &foreach.body {
                ForeachBody::Statement(inner) => {
                    walk_statement(inner, collector);
                }
                ForeachBody::ColonDelimited(body) => {
                    for s in body.statements.iter() {
                        walk_statement(s, collector);
                    }
                }
            }
            collector.flow.edge(collector.flow.current(), head);
            collector.flow.pop_loop();
            collector.flow.enter(after);
        }
        Statement::While(while_stmt) => {
            collector.push_loop(while_stmt.span().start.offset, while_stmt.span().end.offset);
            let head = collector.flow.new_block();
            let after = collector.flow.new_block();
            collector.flow.edge(collector.flow.current(), head);
            collector.flow.enter(head);
            collector.flow.push_loop(after, head);
            walk_expression(while_stmt.condition, collector);
            let done = collector.flow.fork();
            collector.flow.edge(done, after);
            match &while_stmt.body {
                WhileBody::Statement(inner) => {
                    walk_statement(inner, collector);
                }
                WhileBody::ColonDelimited(body) => {
                    for s in body.statements.iter() {
                        walk_statement(s, collector);
                    }
                }
            }
            collector.flow.edge(collector.flow.current(), head);
            collector.flow.pop_loop();
            collector.flow.enter(after);
        }
        Statement::DoWhile(dw) => {
            collector.push_loop(dw.span().start.offset, dw.span().end.offset);
            let condition = collector.flow.new_block();
            let after = collector.flow.new_block();
            collector.flow.fork();
            let body = collector.flow.current();
            collector.flow.push_loop(after, condition);
            walk_statement(dw.statement, collector);
            collector.flow.edge(collector.flow.current(), condition);
            collector.flow.enter(condition);
            walk_expression(dw.condition, collector);
            collector.flow.edge(collector.flow.current(), body);
            collector.flow.edge(collector.flow.current(), after);
            collector.flow.pop_loop();
            collector.flow.enter(after);
        }
        Statement::For(for_stmt) => {
            collector.push_loop(
                for_stmt.initializations_semicolon.end.offset,
                for_stmt.span().end.offset,
            );
            if !for_stmt.increments.is_empty() {
                let body = for_stmt.body.span();
                collector.for_steps.push(ForStep {
                    start: for_stmt.conditions_semicolon.end.offset,
                    end: for_stmt.right_parenthesis.start.offset,
                    body_start: body.start.offset,
                    body_end: body.end.offset,
                });
            }
            for init in for_stmt.initializations.iter() {
                walk_expression(init, collector);
            }
            collector.flow.fork();
            let head = collector.flow.current();
            for cond in for_stmt.conditions.iter() {
                walk_expression(cond, collector);
            }
            let done = collector.flow.current();
            let after = collector.flow.new_block();
            collector.flow.edge(done, after);
            // The step runs after the body, which leads to it below.
            collector.flow.terminate();
            let step = collector.flow.current();
            for inc in for_stmt.increments.iter() {
                walk_expression(inc, collector);
            }
            collector.flow.edge(collector.flow.current(), head);
            collector.flow.push_loop(after, step);
            collector.flow.enter_after(done);
            match &for_stmt.body {
                ForBody::Statement(inner) => {
                    walk_statement(inner, collector);
                }
                ForBody::ColonDelimited(body) => {
                    for s in body.statements.iter() {
                        walk_statement(s, collector);
                    }
                }
            }
            collector.flow.edge(collector.flow.current(), step);
            collector.flow.pop_loop();
            collector.flow.enter(after);
        }
        Statement::Switch(switch) => {
            walk_expression(switch.expression, collector);
            let after = collector.flow.new_block();
            // `continue` in a `switch` acts as `break` does.
            collector.flow.push_loop(after, after);
            let mut unmatched = collector.flow.current();
            let mut falls_through = None;
            let mut default = None;
            for case in switch.body.cases().iter() {
                let body = collector.flow.new_block();
                let statements = match case {
                    SwitchCase::Expression(c) => {
                        collector.flow.enter_after(unmatched);
                        walk_expression(c.expression, collector);
                        unmatched = collector.flow.current();
                        collector.flow.edge(unmatched, body);
                        &c.statements
                    }
                    SwitchCase::Default(c) => {
                        default = Some(body);
                        &c.statements
                    }
                };
                if let Some(previous) = falls_through {
                    collector.flow.edge(previous, body);
                }
                collector.flow.enter(body);
                for s in statements.iter() {
                    walk_statement(s, collector);
                }
                falls_through = Some(collector.flow.current());
            }
            collector.flow.edge(unmatched, default.unwrap_or(after));
            if let Some(last) = falls_through {
                collector.flow.edge(last, after);
            }
            collector.flow.pop_loop();
            collector.flow.enter(after);
        }
        Statement::Try(try_stmt) => {
            let mut ends = Vec::new();
            let blocks = collector.flow.begin_try(try_stmt.finally_clause.is_some());
            for s in try_stmt.block.statements.iter() {
                walk_statement(s, collector);
            }
            collector.flow.end_branch(&mut ends);
            collector.flow.begin_catches(&blocks);
            for catch in try_stmt.catch_clauses.iter() {
                let catch_start = catch.block.left_brace.start.offset;
                let catch_end = catch.block.right_brace.end.offset;
                let catch_params = if let Some(ref var) = catch.variable {
                    vec![bytes_to_str(var.name).to_string()]
                } else {
                    Vec::new()
                };
                collector.push_frame(Frame {
                    start: catch_start,
                    end: catch_end,
                    kind: FrameKind::Catch,
                    parameters: catch_params,
                    is_static: false,
                });
                collector.flow.begin_catch(&blocks);
                if let Some(ref var) = catch.variable {
                    let name = bytes_to_str(var.name).to_string();
                    collector.push_access_with_role(
                        name,
                        var.span().start.offset,
                        AccessKind::Write,
                        AccessRole::CatchBinding,
                    );
                }
                for s in catch.block.statements.iter() {
                    walk_statement(s, collector);
                }
                collector.pop_frame();
                collector.flow.end_branch(&mut ends);
            }
            collector.flow.end_catches(&blocks, &ends);
            if let Some(ref finally) = try_stmt.finally_clause {
                let pending = collector.flow.begin_finally();
                for s in finally.block.statements.iter() {
                    walk_statement(s, collector);
                }
                collector.flow.end_finally(pending);
            }
        }
        Statement::Block(block) => {
            for s in block.statements.iter() {
                walk_statement(s, collector);
            }
        }
        Statement::Unset(unset) => {
            for val in unset.values.iter() {
                // Unset is conceptually a write (destroying the variable).
                walk_expression_as_write(val, collector);
                if direct_variable(val).is_some() {
                    collector.flow.mark_unset(collector.accesses.len() - 1);
                }
            }
        }
        Statement::Global(global) => {
            // `global $x` is `$x = &$GLOBALS['x']`: later writes to `$x`
            // land in the global scope.
            for var in global.variables.iter() {
                if let Variable::Direct(dv) = var {
                    let name = bytes_to_str(dv.name).to_string();
                    let offset = dv.span().start.offset;
                    collector.push_access_with_role(
                        name.clone(),
                        offset,
                        AccessKind::Write,
                        AccessRole::GlobalDeclaration,
                    );
                    collector.push_reference_binding(name, offset);
                }
            }
        }
        Statement::Static(static_stmt) => {
            for item in static_stmt.items.iter() {
                let dv = item.variable();
                let name = bytes_to_str(dv.name).to_string();
                collector.push_access_with_role(
                    name,
                    dv.span().start.offset,
                    AccessKind::Write,
                    AccessRole::StaticDeclaration,
                );
                // Note: we don't walk the default value expression of
                // static items — it's evaluated once at first call and
                // rarely contains variable references.
                if let StaticItem::Concrete(item) = item
                    && !matches!(item.value, Expression::Literal(_))
                {
                    collector.flow.read_all();
                }
            }
        }
        Statement::Namespace(ns) => {
            for s in ns.statements().iter() {
                walk_statement(s, collector);
            }
        }
        // Skip class/interface/trait/enum/function declarations — they have
        // their own scopes and don't leak variables.
        Statement::Class(_)
        | Statement::Interface(_)
        | Statement::Trait(_)
        | Statement::Enum(_)
        | Statement::Function(_) => {}

        // The body of a `declare (ticks=1) { … }` is not walked.
        Statement::Declare(_) => collector.flow.read_all(),

        // Nops / use — no variable accesses.
        _ => {}
    }
}

/// The receiver of a property or method link, or `None` when `expr` is
/// not one.
fn member_link_receiver<'a>(expr: &'a Expression<'a>) -> Option<&'a Expression<'a>> {
    match expr {
        Expression::Call(Call::Method(mc)) => Some(mc.object),
        Expression::Call(Call::NullSafeMethod(mc)) => Some(mc.object),
        Expression::Access(Access::Property(pa)) => Some(pa.object),
        Expression::Access(Access::NullSafeProperty(pa)) => Some(pa.object),
        _ => None,
    }
}

/// Walk what a member link reads beyond its receiver, which the caller
/// has walked already.
fn walk_member_link(link: &Expression<'_>, collector: &mut Collector<'_>) {
    match link {
        Expression::Call(Call::Method(mc)) => {
            walk_member_selector_read(&mc.method, collector);
            walk_method_call_arguments_inner(
                mc.object,
                &mc.method,
                (&mc.argument_list).into(),
                collector,
            );
        }
        Expression::Call(Call::NullSafeMethod(mc)) => {
            walk_member_selector_read(&mc.method, collector);
            walk_method_call_arguments_inner(
                mc.object,
                &mc.method,
                (&mc.argument_list).into(),
                collector,
            );
        }
        Expression::Access(Access::Property(pa)) => {
            walk_member_selector_read(&pa.property, collector);
        }
        Expression::Access(Access::NullSafeProperty(pa)) => {
            walk_member_selector_read(&pa.property, collector);
        }
        _ => {}
    }
}

/// How many loops a `break` or `continue` leaves, or `None` when that is
/// not a literal.
fn jump_levels(level: Option<&Expression<'_>>) -> Option<u64> {
    match level.map(unwrap_parens) {
        None => Some(1),
        Some(Expression::Literal(Literal::Integer(level))) => level.value,
        Some(_) => None,
    }
}

fn walk_if_statement_body(if_body: &IfStatementBody<'_>, collector: &mut Collector<'_>) {
    let mut ends = Vec::new();
    let mut untaken = collector.flow.fork();
    walk_statement(if_body.statement, collector);
    collector.flow.end_branch(&mut ends);
    for clause in if_body.else_if_clauses.iter() {
        collector.flow.enter_after(untaken);
        walk_expression(clause.condition, collector);
        untaken = collector.flow.fork();
        walk_statement(clause.statement, collector);
        collector.flow.end_branch(&mut ends);
    }
    collector.flow.enter_after(untaken);
    if let Some(ref else_clause) = if_body.else_clause {
        walk_statement(else_clause.statement, collector);
    }
    collector.flow.end_branch(&mut ends);
    collector.flow.join_all(&ends);
}

// ─── Expression walker ──────────────────────────────────────────────────────

pub(super) fn walk_expression(expr: &Expression<'_>, collector: &mut Collector<'_>) {
    // A member chain nests on its receivers, and a generated fluent chain
    // has no length bound, so peel the links and walk them innermost-out
    // rather than a frame per link.
    if member_link_receiver(expr).is_some() {
        let mut links = Vec::new();
        let mut base = expr;
        while let Some(receiver) = member_link_receiver(base) {
            links.push(base);
            base = receiver;
        }
        walk_expression(base, collector);
        // A `?->` on `null` skips the rest of the chain, arguments included.
        let mut skipped = Vec::new();
        for link in links.into_iter().rev() {
            if collector.flow.is_enabled()
                && matches!(
                    link,
                    Expression::Call(Call::NullSafeMethod(_))
                        | Expression::Access(Access::NullSafeProperty(_))
                )
            {
                skipped.push(collector.flow.fork());
            }
            walk_member_link(link, collector);
        }
        if !skipped.is_empty() {
            collector.flow.end_branch(&mut skipped);
            collector.flow.join_all(&skipped);
        }
        return;
    }
    match expr {
        Expression::Variable(var) => {
            walk_variable_read(var, collector);
        }
        Expression::Assignment(assignment) => {
            walk_assignment(assignment, collector);
        }
        // ── Function / method / static-method calls ──
        Expression::Call(call) => match call {
            Call::Function(func_call) => {
                record_by_name_scope_call(func_call, collector);
                walk_expression(func_call.function, collector);
                walk_function_call_arguments(
                    func_call.function,
                    (&func_call.argument_list).into(),
                    collector,
                );
            }
            // Walked as a chain above.
            Call::Method(_) | Call::NullSafeMethod(_) => {}
            Call::StaticMethod(static_call) => {
                walk_expression(static_call.class, collector);
                walk_member_selector_read(&static_call.method, collector);
                walk_static_method_call_arguments(
                    static_call.class,
                    &static_call.method,
                    (&static_call.argument_list).into(),
                    collector,
                );
            }
        },
        // ── Property / constant access ──
        Expression::Access(access) => match access {
            Access::Property(_) | Access::NullSafeProperty(_) => {}
            Access::StaticProperty(spa) => {
                walk_expression(spa.class, collector);
                // Direct is a member name (self::$prop), not a local variable.
                // Indirect/Nested contain expressions that may reference local vars
                // (e.g. self::$$prop, self::${expr}).
                match &spa.property {
                    Variable::Direct(_) => {}
                    Variable::Indirect(iv) => walk_expression(iv.expression, collector),
                    Variable::Nested(nv) => walk_variable_read(nv.variable, collector),
                }
            }
            Access::ClassConstant(cca) => {
                walk_expression(cca.class, collector);
                // `Foo::{$name}` (PHP 8.3) reads the variable it names.
                if let ClassLikeConstantSelector::Expression(selector) = &cca.constant {
                    walk_expression(selector.expression, collector);
                }
            }
        },
        Expression::ArrayAccess(access) => {
            walk_expression(access.array, collector);
            walk_expression(access.index, collector);
        }
        Expression::ArrayAppend(append) => {
            walk_expression(append.array, collector);
        }
        Expression::Array(array) => {
            for element in array.elements.iter() {
                walk_array_element(element, collector);
            }
        }
        Expression::LegacyArray(array) => {
            for element in array.elements.iter() {
                walk_array_element(element, collector);
            }
        }
        Expression::List(list) => {
            // In read position, list entries are reads.
            for element in list.elements.iter() {
                walk_array_element(element, collector);
            }
        }
        Expression::Closure(closure) => {
            walk_closure(closure, collector);
        }
        Expression::ArrowFunction(arrow) => {
            walk_arrow_function(arrow, collector);
        }
        Expression::Parenthesized(paren) => {
            walk_expression(paren.expression, collector);
        }
        // Taking a reference (`$a = &$b`, `[&$b]`) to a variable that does
        // not exist creates it, so it defines `$b` as well as reading it.
        Expression::UnaryPrefix(unary)
            if unary.operator.is_reference() && is_by_ref_write_target(unary.operand) =>
        {
            walk_expression_as_readwrite(unary.operand, collector);
            // The variable now aliases whatever holds the reference, so a
            // later write to it is a write by reference.
            if let Some((name, offset)) = direct_variable(unary.operand) {
                collector.push_reference_binding(name, offset);
            }
        }
        Expression::UnaryPrefix(unary) => {
            walk_expression(unary.operand, collector);
        }
        Expression::UnaryPostfix(unary) => {
            // `$x++` and `$x--` are read-write.
            if let Expression::Variable(Variable::Direct(dv)) = unary.operand {
                let name = bytes_to_str(dv.name).to_string();
                collector.push_access(name, dv.span().start.offset, AccessKind::ReadWrite);
            } else {
                walk_expression(unary.operand, collector);
            }
        }
        // A left-associative chain (`"a" . "b" . "c"`) nests on the left and
        // generated code can make it thousands of operators deep, so walk
        // the left spine in a loop rather than a frame per operator.
        Expression::Binary(_) => {
            let mut spine = Vec::new();
            let mut leftmost = expr;
            while let Expression::Binary(binary) = leftmost {
                spine.push(binary);
                leftmost = binary.lhs;
            }
            walk_expression(leftmost, collector);
            for binary in spine.into_iter().rev() {
                let may_skip = matches!(
                    binary.operator,
                    BinaryOperator::And(_)
                        | BinaryOperator::Or(_)
                        | BinaryOperator::LowAnd(_)
                        | BinaryOperator::LowOr(_)
                        | BinaryOperator::NullCoalesce(_)
                );
                if may_skip {
                    let skipped = collector.flow.fork();
                    walk_expression(binary.rhs, collector);
                    collector.flow.join(skipped);
                } else {
                    walk_expression(binary.rhs, collector);
                }
            }
        }
        // ── Ternary / short ternary / null coalescing ──
        Expression::Conditional(cond) => {
            walk_expression(cond.condition, collector);
            let condition = collector.flow.fork();
            let mut then_end = condition;
            if let Some(then_expr) = cond.then {
                walk_expression(then_expr, collector);
                then_end = collector.flow.current();
                collector.flow.enter_after(condition);
            }
            walk_expression(cond.r#else, collector);
            collector.flow.join(then_end);
        }
        Expression::Instantiation(inst) => {
            walk_expression(inst.class, collector);
            if let Some(ref args) = inst.argument_list {
                walk_constructor_arguments(inst, args.into(), collector);
            }
        }
        Expression::Throw(throw) => {
            walk_expression(throw.exception, collector);
            collector.flow.terminate();
        }
        Expression::Yield(yield_expr) => match yield_expr {
            Yield::Value(yv) => {
                if let Some(val) = yv.value {
                    walk_expression(val, collector);
                }
            }
            Yield::Pair(yp) => {
                walk_expression(yp.key, collector);
                walk_expression(yp.value, collector);
            }
            Yield::From(yf) => {
                walk_expression(yf.iterator, collector);
            }
        },
        Expression::Clone(clone) => {
            walk_expression(clone.object, collector);
        }
        Expression::Match(match_expr) => {
            walk_expression(match_expr.expression, collector);
            let mut unmatched = collector.flow.current();
            let mut default = None;
            let mut ends = Vec::new();
            for arm in match_expr.arms.iter() {
                let result = collector.flow.new_block();
                match arm {
                    MatchArm::Expression(expr_arm) => {
                        for cond in expr_arm.conditions.iter() {
                            collector.flow.enter_after(unmatched);
                            walk_expression(cond, collector);
                            unmatched = collector.flow.current();
                            collector.flow.edge(unmatched, result);
                        }
                        collector.flow.enter(result);
                        walk_expression(expr_arm.expression, collector);
                    }
                    MatchArm::Default(default_arm) => {
                        default = Some(result);
                        collector.flow.enter(result);
                        walk_expression(default_arm.expression, collector);
                    }
                }
                collector.flow.end_branch(&mut ends);
            }
            // With no `default`, a value no arm matches throws.
            if let Some(default) = default {
                collector.flow.edge(unmatched, default);
            }
            collector.flow.join_all(&ends);
        }
        // ── self / static / parent keywords ──
        Expression::Self_(_) => {
            collector.has_this_or_self = true;
            collector.push_access(
                "self".to_string(),
                expr.span().start.offset,
                AccessKind::Read,
            );
        }
        Expression::Static(_) => {
            collector.has_this_or_self = true;
            collector.push_access(
                "static".to_string(),
                expr.span().start.offset,
                AccessKind::Read,
            );
        }
        Expression::Parent(_) => {
            collector.has_this_or_self = true;
            collector.push_access(
                "parent".to_string(),
                expr.span().start.offset,
                AccessKind::Read,
            );
        }
        // ── Language constructs ──
        Expression::Construct(construct) => match construct {
            Construct::Isset(isset) => {
                for val in isset.values.iter() {
                    walk_expression(val, collector);
                }
            }
            Construct::Empty(empty) => {
                walk_expression(empty.value, collector);
            }
            Construct::Eval(eval) => {
                walk_expression(eval.value, collector);
                collector.flow.read_all();
            }
            Construct::Include(inc) => {
                walk_expression(inc.value, collector);
                // The file runs in this scope.
                collector.flow.read_all();
            }
            Construct::IncludeOnce(inc) => {
                walk_expression(inc.value, collector);
                // The file runs in this scope.
                collector.flow.read_all();
            }
            Construct::Require(req) => {
                walk_expression(req.value, collector);
                // The file runs in this scope.
                collector.flow.read_all();
            }
            Construct::RequireOnce(req) => {
                walk_expression(req.value, collector);
                // The file runs in this scope.
                collector.flow.read_all();
            }
            Construct::Print(print) => {
                walk_expression(print.value, collector);
            }
            Construct::Exit(exit) => {
                if let Some(ref args) = exit.arguments {
                    walk_arguments(args.into(), collector);
                }
                collector.flow.terminate();
            }
            Construct::Die(die) => {
                if let Some(ref args) = die.arguments {
                    walk_arguments(args.into(), collector);
                }
                collector.flow.terminate();
            }
        },
        // ── Composite strings (interpolation, heredoc, shell-exec) ──
        Expression::CompositeString(composite) => {
            for part in composite.parts().iter() {
                match part {
                    StringPart::Expression(inner_expr) => {
                        walk_expression(inner_expr, collector);
                    }
                    StringPart::BracedExpression(braced) => {
                        walk_expression(braced.expression, collector);
                    }
                    StringPart::Literal(_) => {}
                }
            }
        }
        // ── Constant access ──
        Expression::ConstantAccess(_) => {}
        // ── Pipe operator (PHP 8.5) ──
        Expression::Pipe(pipe) => {
            walk_expression(pipe.input, collector);
            walk_expression(pipe.callable, collector);
        }
        // ── First-class callable / partial application ──
        // The arguments bound here are evaluated, or taken by reference,
        // when the callable is made.
        Expression::PartialApplication(partial) => match partial {
            PartialApplication::Function(func_pa) => {
                walk_expression(func_pa.function, collector);
                walk_function_call_arguments(
                    func_pa.function,
                    (&func_pa.argument_list).into(),
                    collector,
                );
            }
            PartialApplication::Method(method_pa) => {
                walk_expression(method_pa.object, collector);
                walk_member_selector_read(&method_pa.method, collector);
                walk_method_call_arguments_inner(
                    method_pa.object,
                    &method_pa.method,
                    (&method_pa.argument_list).into(),
                    collector,
                );
            }
            PartialApplication::StaticMethod(static_pa) => {
                walk_expression(static_pa.class, collector);
                walk_member_selector_read(&static_pa.method, collector);
                walk_static_method_call_arguments(
                    static_pa.class,
                    &static_pa.method,
                    (&static_pa.argument_list).into(),
                    collector,
                );
            }
        },
        // ── Anonymous class ──
        Expression::AnonymousClass(anon) => {
            if let Some(ref args) = anon.argument_list {
                walk_unknown_call_arguments(args.into(), collector);
            }
            // Skip members — anonymous class body is a separate scope.
        }

        // Non-navigable expressions (literals, identifiers, magic constants, etc.)
        Expression::Literal(_)
        | Expression::MagicConstant(_)
        | Expression::Identifier(_)
        | Expression::Error(_) => {}

        _ => {}
    }
}

/// Walk an expression that appears in a write position (LHS of
/// assignment, foreach binding, unset argument, etc.).
///
/// See also [`walk_expression_as_readwrite`] for by-reference foreach bindings.
fn walk_expression_as_write(expr: &Expression<'_>, collector: &mut Collector<'_>) {
    match expr {
        Expression::Variable(Variable::Direct(dv)) => {
            let name = bytes_to_str(dv.name).to_string();
            collector.push_access(name, dv.span().start.offset, AccessKind::Write);
        }
        Expression::Variable(Variable::Indirect(iv)) => {
            collector.push_dynamic_scope_access(iv.span().start.offset, None);
            walk_expression(iv.expression, collector);
        }
        Expression::Variable(Variable::Nested(nv)) => {
            collector.push_dynamic_scope_access(nv.span().start.offset, None);
            walk_variable_read(nv.variable, collector);
        }
        Expression::Array(array) => {
            // Array destructuring: `[$a, $b] = …`
            for element in array.elements.iter() {
                match element {
                    ArrayElement::KeyValue(kv) => {
                        walk_expression(kv.key, collector);
                        walk_expression_as_write(kv.value, collector);
                    }
                    ArrayElement::Value(v) => {
                        walk_expression_as_write(v.value, collector);
                    }
                    ArrayElement::Variadic(spread) => {
                        walk_expression_as_write(spread.value, collector);
                    }
                    ArrayElement::Missing(_) => {}
                }
            }
        }
        Expression::List(list) => {
            // list() destructuring: `list($a, $b) = …`
            for entry in list.elements.iter() {
                match entry {
                    ArrayElement::KeyValue(kv) => {
                        walk_expression(kv.key, collector);
                        walk_expression_as_write(kv.value, collector);
                    }
                    ArrayElement::Value(v) => {
                        walk_expression_as_write(v.value, collector);
                    }
                    ArrayElement::Variadic(spread) => {
                        walk_expression_as_write(spread.value, collector);
                    }
                    ArrayElement::Missing(_) => {}
                }
            }
        }
        Expression::ArrayAccess(access) => {
            // `$arr[0] = …` — the array itself is being read-written.
            if let Expression::Variable(Variable::Direct(dv)) = access.array {
                let name = bytes_to_str(dv.name).to_string();
                collector.push_access(name, dv.span().start.offset, AccessKind::ReadWrite);
            } else {
                walk_expression_as_write(access.array, collector);
            }
            walk_expression(access.index, collector);
        }
        Expression::ArrayAppend(append) => {
            // `$arr[] = …` — the array itself is being read-written.
            if let Expression::Variable(Variable::Direct(dv)) = append.array {
                let name = bytes_to_str(dv.name).to_string();
                collector.push_access(name, dv.span().start.offset, AccessKind::ReadWrite);
            } else {
                walk_expression_as_write(append.array, collector);
            }
        }
        Expression::Access(Access::Property(pa)) => {
            // `$obj->prop = …` — $obj is read, prop is written.
            walk_expression(pa.object, collector);
            walk_member_selector_read(&pa.property, collector);
        }
        Expression::Access(Access::NullSafeProperty(pa)) => {
            walk_expression(pa.object, collector);
            walk_member_selector_read(&pa.property, collector);
        }
        Expression::Access(Access::StaticProperty(spa)) => {
            walk_expression(spa.class, collector);
            match &spa.property {
                Variable::Direct(_) => {}
                Variable::Indirect(iv) => walk_expression(iv.expression, collector),
                Variable::Nested(nv) => walk_variable_read(nv.variable, collector),
            }
        }
        Expression::UnaryPrefix(up) if matches!(up.operator, UnaryPrefixOperator::Reference(_)) => {
            // `[&$value] = $row` — the inner variable is being written, and
            // aliases the element from here on.
            walk_expression_as_write(up.operand, collector);
            if let Some((name, offset)) = direct_variable(up.operand) {
                collector.push_reference_binding(name, offset);
            }
        }
        _ => {
            // For anything else, walk as read.
            walk_expression(expr, collector);
        }
    }
}

/// Walk an expression that is being both read and written (e.g. a
/// by-reference foreach binding like `&$value`).
fn walk_expression_as_readwrite(expr: &Expression<'_>, collector: &mut Collector<'_>) {
    match expr {
        Expression::UnaryPrefix(up) if matches!(up.operator, UnaryPrefixOperator::Reference(_)) => {
            walk_expression_as_readwrite(up.operand, collector);
        }
        Expression::Variable(Variable::Direct(dv)) => {
            let name = bytes_to_str(dv.name).to_string();
            collector.push_access(name, dv.span().start.offset, AccessKind::ReadWrite);
        }
        _ => {
            // Fallback: treat as a plain write.
            walk_expression_as_write(expr, collector);
        }
    }
}

/// The name and offset of the plain `$var` an expression denotes, after
/// unwrapping parentheses and a leading `&`.  `None` for anything that
/// is not a direct variable (`$obj->prop`, `$arr[0]`, `$$name`, …).
fn direct_variable(expr: &Expression<'_>) -> Option<(String, u32)> {
    match unwrap_parens(expr) {
        Expression::Variable(Variable::Direct(dv)) => {
            Some((bytes_to_str(dv.name).to_string(), dv.span().start.offset))
        }
        Expression::UnaryPrefix(up) if up.operator.is_reference() => direct_variable(up.operand),
        _ => None,
    }
}

/// Walk a variable in read position.
fn walk_variable_read(var: &Variable<'_>, collector: &mut Collector<'_>) {
    match var {
        Variable::Direct(dv) => {
            let name = bytes_to_str(dv.name).to_string();
            let offset = dv.span().start.offset;
            if name == "$this" {
                collector.has_this_or_self = true;
            }
            collector.push_access(name, offset, AccessKind::Read);
        }
        Variable::Indirect(iv) => {
            collector.push_dynamic_scope_access(iv.span().start.offset, None);
            walk_expression(iv.expression, collector);
        }
        Variable::Nested(nv) => {
            collector.push_dynamic_scope_access(nv.span().start.offset, None);
            walk_variable_read(nv.variable, collector);
        }
    }
}

/// Record a call to a function that reaches local variables by name
/// (`compact()`, `extract()`, `get_defined_vars()`).
fn record_by_name_scope_call(call: &FunctionCall<'_>, collector: &mut Collector<'_>) {
    let Expression::Identifier(ident) = call.function else {
        return;
    };
    let name = ident.value();
    let name = name.strip_prefix(b"\\").unwrap_or(name);
    let offset = call.span().start.offset;
    if name.eq_ignore_ascii_case(b"compact") {
        let mut names = Vec::new();
        let mut complete = true;
        for arg in call.argument_list.arguments.iter() {
            complete &= collect_compact_names(arg.value(), &mut names);
        }
        if !complete {
            collector.push_dynamic_scope_access(offset, None);
        }
        for name in names {
            collector.push_dynamic_scope_access(offset, Some(name));
        }
    } else if name.eq_ignore_ascii_case(b"extract")
        || name.eq_ignore_ascii_case(b"get_defined_vars")
    {
        collector.push_dynamic_scope_access(offset, None);
    }
}

/// Collect the variable names (with `$` prefix) one `compact()` argument
/// names: a string literal, or an array of them, nested arbitrarily.
/// Returns `false` when part of the argument is only known at runtime.
fn collect_compact_names(expr: &Expression<'_>, names: &mut Vec<String>) -> bool {
    match unwrap_parens(expr) {
        Expression::Literal(Literal::String(s)) => {
            match s.value.and_then(crate::atom::literal_bytes_to_str) {
                Some(value) => {
                    names.push(format!("${value}"));
                    true
                }
                None => false,
            }
        }
        Expression::Array(array) => collect_compact_element_names(&array.elements, names),
        Expression::LegacyArray(array) => collect_compact_element_names(&array.elements, names),
        _ => false,
    }
}

fn collect_compact_element_names(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    names: &mut Vec<String>,
) -> bool {
    elements.iter().all(|element| match element {
        ArrayElement::KeyValue(kv) => collect_compact_names(kv.value, names),
        ArrayElement::Value(v) => collect_compact_names(v.value, names),
        ArrayElement::Variadic(_) => false,
        ArrayElement::Missing(_) => true,
    })
}

/// Walk an assignment expression.
fn walk_assignment(assignment: &Assignment<'_>, collector: &mut Collector<'_>) {
    // Determine if this is a compound assignment (`+=`, `.=`, etc.)
    let is_compound = !assignment.operator.is_assign();
    let mut written = Vec::new();

    if is_compound {
        // Compound assignment: LHS is both read and written.
        if let Expression::Variable(Variable::Direct(dv)) = assignment.lhs {
            let name = bytes_to_str(dv.name).to_string();
            collector.push_access(name, dv.span().start.offset, AccessKind::ReadWrite);
        } else {
            walk_expression(assignment.lhs, collector);
        }
    } else {
        // Simple assignment: LHS is written, once the RHS is evaluated.
        let outer = collector.flow.defer_writes();
        walk_expression_as_write(assignment.lhs, collector);
        written = collector.flow.take_deferred(outer);
        if matches!(
            unwrap_parens(assignment.rhs),
            Expression::Literal(Literal::Null(_))
        ) {
            for &access in &written {
                collector.flow.mark_null(access as usize);
            }
        }
    }

    // Reference assignment (`$a = &$b`): both sides now alias the same
    // value, so a later write to either one is a write by reference.
    // Walking the RHS records the binding of `$b`.
    if !is_compound
        && assignment.rhs.is_reference()
        && let Some((name, offset)) = direct_variable(assignment.lhs)
    {
        collector.push_reference_binding(name, offset);
    }

    // RHS is always read, though `??=` may not get to it.
    if matches!(assignment.operator, AssignmentOperator::Coalesce(_)) {
        let skipped = collector.flow.fork();
        walk_expression(assignment.rhs, collector);
        collector.flow.join(skipped);
    } else {
        walk_expression(assignment.rhs, collector);
    }
    collector.flow.apply_deferred(written);
}

/// The arguments of a call or of a partial application, whose placeholders
/// keep their positions.
struct CallArguments<'a, A> {
    /// The byte offset just after the `(`.
    start: u32,
    args: &'a [A],
    /// Whether these are bound in a partial application, whose closure
    /// holds on to every reference it is given.
    is_partial: bool,
}

impl<A> std::clone::Clone for CallArguments<'_, A> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<A> Copy for CallArguments<'_, A> {}

impl<'a, 'arena> From<&'a ArgumentList<'arena>> for CallArguments<'a, Argument<'arena>> {
    fn from(list: &'a ArgumentList<'arena>) -> Self {
        Self {
            start: list.left_parenthesis.end.offset,
            args: list.arguments.nodes,
            is_partial: false,
        }
    }
}

impl<'a, 'arena> From<&'a PartialArgumentList<'arena>>
    for CallArguments<'a, PartialArgument<'arena>>
{
    fn from(list: &'a PartialArgumentList<'arena>) -> Self {
        Self {
            start: list.left_parenthesis.end.offset,
            args: list.arguments.nodes,
            is_partial: true,
        }
    }
}

/// Record the variables a call passes that its callee may keep a reference
/// to: those at the `written` positions, or every one when the callee is
/// not known.
fn record_reference_arguments(
    arguments: CallArguments<'_, impl CallArgument>,
    written: Option<&[usize]>,
    collector: &mut Collector<'_>,
) {
    if !collector.flow.is_enabled() {
        return;
    }
    for (index, arg) in arguments.args.iter().enumerate() {
        if written.is_none_or(|written| written.contains(&index))
            && let Some((name, offset)) = arg.passed().and_then(direct_variable)
        {
            collector.flow.add_reference_argument(name, offset);
        }
    }
}

/// Walk the arguments of a call whose callee cannot be named.
fn walk_unknown_call_arguments(
    arguments: CallArguments<'_, impl CallArgument>,
    collector: &mut Collector<'_>,
) {
    record_reference_arguments(arguments, None, collector);
    walk_arguments(arguments, collector);
}

/// Walk arguments in a function/method call.
fn walk_arguments(arguments: CallArguments<'_, impl CallArgument>, collector: &mut Collector<'_>) {
    for value in arguments.args.iter().filter_map(CallArgument::passed) {
        walk_expression(value, collector);
    }
}

/// Known PHP functions with by-reference out-parameters.
///
/// Each entry maps a function name to a list of 0-based argument
/// positions that are by-reference out-parameters.  When the scope
/// collector encounters a call to one of these functions, those
/// argument positions are recorded as writes instead of reads.
const BY_REF_OUT_PARAMS: &[(&str, &[usize])] = &[
    // Regex
    ("preg_match", &[2]),
    ("preg_match_all", &[2]),
    ("preg_replace", &[4]),
    ("preg_replace_callback", &[4]),
    // String/parsing
    ("exec", &[1, 2]),
    ("mb_parse_str", &[1]),
    ("parse_str", &[1]),
    ("similar_text", &[2]),
    ("sscanf", &[2, 3, 4, 5, 6, 7]),
    // cURL
    ("curl_multi_exec", &[1]),
    ("curl_multi_info_read", &[1]),
    // Sockets/streams
    ("fsockopen", &[2, 3]),
    ("pfsockopen", &[2, 3]),
    ("socket_create_pair", &[3]),
    ("stream_socket_accept", &[2]),
    ("stream_socket_client", &[1, 2]),
    ("stream_socket_recvfrom", &[3]),
    ("stream_socket_server", &[1, 2]),
    // OpenSSL
    ("openssl_csr_new", &[1]),
    ("openssl_encrypt", &[6]),
    ("openssl_open", &[1]),
    ("openssl_pkey_export", &[1]),
    ("openssl_pkcs12_export", &[1]),
    ("openssl_pkcs12_read", &[1]),
    ("openssl_public_encrypt", &[1]),
    ("openssl_random_pseudo_bytes", &[1]),
    ("openssl_seal", &[1, 2, 6]),
    ("openssl_sign", &[1]),
    // Process
    ("pcntl_wait", &[0]),
    ("pcntl_waitpid", &[1]),
    // Image
    ("exif_thumbnail", &[1, 2, 3]),
    ("getimagesize", &[1]),
    ("getimagesizefromstring", &[1]),
    // DNS
    ("dns_get_mx", &[1, 2]),
    ("dns_get_record", &[2, 3]),
    ("getmxrr", &[1, 2]),
    // File/IO
    ("flock", &[2]),
    // IPC
    ("msg_receive", &[2, 4, 7]),
    ("msg_send", &[5]),
    // LDAP
    ("ldap_parse_result", &[2, 3, 4, 5, 6]),
    // Misc
    ("getopt", &[2]),
    ("grapheme_extract", &[4]),
    ("headers_sent", &[0, 1]),
];

/// Walk arguments for a direct function call, treating known
/// by-reference out-parameters as writes.
fn walk_function_call_arguments(
    function: &Expression<'_>,
    arguments: CallArguments<'_, impl CallArgument>,
    collector: &mut Collector<'_>,
) {
    // Try to extract a function name, as written.
    let written_name = match function {
        Expression::Identifier(ident) => bytes_to_str(ident.value()),
        // A call of a value (`$fn($out)`, `($this->handler)($out)`).
        _ => {
            walk_call_arguments(
                &ByRefCallKind::CallAt(arguments.start),
                arguments,
                collector,
            );
            return;
        }
    };
    // `\preg_match` names the same builtin the table lists.
    let func_name = written_name.strip_prefix('\\').unwrap_or(written_name);

    // The table needs no lookup, but it only knows positions: a named
    // argument is matched against the declaration when there is one.
    let listed = BY_REF_OUT_PARAMS
        .iter()
        .find(|(name, _)| *name == func_name)
        .map(|(_, positions)| *positions);
    let has_named = || arguments.args.iter().any(|arg| arg.label().is_some());
    let written = match listed {
        Some(positions) if !has_named() => positions.to_vec(),
        _ => {
            let resolved = resolve_written_arguments(
                &ByRefCallKind::Function(written_name),
                arguments,
                collector,
            );
            // No listed function holds on to its arguments itself.
            if listed.is_none() {
                record_reference_arguments(arguments, resolved.as_deref(), collector);
            }
            resolved.unwrap_or_else(|| listed.unwrap_or_default().to_vec())
        }
    };
    if listed.is_some() && arguments.is_partial {
        record_reference_arguments(arguments, Some(&written), collector);
    }
    // By-ref out-parameters are recorded as ReadWrite: the variable is
    // "used" by being passed to the function, even though the function
    // overwrites it.  This prevents false "unused variable" diagnostics
    // for variables that exist solely to satisfy PHP's API (e.g.
    // `getmxrr($domain, $dummy)`).
    walk_arguments_writing(arguments, &written, collector);
}

/// Walk a member-name selector (the `method` in `$obj->{$name}()` or the
/// property in `$obj->{$name}`) as a read position.  A dynamic selector
/// references a local variable that must count as used: `Variable`
/// (`$obj->$name()`) and braced `Expression` (`$obj->{$name}()`) forms
/// both read whatever variable they contain.  Static `Identifier` and
/// `Missing` selectors contain no variable reads.
fn walk_member_selector_read(
    selector: &ClassLikeMemberSelector<'_>,
    collector: &mut Collector<'_>,
) {
    match selector {
        ClassLikeMemberSelector::Identifier(_) | ClassLikeMemberSelector::Missing(_) => {}
        ClassLikeMemberSelector::Variable(var) => walk_variable_read(var, collector),
        ClassLikeMemberSelector::Expression(selector) => {
            walk_expression(selector.expression, collector)
        }
    }
}

/// Walk arguments for an instance method call (`$obj->method(...)`),
/// checking the optional resolver for by-reference parameter positions.
///
/// Same idea as free-function out-params (`preg_match(..., $matches)`):
/// by-ref parameters define the variable at the call site.  When the AST
/// names the receiver's class (`$this->…`, `new A()->…`) the resolver
/// looks the method up directly; any other receiver is resolved by type
/// inference at the call site.
fn walk_method_call_arguments_inner(
    object: &Expression<'_>,
    method: &ClassLikeMemberSelector<'_>,
    arguments: CallArguments<'_, impl CallArgument>,
    collector: &mut Collector<'_>,
) {
    let ClassLikeMemberSelector::Identifier(ident) = method else {
        walk_unknown_call_arguments(arguments, collector);
        return;
    };
    let method_name = bytes_to_str(ident.value);

    let object = unwrap_parens(object);
    let is_relative_new = |inst: &Instantiation<'_>| {
        matches!(
            unwrap_parens(inst.class),
            Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_)
        )
    };
    let class_name = match object {
        Expression::Instantiation(inst) => match unwrap_parens(inst.class) {
            Expression::Identifier(ident) => Some(bytes_to_str(ident.value())),
            _ if is_relative_new(inst) => collector.enclosing_class_name(),
            _ => None,
        },
        Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
            collector.enclosing_class_name()
        }
        _ => None,
    };
    let kind = match class_name {
        Some(class_name) => ByRefCallKind::InstanceMethod(class_name, method_name),
        None => ByRefCallKind::CallAt(arguments.start),
    };

    let written = resolve_written_arguments(&kind, arguments, collector);
    record_reference_arguments(arguments, written.as_deref(), collector);
    walk_arguments_writing(arguments, &written.unwrap_or_default(), collector);
}

/// Walk a call's arguments, those the callee `kind` describes takes by
/// reference as writes.
fn walk_call_arguments(
    kind: &ByRefCallKind<'_>,
    arguments: CallArguments<'_, impl CallArgument>,
    collector: &mut Collector<'_>,
) {
    let written = resolve_written_arguments(kind, arguments, collector);
    record_reference_arguments(arguments, written.as_deref(), collector);
    walk_arguments_writing(arguments, &written.unwrap_or_default(), collector);
}

/// The indices, in call order, of the arguments the call `kind` describes
/// passes by reference.  `None` when the resolver cannot find the callee,
/// or no argument is one a by-ref parameter could define.
fn resolve_written_arguments(
    kind: &ByRefCallKind<'_>,
    arguments: CallArguments<'_, impl CallArgument>,
    collector: &Collector<'_>,
) -> Option<Vec<usize>> {
    let resolver = collector.by_ref_resolver?;
    // Only an argument a by-ref parameter could define needs the callee:
    // anything else walks the same either way.
    if !arguments
        .args
        .iter()
        .any(|arg| arg.passed().is_some_and(is_by_ref_write_target))
    {
        return None;
    }
    let parameters = resolver(kind, collector.enclosing_class_name())?;
    if !parameters.iter().any(|param| param.is_reference) {
        return Some(Vec::new());
    }
    Some(
        resolve_declared_arg_indices(&parameters, arguments.args)
            .into_iter()
            .enumerate()
            .filter(|(_, param)| param.is_some_and(|param| parameters[param].is_reference))
            .map(|(arg, _)| arg)
            .collect(),
    )
}

/// Walk a call's arguments, those at the `written` positions as writes.
fn walk_arguments_writing(
    arguments: CallArguments<'_, impl CallArgument>,
    written: &[usize],
    collector: &mut Collector<'_>,
) {
    if written.is_empty() {
        walk_arguments(arguments, collector);
        return;
    }
    for (idx, arg) in arguments.args.iter().enumerate() {
        let Some(value) = arg.passed() else {
            continue;
        };
        if written.contains(&idx) {
            walk_expression_as_readwrite(value, collector);
        } else {
            walk_expression(value, collector);
        }
    }
}

/// Whether passing `expr` to a by-reference parameter writes a local
/// variable: a plain `$var` other than `$this`, or an element of one.
fn is_by_ref_write_target(expr: &Expression<'_>) -> bool {
    match unwrap_parens(expr) {
        Expression::Variable(Variable::Direct(dv)) => dv.name != b"$this",
        Expression::ArrayAccess(access) => is_by_ref_write_target(access.array),
        Expression::ArrayAppend(append) => is_by_ref_write_target(append.array),
        _ => false,
    }
}

fn walk_static_method_call_arguments(
    class: &Expression<'_>,
    method: &ClassLikeMemberSelector<'_>,
    arguments: CallArguments<'_, impl CallArgument>,
    collector: &mut Collector<'_>,
) {
    // Extract the class name from the AST.
    let class_name = match class {
        Expression::Identifier(ident) => bytes_to_str(ident.value()),
        Expression::Self_(_) => "self",
        Expression::Static(_) => "static",
        Expression::Parent(_) => "parent",
        _ => {
            walk_unknown_call_arguments(arguments, collector);
            return;
        }
    };

    let method_name = match method {
        ClassLikeMemberSelector::Identifier(ident) => bytes_to_str(ident.value),
        // Variable method name (`Cls::$method()`) — can't resolve statically.
        _ => {
            walk_unknown_call_arguments(arguments, collector);
            return;
        }
    };

    walk_call_arguments(
        &ByRefCallKind::StaticMethod(class_name, method_name),
        arguments,
        collector,
    );
}

/// Walk arguments for a constructor call (`new Cls(...)`), checking
/// the optional resolver for by-reference parameter positions.
fn walk_constructor_arguments(
    inst: &Instantiation<'_>,
    arguments: CallArguments<'_, impl CallArgument>,
    collector: &mut Collector<'_>,
) {
    // Extract the class name from the AST.
    let class_name = match inst.class {
        Expression::Identifier(ident) => bytes_to_str(ident.value()),
        Expression::Self_(_) => "self",
        Expression::Static(_) => "static",
        Expression::Parent(_) => "parent",
        _ => {
            walk_unknown_call_arguments(arguments, collector);
            return;
        }
    };

    walk_call_arguments(
        &ByRefCallKind::Constructor(class_name),
        arguments,
        collector,
    );
}

/// Walk array elements in a read context.
fn walk_array_element(element: &ArrayElement<'_>, collector: &mut Collector<'_>) {
    match element {
        ArrayElement::KeyValue(kv) => {
            walk_expression(kv.key, collector);
            walk_expression(kv.value, collector);
        }
        ArrayElement::Value(v) => {
            walk_expression(v.value, collector);
        }
        ArrayElement::Variadic(spread) => {
            walk_expression(spread.value, collector);
        }
        ArrayElement::Missing(_) => {}
    }
}

/// Walk a closure expression.
///
/// Creates a new frame for the closure body.  Records `use()` captures
/// and parameter declarations as writes in the new frame.
fn walk_closure(closure: &Closure<'_>, collector: &mut Collector<'_>) {
    let body_start = closure.body.left_brace.start.offset;
    let body_end = closure.body.right_brace.end.offset;

    let mut captures = Vec::new();
    if let Some(ref use_clause) = closure.use_clause {
        let mut items = Vec::new();
        for var in use_clause.variables.iter() {
            let name = bytes_to_str(var.variable.name).to_string();
            let is_ref = var.ampersand.is_some();
            captures.push((name.clone(), is_ref));
            let var_span = var.variable.span();
            items.push(ClosureUseItem {
                name: name.clone(),
                start: var
                    .ampersand
                    .map_or(var_span.start.offset, |a| a.start.offset),
                end: var_span.end.offset,
            });

            // The captured variable is a read in the outer scope at the
            // `use(...)` site.  A by-reference capture is also a write
            // there: PHP auto-vivifies the outer variable as `null` when
            // it does not exist yet, so the capture itself declares it.
            let kind = if is_ref {
                AccessKind::ReadWrite
            } else {
                AccessKind::Read
            };
            collector.push_access_with_role(
                name,
                var_span.start.offset,
                kind,
                AccessRole::ClosureUse,
            );
        }
        collector.closure_use_lists.push(ClosureUseList {
            frame_start: body_start,
            clause_start: use_clause.r#use.span().start.offset,
            clause_end: use_clause.right_parenthesis.end.offset,
            items,
        });
    }

    let param_names: Vec<String> = closure
        .parameter_list
        .parameters
        .iter()
        .map(|p| bytes_to_str(p.variable.name).to_string())
        .collect();

    let around = collector.flow.begin_closure();
    collector.push_frame(Frame {
        start: body_start,
        end: body_end,
        kind: FrameKind::Closure,
        parameters: param_names,
        is_static: closure.r#static.is_some(),
    });

    for param in closure.parameter_list.parameters.iter() {
        let name = bytes_to_str(param.variable.name).to_string();
        let offset = param.variable.span().start.offset;
        collector.push_access_with_role(
            name.clone(),
            offset,
            AccessKind::Write,
            AccessRole::Parameter,
        );
        if param.ampersand.is_some() {
            collector.push_reference_binding(name, offset);
        }
    }

    // Record captures as writes in the closure frame.  A `use (&$x)`
    // capture aliases the outer variable for the whole closure body.
    for (cap_name, is_ref) in &captures {
        collector.push_access_with_role(
            cap_name.clone(),
            body_start,
            AccessKind::Write,
            AccessRole::ClosureCapture,
        );
        if *is_ref {
            collector.push_reference_binding(cap_name.clone(), body_start);
        }
    }

    for stmt in closure.body.statements.iter() {
        walk_statement(stmt, collector);
    }

    collector.pop_frame();
    collector.flow.end_closure(around);
}

/// Walk an arrow function expression.
///
/// Creates a new frame for the arrow function body expression.  Arrow
/// functions implicitly capture all outer variables by value.
fn walk_arrow_function(arrow: &ArrowFunction<'_>, collector: &mut Collector<'_>) {
    let body_start = arrow.arrow.start.offset;
    let body_end = arrow.expression.span().end.offset;

    let param_names: Vec<String> = arrow
        .parameter_list
        .parameters
        .iter()
        .map(|p| bytes_to_str(p.variable.name).to_string())
        .collect();

    let around = collector.flow.begin_closure();
    let params_start = collector.accesses.len();
    collector.push_frame(Frame {
        start: body_start,
        end: body_end,
        kind: FrameKind::ArrowFunction,
        parameters: param_names,
        is_static: arrow.r#static.is_some(),
    });

    for param in arrow.parameter_list.parameters.iter() {
        let name = bytes_to_str(param.variable.name).to_string();
        let offset = param.variable.span().start.offset;
        collector.push_access_with_role(
            name.clone(),
            offset,
            AccessKind::Write,
            AccessRole::Parameter,
        );
        if param.ampersand.is_some() {
            collector.push_reference_binding(name, offset);
        }
    }

    let params_end = collector.accesses.len();
    walk_expression(arrow.expression, collector);

    collector.pop_frame();
    collector.flow.end_closure(around);
    collector
        .flow
        .capture(params_start, params_end, collector.accesses.len());
}
