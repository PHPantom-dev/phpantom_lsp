//! By-reference parameters and callable arguments.
//!
//! Seeds the variables a call writes through a `&$ref` parameter, and the
//! ones a callback's parameters bind when the callee invokes it before
//! returning.

use super::*;

use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::argument::Argument;
use mago_syntax::walker::Walker;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::call_resolution::{OutParamCallee, named_callees};
use crate::types::{CallableInvocation, ClassInfo, ParameterInfo, ResolvedType};

pub(crate) fn process_by_ref_closure_captures<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    match expr {
        Expression::Call(call) => {
            // The receiver runs before the arguments, and a chained call
            // (`$db->connect()->transaction(...)`) hides closure arguments
            // inside its receiver expression, so recurse into it first.
            match call {
                Call::Method(mc) => process_by_ref_closure_captures(mc.object, scope, ctx),
                Call::NullSafeMethod(mc) => process_by_ref_closure_captures(mc.object, scope, ctx),
                _ => {}
            }

            // `(function () use (&$x) { ... })()` runs the closure right
            // here, so its final variable state replaces the outer one.
            if let Call::Function(fc) = call
                && let Expression::Closure(closure) = crate::parser::unwrap_parens(fc.function)
            {
                process_by_ref_closure_capture(closure, scope, ctx, true);
            }

            let args = match call {
                Call::Function(fc) => &fc.argument_list,
                Call::Method(mc) => &mc.argument_list,
                Call::NullSafeMethod(mc) => &mc.argument_list,
                Call::StaticMethod(sc) => &sc.argument_list,
            };
            // A closure argument widens its captures like one that is only
            // defined: even a callee that runs it before returning may run
            // it no times at all (`array_walk` over an empty array).
            for arg in args.arguments.iter() {
                process_by_ref_closure_captures(arg.value(), scope, ctx);
            }

            // `$write()` on a variable still holding the closure literal it
            // was assigned runs that body here, after the arguments, just
            // as the immediately invoked closure above does.
            if let Call::Function(fc) = call
                && let Expression::Variable(Variable::Direct(var)) =
                    crate::parser::unwrap_parens(fc.function)
            {
                invoke_closure_literal_held_by(bytes_to_str(var.name), scope, ctx);
            }
        }
        // A closure that is defined but not provably invoked (stored in a
        // variable, passed somewhere opaque) may still run any time later,
        // so the types it assigns are unioned into the captured variables.
        Expression::Closure(closure) => {
            process_by_ref_closure_capture(closure, scope, ctx, false);
        }
        // `new Wrapper(function () use (&$x) { … })` hands the closure to an
        // object that invokes it later (or never), which is the
        // widen-don't-replace case the `Closure` arm handles — the point is
        // that the capture is seen at all instead of the mutation going
        // missing.  Same for a closure inside an array literal.
        Expression::Instantiation(instantiation) => {
            if let Some(ref args) = instantiation.argument_list {
                for arg in args.arguments.iter() {
                    process_by_ref_closure_captures(arg.value(), scope, ctx);
                }
            }
        }
        Expression::Array(_) | Expression::LegacyArray(_) => {
            let elements =
                crate::parser::array_literal_elements(expr).expect("an array literal has elements");
            for elem in elements.iter() {
                if let Some(value) = crate::parser::array_element_value(elem) {
                    process_by_ref_closure_captures(value, scope, ctx);
                }
            }
        }
        Expression::Parenthesized(inner) => {
            process_by_ref_closure_captures(inner.expression, scope, ctx);
        }
        Expression::Assignment(assignment) => {
            process_by_ref_closure_captures(assignment.rhs, scope, ctx);
        }
        _ => {}
    }
}

/// What a variable assigned `closure` holds, for [`ScopeState::held_closure`],
/// read off `scope` as it stands before the assignment.  `None` for a
/// closure that captures nothing by reference, since calling it cannot
/// change a local.
pub(crate) fn held_closure_of(closure: &Closure<'_>, scope: &ScopeState) -> Option<HeldClosure> {
    let use_clause = closure.use_clause.as_ref()?;
    if !use_clause
        .variables
        .iter()
        .any(|use_var| use_var.ampersand.is_some())
    {
        return None;
    }
    let mut by_value = Vec::new();
    let mut by_ref = Vec::new();
    for use_var in use_clause.variables.iter() {
        if use_var.ampersand.is_some() {
            by_ref.push(atom(bytes_to_str(use_var.variable.name)));
            continue;
        }
        let name = bytes_to_str(use_var.variable.name);
        let bare = atom(name);
        if let Some(types) = scope.locals.get(&bare) {
            by_value.push((bare, types.clone()));
        }
        for key in scope.locals.compound_keys() {
            if crate::type_engine::type_ops::condition_facts::key_reads_variable(key.as_str(), name)
                && let Some(types) = scope.locals.get(key)
            {
                by_value.push((*key, types.clone()));
            }
        }
    }
    Some(HeldClosure {
        offset: closure.span().start.offset,
        by_value,
        by_ref,
        detached: Vec::new(),
    })
}

