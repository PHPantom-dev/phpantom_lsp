use super::*;

use mago_span::HasSpan;

use crate::atom::bytes_to_str;
use crate::parser::extract_hint_type;
use crate::php_type::{PhpType, TypeKind};
use crate::types::ResolvedType;

/// Bind the exception variable a `catch` clause names into `scope`.
///
/// A clause that names none (`catch (LogicException)`) binds nothing.  A
/// hint naming a class that cannot be loaded still binds the named type,
/// the way `new UndeclaredFoo()` does, so the variable joins the scope
/// after the `try` rather than keeping whatever it held before.
fn bind_catch_variable(
    catch: &TryCatchClause<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Some(ref var) = catch.variable else {
        return;
    };
    let parsed_hint = caught_as_throwable(
        ctx.written_names()
            .resolve_hint(&extract_hint_type(&catch.hint)),
        ctx,
    );
    let resolved = crate::type_engine::type_resolution::type_hint_to_classes_typed(
        &parsed_hint,
        &ctx.current_class.fqn(),
        ctx.file.all_classes,
        ctx.file.class_loader,
    );
    let exception_types = if resolved.is_empty() {
        vec![ResolvedType::from_type_string(parsed_hint)]
    } else {
        ResolvedType::from_classes_with_hint(resolved, parsed_hint)
    };
    scope.set(bytes_to_str(var.name), exception_types);
}

/// A caught value is always a `Throwable`, so a caught name not known to
/// be one (an undeclared class, an interface that does not extend it) is
/// read as its intersection with `Throwable`.
fn caught_as_throwable(hint: PhpType, ctx: &ForwardWalkCtx<'_>) -> PhpType {
    let proven = |name: &str| {
        name.eq_ignore_ascii_case("Throwable")
            || (ctx.file.class_loader)(crate::class_lookup::Fqn::new(name)).is_some_and(|class| {
                crate::class_lookup::is_subtype_of(&class, "Throwable", ctx.file.class_loader)
            })
    };
    let mut widened = false;
    let members: Vec<PhpType> = hint
        .union_members()
        .into_iter()
        .map(|member| match member.kind() {
            TypeKind::Named(name) if !proven(name) => {
                widened = true;
                PhpType::intersection(vec![
                    member.clone(),
                    PhpType::named(crate::atom::atom("Throwable")),
                ])
            }
            _ => member.clone(),
        })
        .collect();
    if widened {
        PhpType::union(members)
    } else {
        hint
    }
}

/// Whether one of the statement's catch clauses takes `\Throwable`, so no
/// exception from the try body leaves it uncaught.
fn catches_everything(try_stmt: &Try<'_>) -> bool {
    try_stmt.catch_clauses.iter().any(|catch| {
        let hint = extract_hint_type(&catch.hint);
        let names_throwable = |ty: &PhpType| {
            ty.base_name().is_some_and(|name| {
                name.trim_start_matches('\\')
                    .eq_ignore_ascii_case("Throwable")
            })
        };
        match hint.kind() {
            TypeKind::Union(members) => members.iter().any(names_throwable),
            _ => names_throwable(&hint),
        }
    })
}

/// Walk `statements` into `scope` and return the join of the state before
/// each statement that can throw, at any depth, or `None` when none of
/// them can.
///
/// That join is what a handler for an exception thrown from the
/// statements starts from: the assignments made before the throw, but not
/// the one the throwing statement was about to make (`$x = mayThrow();`
/// leaves `$x` as it was).
///
/// When `throws` is given, what each statement can throw is added to it.
fn walk_throwing_statements<'b>(
    statements: impl Iterator<Item = &'b Statement<'b>>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    mut throws: Option<&mut ThrowPoints>,
) -> Option<ScopeState> {
    let frame = push_throw_frame(ctx.flow);
    for stmt in statements {
        let flat = matches!(
            stmt,
            Statement::Expression(_)
                | Statement::Return(_)
                | Statement::Echo(_)
                | Statement::EchoTag(_)
        );
        // What a flat statement throws is read here once for both uses; a
        // compound one records its nested throw points as it is walked.
        if flat || throws.is_some() {
            let mut stmt_throws = ThrowPoints::default();
            stmt_throws.collect(stmt, flat.then_some(&*scope), ctx);
            if flat {
                if stmt_throws.may_throw() {
                    record_throw_edge(ctx.flow, scope);
                }
                mark_throw_edge_recorded(ctx.flow, stmt);
            }
            if let Some(throws) = throws.as_deref_mut() {
                throws.absorb(stmt_throws);
            }
        }
        walk_body_forward(std::iter::once(stmt), scope, ctx);
    }
    frame.finish()
}