/// Run the by-reference capturing closure literal `var_name` holds, if
/// [`ScopeState::held_closure`] says it holds one.
///
/// The scope only keeps the closure's offset, since it outlives the
/// syntax tree being walked, so the closure is found again in the parsed
/// file.  Not finding it leaves the captures as the definition widened
/// them.
fn invoke_closure_literal_held_by(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Some(held) = scope.held_closure(var_name) else {
        return;
    };
    let offset = held.offset;
    with_closure_literal_at(offset, ctx, |literal| {
        let Expression::Closure(closure) = literal else {
            return;
        };
        let captured = by_ref_captured_names(closure);
        let mut closure_scope = ScopeState::new();
        seed_closure_captures(&mut closure_scope, scope, closure);
        // The by-value captures were copied where the closure was written,
        // not here.
        if let Some(use_clause) = closure.use_clause.as_ref() {
            for use_var in use_clause.variables.iter() {
                if use_var.ampersand.is_some() {
                    continue;
                }
                let name = bytes_to_str(use_var.variable.name);
                closure_scope.locals.remove(&atom(name));
                closure_scope.locals.retain_compound(|key| {
                    !crate::type_engine::type_ops::condition_facts::key_reads_variable(
                        key.as_str(),
                        name,
                    )
                });
            }
        }
        for (key, types) in &held.by_value {
            closure_scope.locals.insert(*key, types.clone());
        }
        // A capture whose name was bound to another value since reads and
        // writes the slot it was detached from.
        for (key, types) in &held.detached {
            closure_scope.invalidate_dependent_keys(key);
            closure_scope.locals.insert(*key, types.clone());
        }
        let slots = run_by_ref_closure(
            closure,
            captured,
            closure_scope,
            scope,
            ctx,
            true,
            &held.detached,
        );
        if !slots.is_empty()
            && let Some(mut held) = scope.held_closure(var_name)
        {
            std::sync::Arc::make_mut(&mut held).detached = slots;
            scope.closure_literals.insert(atom(var_name), held);
        }
    });
}

/// Hand `read` the closure or arrow function literal that starts at
/// `offset` of the file being walked, if there is one.
pub(super) fn with_closure_literal_at(
    offset: u32,
    ctx: &ForwardWalkCtx<'_>,
    read: impl FnOnce(&Expression<'_>),
) {
    crate::parser::with_parsed_program(ctx.file.content, "closure_literal_at", |program, _| {
        let mut found = None;
        let containing = program.statements.iter().find(|stmt| {
            let span = stmt.span();
            span.start.offset <= offset && offset < span.end.offset
        });
        if let Some(stmt) = containing {
            Walker::walk_statement(&ClosureAtOffset(offset), stmt, &mut found);
        }
        if let Some(literal) = found {
            read(literal);
        }
    });
}

/// Finds the closure or arrow function literal starting at an offset.
struct ClosureAtOffset(u32);

impl<'ast, 'arena> Walker<'ast, 'arena, Option<&'ast Expression<'arena>>> for ClosureAtOffset {
    crate::ast_walk::iterative_binary_walk!(Option<&'ast Expression<'arena>>);

    fn walk_in_expression(
        &self,
        expr: &'ast Expression<'arena>,
        found: &mut Option<&'ast Expression<'arena>>,
    ) {
        if matches!(expr, Expression::Closure(_) | Expression::ArrowFunction(_))
            && expr.span().start.offset == self.0
        {
            *found = Some(expr);
        }
    }
}

/// Whether a call provably invokes its callable argument before
/// returning, so a by-ref capture's final state can *replace* the outer
/// variable rather than widen it.
///
/// Reads the callee's `@param-immediately-invoked-callable` /
/// `@param-later-invoked-callable` tag, wherever the callee is declared,
/// and otherwise follows PHPStan's defaults: a function runs what it is
/// handed through a parameter typed as a callable immediately, and a
/// method keeps it for later.  An unresolvable callee or receiver is not
/// proof either way, so it answers `false` and the caller falls back to
/// widening.
pub(crate) fn call_invokes_arg_immediately(
    call: &Call<'_>,
    selector: &ArgSelector,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    every_callee_param(call, selector, scope, ctx, &param_runs_callable_immediately)
        .unwrap_or(false)
}

/// Whether a call may run its callable argument before returning: every
/// callee it can reach has to say the parameter keeps the callable for
/// later (`@param-later-invoked-callable`) for it not to.  A callee that
/// cannot be found may run it.
pub(crate) fn call_may_invoke_arg_before_returning(
    call: &Call<'_>,
    selector: &ArgSelector,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    !every_callee_param(call, selector, scope, ctx, &|params, selector, _| {
        param_for(params, selector)
            .is_some_and(|param| param.callable_invocation == Some(CallableInvocation::Later))
    })
    .unwrap_or(false)
}

/// Whether `test` holds of the parameters of every callee `call` can reach,
/// for the parameter the `selector` argument fills.  The test is told
/// whether the callee is a function rather than a method.  `None` when the
/// callee cannot be found: a name that resolves to nothing, an unresolvable
/// receiver, or a method no class the receiver may hold has.
fn every_callee_param(
    call: &Call<'_>,
    selector: &ArgSelector,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    test: &dyn Fn(&[ParameterInfo], &ArgSelector, bool) -> bool,
) -> Option<bool> {
    let (classes, method_name, through_class) = match call {
        Call::Function(fc) => {
            let Expression::Identifier(ident) = fc.function else {
                return None;
            };
            // `outer(inner(fn () use (&$x) {...}))` for undefined
            // `outer`/`inner` gives no signal either way.
            let function = ctx.loaders.function_loader.and_then(|load| {
                load(bytes_to_str(ident.value()), fc.function.span().start.offset)
            })?;
            return Some(test(&function.parameters, selector, true));
        }
        Call::Method(MethodCall { object, method, .. })
        | Call::NullSafeMethod(NullSafeMethodCall { object, method, .. }) => {
            let ClassLikeMemberSelector::Identifier(ident) = method else {
                return None;
            };
            (
                receiver_classes(object, scope, ctx),
                bytes_to_str(ident.value),
                false,
            )
        }
        Call::StaticMethod(sc) => {
            let ClassLikeMemberSelector::Identifier(ident) = &sc.method else {
                return None;
            };
            (
                static_receiver_classes(sc.class, scope, ctx),
                bytes_to_str(ident.value),
                true,
            )
        }
    };
    // Each class the receiver may hold has to answer, or the call may land
    // on one that does otherwise.
    if classes.is_empty() {
        return None;
    }
    let mut all = true;
    for class in &classes {
        let merged = ctx.method_owner(
            class,
            method_name,
            through_class,
            scope.bound_scope.as_deref(),
        );
        let method = merged.get_method(method_name)?;
        all &= test(&method.parameters, selector, false);
    }
    Some(all)
}

/// The classes an instance call's receiver may hold.
///
/// `$this` is read from the scope like any variable, since a closure the
/// callee binds (`Closure::call()`, `@param-closure-this`) holds a `$this`
/// of another class; only where the scope holds none is it the enclosing
/// class.  Any other receiver (a property, a chained call, a new object)
/// is resolved against the scope the way the call's own type is.
pub(super) fn receiver_classes(
    object: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    let object = crate::parser::unwrap_parens(object);
    if let Expression::Variable(Variable::Direct(dv)) = object
        && dv.name == b"$this"
        && scope.get("$this").is_empty()
    {
        if ctx.current_class.name.is_empty() {
            return Vec::new();
        }
        return super::super::closure_resolution::find_owner_by_name(
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        )
        .into_iter()
        .collect();
    }
    ResolvedType::into_arced_classes(super::assignment::resolve_rhs_with_scope(
        object, scope, ctx,
    ))
}

/// The classes the class expression of a static call or `new` names
/// (`Foo::make()`, `$class::make()`, `new $class`), read against the
/// scope.
pub(super) fn static_receiver_classes(
    class_expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    let scope_resolver = |name: &str| scope.get(name).to_vec();
    let var_ctx = ctx.var_ctx_for_with_scope(
        "",
        class_expr.span().start.offset,
        &scope_resolver,
        Some(scope.proofs()),
    );
    super::super::closure_resolution::resolve_static_receiver_classes(
        class_expr,
        &var_ctx.as_resolution_ctx(),
    )
}

/// Whether the parameter the `selector` argument fills runs the callable
/// it is handed before the call returns.
///
/// A parameter whose docblock does not say is read as PHPStan reads it:
/// immediately when it belongs to a function (`of_function`) and is typed
/// as a callable, and later otherwise, since a parameter that takes
/// anything (`mixed ...$args`) may just keep what it is given.  An
/// argument no parameter takes is not proof either way.
fn param_runs_callable_immediately(
    parameters: &[ParameterInfo],
    selector: &ArgSelector,
    of_function: bool,
) -> bool {
    param_for(parameters, selector).is_some_and(|param| match param.callable_invocation {
        Some(invocation) => invocation == CallableInvocation::Immediate,
        None => of_function && param.type_hint.as_ref().is_some_and(admits_a_callable),
    })
}

/// The parameter the `selector` argument fills.
fn param_for<'p>(
    parameters: &'p [ParameterInfo],
    selector: &ArgSelector,
) -> Option<&'p ParameterInfo> {
    match selector {
        ArgSelector::Position(idx) => parameters
            .get(*idx)
            .or_else(|| parameters.last().filter(|param| param.is_variadic)),
        ArgSelector::Name(name) => parameters
            .iter()
            .find(|param| param.name.strip_prefix('$') == Some(name.as_str())),
    }
}

/// Whether `ty` is a callable type, or a union with one among its members
/// (`?callable`, `Closure|string`).
fn admits_a_callable(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Union(members) => members.iter().any(PhpType::is_callable),
        _ => ty.is_callable(),
    }
}

/// Extract a call argument's value expression and the selector that
/// identifies which parameter it fills. `next_positional` tracks the
/// running position of positional arguments (PHP requires positional
/// arguments to precede named ones, so this stays aligned with the
/// parameter list).
pub(crate) fn arg_expr_and_selector<'b>(
    arg: &'b Argument<'b>,
    next_positional: &mut usize,
) -> (&'b Expression<'b>, ArgSelector) {
    match arg {
        Argument::Positional(pos) => {
            let selector = ArgSelector::Position(*next_positional);
            *next_positional += 1;
            (pos.value, selector)
        }
        Argument::Named(named) => (
            named.value,
            ArgSelector::Name(bytes_to_str(named.name.value).to_string()),
        ),
    }
}