/// Walk the `try` body into `scope` and return the scope a `catch` clause
/// starts from (see [`walk_throwing_statements`]), or `None` when nothing
/// in the body can throw.
fn walk_try_body<'b>(
    try_stmt: &'b Try<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    throws: Option<&mut ThrowPoints>,
) -> Option<ScopeState> {
    walk_throwing_statements(try_stmt.block.statements.iter(), scope, ctx, throws)
}

/// Walk a `catch` clause from `catch_entry` and return the scope it
/// finishes with.
///
/// When `thrown` is given, the state before each statement of the clause
/// that can throw is merged into it: an exception the clause throws
/// partway through still runs the `finally` block.
fn walk_catch<'b>(
    catch: &'b TryCatchClause<'b>,
    catch_entry: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    thrown: Option<&mut Option<ScopeState>>,
) -> ScopeState {
    let mut catch_scope = catch_entry.clone();
    bind_catch_variable(catch, &mut catch_scope, ctx);
    let statements = catch.block.statements.iter();
    match thrown {
        Some(thrown) => {
            if let Some(entry) = walk_throwing_statements(statements, &mut catch_scope, ctx, None) {
                merge_into(thrown, entry);
            }
        }
        None => walk_body_forward(statements, &mut catch_scope, ctx),
    }
    catch_scope
}

fn merge_into(target: &mut Option<ScopeState>, state: ScopeState) {
    match target.as_mut() {
        Some(target) => target.merge_branch(&state),
        None => *target = Some(state),
    }
}