/// The `use (&$x)` variables a closure captures by reference, in
/// declaration order.
pub(crate) fn by_ref_captured_names(closure: &Closure<'_>) -> Vec<String> {
    closure
        .use_clause
        .as_ref()
        .map(|use_clause| {
            use_clause
                .variables
                .iter()
                .filter(|use_var| use_var.ampersand.is_some())
                .map(|use_var| bytes_to_str(use_var.variable.name).to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Refine a closure's `use (&$x)` entry types to account for the body
/// reassigning them.
///
/// The closure may run any number of times relative to whatever point is
/// being resolved (before, after, or several times around it), so a read
/// anywhere in the body — including its very first statement — must see
/// not just what the capture held before the closure literal, but also
/// whatever a previous run of the body could have left it holding:
///
/// ```php
/// $a = 0;
/// $cb = function () use (&$a): void {
///     $a; // 0|'s' — a previous run may already have assigned 's'
///     $a = 's';
/// };
/// ```
///
/// This is exactly the loop fixed-point problem
/// (`walk_loop_body_to_fixed_point`) with the closure body standing in
/// for a loop body of unknown trip count: re-walk a cursor-suppressed
/// copy of the body, union each capture's exit types back into its entry,
/// and repeat until nothing new appears. Capped by the body's own
/// assignment-dependency depth, exactly as a loop body is, and like a
/// loop's, these walks are settling walks (see
/// [`ForwardWalkCtx::settling`]) and a capture that grows from one to the
/// next is widened.
pub(crate) fn seed_by_ref_capture_fixed_point<'b>(
    closure: &'b Closure<'b>,
    closure_scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    captured: &[String],
) {
    if captured.is_empty() {
        return;
    }
    let body_stmts: Vec<&Statement<'_>> = closure.body.statements.iter().collect();
    let assignments = loop_assignments(&body_stmts, std::iter::empty(), closure_scope);
    let depth = assignments.depth;
    if depth <= 1 {
        return;
    }

    let mut discovery_ctx = ctx.for_settling_walk();
    discovery_ctx.cursor_offset = u32::MAX;
    let seed_scope = closure_scope.clone();
    let mut entry_scope = seed_scope.clone();

    for iteration in 0..depth.saturating_sub(1) {
        let mut probe = entry_scope.clone();
        let return_frame = push_return_frame(discovery_ctx.flow);
        walk_body_forward(body_stmts.iter().copied(), &mut probe, &discovery_ctx);
        if let Some(returned) = return_frame.finish() {
            probe.merge_branch(&returned);
        }

        let mut next_entry = seed_scope.clone();
        let mut changed = false;
        for var_name in captured {
            // A run that leaves the capture holding a value nothing could
            // type means the next run may start with anything in it.
            // Joining an empty exit into the seed would keep the seed's
            // own type instead, and a check on it would then rule out the
            // value the previous run stored.
            if probe.contains(var_name) && probe.get(var_name).is_empty() {
                if !entry_scope.get(var_name).is_empty() {
                    changed = true;
                }
                next_entry.set_untyped(var_name);
                continue;
            }
            let mut combined = seed_scope.get(var_name).to_vec();
            ResolvedType::extend_unique(&mut combined, probe.get(var_name).to_vec());
            // A counter grows on every run, as it does in a loop, and so does
            // what an array counts in its entries once a run has written them.
            // A value nested in itself on every run is folded into a type
            // that contains itself first.
            if assignments.self_dependent.contains(var_name) {
                if let Some(folded) = super::loops::fold_recursion(
                    seed_scope.get(var_name),
                    entry_scope.get(var_name),
                    &combined,
                    crate::php_type::Folding::Entry,
                ) {
                    combined = folded;
                }
                if let Some(widened) =
                    super::loops::widen_grown(entry_scope.get(var_name), &combined, iteration > 0)
                {
                    combined = widened;
                }
            }
            if resolved_types_differ(&combined, entry_scope.get(var_name)) {
                changed = true;
            }
            next_entry.set(var_name, combined);
        }
        entry_scope = next_entry;
        if !changed {
            break;
        }
    }

    *closure_scope = entry_scope;
}

/// Walk a closure body and propagate the types it assigns to `use (&$x)`
/// captures back into the outer scope.
///
/// `runs_once` decides how: only a closure called where it is written
/// runs exactly once, so its final state *replaces* the outer variable.
/// Any other closure may run zero or more times, whether a callee runs it
/// before returning (`array_walk` over an empty array runs it never) or it
/// is kept for later, so the assigned types are *unioned* with the outer
/// types, as PHPStan does.  Its body is walked the way a loop body is, and
/// an append inside it builds the collection instead of a one-entry shape.
pub(crate) fn process_by_ref_closure_capture<'b>(
    closure: &'b Closure<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    runs_once: bool,
) {
    let captured = by_ref_captured_names(closure);
    if captured.is_empty() {
        return;
    }
    let mut closure_scope = ScopeState::new();
    seed_closure_captures(&mut closure_scope, scope, closure);
    run_by_ref_closure(closure, captured, closure_scope, scope, ctx, runs_once, &[]);
}

/// [`process_by_ref_closure_capture`] once the closure's scope has been
/// entered with its captures.
///
/// The `detached` captures no longer share a value with the variable of
/// their name, so what the body leaves in them is returned, for the next
/// run, instead of written back.
fn run_by_ref_closure<'b>(
    closure: &'b Closure<'b>,
    captured: Vec<String>,
    mut closure_scope: ScopeState,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    runs_once: bool,
    detached: &[(Atom, Vec<ResolvedType>)],
) -> Vec<(Atom, Vec<ResolvedType>)> {
    // A callback that may run any number of times is walked as a loop body,
    // settled over its captures below.
    let cursorless = ctx.with_cursor_offset(u32::MAX);
    let full_ctx = if runs_once {
        cursorless
    } else {
        cursorless.in_repeated_body()
    };

    seed_closure_params(
        &mut closure_scope,
        &closure.parameter_list,
        closure.span().start.offset,
        &[],
        &full_ctx,
    );

    seed_by_ref_capture_fixed_point(closure, &mut closure_scope, &full_ctx, &captured);

    // Inside a `try`, an exception the body throws partway leaves the
    // captures holding what they held at that point, not what the body
    // finishes with, so the states before its throw points are collected.
    // The frame goes above the barrier the return frame puts up, which
    // keeps the body's throws from reaching the `try` directly.
    let in_try = throw_edges_collecting(ctx.flow);
    let return_frame = push_return_frame(full_ctx.flow);
    let throw_frame = in_try.then(|| push_throw_frame(full_ctx.flow));
    walk_body_forward(
        closure.body.statements.iter(),
        &mut closure_scope,
        &full_ctx,
    );
    let thrown = throw_frame.and_then(|frame| frame.finish());
    // Every `return` in the body is an exit of the closure just as much as
    // falling off its end is, and a capture written on a returning path is
    // still written.  `walk_body_forward` leaves only the fall-through
    // state behind, so the returning paths are folded back in here.
    if let Some(returned) = return_frame.finish() {
        closure_scope.merge_branch(&returned);
    }

    let slots = detached
        .iter()
        .map(|(key, types)| {
            let left = closure_scope.get(key);
            (
                *key,
                if left.is_empty() {
                    types.clone()
                } else {
                    left.to_vec()
                },
            )
        })
        .collect();
    // A capture the body only reads through still holds the object it
    // held, and whatever else names that object still does too.  What the
    // body writes to its properties is a call effect, applied like a
    // by-value capture's.
    let written: Vec<String> = captured
        .into_iter()
        .filter(|name| !detached.iter().any(|(key, _)| key.as_str() == name))
        .filter(|name| !only_reached_through(closure, name))
        .collect();

    if let Some(thrown) = thrown {
        let mut at_throw = scope.clone();
        for var_name in &written {
            let types = thrown.get(var_name);
            if types.is_empty() {
                continue;
            }
            let mut held = if runs_once {
                Vec::new()
            } else {
                scope.get(var_name).to_vec()
            };
            ResolvedType::extend_unique(&mut held, types.to_vec());
            at_throw.invalidate_dependent_keys(var_name);
            at_throw.invalidate_proofs(var_name);
            at_throw.set(var_name, held);
        }
        record_throw_edge(ctx.flow, &at_throw);
    }

    for var_name in written {
        scope.invalidate_dependent_keys(&var_name);
        scope.invalidate_proofs(&var_name);
        let types = closure_scope.get(&var_name).to_vec();
        if !types.is_empty() {
            // A capture the closure may set to anything is anything
            // afterwards: joined with the old type, a `mixed` would read as
            // the old type alone.
            if runs_once || types.iter().any(|rt| rt.type_string.is_mixed()) {
                scope.set(&var_name, types);
            } else {
                let mut combined = scope.get(&var_name).to_vec();
                ResolvedType::extend_unique(&mut combined, types);
                scope.set(&var_name, combined);
            }
        } else if closure_scope.contains(&var_name) {
            // The closure writes a value of no known type (an untyped
            // parameter). Left without a type, the read would fall back to
            // what was assigned before the closure.
            scope.set(
                &var_name,
                vec![ResolvedType::from_type_string(PhpType::mixed())],
            );
        }
    }
    slots
}

/// Whether every use of `var_name` in the body of `closure` reads through
/// it, as the object of a property access or a method call
/// (`$self->foo = null`, `$self->reset()`), so running the body cannot
/// put another value in the variable.  Any other use (an assignment, an
/// argument that may be taken by reference, a nested capture) may.
fn only_reached_through(closure: &Closure<'_>, var_name: &str) -> bool {
    let mut uses = ReceiverUses {
        name: var_name.as_bytes(),
        all: 0,
        through: 0,
    };
    for stmt in closure.body.statements.iter() {
        ReceiverUseCounter.walk_statement(stmt, &mut uses);
    }
    uses.all == uses.through
}

struct ReceiverUses<'n> {
    name: &'n [u8],
    /// Every occurrence of the variable.
    all: u32,
    /// The occurrences that are the object of an access or a call.
    through: u32,
}

struct ReceiverUseCounter;

impl<'ast, 'arena, 'n> Walker<'ast, 'arena, ReceiverUses<'n>> for ReceiverUseCounter {
    crate::ast_walk::iterative_binary_walk!(ReceiverUses<'n>);

    fn walk_in_direct_variable(
        &self,
        var: &'ast DirectVariable<'arena>,
        uses: &mut ReceiverUses<'n>,
    ) {
        if var.name == uses.name {
            uses.all += 1;
        }
    }

    fn walk_in_expression(&self, expr: &'ast Expression<'arena>, uses: &mut ReceiverUses<'n>) {
        let object = match expr {
            Expression::Access(Access::Property(access)) => access.object,
            Expression::Access(Access::NullSafeProperty(access)) => access.object,
            Expression::Call(Call::Method(call)) => call.object,
            Expression::Call(Call::NullSafeMethod(call)) => call.object,
            _ => return,
        };
        if let Expression::Variable(Variable::Direct(var)) = object
            && var.name == uses.name
        {
            uses.through += 1;
        }
    }
}

/// Write what the call `expr` hands back through the variables it passes
/// by reference, once its arguments have been evaluated.
///
/// The expression walk calls this at every call it evaluates, so a write
/// lands where the call happens: `preg_match('/(a)/', $s, $m) && $m[1]`
/// reads the `$m` the call filled, and in `$file = end($file);` the
/// assignment that follows the call is what `$file` ends up holding.
pub(crate) fn process_pass_by_ref<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Only a variable passed as an argument, or an offset of one, can be
    // written through a by-reference parameter, so a call without one is
    // left alone before anything is looked up.  `extract()` is the
    // exception: it writes locals named by its argument's keys, whatever
    // the argument is.
    super::by_ref_builtins::seed_http_response_header(expr, scope, ctx);
    let passes_variable = passes_a_variable(expr);
    if !passes_variable
        && !is_extract_call(expr)
        && !super::array_assignment::passes_a_property_first(expr)
    {
        return;
    }