/// Process a `try-catch-finally` statement.
pub(crate) fn process_try<'b>(
    try_stmt: &'b Try<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let try_body_span = try_stmt.block.span();
    let cursor_in_try = ctx.cursor_offset >= try_body_span.start.offset
        && ctx.cursor_offset <= try_body_span.end.offset;

    if cursor_in_try {
        walk_body_forward(try_stmt.block.statements.iter(), scope, ctx);
        return;
    }

    let cursor_in_catch = try_stmt.catch_clauses.iter().find(|catch| {
        let catch_span = catch.block.span();
        ctx.cursor_offset >= catch_span.start.offset && ctx.cursor_offset <= catch_span.end.offset
    });
    if let Some(catch) = cursor_in_catch {
        let pre_try = scope.clone();
        *scope = walk_try_body(try_stmt, scope, ctx, None).unwrap_or(pre_try);
        bind_catch_variable(catch, scope, ctx);
        walk_body_forward(catch.block.statements.iter(), scope, ctx);
        return;
    }

    if let Some(ref finally) = try_stmt.finally_clause {
        let finally_span = finally.block.span();
        if ctx.cursor_offset >= finally_span.start.offset
            && ctx.cursor_offset <= finally_span.end.offset
        {
            // Every path through the statement runs the finally block: the
            // try body finishing, each catch finishing (even one that
            // returns or rethrows, since the block runs before it leaves),
            // an exception no catch takes, which arrives with whatever the
            // try body or catch had done when it threw, and a `return` out
            // of the try body.
            let mut throws = ThrowPoints::default();
            let return_frame = push_try_return_frame(ctx.flow);
            let pre_try = scope.clone();
            let thrown = walk_try_body(try_stmt, scope, ctx, Some(&mut throws));
            let mut uncaught = thrown
                .as_ref()
                .filter(|_| !catches_everything(try_stmt))
                .cloned();
            let catch_entry = thrown.unwrap_or(pre_try);
            let mut merged = scope.clone();
            for catch in try_stmt.catch_clauses.iter() {
                if !throws.reach(catch, ctx) {
                    continue;
                }
                let catch_scope = walk_catch(catch, &catch_entry, ctx, Some(&mut uncaught));
                merged.merge_branch(&catch_scope);
            }
            if let Some(uncaught) = &uncaught {
                merged.merge_branch(uncaught);
            }
            if let Some(returned) = return_frame.finish() {
                merged.merge_branch(&returned);
                record_return_edge(ctx.flow, &returned);
            }
            *scope = merged;
            walk_body_forward(finally.block.statements.iter(), scope, ctx);
            return;
        }
    }

    // Cursor is after the try/catch/finally.  Walk the try body and
    // merge all catch scopes.
    let mut throws = ThrowPoints::default();
    let collect = (!try_stmt.catch_clauses.is_empty()).then_some(&mut throws);
    // A `finally` block also runs on the way out of a `return` in the try
    // body or a catch, so what each one carries out is collected for it.
    let return_frame = try_stmt
        .finally_clause
        .is_some()
        .then(|| push_try_return_frame(ctx.flow));
    // A `try` this one is nested in collects what leaves this one.
    let outer_collecting = throw_edges_collecting(ctx.flow);
    // So does a `break` or `continue` out of the try body or a catch.
    let jump_marks = try_stmt
        .finally_clause
        .is_some()
        .then(|| exit_frame_marks(ctx.flow));
    let pre_try = scope.clone();
    let thrown = walk_try_body(try_stmt, scope, ctx, collect);
    let has_finally = try_stmt.finally_clause.is_some();
    // The exceptions that leave the statement: one from the try body that
    // no catch takes, or, through the `finally` block, one a catch throws
    // partway through.  Without a `finally` block a catch's own throw
    // points are recorded for the outer `try` as the catch is walked.
    let mut uncaught = thrown
        .as_ref()
        .filter(|_| (has_finally || outer_collecting) && !catches_everything(try_stmt))
        .cloned();
    let catch_entry = thrown.unwrap_or(pre_try);
    let mut try_scope = scope.clone();
    // A try body that always returns or throws never runs off its end, so
    // only the catches that carry on reach the statement after the `try`.
    // The join treats an unreachable scope as contributing nothing.
    if branch_exits_stmts(try_stmt.block.statements.iter(), &try_scope, ctx) {
        try_scope.unreachable = true;
    }

    let mut all_scopes = vec![try_scope];
    // The catches that return or rethrow, which leave through the
    // `finally` block without reaching the statement after the `try`.
    let mut exited: Option<ScopeState> = None;
    for catch in try_stmt.catch_clauses.iter() {
        throws.record_catch_types(catch, ctx);
        if !throws.reach(catch, ctx) {
            continue;
        }
        let catch_scope = walk_catch(
            catch,
            &catch_entry,
            ctx,
            has_finally.then_some(&mut uncaught),
        );
        // A catch that rethrows or returns never reaches the statement
        // after the `try`, so the state it leaves must not be merged in:
        // that is what puts the pre-try type of a variable the try body
        // assigned back into the join.
        if branch_exits_stmts(catch.block.statements.iter(), &catch_scope, ctx) {
            if has_finally {
                merge_into(&mut exited, catch_scope);
            }
            continue;
        }
        all_scopes.push(catch_scope);
    }
    let returned = return_frame.and_then(ReturnFrameGuard::finish);

    // Merge all scopes.
    let mut merged = all_scopes[0].clone();
    for s in &all_scopes[1..] {
        merged.merge_branch(s);
    }
    *scope = merged;

    if let Some(ref finally) = try_stmt.finally_clause {
        if let Some(marks) = jump_marks {
            // The block's own statements are read with the jumps by the
            // walk below; these walks only carry each jump through it.
            pass_exit_edges_since(ctx.flow, &marks, |jumped| {
                let _quiet = suspend_snapshot_recording();
                let _barrier = suspend_return_edges(ctx.flow);
                walk_body_forward(finally.block.statements.iter(), jumped, ctx);
                if !jumped.unreachable
                    && branch_exits_stmts(finally.block.statements.iter(), jumped, ctx)
                {
                    jumped.unreachable = true;
                }
            });
        }
        walk_finally_block(
            finally,
            scope,
            [exited.as_ref(), returned.as_ref(), uncaught.as_ref()],
            ctx,
        );
    }
    // The `return`s collected above still leave the enclosing body.
    if let Some(returned) = &returned {
        record_return_edge(ctx.flow, returned);
    }
    if let Some(uncaught) = &uncaught {
        record_throw_edge(ctx.flow, uncaught);
    }
}