    // A callee taking the closure variable by reference may put something
    // else in it without the passes below noticing (an untyped `&$cb`
    // leaves a typed variable alone), so passing it on to one, or to a
    // callee that cannot be found, is enough to stop trusting that a later
    // call runs the closure it was assigned.  One that takes it by value
    // cannot change what the variable holds.
    if !scope.closure_literals.is_empty()
        && let Some(arg_list) = call_argument_list(expr)
    {
        let holders: Vec<&str> = arg_list
            .arguments
            .iter()
            .filter_map(|arg| match arg.value() {
                Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
                _ => None,
            })
            .filter(|name| scope.held_closure(name).is_some())
            .collect();
        if !holders.is_empty() {
            let passed_by_value: Vec<&str> = by_ref_call(expr, scope, ctx)
                .map(|call| {
                    let bound =
                        crate::call_args::bind_args_to_params(&call.parameters, call.arguments);
                    call.parameters
                        .iter()
                        .zip(bound)
                        .filter(|(param, _)| !param.is_reference && !param.is_variadic)
                        .filter_map(|(_, arg)| match arg {
                            Some(Expression::Variable(Variable::Direct(dv))) => {
                                Some(bytes_to_str(dv.name))
                            }
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            for holder in holders {
                if !passed_by_value.contains(&holder) {
                    scope.forget_held_closure(holder);
                }
            }
        }
    }

    if super::array_assignment::process_array_push_call(expr, scope, ctx)
        || super::array_assignment::process_array_cursor_call(expr, scope, ctx)
        || super::array_assignment::process_array_sort_call(expr, scope, ctx)
        || super::array_assignment::process_array_splice_call(expr, scope, ctx)
    {
        return;
    }
    // Other by-reference parameters are only followed into variables.
    if !passes_variable && !is_extract_call(expr) {
        return;
    }
    if apply_callable_by_ref_types(expr, scope, ctx) {
        return;
    }
    if !process_extract_call(expr, scope, ctx) {
        apply_by_ref_parameter_types(expr, scope, ctx);
    }
}

/// Give the variables a call through a callable value (`$cb($save)`) passes
/// by reference the types its signature gives those parameters, the way a
/// call to a declared function leaves them.  Returns whether `expr` calls
/// a value rather than a function by name.
///
/// The value's signature is all there is to go by: a closure the variable
/// holds, or a `callable(bool &$save): void` it is declared as. An object
/// is called through its `__invoke()`, a method like any other, and a
/// callable string or array is a call of the function or method it names.
fn apply_callable_by_ref_types<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let Expression::Call(Call::Function(call)) = expr else {
        return false;
    };
    if matches!(call.function, Expression::Identifier(_)) {
        return false;
    }
    let callee = resolve_rhs_with_scope(call.function, scope, ctx);
    if callee.is_empty() {
        return true;
    }
    let joined = ResolvedType::types_joined(&callee);
    let Some(params) = joined.callable_param_types() else {
        let calls = value_calls(&call.argument_list, callee, scope, ctx);
        // Only one of several callees runs, so each writes to the scope
        // the call found.
        let before = (calls.len() > 1).then(|| scope.clone());
        for (index, call) in calls.iter().enumerate() {
            match &before {
                Some(before) if index > 0 => {
                    let mut branch = before.clone();
                    seed_by_ref_parameters(expr, call, &mut branch, ctx);
                    scope.merge_branch(&branch);
                }
                _ => seed_by_ref_parameters(expr, call, scope, ctx),
            }
        }
        return true;
    };
    if !params.iter().any(|param| param.by_ref) {
        return true;
    }
    let params = params.to_vec();
    for (index, arg) in call.argument_list.arguments.iter().enumerate() {
        let Argument::Positional(arg) = arg else {
            break;
        };
        if arg.ellipsis.is_some() {
            break;
        }
        let Some(param) = params
            .get(index)
            .or_else(|| params.last().filter(|param| param.variadic))
        else {
            break;
        };
        // A parameter that names no type leaves nothing sounder than what
        // the variable held, as for a declared function's.
        let out_type = param.out_type.as_ref().unwrap_or(&param.type_hint);
        if !param.by_ref || out_type.is_mixed() {
            continue;
        }
        let written = ctx.resolved_types_for(out_type.clone());
        match arg.value {
            Expression::Variable(Variable::Direct(dv)) => {
                let name = bytes_to_str(dv.name);
                scope.set(name, written);
                scope.invalidate_proofs(name);
                scope.forget_array_reads(name, ArrayRewrite::Replaced);
                let documented = scope.get(name).to_vec();
                scope.note_documented(name, &documented);
            }
            target @ Expression::ArrayAccess(_) => {
                let Some(key) = super::array_assignment::by_ref_offset_target(target, scope, ctx)
                else {
                    continue;
                };
                scope.set(&key, written);
                super::array_assignment::write_offset_back(target, &key, scope, ctx);
            }
            _ => {}
        }
    }
    true
}

/// A call that can write through by-reference parameters: the arguments it
/// passes, the parameters they bind to, and the callee those belong to,
/// which an out type read from the callee's body or `@param-out` needs.
pub(super) struct ByRefCall<'b> {
    pub(super) arguments: &'b ArgumentList<'b>,
    pub(super) parameters: crate::types::SharedVec<ParameterInfo>,
    pub(super) callee: OutParamCallee,
}

/// Give the variables a call passes by reference the types its parameters
/// leave in them.
fn apply_by_ref_parameter_types<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // `preg_match`'s `$matches` is typed from the pattern, which needs no
    // callee, and it has no other by-reference parameter beside it, so
    // nothing below is left to do once the pattern has typed it.
    if seed_preg_matches(expr, scope, ctx)
        || super::by_ref_builtins::apply_settype(expr, scope, ctx)
    {
        return;
    }
    if let Some(call) = by_ref_call(expr, scope, ctx) {
        seed_by_ref_parameters(expr, &call, scope, ctx);
        super::by_ref_builtins::refine_proc_open_pipes(&call, scope, ctx);
    }
}

/// The call `expr` makes, for the by-reference passes: a function, or a
/// method or constructor on whichever class the receiver names first that
/// declares it.
pub(super) fn by_ref_call<'b>(
    expr: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ByRefCall<'b>> {
    match expr {
        Expression::Call(Call::Function(call)) => {
            let Expression::Identifier(ident) = call.function else {
                let callee = resolve_rhs_with_scope(call.function, scope, ctx);
                let mut calls = value_calls(&call.argument_list, callee, scope, ctx);
                return if calls.len() == 1 { calls.pop() } else { None };
            };
            let function_loader = ctx.loaders.function_loader?;
            let function = function_loader(
                bytes_to_str(ident.value()),
                call.function.span().start.offset,
            )?;
            Some(ByRefCall {
                arguments: &call.argument_list,
                parameters: function.parameters.clone(),
                callee: OutParamCallee::Function(Box::new(function)),
            })
        }
        Expression::Call(Call::Method(call)) => named_method_call(
            &call.argument_list,
            &call.method,
            &receiver_classes(call.object, scope, ctx),
            false,
            scope,
            ctx,
        ),
        Expression::Call(Call::NullSafeMethod(call)) => named_method_call(
            &call.argument_list,
            &call.method,
            &receiver_classes(call.object, scope, ctx),
            false,
            scope,
            ctx,
        ),
        Expression::Call(Call::StaticMethod(call)) => named_method_call(
            &call.argument_list,
            &call.method,
            &static_receiver_classes(call.class, scope, ctx),
            true,
            scope,
            ctx,
        ),
        Expression::Instantiation(new) => method_call_on(
            new.argument_list.as_ref()?,
            "__construct",
            &static_receiver_classes(new.class, scope, ctx),
            true,
            scope,
            ctx,
        ),
        _ => None,
    }
}

/// The calls that calling a value of one of `types` may make: of each
/// function or method a callable string or array names, and of an object's
/// `__invoke()`.
fn value_calls<'b>(
    arguments: &'b ArgumentList<'b>,
    types: Vec<ResolvedType>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ByRefCall<'b>> {
    let (callees, _) = named_callees(
        types.iter().map(|rt| &rt.type_string),
        &ctx.file,
        &ctx.current_class.fqn(),
        ctx.loaders.function_loader,
        ctx.resolved_class_cache,
    );
    callees
        .into_iter()
        .map(|callee| ByRefCall {
            arguments,
            parameters: callee.parameters(),
            callee,
        })
        .chain(invoke_call(arguments, types, scope, ctx))
        .collect()
}

/// The `__invoke()` call that calling a value of one of `types` makes.
///
/// `None` when one of them is a closure or another callable, whose
/// parameters its own signature gives: the `Closure` class declares an
/// `__invoke()` that says nothing about them.
fn invoke_call<'b>(
    arguments: &'b ArgumentList<'b>,
    types: Vec<ResolvedType>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ByRefCall<'b>> {
    let calls_signature = types.iter().any(|rt| {
        rt.type_string
            .union_members()
            .iter()
            .any(|member| member.is_callable())
    });
    if calls_signature {
        return None;
    }
    method_call_on(
        arguments,
        "__invoke",
        &ResolvedType::into_arced_classes(types),
        false,
        scope,
        ctx,
    )
}