/// Walk a `finally` block for the code after its `try` statement.
///
/// `scope` holds the paths that carry on past the statement, and `exits`
/// the ones that leave it by a `return`, a rethrowing `catch` or an
/// uncaught exception, which run the block on their way out too.  The code after the statement must only
/// see the first, while the block's own statements are read with both.  So when
/// the walk records the scopes statements are read with, the block is
/// walked twice: once for `scope`, recording nothing, and once more from
/// the join with `exits`, for the record.  A walk that records nothing
/// has no use for the second one.
///
/// Only the recording walk ever takes the second path, and a `try` nested
/// in the block is walked by the quiet one as a single walk again, so a
/// block nested `n` deep is walked `n + 1` times rather than `2^n`.
fn walk_finally_block<'b>(
    finally: &'b TryFinallyClause<'b>,
    scope: &mut ScopeState,
    exits: [Option<&ScopeState>; 3],
    ctx: &ForwardWalkCtx<'_>,
) {
    let statements = &finally.block.statements;
    let recording = is_diagnostic_scope_active() && !snapshot_recording_suspended();
    let entry = (recording && exits.iter().any(Option::is_some))
        .then(|| {
            let mut entry = scope.clone();
            for exit in exits.into_iter().flatten() {
                entry.merge_branch(exit);
            }
            entry
        })
        .filter(|entry| !entry.walks_the_same_as(scope));
    let Some(mut entry) = entry else {
        walk_body_forward(statements.iter(), scope, ctx);
        return;
    };
    {
        let _quiet = suspend_snapshot_recording();
        walk_body_forward(statements.iter(), scope, ctx);
    }
    // This walk is only there for the record, so it must leave nothing else
    // behind: the returns the block makes were recorded by the one above.
    let _barrier = suspend_return_edges(ctx.flow);
    walk_body_forward(statements.iter(), &mut entry, ctx);
}

/// Process a `switch` statement.
///
/// PHP evaluates the subject once, then compares it with each label in
/// turn (with `==`) until one matches, and runs the statements from that
/// label on.  So a label is only evaluated where every label before it
/// failed, an arm is entered where one of the labels leading into it
/// matched, and `default` is entered where every label failed, wherever it
/// is written.  An arm that does not end in a jump runs on into the next
/// one, which then also starts from what that arm left.
///
/// Only one way through the arms runs, so each arm is walked on its own
/// scope and what leaves the `switch` is joined: the `break`s, the last
/// arm running off its end, and, without a `default`, the subject matching
/// no label at all.
pub(crate) fn process_switch<'b>(
    switch: &'b Switch<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    process_expr(switch.expression, scope, ctx);
    // A cursor inside the subject is answered by the scope the subject
    // walk reached it with; nothing an arm does is in force there yet.
    let subject_span = switch.expression.span();
    if ctx.cursor_offset >= subject_span.start.offset
        && ctx.cursor_offset <= subject_span.end.offset
    {
        return;
    }

    let cases: Vec<_> = switch.body.cases().iter().collect();
    if cases.is_empty() {
        return;
    }
    let pre_switch_scope = scope.clone();

    // Every label is evaluated before any arm is walked, since `default`
    // needs to know where all of them failed.  `evaluated` holds, for each
    // label, the scope it was evaluated on, with whatever it wrote.
    let mut failed = pre_switch_scope.clone();
    let mut evaluated: Vec<Option<ScopeState>> = Vec::with_capacity(cases.len());
    let mut labels_wrote = false;
    for case in &cases {
        match case {
            SwitchCase::Expression(c) => {
                labels_wrote |= process_expr_writes(c.expression, &mut failed, ctx);
                evaluated.push(Some(failed.clone()));
                apply_subject_mismatch_narrowing(
                    switch.expression,
                    &[c.expression],
                    false,
                    &mut failed,
                    ctx,
                );
            }
            SwitchCase::Default(_) => evaluated.push(None),
        }
    }

    // PHP counts a `switch` as a breakable structure: a `break;` in a case
    // arm leaves the switch (and must not be attributed to an enclosing
    // loop, which is what a `break 2` would target).  PHP treats a
    // `continue` that targets the `switch` as a `break` too.
    let mut branch_scopes: Vec<ScopeState> = Vec::new();
    // What the arm before ran off its end with, carrying on into the next.
    let mut fell_through: Option<ScopeState> = None;
    let mut group_start = 0;
    for (index, case) in cases.iter().enumerate() {
        let stmts: Vec<_> = case.statements().iter().collect();
        // A case with no statements shares the arm of the case after it.
        if stmts.is_empty() && index + 1 < cases.len() {
            continue;
        }
        let group = group_start..=index;
        group_start = index + 1;
        let entered = switch_arm_entry(
            switch.expression,
            &cases[group.clone()],
            &evaluated[group],
            &failed,
            labels_wrote,
            ctx,
        );
        let mut case_scope = match fell_through.take() {
            Some(mut fell) => {
                fell.merge_branch(&entered);
                fell
            }
            None => entered,
        };

        let arm_jumps_out = branch_exits_stmts(stmts.iter().copied(), &case_scope, ctx);
        let exit_frame = ExitFrameGuard::push(ctx.flow);
        walk_body_forward(stmts.iter().copied(), &mut case_scope, ctx);
        let arm_exits = exit_frame.pop();
        // The cursor sits in this arm, so what the arm knows at the
        // cursor is the answer, not the join of every arm after it.
        let holds_cursor = stmts
            .first()
            .zip(stmts.last())
            .is_some_and(|(first, last)| {
                ctx.cursor_offset >= first.span().start.offset
                    && ctx.cursor_offset <= last.span().end.offset
            });
        if holds_cursor {
            *scope = case_scope;
            return;
        }
        branch_scopes.extend(arm_exits.breaks);
        branch_scopes.extend(arm_exits.continues);
        // An arm that jumps out never runs off its end: an arm that throws
        // or returns hands the code after it nothing.
        if !arm_jumps_out && !case_scope.unreachable {
            fell_through = Some(case_scope);
        }
    }
    // The last arm runs off the end of the `switch`.
    branch_scopes.extend(fell_through);
    // Without a `default`, a subject that matched no label runs no arm.
    if !cases
        .iter()
        .any(|case| matches!(case, SwitchCase::Default(_)))
    {
        branch_scopes.push(failed);
    }

    // Every arm returns or throws and a `default` catches every value:
    // nothing reaches the code after the `switch`.  As with an `if` whose
    // branches all exit, the pre-switch types are the least surprising
    // answer for a cursor in that dead code.
    match ScopeState::join_all(branch_scopes) {
        Some(merged) if !merged.unreachable || pre_switch_scope.unreachable => *scope = merged,
        _ => {
            *scope = pre_switch_scope;
            scope.unreachable = true;
        }
    }
}