/// The method a call's `selector` names on the first of `classes` that has
/// it, with the arguments the call passes it.
fn named_method_call<'b>(
    arguments: &'b ArgumentList<'b>,
    selector: &ClassLikeMemberSelector<'_>,
    classes: &[Arc<ClassInfo>],
    through_class: bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ByRefCall<'b>> {
    let ClassLikeMemberSelector::Identifier(ident) = selector else {
        return None;
    };
    method_call_on(
        arguments,
        bytes_to_str(ident.value),
        classes,
        through_class,
        scope,
        ctx,
    )
}

/// `method_name` on the first of `classes` that has it, once everything the
/// class inherits is merged in, with the arguments the call passes it.
fn method_call_on<'b>(
    arguments: &'b ArgumentList<'b>,
    method_name: &str,
    classes: &[Arc<ClassInfo>],
    through_class: bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ByRefCall<'b>> {
    classes.iter().find_map(|class| {
        let merged = ctx.method_owner(
            class,
            method_name,
            through_class,
            scope.bound_scope.as_deref(),
        );
        let parameters = merged.get_method(method_name)?.parameters.clone();
        Some(ByRefCall {
            arguments,
            parameters,
            callee: OutParamCallee::Method(merged, atom(method_name)),
        })
    })
}

/// Whether the call `expr` passes a plain variable as one of its arguments
/// (`$matches` in `preg_match($pattern, $subject, $matches)`), or an offset
/// (`$rows['tags']`), the kinds of argument a by-reference parameter can
/// write through.
fn passes_a_variable(expr: &Expression<'_>) -> bool {
    call_argument_list(expr).is_some_and(|arg_list| {
        arg_list.arguments.iter().any(|arg| {
            matches!(
                arg.value(),
                Expression::Variable(Variable::Direct(_)) | Expression::ArrayAccess(_)
            )
        })
    })
}

/// The variables among those `tracked` accepts that the call `expr` hands
/// to a parameter its callee takes by reference, as they are or through an
/// offset (`sort($seen)`, `preg_match($p, $s, $found['m'])`).  A callee
/// that cannot be found could take any argument by reference.
pub(super) fn by_reference_arguments<'b>(
    expr: &'b Expression<'b>,
    tracked: impl Fn(&str) -> bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<&'b str> {
    fn root<'b>(arg: &'b Expression<'b>) -> Option<&'b str> {
        match arg {
            Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
            Expression::ArrayAccess(access) => root(access.array),
            _ => None,
        }
    }
    let Some(arguments) = call_argument_list(expr) else {
        return Vec::new();
    };
    let passed: Vec<&'b str> = arguments
        .arguments
        .iter()
        .filter_map(|arg| root(arg.value()))
        .filter(|name| tracked(name))
        .collect();
    if passed.is_empty() {
        return passed;
    }
    let Some(call) = by_ref_call(expr, scope, ctx) else {
        return passed;
    };
    let bound = crate::call_args::bind_args_to_params(&call.parameters, call.arguments);
    call.parameters
        .iter()
        .zip(bound)
        .filter(|(param, _)| param.is_reference)
        .filter_map(|(_, arg)| root(arg?))
        .filter(|name| tracked(name))
        .collect()
}

/// The arguments the call or instantiation `expr` passes, if it is one.
fn call_argument_list<'a, 'b>(expr: &'a Expression<'b>) -> Option<&'a ArgumentList<'b>> {
    match expr {
        Expression::Call(Call::Function(fc)) => Some(&fc.argument_list),
        Expression::Call(Call::Method(mc)) => Some(&mc.argument_list),
        Expression::Call(Call::NullSafeMethod(mc)) => Some(&mc.argument_list),
        Expression::Call(Call::StaticMethod(sc)) => Some(&sc.argument_list),
        Expression::Instantiation(inst) => inst.argument_list.as_ref(),
        _ => None,
    }
}