/// The scope a `switch` arm is entered on from the labels that lead into
/// it: `cases` holds the arm's own case and the empty ones written above
/// it, whose labels were evaluated on `evaluated`.
///
/// The arm runs where the subject matched one of the labels, and where it
/// reached `default`, which is where every label (`failed`) did not match.
/// When no label wrote, each match narrows the scope the first of them was
/// evaluated on, as the legs of one `||` would; otherwise each narrows the
/// scope its own evaluation left, which is the only one that holds its
/// writes.
fn switch_arm_entry<'b>(
    subject: &'b Expression<'b>,
    cases: &[&'b SwitchCase<'b>],
    evaluated: &[Option<ScopeState>],
    failed: &ScopeState,
    labels_wrote: bool,
    ctx: &ForwardWalkCtx<'_>,
) -> ScopeState {
    let labels: Vec<(&'b Expression<'b>, &ScopeState)> = cases
        .iter()
        .zip(evaluated)
        .filter_map(|(case, evaluated)| match case {
            SwitchCase::Expression(c) => Some((c.expression, evaluated.as_ref()?)),
            SwitchCase::Default(_) => None,
        })
        .collect();
    let mut paths: Vec<ScopeState> = Vec::new();
    if labels_wrote {
        for (label, evaluated) in &labels {
            let mut path = (*evaluated).clone();
            apply_subject_match_narrowing(subject, &[label], false, &mut path, ctx);
            paths.push(path);
        }
    } else if let Some((_, first)) = labels.first() {
        let mut path = (*first).clone();
        let exprs: Vec<&'b Expression<'b>> = labels.iter().map(|(label, _)| *label).collect();
        apply_subject_match_narrowing(subject, &exprs, false, &mut path, ctx);
        paths.push(path);
    }
    if cases
        .iter()
        .any(|case| matches!(case, SwitchCase::Default(_)))
    {
        paths.push(failed.clone());
    }
    // Every group holds a label or `default`, so some path leads in.
    ScopeState::join_all(paths).unwrap_or_else(|| failed.clone())
}
